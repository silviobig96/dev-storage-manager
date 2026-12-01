use dev_storage_application::ApplicationService;
use dev_storage_core::scanner::{
    DeveloperToolsScanRequest, ProviderScanRequest, ScanErrorCode, ScanFailure, ScanRequest,
    ScanSessionId, ScanSnapshot, ScanStatus,
};
use dev_storage_platform::MacOsAdapter;
use std::sync::Arc;
use tauri::{Runtime, State, Webview};

fn unavailable() -> ScanFailure {
    ScanFailure {
        code: ScanErrorCode::ApplicationUnavailable,
    }
}

async fn scan_job<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, ScanFailure> + Send + 'static,
) -> Result<T, ScanFailure> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|_| unavailable())?
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderEnvelope<T> {
    request: T,
}

fn decode_provider_request<T: serde::de::DeserializeOwned>(
    invocation: &tauri::ipc::Request<'_>,
) -> Result<T, ScanFailure> {
    use serde::Deserialize;
    let invalid = ScanFailure {
        code: ScanErrorCode::InvalidRequest,
    };
    let tauri::ipc::InvokeBody::Json(body) = invocation.body() else {
        return Err(invalid);
    };
    if !body
        .get("request")
        .is_some_and(|request| request.is_object())
    {
        return Err(invalid);
    }
    Ok(ProviderEnvelope::<T>::deserialize(body)
        .map_err(|_| invalid)?
        .request)
}

#[tauri::command]
pub async fn start_developer_tools_scan<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
    invocation: tauri::ipc::Request<'_>,
) -> Result<ScanSnapshot, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let request = decode_provider_request::<DeveloperToolsScanRequest>(&invocation)?;
    let service = state.inner().clone();
    scan_job(move || service.start_developer_tools_scan(request)).await
}

#[tauri::command]
pub async fn start_provider_scan<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
    invocation: tauri::ipc::Request<'_>,
) -> Result<ScanSnapshot, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let request = decode_provider_request::<ProviderScanRequest>(&invocation)?;
    let service = state.inner().clone();
    scan_job(move || service.start_provider_scan(request)).await
}

#[tauri::command]
pub async fn start_workspace_scan<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
    request: ScanRequest,
) -> Result<ScanSnapshot, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let service = state.inner().clone();
    scan_job(move || service.start_scan(request)).await
}

#[tauri::command]
pub async fn get_workspace_scan<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
) -> Result<ScanStatus, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let service = state.inner().clone();
    scan_job(move || service.current_scan()).await
}

#[tauri::command]
pub async fn get_workspace_scan_session<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
    session_id: ScanSessionId,
) -> Result<ScanSnapshot, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let service = state.inner().clone();
    scan_job(move || service.scan_session(&session_id)).await
}

#[tauri::command]
pub async fn cancel_workspace_scan<R: Runtime>(
    webview: Webview<R>,
    state: State<'_, Arc<ApplicationService<MacOsAdapter>>>,
    session_id: ScanSessionId,
) -> Result<ScanSnapshot, ScanFailure> {
    crate::workspaces::ensure_main(&webview).map_err(|_| unavailable())?;
    let service = state.inner().clone();
    scan_job(move || service.cancel_scan(&session_id)).await
}

#[cfg(test)]
pub(crate) mod tests {
    pub(crate) mod scoped_provider {
        include!("scans/tests/scoped_provider.rs");
    }

