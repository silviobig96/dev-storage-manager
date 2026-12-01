use super::*;
use crate::{DeveloperToolsScanRunner, NodeRuntimesScanRunner};
use dev_storage_core::providers::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Legacy,
    Caches,
    Runtimes,
}

impl Route {
    fn group(self) -> ProviderScanGroup {
        match self {
            Self::Legacy | Self::Caches => ProviderScanGroup::JavaScriptCaches,
            Self::Runtimes => ProviderScanGroup::NodeRuntimes,
        }
    }

    fn start(
        self,
        service: &ApplicationService<Adapter>,
        request: &ScanRequest,
    ) -> Result<ScanSnapshot, ScanFailure> {
        match self {
            Self::Legacy => service.start_developer_tools_scan(DeveloperToolsScanRequest {
                request_id: request.request_id.clone(),
                expected_epoch: request.expected_epoch.clone(),
                mode: request.mode,
            }),
            Self::Caches | Self::Runtimes => service.start_provider_scan(ProviderScanRequest {
                request_id: request.request_id.clone(),
                expected_epoch: request.expected_epoch.clone(),
                mode: request.mode,
                group: self.group(),
            }),
        }
    }
}

struct CountedRunner {
    route: Route,
    calls: Arc<AtomicUsize>,
    entered: mpsc::Sender<(Route, ScanMode)>,
    release: Arc<Mutex<mpsc::Receiver<()>>>,
}

impl CountedRunner {
    fn hold<T: Clone>(
        &self,
        mode: ScanMode,
        rows: T,
        publish: &mut dyn FnMut(ScanProgress, T),
    ) -> (ScanReport, T) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let progress = ScanProgress {
            workspaces: vec![],
            metrics: empty_metrics(),
            coverage: Coverage::Unavailable,
            diagnostics: vec![],
            entry_attempts: DecimalQuantity(5),
        };
        publish(progress.clone(), rows.clone());
        self.entered.send((self.route, mode)).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        (
            ScanReport {
                progress,
                state: ScanState::Completed,
                failure: None,
                stop_reason: None,
            },
            rows,
        )
    }
}

impl DeveloperToolsScanRunner for CountedRunner {
    fn run(
        &self,
        mode: ScanMode,
        _: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult) {
        let mut rows = DeveloperToolsResult::pending();
        for spec in catalog() {
            rows.update(validate_provider_observation(&ProviderObservation {
                root_id: spec.root_id,
                outcome: ProviderOutcome::Missing,
                evidence: None,
                metrics: None,
                coverage: Coverage::Unavailable,
                proposed_protection: SafetyLevel::Protected,
                covered_by_root_ids: vec![],
            }));
        }
        self.hold(mode, rows, publish)
    }
}

impl NodeRuntimesScanRunner for CountedRunner {
    fn run(
        &self,
        mode: ScanMode,
        _: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult) {
        let mut rows = NodeRuntimesResult::pending();
        for layout in RuntimeLayout::ALL {
            rows.set_location(
                layout,
                RuntimeLocationOutcome::Missing,
                RuntimeLocationCounts::default(),
            );
        }
        self.hold(mode, rows, publish)
    }
}

struct Harness {
    service: ApplicationService<Adapter>,
    calls: Arc<AtomicUsize>,
    entered: mpsc::Receiver<(Route, ScanMode)>,
    release: mpsc::Sender<()>,
}

fn harness(enable_scoped: bool) -> Harness {
    let calls = Arc::new(AtomicUsize::new(0));
    let (entered, observed) = mpsc::channel();
    let (release, receive) = mpsc::channel();
    let receive = Arc::new(Mutex::new(receive));
    let runner = |route| {
        Arc::new(CountedRunner {
            route,
            calls: calls.clone(),
            entered: entered.clone(),
            release: receive.clone(),
        })
    };
    let mut service = ApplicationService::new_with_scan_runner(
        Adapter,
        Database::open_in_memory().unwrap(),
        Arc::new(NeverRun::default()),
    )
    .with_developer_tools_scan_runner(runner(Route::Legacy));
    if enable_scoped {
        service =
            service.with_provider_scan_runners(runner(Route::Caches), runner(Route::Runtimes));
    }
    Harness {
        service,
        calls,
        entered: observed,
        release,
    }
}

