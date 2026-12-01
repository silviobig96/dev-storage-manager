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

const COMMANDS: [&str; 12] = [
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
];

// Regression caught: broadening a capability to a child/window/remote caller,
// or removing the actual-parent guard, would reach a service/picker or mutate DB.
pub(super) async fn run(fixture: &Fixture, case: NativeCase) -> QaResult<Value> {
    let (name, commands) = match case {
        NativeCase::InheritedAcl => ("inherited-acl", &COMMANDS[..7]),
        NativeCase::ScannerAcl => ("scanner-acl", &COMMANDS[..11]),
        NativeCase::ProviderAcl => ("provider-acl", &COMMANDS[..]),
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
    Ok(
        json!({"case":name, "engine":"actual Wry", "allowedHealthAndList":2, "fixtureMutations":5,
        "commands":commands,"deniedBeforeHandler":{"child":commands.len(),"otherWindow":commands.len(),"externalMain":commands.len()}, "wrongParentGuard":commands.len(),
        "missingBridgeIsFailure":true,"unsettledPromiseIsFailure":true,"unchangedFixtureDatabase":true,
        "nativePickerPositive":picker_status,"syntheticRunnerPositiveCalls":if scanner {1} else {0},"unauthorizedRunnerCalls":0, "providerRunnerPositiveCalls":usize::from(fixture.provider_runner.is_some()),
        "scanner":if scanner {"counted synthetic only; no metadata traversal"} else {"not wired"}}),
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
    let runner_calls = || {
        fixture
            .runner
            .as_ref()
            .map_or(0, |r| r.calls.load(Ordering::SeqCst))
    };
    let provider_calls = || {
        fixture
            .provider_runner
            .as_ref()
            .map_or(0, |r| r.0.load(Ordering::SeqCst))
    };
    let before_provider = provider_calls();
    let before_runner = runner_calls();
    let key = format!("{case}:{}:{}", caller.window().label(), caller.label());
    let initial = fixture.count(&key);
    for command in commands {
        let session = before_scan
            .session
            .as_ref()
            .map(|s| json!(s.session_id))
            .unwrap_or(json!("s:p1-t1-g0:1"));
        let args = if *command == "start_developer_tools_scan" {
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
                && runner_calls() == before_runner
                && provider_calls() == before_provider,
            format!("{case} {command} reached scanner"),
        )?;
        eprintln!("PASS caller={case} command={command} rejection={} handler_entries={} runner_delta=0 provider_runner_delta=0 database=identical scan=identical",
            if guard {"actual_parent_guard"} else {"acl_not_allowed"},fixture.count(&key)-initial);
    }
    require(
        fixture.count(&key) - initial == if guard { commands.len() } else { 0 },
        format!("{case}: unexpected handler entries"),
    )?;
    eprintln!(
        "PASS caller={case} commands={} handler_entries={} runner_delta=0 provider_runner_delta=0 database=identical scan=identical",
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