    use crate::workspaces::tests::invoke;
    use dev_storage_application::{ApplicationService, ScanRunner};
    use dev_storage_core::{scanner::*, workspaces::*};
    use dev_storage_persistence::Database;
    use dev_storage_platform::MacOsAdapter;
    use serde_json::{json, Value};
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    };
    use std::time::Duration;

    /// Test-only fixed catalog with no platform adapter or filesystem access.
    #[derive(Default)]
    pub(crate) struct CountedProviderRunner(pub(crate) AtomicUsize);

    impl dev_storage_application::DeveloperToolsScanRunner for CountedProviderRunner {
        fn run(
            &self,
            _: ScanMode,
            _: &ScanControl,
            _: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
        ) -> (ScanReport, DeveloperToolsResult) {
            use dev_storage_core::providers::*;
            self.0.fetch_add(1, Ordering::SeqCst);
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
            let progress = ScanProgress {
                workspaces: vec![], coverage: Coverage::Unavailable, diagnostics: vec![],
                entry_attempts: DecimalQuantity(0),
                metrics: serde_json::from_value(json!({
                    "observedLogicalBytes":"0", "observedAllocatedBytes":null,
                    "uniqueFiles":"0", "uniqueDirectories":"0", "referencesDeduplicated":"0",
                    "allocationMeasuredFiles":"0", "allocationUnknownFiles":"0", "policyExcludedEntries":"0",
                    "unmeasuredEntriesLowerBound":"0", "unmeasuredBytes":null,
                    "logicalCoverage":"unavailable", "allocatedCoverage":"unavailable"
                })).unwrap(),
            };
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

    fn provider_fixture() -> (
        Arc<CountedProviderRunner>,
        Arc<ApplicationService<MacOsAdapter>>,
    ) {
        let runner = Arc::new(CountedProviderRunner::default());
        let service = ApplicationService::new(MacOsAdapter, Database::open_in_memory().unwrap())
            .with_developer_tools_scan_runner(runner.clone());
        (runner, Arc::new(service))
    }

    const PROVIDER_START: &str = "start_developer_tools_scan";
    fn provider_request(service: &ApplicationService<MacOsAdapter>) -> Value {
        json!({"request":{"requestId":"01234567-89ab-cdef-0123-456789abcdef",
            "expectedEpoch":service.current_scan().unwrap().epoch,"mode":"quick"}})
    }

    #[test]
    fn scan_provider_ipc_contract() {
        let (runner, service) = provider_fixture();
        let app = tauri::test::mock_builder()
            .manage(service.clone())
            .invoke_handler(crate::application_handler())
            .build(crate::application_context())
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let call = |cmd, args| invoke(main.as_ref(), cmd, "tauri://localhost", args);
        let valid = provider_request(&service);
        for field in [
            "path",
            "paths",
            "limits",
            "providers",
            "overrides",
            "workspaceIds",
        ] {
            for nested in [false, true] {
                let mut invalid = valid.clone();
                let object = if nested {
                    &mut invalid["request"]
                } else {
                    &mut invalid
                };
                object[field] = json!(["fixture"]);
                assert_eq!(
                    call(PROVIDER_START, invalid).unwrap_err()["code"],
                    "invalid_request",
                    "{field}, nested={nested}"
                );
            }
        }
        for invalid in [
            json!({}),
            valid["request"].clone(),
            json!({"request":null}),
            json!([valid["request"]]),
            json!({"request":[valid["request"]["requestId"], valid["request"]["expectedEpoch"], "quick"]}),
        ] {
            assert_eq!(
                call(PROVIDER_START, invalid).unwrap_err()["code"],
                "invalid_request"
            );
        }
        assert!(service.current_scan().unwrap().session.is_none());
        assert_eq!(runner.0.load(Ordering::SeqCst), 0);
        let first = call(PROVIDER_START, valid.clone()).unwrap();
        assert_eq!(first["workspaces"], json!([]));
        assert_eq!(
            first["developerTools"]["variants"]
                .as_array()
                .unwrap()
                .len(),
            5
        );
        assert_eq!(
            call(PROVIDER_START, valid.clone()).unwrap()["sessionId"],
            first["sessionId"]
        );
        let mut workspace = valid;
        workspace["request"]["workspaceIds"] = json!(["1"]);
        assert_eq!(
            call("start_workspace_scan", workspace).unwrap_err()["code"],
            "request_conflict"
        );
        let until = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let result = call(
                "get_workspace_scan_session",
                json!({"sessionId":first["sessionId"]}),
            )
            .unwrap();
            if result["workerActive"] == false {
                assert_eq!(result["state"], "completed");
                assert!(result["developerTools"]["variants"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|r| r["outcome"] == "missing"));
                break;
            }
            assert!(std::time::Instant::now() < until);
            std::thread::yield_now();
        }
        assert_eq!(runner.0.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn scan_provider_authority_checks_acl_and_actual_parent() {
        let (runner, service) = provider_fixture();
        let entries = Arc::new(AtomicUsize::new(0));
        let count = entries.clone();
        let handler = crate::application_handler();
        let app = tauri::test::mock_builder()
            .manage(service.clone())
            .invoke_handler(move |msg| {
                count.fetch_add(1, Ordering::SeqCst);
                handler(msg)
            })
            .build(crate::application_context())
            .unwrap();
        let wrong = tauri::WindowBuilder::new(&app, "other").build().unwrap();
        let main = wrong
            .add_child(
                tauri::WebviewBuilder::new("main", Default::default()),
                tauri::LogicalPosition::new(0., 0.),
                tauri::LogicalSize::new(100., 100.),
            )
            .unwrap();
        let child = wrong
            .add_child(
                tauri::WebviewBuilder::new("child", Default::default()),
                tauri::LogicalPosition::new(0., 0.),
                tauri::LogicalSize::new(100., 100.),
            )
            .unwrap();
        let request = provider_request(&service);
        for (caller, origin) in [
            (&child, "tauri://localhost"),
            (&main, "https://untrusted.example"),
        ] {
            let error = invoke(caller, PROVIDER_START, origin, request.clone()).unwrap_err();
            assert!(error.as_str().unwrap().contains("not allowed"));
            assert_eq!(entries.load(Ordering::SeqCst), 0);
        }
        assert_eq!(
            invoke(&main, PROVIDER_START, "tauri://localhost", request).unwrap_err()["code"],
            "application_unavailable"
        );
        assert_eq!(entries.load(Ordering::SeqCst), 1);
        assert_eq!(runner.0.load(Ordering::SeqCst), 0);
        assert!(service.current_scan().unwrap().session.is_none());
    }

    struct Runner {
        entered: mpsc::Sender<()>,
        release: Mutex<mpsc::Receiver<()>>,
        calls: AtomicUsize,
    }
    impl ScanRunner for Runner {
        fn run(
            &self,
            roots: Vec<StoredWorkspace>,
            mode: ScanMode,
            _: &ScanControl,
            publish: &mut dyn FnMut(ScanProgress),
        ) -> ScanReport {
            self.calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(roots.len(), 1);
            assert_eq!(roots[0].id.get(), 1);
            assert_eq!(mode, ScanMode::Quick);
            let metrics: ScanMetrics = serde_json::from_value(json!({
                    "observedLogicalBytes":"9007199254740993", "observedAllocatedBytes":null,
                    "uniqueFiles":"1", "uniqueDirectories":"1", "referencesDeduplicated":"0",
                    "allocationMeasuredFiles":"0", "allocationUnknownFiles":"1", "policyExcludedEntries":"0",
                    "unmeasuredEntriesLowerBound":"0", "unmeasuredBytes":null,
                    "logicalCoverage":"partial", "allocatedCoverage":"unavailable"
            })).unwrap();
            let workspaces = roots
                .iter()
                .map(|r| WorkspaceScanResult {
                    workspace_id: r.id,
                    display_name: WorkspaceRecord::from(r).display_name,
                    selected_path: r.root.selected_path.clone(),
                    state: WorkspaceScanState::Running,
                    metrics: Some(metrics.clone()),
                    coverage: Coverage::Partial,
                    covered_by_workspace_ids: vec![],
                })
                .collect();
            let progress = ScanProgress {
                workspaces,
                metrics,
                coverage: Coverage::Partial,
                diagnostics: vec![],
                entry_attempts: DecimalQuantity(3),
            };
            publish(progress.clone());
            self.entered.send(()).unwrap();
            self.release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
            ScanReport {
                progress,
                state: ScanState::Completed,
                stop_reason: None,
                failure: None,
            }
        }
    }

    // Catches wrong request nesting, widened typed inputs, facade-only replay, and lossy quantities.
    #[test]
    fn scan_ipc_contract() {
        let (entered, started) = mpsc::channel();
        let (release, released) = mpsc::channel();
        let runner = Arc::new(Runner {
            entered,
            release: Mutex::new(released),
            calls: AtomicUsize::new(0),
        });
        let service = Arc::new(ApplicationService::new_with_scan_runner(
            MacOsAdapter,
            Database::open_in_memory().unwrap(),
            runner.clone(),
        ));
        service
            .add_workspace(
                ValidatedWorkspace {
                    selected_path: "/controlled/fixture".into(),
                    canonical_path: "/controlled/fixture".into(),
                    identity: DirectoryIdentity::new("fixture"),
                },
                1,
            )
            .unwrap();
        let app = tauri::test::mock_builder()
            .manage(service.clone())
            .manage(crate::workspace_runtime::WorkspaceRuntime::default())
            .invoke_handler(crate::application_handler())
            .build(crate::application_context())
            .unwrap();
        let main = tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
            .build()
            .unwrap();
        let call = |command, args| invoke(main.as_ref(), command, "tauri://localhost", args);
        let status = call("get_workspace_scan", json!({})).unwrap();
        assert_eq!(status["session"], Value::Null);
        assert_eq!(
            call("get_app_health", json!({})).unwrap()["databaseSchemaVersion"],
            2
        );
        let request = json!({"requestId":"01234567-89ab-cdef-0123-456789abcdef", "expectedEpoch":status["epoch"], "workspaceIds":["1"], "mode":"quick"});
        assert!(call("start_workspace_scan", request.clone())
            .unwrap_err()
            .as_str()
            .unwrap()
            .contains("invalid args"));
        for (field, value) in [
            ("path", json!("/never/read")),
            ("paths", json!(["/never/read"])),
            ("options", json!({})),
            ("budget", json!(1)),
            ("maxEntryAttempts", json!(1)),
            ("mode", json!("turbo")),
            ("workspaceIds", json!([1])),
            ("workspaceIds", json!(["01"])),
            ("expectedEpoch", json!("p01-t1-g0")),
            ("requestId", json!("not-a-token")),
        ] {
            let mut invalid = request.clone();
            invalid[field] = value;
            let error = call("start_workspace_scan", json!({"request":invalid})).unwrap_err();
            assert!(
                error.as_str().unwrap().contains("invalid args"),
                "{field}: {error}"
            );
        }
        for command in ["get_workspace_scan_session", "cancel_workspace_scan"] {
            for id in [json!(1), json!("s:p1-t1-g0:0"), json!("/private/path")] {
                assert!(call(command, json!({"sessionId":id}))
                    .unwrap_err()
                    .as_str()
                    .unwrap()
                    .contains("invalid args"));
            }
            assert_eq!(
                call(command, json!({"sessionId":"s:p1-t1-g0:1"})).unwrap_err()["code"],
                "session_not_found"
            );
        }
        assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
        let first = call("start_workspace_scan", json!({"request":request})).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        let session = first["sessionId"].clone();
        assert_eq!(
            call("select_and_add_workspace", json!({})).unwrap_err()["code"],
            "scan_in_progress"
        );
        let current = call("get_workspace_scan", json!({})).unwrap();
        assert_eq!(current["session"]["sessionId"], session);
        assert_eq!(current["session"]["entryAttempts"], "3");
        assert_eq!(
            current["session"]["metrics"]["observedLogicalBytes"],
            "9007199254740993"
        );
        assert!(current["session"]["revision"].is_string());
        assert!(current["session"]["startedAt"].is_string());
        assert_eq!(
            call("start_workspace_scan", json!({"request":request})).unwrap()["sessionId"],
            session
        );
        let mut other = request.clone();
        other["requestId"] = json!("11234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(
            call("start_workspace_scan", json!({"request":other})).unwrap_err()["code"],
            "stale_epoch"
        );
        let mut conflicting = request.clone();
        conflicting["mode"] = json!("deep");
        assert_eq!(
            call("start_workspace_scan", json!({"request":conflicting})).unwrap_err()["code"],
            "request_conflict"
        );
        let cancelled = call("cancel_workspace_scan", json!({"sessionId":session})).unwrap();
        assert_eq!(cancelled["state"], "cancelling");
        assert_eq!(cancelled["workerActive"], true);
        assert_eq!(cancelled["finishedAt"], Value::Null);
        assert_eq!(
            call("get_workspace_scan_session", json!({"sessionId":session})).unwrap(),
            cancelled
        );
        assert_eq!(runner.calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            service
                .remove_workspace(WorkspaceId::try_from(1).unwrap())
                .unwrap_err()
                .code,
            WorkspaceErrorCode::ScanInProgress
        );
        release.send(()).unwrap();
    }
}