#[test]
fn scan_scoped_provider_unavailable_until_installed_for_either_group() {
    let h = harness(false);
    let request = request(&h.service, vec![], 1);
    for route in [Route::Caches, Route::Runtimes] {
        assert_eq!(
            route.start(&h.service, &request).unwrap_err().code,
            ScanErrorCode::ApplicationUnavailable
        );
    }
    let status = h.service.current_scan().unwrap();
    assert_eq!(status.epoch, request.expected_epoch);
    assert!(status.session.is_none());
    assert_eq!(h.calls.load(Ordering::SeqCst), 0);
    Route::Legacy.start(&h.service, &request).unwrap();
    assert_eq!(
        h.entered.recv_timeout(Duration::from_secs(2)).unwrap(),
        (Route::Legacy, ScanMode::Quick)
    );
    assert!(
        Route::Caches
            .start(&h.service, &request)
            .unwrap()
            .worker_active
    );
    h.release.send(()).unwrap();
    assert_eq!(wait_scan(&h.service).state, ScanState::Completed);
    assert_eq!(h.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn scan_scoped_provider_lost_start_recovers_and_replays_across_commands() {
    for (origin, replay) in [
        (Route::Legacy, Route::Caches),
        (Route::Caches, Route::Legacy),
        (Route::Runtimes, Route::Runtimes),
    ] {
        let h = harness(true);
        let mut req = request(&h.service, vec![], 1);
        req.mode = ScanMode::Deep;
        drop(origin.start(&h.service, &req).unwrap());
        assert_eq!(
            h.entered.recv_timeout(Duration::from_secs(2)).unwrap(),
            (origin, ScanMode::Deep)
        );
        let status = h.service.current_scan().unwrap();
        assert_ne!(req.expected_epoch, status.epoch);
        let active = status.session.unwrap();
        assert!(active.worker_active);
        assert_eq!(active.request_id, req.request_id);
        assert_eq!(active.entry_attempts, DecimalQuantity(5));
        match origin {
            Route::Legacy | Route::Caches => assert!(active
                .developer_tools()
                .unwrap()
                .variants()
                .iter()
                .all(|r| r.outcome() == ProviderOutcome::Missing)),
            Route::Runtimes => assert!(active
                .node_runtimes()
                .unwrap()
                .managers()
                .iter()
                .flat_map(|manager| manager.locations())
                .all(|r| r.outcome() == RuntimeLocationOutcome::Missing)),
        }
        assert_eq!(h.service.scan_session(&active.session_id).unwrap(), active);
        assert_eq!(replay.start(&h.service, &req).unwrap(), active);
        let other = if origin == Route::Runtimes {
            Route::Caches
        } else {
            Route::Runtimes
        };
        assert_eq!(
            other.start(&h.service, &req).unwrap_err().code,
            ScanErrorCode::RequestConflict
        );
        let mut changed = req.clone();
        changed.mode = ScanMode::Quick;
        assert_eq!(
            replay.start(&h.service, &changed).unwrap_err().code,
            ScanErrorCode::RequestConflict
        );
        assert_eq!(
            h.service.start_scan(req.clone()).unwrap_err().code,
            ScanErrorCode::RequestConflict
        );
        let mut stale = request(&h.service, vec![], 2);
        stale.expected_epoch = req.expected_epoch.clone();
        assert_eq!(
            other.start(&h.service, &stale).unwrap_err().code,
            ScanErrorCode::StaleEpoch
        );
        h.release.send(()).unwrap();
        let terminal = wait_scan(&h.service);
        assert_eq!(terminal.state, ScanState::Completed);
        assert_eq!(terminal.session_id, active.session_id);
        assert!(terminal.revision.0 > active.revision.0);
        assert_eq!(terminal.scope, active.scope);
        assert_eq!(replay.start(&h.service, &req).unwrap(), terminal);
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn scan_scoped_provider_cancelling_holds_all_starts_and_workspace_writes_until_exit() {
    for route in [Route::Caches, Route::Runtimes] {
        let h = harness(true);
        let id = add(&h.service, "/fixture/selected");
        let req = request(&h.service, vec![], 1);
        let accepted = route.start(&h.service, &req).unwrap();
        h.entered.recv_timeout(Duration::from_secs(2)).unwrap();
        let cancelling = h.service.cancel_scan(&accepted.session_id).unwrap();
        assert!(cancelling.worker_active);
        assert!(cancelling.finished_at.is_none());
        assert_eq!(cancelling.state, ScanState::Cancelling);
        let distinct = request(&h.service, vec![id], 2);
        for other in [Route::Legacy, Route::Caches, Route::Runtimes] {
            assert_eq!(
                other.start(&h.service, &distinct).unwrap_err().code,
                ScanErrorCode::ScanBusy
            );
        }
        assert_eq!(
            h.service.start_scan(distinct).unwrap_err().code,
            ScanErrorCode::ScanBusy
        );
        assert_eq!(
            h.service.reserve_workspace_change().err().unwrap().code,
            WorkspaceErrorCode::ScanInProgress
        );
        assert_eq!(
            h.service
                .set_workspace_enabled(id, false, 2)
                .unwrap_err()
                .code,
            WorkspaceErrorCode::ScanInProgress
        );
        assert_eq!(h.service.health().unwrap().platform, Platform::MacOs);
        assert_eq!(h.service.list_workspaces().unwrap().workspaces.len(), 1);
        assert_eq!(
            h.service.check_workspace(id, 3).unwrap().checked_at,
            Some(3)
        );
        assert_eq!(route.start(&h.service, &req).unwrap(), cancelling);
        h.release.send(()).unwrap();
        let done = wait_scan(&h.service);
        assert_eq!(done.state, ScanState::Cancelled);
        assert!(!done.worker_active);
        assert!(done.finished_at.is_some());
        assert_eq!(h.calls.load(Ordering::SeqCst), 1);
        assert!(h.service.set_workspace_enabled(id, false, 4).is_ok());
    }
}

#[test]
fn scan_scoped_provider_rejected_publication_retains_node_prefix_and_terminal_reserve() {
    for wrong_family in [false, true] {
        let h = harness(true);
        let req = request(&h.service, vec![], 1);
        let accepted = Route::Runtimes.start(&h.service, &req).unwrap();
        h.entered.recv_timeout(Duration::from_secs(2)).unwrap();
        let approved = h.service.scan_session(&accepted.session_id).unwrap();
        let mut update = ScanProgress {
            workspaces: vec![],
            metrics: empty_metrics(),
            coverage: Coverage::Unavailable,
            entry_attempts: DecimalQuantity(6),
            diagnostics: vec![],
        };
        let candidate_scope = if wrong_family {
            ScanSnapshotScope::JavaScriptCaches(Box::new(DeveloperToolsResult::pending()))
        } else {
            update.diagnostics = vec![
                ScanDiagnostic {
                    workspace_id: None,
                    provider_root_id: None,
                    runtime: Some(RuntimeDiagnosticScope::Layout(RuntimeLayout::VoltaDefault)),
                    code: ScanDiagnosticCode::RuntimeParentChanged,
                    severity: DiagnosticSeverity::Warning,
                    count: DecimalQuantity(1),
                };
                ScanLimits::for_mode(req.mode).max_diagnostic_groups() + 1
            ];
            approved.scope.clone()
        };
        publish(
            &h.service.scans.shared,
            &accepted.session_id,
            update,
            Some(candidate_scope),
        );
        let stopping = h.service.scan_session(&accepted.session_id).unwrap();
        assert_eq!(stopping.state, ScanState::Stopping);
        assert!(stopping.worker_active);
        assert_eq!(stopping.stop_reason, Some(StopReason::ResultLimit));
        assert_eq!(stopping.scope, approved.scope);
        assert_eq!(stopping.entry_attempts, DecimalQuantity(5));
        assert!(fits(&stopping, false));
        h.release.send(()).unwrap();
        let done = wait_scan(&h.service);
        assert_eq!(done.state, ScanState::Partial);
        assert_eq!(done.stop_reason, Some(StopReason::ResultLimit));
        assert_eq!(done.scope, approved.scope);
        assert_eq!(done.entry_attempts, DecimalQuantity(5));
        assert_eq!(done.diagnostics.len(), 1);
        assert_eq!(done.diagnostics[0].code, ScanDiagnosticCode::ResultLimit);
        assert!(fits(&done, true));
    }
}
