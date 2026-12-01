use super::*;
use crate::DeveloperToolsScanRunner;
use dev_storage_core::providers::*;

struct Fixture {
    calls: AtomicUsize,
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
    finish: FixtureFinish,
}
#[derive(Clone, Copy)]
enum FixtureFinish {
    Normal,
    Panic,
    OverBudget,
    EmptyRoot,
}

impl DeveloperToolsScanRunner for Fixture {
    fn run(
        &self,
        _: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut rows = DeveloperToolsResult::pending();
        let spec = &catalog()[0];
        let mut progress = progress(&[]);
        if matches!(self.finish, FixtureFinish::EmptyRoot) {
            progress.metrics = ScanMetrics {
                unique_files: DecimalQuantity(0),
                observed_logical_bytes: DecimalQuantity(0),
                observed_allocated_bytes: Some(DecimalQuantity(0)),
                allocation_measured_files: DecimalQuantity(0),
                ..metrics()
            };
        }
        rows.update(validate_provider_observation(&ProviderObservation {
            root_id: spec.root_id,
            outcome: ProviderOutcome::Measured,
            evidence: Some(spec.evidence),
            metrics: Some(progress.metrics.clone()),
            coverage: Coverage::CompleteWithinPolicy,
            proposed_protection: SafetyLevel::Protected,
            covered_by_root_ids: vec![],
        }));
        publish(progress.clone(), rows.clone());
        self.entered.send(()).unwrap();
        self.release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        match self.finish {
            FixtureFinish::Normal if control.checkpoint().is_ok() => {
                for spec in &catalog()[1..] {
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
            }
            FixtureFinish::Normal | FixtureFinish::EmptyRoot => (),
            FixtureFinish::Panic => panic!("fixture worker panic"),
            FixtureFinish::OverBudget => {
                progress.diagnostics = vec![
                    ScanDiagnostic {
                        runtime: None,
                        provider_root_id: None,
                        workspace_id: None,
                        code: ScanDiagnosticCode::ResultLimit,
                        severity: DiagnosticSeverity::Warning,
                        count: DecimalQuantity(1)
                    };
                    1500
                ];
                assert!(
                    serde_json::to_vec(&progress.diagnostics).unwrap().len()
                        > ScanLimits::for_mode(ScanMode::Quick).max_snapshot_bytes()
                );
            }
        }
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
fn fixture(
    finish: FixtureFinish,
) -> (
    ApplicationService<Adapter>,
    Arc<Fixture>,
    mpsc::Receiver<()>,
    mpsc::Sender<()>,
) {
    let (entered, observed) = mpsc::channel();
    let (release, receive) = mpsc::channel();
    let fixture = Arc::new(Fixture {
        calls: AtomicUsize::new(0),
        entered,
        release: Mutex::new(receive),
        finish,
    });
    let service = ApplicationService::new_with_scan_runner(
        Adapter,
        Database::open_in_memory().unwrap(),
        Arc::new(NeverRun::default()),
    )
    .with_developer_tools_scan_runner(fixture.clone());
    (service, fixture, observed, release)
}
fn tools_request(workspace: &ScanRequest) -> DeveloperToolsScanRequest {
    DeveloperToolsScanRequest {
        request_id: workspace.request_id.clone(),
        expected_epoch: workspace.expected_epoch.clone(),
        mode: workspace.mode,
    }
}
fn assert_rows(snapshot: &ScanSnapshot) {
    let serialized = serde_json::to_value(snapshot).unwrap();
    assert_eq!(
        serialized["protection"],
        serde_json::to_value(measurement_protection()).unwrap()
    );
    let rows = serialized["developerTools"]["variants"].as_array().unwrap();
    assert_eq!(rows.len(), 5);
    for (spec, row) in catalog().iter().zip(rows) {
        assert_eq!(row["rootId"], serde_json::to_value(spec.root_id).unwrap());
        assert_eq!(row["validatedProtection"]["safetyLevel"], "protected");
    }
    assert!(snapshot.workspaces().is_empty());
    assert!(fits(snapshot, !snapshot.worker_active));
}

#[test]
fn scan_provider_shared_session_and_replay() {
    let (service, fixture, entered, release) = fixture(FixtureFinish::Normal);
    let workspace = request(&service, vec![], 1);
    let req = tools_request(&workspace);
    let mut invalid = serde_json::to_value(&req).unwrap();
    invalid["workspaceIds"] = serde_json::json!([]);
    assert!(serde_json::from_value::<DeveloperToolsScanRequest>(invalid).is_err());
    assert_eq!(
        service.start_scan(workspace.clone()).unwrap_err().code,
        ScanErrorCode::ScopeEmpty
    );
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 0);
    let start = service.start_developer_tools_scan(req.clone()).unwrap();
    assert_rows(&start);
    assert!(start
        .developer_tools()
        .unwrap()
        .variants()
        .iter()
        .all(|r| r.outcome() == ProviderOutcome::NotAttempted));
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let running = service.start_developer_tools_scan(req.clone()).unwrap();
    assert_eq!(running.state, ScanState::Running);
    assert_eq!(
        service.current_scan().unwrap().session.as_ref(),
        Some(&running)
    );
    assert_eq!(running, service.scan_session(&start.session_id).unwrap());
    assert_eq!(
        service.start_scan(workspace).unwrap_err().code,
        ScanErrorCode::RequestConflict
    );
    let mut changed = req.clone();
    changed.mode = ScanMode::Deep;
    assert_eq!(
        service
            .start_developer_tools_scan(changed)
            .unwrap_err()
            .code,
        ScanErrorCode::RequestConflict
    );
    let current = request(&service, vec![], 2);
    assert_eq!(
        service.start_scan(current.clone()).unwrap_err().code,
        ScanErrorCode::ScanBusy
    );
    let mut stale = tools_request(&current);
    stale.expected_epoch = req.expected_epoch.clone();
    assert_eq!(
        service.start_developer_tools_scan(stale).unwrap_err().code,
        ScanErrorCode::StaleEpoch
    );
    release.send(()).unwrap();
    let done = wait_scan(&service);
    assert_eq!(done, service.start_developer_tools_scan(req).unwrap());
    assert_eq!(done.state, ScanState::Completed);
    let variants = done.developer_tools().unwrap().variants();
    assert_eq!(variants[0].outcome(), ProviderOutcome::Measured);
    assert!(variants[1..]
        .iter()
        .all(|r| r.outcome() == ProviderOutcome::Missing));
    assert_eq!(fixture.calls.load(Ordering::SeqCst), 1);
}
#[test]
fn scan_provider_cancel_retains_gate_and_bounds_json() {
    for finish in [
        FixtureFinish::Normal,
        FixtureFinish::Panic,
        FixtureFinish::OverBudget,
    ] {
        let (service, _, entered, release) = fixture(finish);
        let id = add(&service, "/fixture/a");
        let req = tools_request(&request(&service, vec![], 1));
        let start = service.start_developer_tools_scan(req).unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        if matches!(finish, FixtureFinish::Normal) {
            let stopped = service.cancel_scan(&start.session_id).unwrap();
            assert!(stopped.worker_active);
            assert_eq!(stopped.state, ScanState::Cancelling);
            assert_rows(&stopped);
            assert_eq!(
                stopped.developer_tools().unwrap().variants()[0].coverage(),
                Coverage::Partial
            );
        }
        assert_eq!(service.check_workspace(id, 5).unwrap().checked_at, Some(5));
        assert_eq!(
            service.reserve_workspace_change().err().unwrap().code,
            WorkspaceErrorCode::ScanInProgress
        );
        release.send(()).unwrap();
        let done = wait_scan(&service);
        assert!(!done.worker_active);
        assert_rows(&done);
        let rows = done.developer_tools().unwrap().variants();
        assert!(rows[1..]
            .iter()
            .all(|r| r.outcome() == ProviderOutcome::NotAttempted));
        assert_eq!(
            rows[0].metrics().unwrap().observed_logical_bytes,
            DecimalQuantity(3)
        );
        assert_eq!(
            done.developer_tools().unwrap().variants()[0].coverage(),
            Coverage::Partial
        );
        match finish {
            FixtureFinish::Normal | FixtureFinish::EmptyRoot => {
                assert_eq!(done.state, ScanState::Cancelled)
            }
            FixtureFinish::Panic => assert_eq!(done.state, ScanState::Error),
            FixtureFinish::OverBudget => {
                assert_eq!(done.stop_reason, Some(StopReason::ResultLimit))
            }
        }
        assert!(service.reserve_workspace_change().is_ok());
    }
}

#[test]
fn scan_provider_cancelling_empty_measured_root_keeps_allocation_unavailable() {
    let (service, _, entered, release) = fixture(FixtureFinish::EmptyRoot);
    let start = service
        .start_developer_tools_scan(tools_request(&request(&service, vec![], 1)))
        .unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let measured = service.scan_session(&start.session_id).unwrap();
    assert_eq!(
        measured.metrics.observed_allocated_bytes,
        Some(DecimalQuantity(0))
    );
    assert_eq!(
        measured.metrics.allocated_coverage,
        Coverage::CompleteWithinPolicy
    );

    let cancelling = service.cancel_scan(&start.session_id).unwrap();
    assert_eq!(cancelling.state, ScanState::Cancelling);
    assert!(cancelling.worker_active);
    release.send(()).unwrap();
    let cancelled = wait_scan(&service);
    assert_eq!(cancelled.state, ScanState::Cancelled);
    assert!(!cancelled.worker_active);
    for snapshot in [cancelling, cancelled] {
        assert_eq!(snapshot.metrics.observed_logical_bytes.0, 0);
        assert_eq!(snapshot.metrics.logical_coverage, Coverage::Partial);
        assert_eq!(snapshot.metrics.allocated_coverage, Coverage::Unavailable);
        assert_eq!(snapshot.metrics.observed_allocated_bytes, None);
        let row = &snapshot.developer_tools().unwrap().variants()[0];
        assert_eq!(row.outcome(), ProviderOutcome::Measured);
        assert_eq!(row.metrics(), Some(&snapshot.metrics));
    }
}
