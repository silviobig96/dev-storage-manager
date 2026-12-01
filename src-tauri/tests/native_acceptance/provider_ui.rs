//! Actual production controls and metadata adapters against two temporary account fixtures.
use super::*;
use dev_storage_application::{DeveloperToolsScanRunner, MetadataProviderRunner};
use dev_storage_core::scanner::*;
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Instant,
};

pub(super) struct ProviderUi {
    complete: PathBuf,
    partial: PathBuf,
    calls: AtomicUsize,
    release: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}
impl ProviderUi {
    pub(super) fn build(base: &Path) -> QaResult<Self> {
        let complete = base.join("sample-account");
        let partial = base.join("denied-account");
        for home in [&complete, &partial] {
            fs::create_dir_all(home.join(".npm/_cacache/index-v5")).map_err(transport)?;
            fs::create_dir_all(home.join(".npm/_cacache/content-v2")).map_err(transport)?;
            fs::write(home.join(".npm/_cacache/content-v2/sample"), b"1234").map_err(transport)?;
        }
        fs::DirBuilder::new()
            .mode(0o000)
            .create(partial.join(".yarn"))
            .map_err(transport)?;
        for (relative, data) in [
            (
                "Library/Caches/Yarn/v6/npm-example/node_modules/sample",
                "classic",
            ),
            (".yarn/berry/cache/pkg-10.zip", "12345"),
            ("Library/pnpm/store/v10/files/sample", "123456"),
            ("Library/pnpm/store/v11/files/sample", "v11store"),
            ("Library/pnpm/store/v11/index.db", "excluded"),
        ] {
            let path = complete.join(relative);
            fs::create_dir_all(path.parent().unwrap()).map_err(transport)?;
            fs::write(path, data).map_err(transport)?;
        }
        fs::create_dir_all(complete.join("Library/pnpm/store/v10/index")).map_err(transport)?;
        Ok(Self {
            complete,
            partial,
            calls: AtomicUsize::default(),
            release: Arc::default(),
        })
    }
}
impl DeveloperToolsScanRunner for ProviderUi {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, DeveloperToolsResult),
    ) -> (ScanReport, DeveloperToolsResult) {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        let home = if call == 1 {
            &self.partial
        } else {
            &self.complete
        };
        let (discovery, filesystem) = crate::fixture_macos::fixture_provider_adapters(home.clone());
        let runner = MetadataProviderRunner::new(discovery, filesystem);
        if call != 2 {
            return runner.run(mode, control, publish);
        }
        // Hold the first native cursor read so the visible Cancel action can win deterministically.
        let (tx, rx) = mpsc::channel();
        let release = self.release.clone();
        let hook = Box::new(move || {
            *release.lock().unwrap() = Some(tx);
            let _ = rx.recv_timeout(Duration::from_secs(25));
        });
        crate::fixture_macos::fixture_scan_receipt(Some(hook), || {
            runner.run(mode, control, publish)
        })
        .0
    }
}

pub(super) async fn activate(main: &Webview, name: &str) -> QaResult<()> {
    let label = serde_json::to_string(name).unwrap();
    let script = format!(
        r#"(() => {{
        const button = [...document.querySelectorAll('button')].find(b => (b.getAttribute('aria-label') || b.textContent.trim()) === {label});
        if (!button || button.disabled) return false;
        button.focus();
        if (document.activeElement !== button) return false;
        button.click();
        return true;
    }})()"#
    );
    wait_for(main, &script, "enabled focusable control")
        .await
        .map_err(|e| QaFailure::Assertion(format!("{name}: {e:?}")))?;
    Ok(())
}

async fn view_state(main: &Webview) -> QaResult<Value> {
    eval(main, r#"(() => ({
        visibility: document.visibilityState, focused: document.hasFocus(),
        viewport: [innerWidth,innerHeight],
        view: document.querySelector('main h1')?.textContent,
        statuses: [...document.querySelectorAll('.scan-summary [role=status]')].slice(0,4)
            .map(e=>e.textContent.slice(0,180)),
        reconnect: [...document.querySelectorAll('.scan-controls button')].some(b=>b.textContent.includes('Reconnect'))
    }))()"#).await
}

async fn status(fixture: &Fixture, main: &Webview, message: &str) -> QaResult<()> {
    let literal = serde_json::to_string(message).unwrap();
    if let Err(error) = wait_for(
        main,
        &format!(
            "[...document.querySelectorAll('[role=status]')].some(e=>e.textContent==={literal})"
        ),
        "visible scan status",
    )
    .await
    {
        let session = snapshot(fixture)?;
        let rows = session["developerTools"]["variants"].as_array();
        let outcomes: Vec<_> = rows
            .into_iter()
            .flatten()
            .take(5)
            .map(|row| row["outcome"].clone())
            .collect();
        eprintln!(
            "PROVIDER_STATUS_DIAGNOSTIC {}",
            json!({
                "expected":message, "mode":session["mode"], "state":session["state"],
                "workerActive":session["workerActive"], "stopReason":session["stopReason"],
                "providerRows":rows.map_or(0,Vec::len),"outcomes":outcomes,
                "workspaceRows":session["workspaces"].as_array().map_or(0,Vec::len),
                "providerCalls":fixture.provider_ui.as_ref().unwrap().calls.load(Ordering::SeqCst),
                "ui":view_state(main).await?
            })
        );
        return Err(QaFailure::Assertion(format!("{message}: {error:?}")));
    }
    Ok(())
}

