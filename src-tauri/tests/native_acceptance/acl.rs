use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
use tauri::{
    LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl, WebviewWindowBuilder, WindowBuilder,
};

const COMMANDS: [&str; 13] = [
    "get_app_health",
    "list_workspaces",
    "select_and_add_workspace",
    "remove_workspace",
    "set_workspace_enabled",
    "check_workspace",
    "skip_workspace_setup",
    "start_workspace_scan",
    "get_workspace_scan",
    "get_workspace_scan_session",
    "cancel_workspace_scan",
    "start_developer_tools_scan",
    "start_provider_scan",
];

// Regression caught: broadening a capability to a child/window/remote caller,
// or removing the actual-parent guard, would reach a service/picker or mutate DB.
pub(super) async fn run(fixture: &Fixture, case: NativeCase) -> QaResult<Value> {
    let (name, commands) = match case {
        NativeCase::InheritedAcl => ("inherited-acl", &COMMANDS[..7]),
        NativeCase::ScannerAcl => ("scanner-acl", &COMMANDS[..11]),
        NativeCase::ProviderAcl => ("provider-acl", &COMMANDS[..12]),
        NativeCase::ScopedProviderAcl => ("scoped-provider-acl", &COMMANDS[..]),
        _ => unreachable!("ACL case required"),
    };
    let scanner = fixture.runner.is_some();
    let main = fixture.main()?;
    ready(&main).await?;
    for command in ["get_app_health", "list_workspaces"] {
        let response = invoke(&main, command, json!({}), "allowed").await?;
        require(
            response["status"] == "resolved",
            format!("allowed main {command}: {response}"),
        )?;
        if command == "get_app_health" {
            require(
                response["value"]["databaseSchemaVersion"] == 2,
                "health contract",
            )?;
        } else {
            require(
                response["value"]["workspaces"].as_array().map(Vec::len) == Some(12),
                "seeded list contract",
            )?;
        }
    }
    require(
        fixture.count("allowed:main:main") == 2,
        "positive control must reach real handler",
    )?;
    for (command, args) in [
        ("set_workspace_enabled", json!({"id":"12","enabled":false})),
        ("set_workspace_enabled", json!({"id":"12","enabled":true})),
        ("check_workspace", json!({"id":"12"})),
        ("skip_workspace_setup", json!({})),
        ("remove_workspace", json!({"id":"12"})),
    ] {
        let response = invoke(&main, command, args, "mutation-control").await?;
        require(
            response["status"] == "resolved",
            format!("fixture mutation {command}: {response}"),
        )?;
    }
    require(
        fixture
            .service
            .list_workspaces()
            .map_err(transport)?
            .workspaces
            .len()
            == 11,
        "real fixture mutation positive control",
    )?;
    if scanner {
        super::scanner::positive(fixture, &main).await?;
    }
    if fixture.provider_runner.is_some() {
        super::scanner::provider_positive(fixture, &main).await?;
    }
    if fixture.runtime_runner.is_some() {
        scoped_positive(fixture, &main).await?;
    }
    // Invalid transport and a never-settled promise must fail, never look denied.
    require(
        matches!(
            invoke_using(&main, "get_app_health", json!({}), "invalid", "undefined").await,
            Err(QaFailure::BridgeMissing)
        ),
        "missing bridge must be a test failure",
    )?;
    eval(&main, "window.__dsmNativeReport = null").await?;
    require(
        matches!(
            wait_for(
                &main,
                "window.__dsmNativeReport",
                "deliberately unsettled promise"
            )
            .await,
            Err(QaFailure::Timeout(_))
        ),
        "unsettled promise must be a test failure",
    )?;

    let child = main
        .window()
        .add_child(
            WebviewBuilder::new("ungranted-child", WebviewUrl::default()),
            LogicalPosition::new(0., 0.),
            LogicalSize::new(400., 300.),
        )
        .map_err(transport)?;
    ready(&child).await?;
    denied(fixture, &child, "child", false, commands).await?;
    child.close().map_err(transport)?;
    let other = WebviewWindowBuilder::new(&fixture.app, "other", WebviewUrl::default())
        .build()
        .map_err(transport)?;
    ready(other.as_ref()).await?;
    denied(fixture, other.as_ref(), "other", false, commands).await?;
    other.close().map_err(transport)?;

    {
        let server = OriginServer::start()?;
        main.state::<LoadedPages>().0.lock().unwrap().remove("main");
        main.navigate(server.url.parse().map_err(transport)?)
            .map_err(transport)?;
        wait_for(
            &main,
            "window.__dsmOriginReady === 'DSM_NATIVE_ACCEPTANCE_ONLY_V1'",
            "loopback origin navigation",
        )
        .await?;
        require(
            main.url().map_err(transport)?.as_str() == server.url,
            "actual main must navigate to external loopback origin",
        )?;
        denied(fixture, &main, "external", false, commands).await?;
    } // Stop and join server before the next isolated caller case.
    main.window().close().map_err(transport)?;
    main.state::<LoadedPages>().0.lock().unwrap().remove("main");
    tokio::time::timeout(DEADLINE, async {
        while fixture.app.get_webview("main").is_some() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .map_err(|_| QaFailure::Timeout("closing main before wrong-parent case"))?;
    let wrong_window = WindowBuilder::new(&fixture.app, "wrong-parent")
        .build()
        .map_err(transport)?;
    let wrong = wrong_window
        .add_child(
            WebviewBuilder::new("main", WebviewUrl::default()),
            LogicalPosition::new(0., 0.),
            LogicalSize::new(600., 400.),
        )
        .map_err(transport)?;
    ready(&wrong).await?;
    denied(fixture, &wrong, "wrong-parent", true, commands).await?;
    wrong_window.close().map_err(transport)?;
    // Explicit opt-in UI control follows the mandatory matrix. When requested,
    // any timeout or error fails the run; an unexercised picker is never PASS.
    let mut picker_status = json!("not_exercised");
    if scanner && std::env::args().any(|arg| arg == "--picker-cancel") {
        tokio::time::timeout(DEADLINE, async {
            while fixture.app.get_webview("main").is_some() {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .map_err(|_| QaFailure::Timeout("closing wrong parent before selector control"))?;
        fixture
            .app
            .state::<LoadedPages>()
            .0
            .lock()
            .unwrap()
            .remove("main");
        let restored = WebviewWindowBuilder::new(&fixture.app, "main", WebviewUrl::default())
            .build()
            .map_err(transport)?;
        ready(restored.as_ref()).await?;
        super::scanner::picker_positive(fixture, restored.as_ref()).await?;
        picker_status = json!("cancelled");
    }
    let (workspace_calls, cache_calls, runtime_calls) = worker_counts(fixture);
    Ok(
        json!({"case":name, "engine":"actual Wry", "allowedHealthAndList":2, "fixtureMutations":5,
        "commands":commands,"deniedBeforeHandler":{"child":commands.len(),"otherWindow":commands.len(),"externalMain":commands.len()}, "wrongParentGuard":commands.len(),
        "missingBridgeIsFailure":true,"unsettledPromiseIsFailure":true,"unchangedFixtureDatabase":true,
        "nativePickerPositive":picker_status,"syntheticRunnerPositiveCalls":workspace_calls,"unauthorizedRunnerCalls":0, "providerRunnerPositiveCalls":cache_calls,"runtimeRunnerPositiveCalls":runtime_calls,
        "scanner":if scanner {"counted synthetic only; no metadata traversal"} else {"not wired"}}),
    )
}

fn worker_counts(fixture: &Fixture) -> (usize, usize, usize) {
    (
        fixture
            .runner
            .as_ref()
            .map_or(0, |r| r.calls.load(Ordering::SeqCst)),
        fixture
            .provider_runner
            .as_ref()
            .map_or(0, |r| r.0.load(Ordering::SeqCst)),
        fixture
            .runtime_runner
            .as_ref()
            .map_or(0, |r| r.calls.load(Ordering::SeqCst)),
    )
}

async fn scoped_positive(fixture: &Fixture, main: &Webview) -> QaResult<()> {
    let before = fixture.snapshot()?;
    // The preceding native workspace and legacy provider controls have completed.
    require(
        worker_counts(fixture) == (1, 1, 0),
        "baseline synthetic worker counts",
    )?;
    for (group, id, scope, other_scope, expected_counts) in [
        (
            "javascript_caches",
            "31234567-89ab-cdef-0123-456789abcdef",
            "developerTools",
            "nodeRuntimes",
            (1, 2, 0),
        ),
        (
            "node_runtimes",
            "41234567-89ab-cdef-0123-456789abcdef",
            "nodeRuntimes",
            "developerTools",
            (1, 2, 1),
        ),
    ] {
        let status = invoke(main, "get_workspace_scan", json!({}), "scoped-positive").await?;
        require(
            status["status"] == "resolved" && status["value"]["epoch"].is_string(),
            "current scan epoch",
        )?;
        let request = json!({"request":{"requestId":id,"expectedEpoch":status["value"]["epoch"],"mode":"quick","group":group}});
        let start = invoke(main, "start_provider_scan", request, "scoped-positive").await?;
        let snapshot = &start["value"];
        require(
            start["status"] == "resolved"
                && snapshot["sessionId"].is_string()
                && snapshot["workspaces"] == json!([])
                && snapshot[scope].is_object()
                && snapshot.get(other_scope).is_none(),
            format!("authorized {group} start: {start}"),
        )?;
        tokio::time::timeout(DEADLINE, async {
            while fixture
                .service
                .current_scan()
                .map_err(transport)?
                .session
                .is_some_and(|s| s.worker_active)
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok(())
        })
        .await
        .map_err(|_| QaFailure::Timeout("scoped synthetic worker completion"))??;
        let session = json!({"sessionId":snapshot["sessionId"]});
        let terminal = invoke(
            main,
            "get_workspace_scan_session",
            session,
            "scoped-positive",
        )
        .await?;
        require(
            terminal["status"] == "resolved"
                && terminal["value"]["sessionId"] == snapshot["sessionId"]
                && terminal["value"]["state"] == "completed"
                && terminal["value"][scope].is_object()
                && worker_counts(fixture) == expected_counts
                && fixture.snapshot()? == before,
            format!("completed {group} fixture, expected workers {expected_counts:?}: {terminal}"),
        )?;
        eprintln!("PASS caller=local-main group={group} worker_counts={expected_counts:?} database=identical");
    }
    require(
        fixture.count("scoped-positive:main:main") == 6,
        "six scoped positive handler entries",
    )
}

async fn denied(
    fixture: &Fixture,
    caller: &Webview,
    case: &str,
    guard: bool,
    commands: &[&str],
) -> QaResult<()> {
    let before = fixture.snapshot()?;
    let before_scan = fixture.service.current_scan().map_err(transport)?;
    let before_workers = worker_counts(fixture);
    let key = format!("{case}:{}:{}", caller.window().label(), caller.label());
    let initial = fixture.count(&key);
    for command in commands {
        let session = before_scan
            .session
            .as_ref()
            .map(|s| json!(s.session_id))
            .unwrap_or(json!("s:p1-t1-g0:1"));
        let args = if *command == "start_provider_scan" {
            json!({"request":{"requestId":"51234567-89ab-cdef-0123-456789abcdef","expectedEpoch":before_scan.epoch,"mode":"quick","group":"node_runtimes"}})
        } else if *command == "start_developer_tools_scan" {
            json!({"request":{"requestId":"11234567-89ab-cdef-0123-456789abcdef","expectedEpoch":before_scan.epoch,"mode":"quick"}})
        } else {
            json!({"id":"1","enabled":false,
            "sessionId":session,"request":{"requestId":"11234567-89ab-cdef-0123-456789abcdef",
            "expectedEpoch":before_scan.epoch,"workspaceIds":["1"],"mode":"quick"}})
        };
        let handler_before = fixture.count(&key);
        let response = invoke(caller, command, args, case).await?;
        require(
            fixture.count(&key) - handler_before == usize::from(guard),
            format!("{case} {command} handler entry count"),
        )?;
        require(
            response["status"] == "rejected",
            format!("{case} {command} did not reject: {response}"),
        )?;
        if guard {
            require(
                response["error"]["code"] == "application_unavailable",
                format!("{case} {command} did not hit actual-parent guard: {response}"),
            )?;
        } else {
            require(
                response["error"]
                    .as_str()
                    .is_some_and(|error| error.contains("not allowed")),
                format!("{case} {command} was not ACL rejection: {response}"),
            )?;
        }
        require(
            fixture.snapshot()? == before,
            format!("{case} {command} changed fixture database"),
        )?;
        require(
            fixture.service.current_scan().map_err(transport)? == before_scan
                && worker_counts(fixture) == before_workers,
            format!("{case} {command} reached scanner"),
        )?;
        eprintln!("PASS caller={case} command={command} rejection={} handler_entries={} runner_delta=0 provider_runner_delta=0 runtime_runner_delta=0 database=identical scan=identical",
            if guard {"actual_parent_guard"} else {"acl_not_allowed"},fixture.count(&key)-handler_before);
    }
    require(
        fixture.count(&key) - initial == if guard { commands.len() } else { 0 },
        format!("{case}: unexpected handler entries"),
    )?;
    eprintln!(
        "PASS caller={case} commands={} handler_entries={} runner_delta=0 provider_runner_delta=0 runtime_runner_delta=0 database=identical scan=identical",
        commands.len(),
        fixture.count(&key) - initial
    );
    Ok(())
}

struct OriginServer {
    url: String,
    stopped: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl OriginServer {
    fn start() -> QaResult<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).map_err(transport)?;
        listener.set_nonblocking(true).map_err(transport)?;
        let url = format!("http://{}/", listener.local_addr().map_err(transport)?);
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let worker = thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                        let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));
                        let mut request = [0; 4096];
                        let _ = stream.read(&mut request);
                        let body = include_str!("origin.html");
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            url,
            stopped,
            worker: Some(worker),
        })
    }
}
impl Drop for OriginServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
