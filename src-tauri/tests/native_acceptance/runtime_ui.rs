//! Bundled frontend and production scan commands against isolated native runtime fixtures.
use super::*;
use dev_storage_application::{MetadataRuntimeRunner, NodeRuntimesScanRunner};
use dev_storage_core::{providers::NodeRuntimesResult, scanner::*};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc,
    },
    time::Instant,
};

use super::provider_ui::activate;

const GROUP: &str = "select[aria-label='Scan group']";
const NODE: &str = "node_runtimes";
const CACHES: &str = "javascript_caches";
const QUICK: &str = "Quick Node Runtimes scan";
const DEEP: &str = "Deep Node Runtimes scan";
const CANCEL: &str = "Cancel Node Runtimes scan";

pub(super) struct RuntimeUi {
    complete: PathBuf,
    partial: PathBuf,
    calls: AtomicUsize,
    release: Arc<Mutex<Option<mpsc::Sender<()>>>>,
}

fn marker(home: &Path, version_root: &str, data: &[u8]) -> io::Result<()> {
    let bin = home.join(version_root).join("bin");
    fs::create_dir_all(&bin)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o755)
        .open(bin.join("node"))?
        .write_all(data)
}

impl RuntimeUi {
    pub(super) fn build(base: &Path) -> QaResult<Self> {
        let complete = base.join("complete-runtimes");
        let partial = base.join("partial-runtimes");
        marker(&complete, ".nvm/versions/node/v20.11.1", b"1234").map_err(transport)?;
        marker(
            &complete,
            "Library/Application Support/fnm/node-versions/v20.11.1/installation",
            b"1234567",
        )
        .map_err(transport)?;
        marker(&complete, ".volta/tools/image/node/22.4.0", b"12345678901").map_err(transport)?;
        marker(&partial, ".nvm/versions/node/v18.9.2", b"123456").map_err(transport)?;
        fs::DirBuilder::new()
            .mode(0o000)
            .create(partial.join(".fnm"))
            .map_err(transport)?;
        Ok(Self {
            complete,
            partial,
            calls: AtomicUsize::default(),
            release: Arc::default(),
        })
    }
}

impl NodeRuntimesScanRunner for RuntimeUi {
    fn run(
        &self,
        mode: ScanMode,
        control: &ScanControl,
        publish: &mut dyn FnMut(ScanProgress, NodeRuntimesResult),
    ) -> (ScanReport, NodeRuntimesResult) {
        let call = self.calls.fetch_add(1, SeqCst);
        let home = if call == 1 {
            &self.partial
        } else {
            &self.complete
        };
        let runner =
            MetadataRuntimeRunner::new(crate::fixture_macos::fixture_runtime_adapter(home.clone()));
        if call != 2 {
            return runner.run(mode, control, publish);
        }
        let release = self.release.clone();
        let hook = Box::new(move || {
            let (tx, rx) = mpsc::channel();
            *release.lock().unwrap() = Some(tx);
            let _ = rx.recv_timeout(Duration::from_secs(25));
        });
        crate::fixture_macos::fixture_scan_receipt(Some(hook), || {
            runner.run(mode, control, publish)
        })
        .0
    }
}

fn session(fixture: &Fixture) -> QaResult<Value> {
    Ok(
        serde_json::to_value(fixture.service.current_scan().map_err(transport)?)
            .map_err(transport)?["session"]
            .clone(),
    )
}

async fn group(main: &Webview, value: &str) -> QaResult<()> {
    let target = json!(value);
    wait_for(
        main,
        &format!(
            r#"(() => {{
        const select = document.querySelector({selector});
        if (!select || select.disabled) return false;
        if (select.value !== {target}) {{
            select.focus();
            select.value = {target};
            select.dispatchEvent(new Event('change', {{bubbles:true}}));
        }}
        return select.value === {target};
    }})()"#,
            selector = json!(GROUP)
        ),
        "DOM group selection",
    )
    .await?;
    Ok(())
}

async fn node_status(main: &Webview, state: &str) -> QaResult<()> {
    wait_for(
        main,
        &format!(
            r#"[...document.querySelectorAll('.scan-summary [role=status]')].some(
        e => /node runtimes/i.test(e.textContent) && e.textContent.toLowerCase().includes({}))"#,
            json!(state)
        ),
        "announced Node Runtimes state",
    )
    .await?;
    Ok(())
}