fn snapshot(fixture: &Fixture) -> QaResult<Value> {
    Ok(
        serde_json::to_value(fixture.service.current_scan().map_err(transport)?)
            .map_err(transport)?["session"]
            .clone(),
    )
}

const QUICK: &str = "Quick developer tools scan";
const DEEP: &str = "Deep developer tools scan";

async fn capture(main: &Webview, theme: &str) -> QaResult<Value> {
    let theme = match theme {
        "light" => tauri::Theme::Light,
        "dark" => tauri::Theme::Dark,
        _ => return Err(QaFailure::Assertion("expected --capture light|dark".into())),
    };
    main.window().set_theme(Some(theme)).map_err(transport)?;
    main.set_zoom(1.).map_err(transport)?;
    require(
        geometry::page_zoom(main).await? == 1.,
        "capture at native pageZoom 1",
    )?;
    wait_for(
        main,
        &format!(
            "matchMedia('(prefers-color-scheme: dark)').matches === {}",
            theme == tauri::Theme::Dark
        ),
        "capture appearance",
    )
    .await?;
    eval(
        main,
        r#"(() => {
        const quick = document.querySelector('button[data-mode=quick]');
        quick.focus();
        quick.closest('section').scrollIntoView({block:'start'});
        window.__dsmProviderKeys = [];
        document.addEventListener('keydown', event => {
            if (!event.isTrusted || !['Tab','Enter',' ','F8'].includes(event.key)) return;
            const name = e => e?.getAttribute('aria-label') || e?.textContent?.trim().slice(0,55);
            const entry = { key:event.key, shift:event.shiftKey, before:name(event.target) };
            window.__dsmProviderKeys.push(entry);
            setTimeout(()=>entry.after=name(document.activeElement),0);
            if (event.key === 'F8') event.preventDefault();
        },true);
    })()"#,
    )
    .await?;
    eprintln!(
        "PROVIDER_CAPTURE_READY pid={} theme={theme:?} pageZoom=1 holdSeconds=60 F8=finish ui={}",
        std::process::id(),
        view_state(main).await?
    );
    let started = Instant::now();
    let keys = loop {
        let keys = eval(main, "window.__dsmProviderKeys").await?;
        if started.elapsed() >= Duration::from_secs(60)
            || keys
                .as_array()
                .is_some_and(|v| v.iter().any(|e| e["key"] == "F8"))
        {
            break keys;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    };
    main.window().set_theme(None).map_err(transport)?;
    Ok(
        json!({"capture":format!("{theme:?}"),"pageZoom":1,"trustedKeydowns":keys,"visualQa":"AWAITING HUMAN REVIEW"}),
    )
}

