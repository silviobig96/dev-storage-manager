use super::{provider_request, CountedProviderRunner, PROVIDER_START};
use crate::workspaces::tests::invoke;
use dev_storage_application::{ApplicationService, NodeRuntimesScanRunner};
use dev_storage_core::{providers::*, scanner::*};
use dev_storage_persistence::Database;
use dev_storage_platform::MacOsAdapter;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::test::MockRuntime;

const SCOPED_START: &str = "start_provider_scan";
const LOCAL: &str = "tauri://localhost";

/// Synthetic runtime inventory for both MockRuntime and the opt-in native ACL case.
#[derive(Default)]
pub(crate) struct CountedRuntimeRunner {
    pub(crate) calls: AtomicUsize,
    release: Option<Mutex<mpsc::Receiver<()>>>,
}

impl NodeRuntimesScanRunner for CountedRuntimeRunner {
    fn run(
        &self,
        _: ScanMode,
        _: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult) {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut rows = NodeRuntimesResult::pending();
        for layout in RuntimeLayout::ALL {
            rows.set_location(layout, RuntimeLocationOutcome::Missing, Default::default());
        }
        let zero = DecimalQuantity(0);
        let progress = ScanProgress {
            workspaces: vec![],
            coverage: Coverage::Unavailable,
            diagnostics: vec![],
            entry_attempts: zero,
            metrics: ScanMetrics {
                observed_logical_bytes: zero,
                observed_allocated_bytes: None,
                unique_files: zero,
                unique_directories: zero,
                references_deduplicated: zero,
                allocation_measured_files: zero,
                allocation_unknown_files: zero,
                policy_excluded_entries: zero,
                unmeasured_entries_lower_bound: zero,
                unmeasured_bytes: None,
                logical_coverage: Coverage::Unavailable,
                allocated_coverage: Coverage::Unavailable,
            },
        };
        publish(progress.clone(), rows.clone());
        if let Some(release) = &self.release {
            release
                .lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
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

struct Fixture {
    app: tauri::App<MockRuntime>,
    service: Arc<ApplicationService<MacOsAdapter>>,
    entries: Arc<AtomicUsize>,
    caches: Arc<CountedProviderRunner>,
    runtimes: Arc<CountedRuntimeRunner>,
}

impl Fixture {
    fn new(release: Option<mpsc::Receiver<()>>) -> Self {
        let caches = Arc::new(CountedProviderRunner::default());
        let runtimes = Arc::new(CountedRuntimeRunner {
            release: release.map(Mutex::new),
            ..Default::default()
        });
        let service = Arc::new(
            ApplicationService::new(MacOsAdapter, Database::open_in_memory().unwrap())
                .with_developer_tools_scan_runner(caches.clone())
                .with_provider_scan_runners(caches.clone(), runtimes.clone()),
        );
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
        Self {
            app,
            service,
            entries,
            caches,
            runtimes,
        }
    }

    fn worker_counts(&self) -> (usize, usize) {
        (
            self.caches.0.load(Ordering::SeqCst),
            self.runtimes.calls.load(Ordering::SeqCst),
        )
    }

    fn request(&self, group: &str) -> Value {
        let mut request = provider_request(&self.service);
        request["request"]["group"] = json!(group);
        request
    }
}

#[test]
fn scan_scoped_provider_rejects_invalid_wire_bodies_before_worker_entry() {
    let fixture = Fixture::new(None);
    let main = tauri::WebviewWindowBuilder::new(&fixture.app, "main", Default::default())
        .build()
        .unwrap();
    let before = fixture.service.current_scan().unwrap();
    let valid = fixture.request("node_runtimes");
    let reject = |cmd, body: Value| {
        assert_eq!(
            invoke(main.as_ref(), cmd, LOCAL, body.clone()).unwrap_err()["code"],
            "invalid_request",
            "{cmd} {body}"
        );
        assert_eq!(fixture.worker_counts(), (0, 0));
        assert_eq!(fixture.service.current_scan().unwrap(), before);
    };
    for body in [
        Value::Null,
        json!({}),
        valid["request"].clone(),
        json!({"request": null}),
        json!([valid["request"]]),
        json!({"request": [valid["request"]["requestId"], valid["request"]["expectedEpoch"], "quick", "node_runtimes"]}),
        provider_request(&fixture.service),
    ] {
        reject(SCOPED_START, body);
    }
    for (field, value) in [
        ("group", json!("workspace")),
        ("group", Value::Null),
        ("group", json!(1)),
        ("group", json!({"node_runtimes":null})),
        ("mode", json!("turbo")),
        ("mode", json!({"quick":null})),
        ("requestId", json!("not-an-id")),
        ("expectedEpoch", json!("p01-t1-g0")),
    ] {
        let mut body = valid.clone();
        body["request"][field] = value;
        reject(SCOPED_START, body);
    }
    for field in ["path", "limits", "providers"] {
        let mut outer = valid.clone();
        outer[field] = json!("fixture");
        reject(SCOPED_START, outer);
        let mut inner = valid.clone();
        inner["request"][field] = json!("fixture");
        reject(SCOPED_START, inner);
    }
    for group in ["javascript_caches", "node_runtimes"] {
        reject(PROVIDER_START, fixture.request(group));
    }
    // Even bytes containing valid JSON must not be accepted as a JSON invoke.
    let raw = tauri::test::get_ipc_response(
        &main,
        tauri::webview::InvokeRequest {
            cmd: SCOPED_START.into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: LOCAL.parse().unwrap(),
            body: tauri::ipc::InvokeBody::Raw(serde_json::to_vec(&valid).unwrap()),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.into(),
        },
    );
    assert_eq!(raw.unwrap_err()["code"], "invalid_request");
    assert_eq!(fixture.worker_counts(), (0, 0));
    assert_eq!(fixture.service.current_scan().unwrap(), before);
}

#[test]
fn scan_scoped_provider_main_uses_both_groups_and_shared_session_commands() {
    let (release, wait) = mpsc::channel();
    let fixture = Fixture::new(Some(wait));
    let main = tauri::WebviewWindowBuilder::new(&fixture.app, "main", Default::default())
        .build()
        .unwrap();
    let call = |cmd, args| invoke(main.as_ref(), cmd, LOCAL, args).unwrap();
    let wait_terminal = |session: &Value| {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let snapshot = call("get_workspace_scan_session", json!({"sessionId": session}));
            if snapshot["workerActive"] == false {
                break snapshot;
            }
            assert!(Instant::now() < deadline, "worker still active");
            std::thread::yield_now();
        }
    };
    let legacy = provider_request(&fixture.service);
    let cache = call(SCOPED_START, fixture.request("javascript_caches"));
    assert_eq!(cache["workspaces"], json!([]));
    assert!(cache["developerTools"]["variants"].is_array());
    assert!(cache.get("nodeRuntimes").is_none());
    let terminal = wait_terminal(&cache["sessionId"]);
    assert_eq!(terminal["state"], "completed");
    assert_eq!(call(PROVIDER_START, legacy), terminal);
    assert_eq!(fixture.worker_counts(), (1, 0));

    let mut request = fixture.request("node_runtimes");
    request["request"]["requestId"] = json!("11234567-89ab-cdef-0123-456789abcdef");
    request["request"]["mode"] = json!("deep");
    let node = call(SCOPED_START, request.clone());
    assert_eq!(node["workspaces"], json!([]));
    assert!(node["nodeRuntimes"]["managers"].is_array());
    assert!(node.get("developerTools").is_none());
    let session = &node["sessionId"];
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let status = call("get_workspace_scan", json!({}));
        let current = &status["session"];
        assert_eq!(current["sessionId"], *session);
        if current["nodeRuntimes"]["managers"][0]["locations"][0]["outcome"] == "missing" {
            break;
        }
        assert!(Instant::now() < deadline, "runtime worker did not publish");
        std::thread::yield_now();
    }
    assert_eq!(call(SCOPED_START, request)["sessionId"], *session);
    let cancel = call("cancel_workspace_scan", json!({"sessionId":session}));
    assert_eq!(cancel["state"], "cancelling");
    assert_eq!(cancel["workerActive"], true);
    release.send(()).unwrap();
    let terminal = wait_terminal(session);
    assert_eq!(terminal["state"], "cancelled");
    assert_eq!(fixture.worker_counts(), (1, 1));
}

#[test]
fn scan_scoped_provider_authority_checks_acl_and_actual_parent() {
    let fixture = Fixture::new(None);
    let other = tauri::WindowBuilder::new(&fixture.app, "other")
        .build()
        .unwrap();
    let add_child = |label| {
        other
            .add_child(
                tauri::WebviewBuilder::new(label, Default::default()),
                tauri::LogicalPosition::new(0., 0.),
                tauri::LogicalSize::new(100., 100.),
            )
            .unwrap()
    };
    let wrong_parent = add_child("main");
    let child = add_child("child");
    let before = fixture.service.current_scan().unwrap();
    for group in ["javascript_caches", "node_runtimes"] {
        for (caller, origin) in [
            (&child, LOCAL),
            (&wrong_parent, "https://untrusted.example"),
        ] {
            let entries = fixture.entries.load(Ordering::SeqCst);
            let error = invoke(caller, SCOPED_START, origin, fixture.request(group)).unwrap_err();
            assert!(
                error
                    .as_str()
                    .is_some_and(|msg| msg.contains("not allowed")),
                "{error}"
            );
            assert_eq!(fixture.entries.load(Ordering::SeqCst), entries);
            assert_eq!(fixture.worker_counts(), (0, 0));
            assert_eq!(fixture.service.current_scan().unwrap(), before);
        }
        let entries = fixture.entries.load(Ordering::SeqCst);
        let error = invoke(&wrong_parent, SCOPED_START, LOCAL, fixture.request(group)).unwrap_err();
        assert_eq!(error["code"], "application_unavailable");
        assert_eq!(fixture.entries.load(Ordering::SeqCst), entries + 1);
        assert_eq!(fixture.worker_counts(), (0, 0));
        assert_eq!(fixture.service.current_scan().unwrap(), before);
    }
}