async fn complete_rows(main: &Webview) -> QaResult<()> {
    wait_for(main, r#"(() => {
        const managers = [...document.querySelectorAll('.scan-summary .runtime-manager')];
        const logical = parent => [...parent.querySelectorAll('.list-row-label')]
            .find(label=>label.textContent==='Observed file sizes')?.closest('li')?.querySelector('.scan-exact-bytes')?.textContent;
        const expected = [
            ['NVM','20.11.1','~/.nvm/versions/node/v20.11.1','4 bytes'],
            ['fnm','20.11.1','~/Library/Application Support/fnm/node-versions/v20.11.1/installation','7 bytes'],
            ['Volta','22.4.0','~/.volta/tools/image/node/22.4.0','11 bytes']
        ];
        return managers.length===3 && expected.every(([name,version,path,bytes])=>{
            const manager=managers.find(m=>m.querySelector('h3')?.textContent===name);
            if (!manager || logical(manager)!==bytes) return false;
            const labels=[...manager.querySelectorAll('li strong')].filter(e=>e.textContent.startsWith('Node '));
            const row=labels[0]?.closest('li');
            const size=[...(row?.querySelectorAll('.variant-metric')??[])].find(e=>e.textContent.startsWith('Logical'))
                ?.querySelector(':scope > .numeric')?.textContent;
            if (labels.length!==1 || labels[0].textContent!=='Node '+version || size!==bytes) return false;
            return [path,'Evidence: bin/node is a regular file with an execute bit set.','Protected',
                'Logical coverage: Complete within declared scope','Allocated coverage: Complete within declared scope']
                .every(s=>row.textContent.includes(s));
        });
    })()"#, "three runtime rows with fixed locations, evidence, protection and coverage").await?;
    Ok(())
}

// Invoked at 100% and 200% from the shared geometry matrix. Check visible content,
// including text fragments after wrapping, and scroll each item into the actual pane.
pub(super) async fn layout_probe(main: &Webview) -> QaResult<Value> {
    wait_for(
        main,
        r#"document.querySelector('select[aria-label="Scan group"]')?.value==='node_runtimes'"#,
        "retained Node group on Overview",
    )
    .await?;
    complete_rows(main).await?;
    let probe = eval(main, r#"(() => {
        const pane = document.querySelector('main');
        const viewport = pane.getBoundingClientRect();
        const group = document.querySelector('select[aria-label="Scan group"]');
        const section = group.closest('section');
        const rows = [...section.querySelectorAll('li')].filter(row=>/^Node \d/.test(row.querySelector('strong')?.textContent??''));
        const elements = [group,...section.querySelectorAll('.scan-controls button,h3'), ...rows.flatMap(row=>[...row.querySelectorAll('strong,p')])];
        const initialScroll = pane.scrollTop;
        const failures = [];
        for (const element of elements) {
            element.scrollIntoView({block:'center',inline:'nearest'});
            const rect = element.getBoundingClientRect();
            const crosses = box=>box.left < viewport.left-1 || box.right > viewport.right+1;
            let fits = rect.width>0 && rect.height>0 && rect.bottom>viewport.top && rect.top<viewport.bottom && !crosses(rect);
            if (element.tagName!=='SELECT') {
                const range = document.createRange();
                range.selectNodeContents(element);
                fits &&= [...range.getClientRects()].every(box=>!crosses(box));
            }
            if (!fits) failures.push(element.tagName+' '+element.textContent.slice(0,60));
        }
        group.focus();
        group.scrollIntoView({block:'center'});
        const focus = group.getBoundingClientRect();
        const focusedInView = document.activeElement===group && focus.top>=viewport.top-1 && focus.bottom<=viewport.bottom+1;
        pane.scrollTop=initialScroll;
        return {selected:group.value,rows:rows.length,checked:elements.length,failures,focusedInView};
    })()"#).await?;
    require(
        probe["selected"] == NODE
            && probe["rows"] == 3
            && probe["failures"] == json!([])
            && probe["focusedInView"] == true,
        format!("runtime geometry: {probe}"),
    )?;
    Ok(probe)
}