pub(super) async fn run(fixture: &Fixture) -> QaResult<Value> {
    let main = fixture.main()?;
    fixture
        .app
        .set_activation_policy(tauri::ActivationPolicy::Regular)
        .map_err(transport)?;
    fixture.app.show().map_err(transport)?;
    main.window().show().map_err(transport)?;
    main.window().set_focus().map_err(transport)?;
    ready(&main).await?;
    eprintln!("PROVIDER_FOREGROUND_READY pid={}", std::process::id());
    wait_for(
        &main,
        "document.visibilityState==='visible'",
        "foreground provider fixture",
    )
    .await?;
    let before = fixture.snapshot()?;
    activate(&main, QUICK).await?;
    status(
        fixture,
        &main,
        "Developer tools scan completed within the declared scope.",
    )
    .await?;
    let quick = snapshot(fixture)?;
    require(
        quick["mode"] == "quick"
            && quick["metrics"]["observedLogicalBytes"] == "30"
            && quick["workspaces"] == json!([]),
        "Quick tools totals",
    )?;
    wait_for(&main, r#"(() => {
        const rows = [...document.querySelectorAll('.scan-summary .data-list > li:has(.variant-metric)')];
        const markers = ['Sibling index-v5 directory', 'Yarn Classic package with a node_modules directory',
            'Yarn Modern archive filename', 'Sibling index directory', 'Sibling index.db file'];
        return rows.length===5 && [4,7,5,6,8].every((n,i) => {
            const logical = [...rows[i].querySelectorAll('.variant-metric')].find(p => p.textContent.startsWith('Logical'));
            return logical?.querySelector(':scope > .numeric')?.textContent === n+' bytes' &&
                rows[i].textContent.includes('Evidence: '+markers[i]) && rows[i].textContent.includes('Measured contribution');
        }) &&
            document.querySelector('.scan-summary').textContent.includes('Reclaimable space is unknown.');
    })()"#, "five measured contributions and protection").await?;
    if let Some(args) = std::env::args()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| pair[0] == "--capture")
    {
        return capture(&main, &args[1]).await;
    }
    activate(&main, DEEP).await?;
    status(
        fixture,
        &main,
        "Partial developer tools scan. Measurements are incomplete.",
    )
    .await?;
    let partial = snapshot(fixture)?;
    require(
        partial["mode"] == "deep"
            && partial["state"] == "partial"
            && partial["metrics"]["observedLogicalBytes"] == "4"
            && partial["developerTools"]["variants"][2]["outcome"] == "unavailable",
        "Deep mixed fixture",
    )?;
    activate(&main, DEEP).await?;
    let runner = fixture.provider_ui.as_ref().unwrap();
    tokio::time::timeout(DEADLINE, async {
        while runner.release.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .map_err(|_| QaFailure::Timeout("held provider cursor"))?;
    activate(&main, "Workspaces").await?;
    status(
        fixture,
        &main,
        "Developer tools scan is active in Overview.",
    )
    .await?;
    require(eval(&main, "[...document.querySelectorAll('button')].some(b=>b.textContent==='Quick scan' && b.disabled)").await? == true, "workspace start disabled during active tools scan")?;
    activate(&main, "Open Developer tools in Overview").await?;
    activate(&main, "Cancel developer tools scan").await?;
    status(
        fixture,
        &main,
        "Cancelling developer tools scan. Waiting for the worker to stop.",
    )
    .await?;
    let cancelling = snapshot(fixture)?;
    require(
        cancelling["workerActive"] == true && cancelling["state"] == "cancelling",
        "worker reserved through cancellation",
    )?;
    runner
        .release
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(())
        .map_err(transport)?;
    status(
        fixture,
        &main,
        "Developer tools scan cancelled. Measurements are incomplete.",
    )
    .await?;
    let cancelled = snapshot(fixture)?;
    require(
        cancelled["workerActive"] == false
            && cancelled["state"] == "cancelled"
            && cancelled["sessionId"] == cancelling["sessionId"],
        "same cancelled session",
    )?;
    wait_for(
        &main,
        "document.activeElement?.getAttribute('aria-label')==='Deep developer tools scan'",
        "Cancel focus restoration to Deep",
    )
    .await?;
    activate(&main, "Workspaces").await?;
    activate(&main, "Quick scan").await?;
    status(fixture, &main, "Scan completed within the declared scope.").await?;
    let workspace = snapshot(fixture)?;
    require(
        workspace["developerTools"].is_null()
            && workspace["workspaces"]
                .as_array()
                .is_some_and(|r| r.len() == 1)
            && workspace["metrics"]["observedLogicalBytes"] == "14",
        "separate workspace scope and fixture totals",
    )?;
    activate(&main, "Overview").await?;
    wait_for(&main, "document.body.textContent.includes('No developer tools measurement yet.') && !document.querySelector('.variant-metric')", "workspace scope replaces provider measurement").await?;
    // Native maximize/restore may hide WKWebView. Finish polling checks before geometry.
    activate(&main, QUICK).await?;
    status(
        fixture,
        &main,
        "Developer tools scan completed within the declared scope.",
    )
    .await?;
    let layout_session = snapshot(fixture)?;
    require(
        layout_session["sessionId"] != quick["sessionId"]
            && layout_session["mode"] == "quick"
            && layout_session["metrics"]["observedLogicalBytes"] == "30"
            && layout_session["workspaces"] == json!([]),
        "fresh Quick tools result after workspace scan",
    )?;
    let geometry = geometry::populated_matrix(&main).await?;
    eprintln!("PROVIDER_GEOMETRY_RESTORED {}", view_state(&main).await?);
    require(
        geometry["matrix"].as_array().unwrap().iter().all(|cell| {
            cell["overview"]["providerRows"] == 5
                && cell["overviewZoom2"]["geometry"]["providerRows"] == 5
        }),
        "measured tools list in each cell",
    )?;
    require(before == fixture.snapshot()?, "persisted fixture unchanged")?;
    Ok(
        json!({"case":"provider-ui","activation":"DOM focus and click in Wry","quickLogicalBytes":quick["metrics"]["observedLogicalBytes"],"deep":partial["state"],"deepLogicalBytes":partial["metrics"]["observedLogicalBytes"],"heldWorker":cancelling["state"],"terminal":cancelled["state"],"restoredFocus":DEEP,"workspaceLogicalBytes":workspace["metrics"]["observedLogicalBytes"],"layoutQuickLogicalBytes":layout_session["metrics"]["observedLogicalBytes"],"geometry":geometry,"visualQa":"AWAITING HUMAN REVIEW"}),
    )
}