async fn prepare_capture(main: &Webview, appearance: &str, view_only: bool) -> QaResult<Value> {
    let theme = match appearance {
        "light" => tauri::Theme::Light,
        "dark" => tauri::Theme::Dark,
        _ => {
            return Err(QaFailure::Assertion(
                "expected capture appearance light|dark".into(),
            ))
        }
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
    if view_only {
        group(main, NODE).await?;
        return Ok(Value::Null);
    }
    eval(main, r#"(() => {
        const select=document.querySelector('select[aria-label="Scan group"]');
        const events=window.__runtimeKeys=[];
        const name=e=>e?.getAttribute('aria-label') || e?.textContent.trim().slice(0,55);
        for(const type of ['keydown','change']) {
            document.addEventListener(type,event=>{
                if (!event.isTrusted) return;
                const key=event.key;
                const record={type,key,shift:event.shiftKey,before:name(event.target),value:select.value};
                events.push(record);
                if (key==='F6' || key==='F8') event.preventDefault();
                setTimeout(()=>record.after=name(document.activeElement),0);
            },true);
        }
        select.focus(); select.scrollIntoView({block:'center'});
    })()"#).await?;
    eprintln!(
        "RUNTIME_GROUP_KEY_READY pid={} appearance={appearance} nativePageZoom=1 key=n",
        std::process::id()
    );
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let keys = eval(main, "window.__runtimeKeys").await?;
            let events = keys.as_array().ok_or_else(|| transport(&keys))?;
            if events
                .iter()
                .any(|e| e["type"] == "keydown" && e["before"] == "Scan group")
                && events.iter().any(|e| {
                    e["type"] == "change" && e["before"] == "Scan group" && e["value"] == NODE
                })
            {
                return Ok(keys);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| QaFailure::Timeout("trusted keyboard group selection"))?
}

async fn capture(main: &Webview, appearance: &str, group_keys: Value) -> QaResult<Value> {
    eval(
        main,
        r#"(() => {
        const quick=document.querySelector('button[aria-label="Quick Node Runtimes scan"]');
        quick.focus(); quick.closest('section').scrollIntoView({block:'start'});
    })()"#,
    )
    .await?;
    if group_keys.is_null() {
        eprintln!("RUNTIME_CAPTURE_VIEW_READY pid={} appearance={appearance} nativePageZoom=1 holdSeconds=12", std::process::id());
        tokio::time::sleep(Duration::from_secs(12)).await;
        main.window().set_theme(None).map_err(transport)?;
        return Ok(
            json!({"case":"runtime-ui-capture-view","appearance":appearance,"nativePageZoom":1,
            "activation":"DOM selection and click in WKWebView","trustedKeyboard":"UNVERIFIED",
            "quickLogicalBytes":"22","visualQa":"AWAITING HUMAN REVIEW"}),
        );
    }
    eprintln!("RUNTIME_CAPTURE_READY pid={} appearance={appearance} nativePageZoom=1 holdSeconds=60 Tab Shift+Tab F6=version F8=finish",
        std::process::id());
    let start = Instant::now();
    let mut showing_version = false;
    let keys = loop {
        let keys = eval(main, "window.__runtimeKeys").await?;
        if !showing_version
            && keys
                .as_array()
                .is_some_and(|events| events.iter().any(|e| e["key"] == "F6"))
        {
            wait_for(main, r#"(() => {
                const label=[...document.querySelectorAll('.scan-summary li p')]
                    .find(p=>p.textContent==='~/Library/Application Support/fnm/node-versions/v20.11.1/installation');
                if (!label) return false;
                label.closest('li').scrollIntoView({block:'start'});
                return true;
            })()"#, "fnm version detail capture").await?;
            showing_version = true;
            eprintln!(
                "RUNTIME_VERSION_CAPTURE_READY pid={} appearance={appearance}",
                std::process::id()
            );
        }
        if keys
            .as_array()
            .is_some_and(|events| events.iter().any(|e| e["key"] == "F8"))
            || start.elapsed() >= Duration::from_secs(60)
        {
            break keys;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    };
    main.window().set_theme(None).map_err(transport)?;
    require(
        keys.as_array().is_some_and(|events| {
            [(false, QUICK, DEEP), (true, DEEP, QUICK)]
                .iter()
                .all(|&(shift, before, after)| {
                    events.iter().any(|e| {
                        e["key"] == "Tab"
                            && e["shift"] == shift
                            && e["before"] == before
                            && e["after"] == after
                    })
                })
        }),
        format!("trusted Quick/Deep focus round trip: {keys}"),
    )?;
    Ok(
        json!({"case":"runtime-ui-capture","appearance":appearance,"nativePageZoom":1,
        "groupKeys":group_keys,"trustedEvents":keys,"quickLogicalBytes":"22","visualQa":"AWAITING HUMAN REVIEW"}),
    )
}

pub(super) async fn run(fixture: &Fixture) -> QaResult<Value> {
    let main = fixture.main()?;
    let runner = fixture.runtime_ui.as_ref().unwrap();
    fixture
        .app
        .set_activation_policy(tauri::ActivationPolicy::Regular)
        .map_err(transport)?;
    fixture.app.show().map_err(transport)?;
    main.window().show().map_err(transport)?;
    main.window().set_focus().map_err(transport)?;
    ready(&main).await?;
    wait_for(&main,r#"document.visibilityState==='visible' &&
        document.querySelector('select[aria-label="Scan group"]:enabled')?.value==='javascript_caches' &&
        [...document.querySelectorAll('button')].some(b=>b.getAttribute('aria-label')==='Quick developer tools scan'&&!b.disabled)"#,
        "visible Overview defaults to JavaScript Caches").await?;
    let before = fixture.snapshot()?;
    require(
        before.0["workspaces"] == json!([]) && session(fixture)?.is_null(),
        "fresh zero-workspace fixture",
    )?;
    let capture_request = std::env::args()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|pair| matches!(pair[0].as_str(), "--capture" | "--capture-view"))
        .map(|pair| (pair[1].clone(), pair[0] == "--capture-view"));
    let group_keys = if let Some((theme, view_only)) = &capture_request {
        prepare_capture(&main, theme, *view_only).await?
    } else {
        group(&main, NODE).await?;
        Value::Null
    };
    require(
        session(fixture)?.is_null() && runner.calls.load(SeqCst) == 0,
        "selecting Node started no scan",
    )?;
    activate(&main, QUICK).await?;
    node_status(&main, "completed").await?;
    complete_rows(&main).await?;
    let quick = session(fixture)?;
    require(
        quick["state"] == "completed"
            && quick["mode"] == "quick"
            && quick["workspaces"] == json!([])
            && quick["developerTools"].is_null()
            && quick["metrics"]["observedLogicalBytes"] == "22",
        "complete Quick Node fixture",
    )?;
    if let Some((theme, _)) = capture_request {
        return capture(&main, &theme, group_keys).await;
    }
    group(&main, CACHES).await?;
    wait_for(&main,r#"document.querySelector('button[aria-label="Quick developer tools scan"]') &&
        !document.querySelector('.scan-summary')?.textContent.includes('20.11.1') &&
        ![...document.querySelectorAll('.scan-summary')].some(s=>s.textContent.includes('Observed file sizes'))"#,
        "retained Node result hidden from caches").await?;
    require(
        session(fixture)? == quick,
        "changing groups retained the session",
    )?;
    group(&main, NODE).await?;
    complete_rows(&main).await?;
    activate(&main, DEEP).await?;
    node_status(&main, "partial").await?;
    let partial = session(fixture)?;
    require(
        partial["state"] == "partial"
            && partial["mode"] == "deep"
            && partial["workspaces"] == json!([])
            && partial["metrics"]["observedLogicalBytes"] == "6"
            && partial["nodeRuntimes"]["managers"][1]["locations"][1]["outcome"] == "unavailable",
        format!("partial Deep Node fixture: {}", partial["state"]),
    )?;
    wait_for(&main,r#"(() => {
        const rows=[...document.querySelectorAll('.runtime-manager .list-row')];
        const denied=rows.find(row=>row.querySelector('.list-row-label')?.textContent==='~/.fnm/node-versions');
        const measured=rows.find(row=>row.querySelector('strong')?.textContent==='Node 18.9.2');
        return denied?.textContent.includes('Location unavailable') &&
            measured?.textContent.includes('6 bytes') && !rows.some(row=>row.textContent.includes('20.11.1'));
    })()"#,"partial evidence and measured subtotal").await?;
    activate(&main, DEEP).await?;
    tokio::time::timeout(DEADLINE, async {
        while runner.release.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .map_err(|_| QaFailure::Timeout("held runtime discovery worker"))?;
    let held = session(fixture)?;
    require(
        held["workerActive"] == true
            && held["mode"] == "deep"
            && held["sessionId"] != partial["sessionId"],
        "held new Deep worker",
    )?;
    // Full frontend restart forces the new App controller to discover the active
    // session from the actual backend. The marker distinguishes the new document.
    eval(
        &main,
        "window.__beforeRuntimeReload=true; location.reload()",
    )
    .await?;
    wait_for(&main,r#"!window.__beforeRuntimeReload &&
        document.querySelector('select[aria-label="Scan group"]:disabled')?.value==='node_runtimes' &&
        !![...document.querySelectorAll('button')].find(b=>b.textContent==='Cancel Node Runtimes scan'&&!b.disabled)"#,
        "reload recovered and locked the active Node scope").await?;
    activate(&main, "Workspaces").await?;
    wait_for(&main,r#"(() => {
        const view=document.querySelector('.workspaces-view');
        const buttons=[...(view?.querySelectorAll('button')??[])];
        return /Node Runtimes/i.test(view?.textContent??'') && !!view.querySelector('.empty-state') &&
            ['Quick scan','Deep scan','Add workspace'].every(label=>buttons.some(b=>b.textContent===label&&b.disabled));
    })()"#, "empty Workspaces reachable with writes and starts frozen").await?;
    activate(&main, "Overview").await?;
    activate(&main, CANCEL).await?;
    node_status(&main, "cancelling").await?;
    let stopping = session(fixture)?;
    require(
        stopping["workerActive"] == true
            && stopping["state"] == "cancelling"
            && stopping["sessionId"] == held["sessionId"],
        "cancel reserved the recovered worker",
    )?;
    runner
        .release
        .lock()
        .unwrap()
        .take()
        .unwrap()
        .send(())
        .map_err(transport)?;
    node_status(&main, "cancelled").await?;
    let stopped = session(fixture)?;
    require(
        stopped["workerActive"] == false
            && stopped["state"] == "cancelled"
            && stopped["sessionId"] == held["sessionId"]
            && runner.calls.load(SeqCst) == 3,
        "recovered worker stopped once",
    )?;
    wait_for(
        &main,
        r#"document.activeElement?.getAttribute('aria-label')==='Deep Node Runtimes scan'"#,
        "restored Deep focus",
    )
    .await?;
    group(&main, CACHES).await?;
    activate(&main, "Quick developer tools scan").await?;
    wait_for(&main,r#"[...document.querySelectorAll('.scan-summary [role=status]')].some(e=>e.textContent==='Developer tools scan completed within the declared scope.')"#,
        "independent cache result").await?;
    let caches = session(fixture)?;
    require(
        caches["nodeRuntimes"].is_null()
            && caches["developerTools"]["variants"]
                .as_array()
                .is_some_and(|v| v.len() == 5)
            && caches["metrics"]["observedLogicalBytes"] == "30",
        "scoped cache Quick on the temporary cache home",
    )?;
    group(&main, NODE).await?;
    wait_for(&main,r#"document.querySelector('button[aria-label="Quick Node Runtimes scan"]') &&
        !document.querySelector('.variant-metric') &&
        ![...document.querySelectorAll('.scan-summary')].some(s=>s.textContent.includes('Observed file sizes'))"#,
        "cache result hidden from Node").await?;
    require(
        session(fixture)? == caches && runner.calls.load(SeqCst) == 3,
        "scope switch retained cache session",
    )?;
    activate(&main, QUICK).await?;
    node_status(&main, "completed").await?;
    complete_rows(&main).await?;
    let matrix = geometry::runtime_matrix(&main).await?;
    require(
        runner.calls.load(SeqCst) == 4 && fixture.snapshot()? == before,
        "navigation and geometry preserve the fixture",
    )?;
    Ok(
        json!({"case":"runtime-ui","activation":"DOM focus, selection and click in WKWebView; trusted keyboard is a separate capture",
        "registeredWorkspaces":0,"quickLogicalBytes":"22","deepPartialLogicalBytes":"6","cacheLogicalBytes":"30",
        "recovery":"reloaded frontend recovered the held Deep Node session","cancellation":"same worker stopped","restoredFocus":DEEP,
        "geometry":matrix,"visualQa":"AWAITING HUMAN REVIEW"}),
    )
}
