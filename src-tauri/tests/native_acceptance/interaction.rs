//! Evidence collector for physical input and preference checks on the fixture UI.
use super::*;

const OBSERVE: &str = r#"(() => {
    const qa = window.__acceptanceObservations = { events: [], theme: false, finish: false };
    const focus = () => {
        const a = document.activeElement;
        return { tag: a?.tagName, title: a?.getAttribute('aria-label') || a?.textContent?.trim().slice(0, 55),
            inDialog: !!a?.closest('dialog'), disabled: a?.matches(':disabled') };
    };
    for (const type of ['keydown', 'keyup', 'pointerdown', 'click', 'focusin', 'focusout']) {
        document.addEventListener(type, event => {
            if (!event.isTrusted) return;
            qa.events.push({type, key: event.key, shift: event.shiftKey,
                target: event.target?.tagName, dialog: !!document.querySelector('dialog[open]'),
                focus: focus()});
            if (type === 'keydown' && event.key === 'F6') { event.preventDefault(); qa.theme = true; }
            if (type === 'keydown' && event.key === 'F8') { event.preventDefault(); qa.finish = true; }
        }, true);
    }
    return true;
})()"#;

const SAMPLE: &str = r#"(() => {
    const qa = window.__acceptanceObservations;
    const theme = qa.theme; qa.theme = false;
    const entries = qa.events.splice(0);
    const css = getComputedStyle(document.documentElement);
    const buttons = [...document.querySelectorAll('button')];
    const button = label => buttons.find(b => b.textContent === label);
    return { theme, finish: qa.finish, entries,
        ui: { view: document.querySelector('main h1')?.textContent,
            focus: document.activeElement?.getAttribute('aria-label') ||
                document.activeElement?.textContent?.trim().slice(0,55),
            dialog: !!document.querySelector('dialog[open]'),
            addDisabled: button('Add workspace')?.disabled,
            enabledDisabled: document.querySelector('.workspace-enabled input')?.disabled,
            removeDisabled: document.querySelector('.workspace-actions button:last-child')?.disabled,
            quickDisabled: button('Quick scan')?.disabled, cancelVisible: !!button('Cancel scan'),
            dark: matchMedia('(prefers-color-scheme: dark)').matches,
            contrast: matchMedia('(prefers-contrast: more)').matches,
            reducedMotion: matchMedia('(prefers-reduced-motion: reduce)').matches,
            focusWidth: css.getPropertyValue('--focus-width').trim(),
            separator: css.getPropertyValue('--separator').trim(),
            scrollBehavior: css.scrollBehavior,
            transition: button('Overview') && getComputedStyle(button('Overview')).transitionProperty,
            animation: button('Overview') && getComputedStyle(button('Overview')).animationName }
    };
})()"#;

pub(super) async fn run(fixture: &Fixture, main: &Webview) -> QaResult<Value> {
    let before = fixture.snapshot()?;
    let mut dark = false;
    main.window()
        .set_title("Phase 03 — Native acceptance fixtures")
        .map_err(transport)?;
    main.window()
        .set_theme(Some(tauri::Theme::Light))
        .map_err(transport)?;
    main.set_zoom(1.).map_err(transport)?;
    require(geometry::page_zoom(main).await? == 1., "review WK pageZoom")?;
    eval(main, OBSERVE).await?;
    eprintln!(
        "INTERACTIVE_ACCEPTANCE_READY pid={} pageZoom=1 F6=appearance F8=finish",
        std::process::id()
    );
    let mut previous = Value::Null;
    let deadline = std::time::Instant::now() + Duration::from_secs(900);
    while std::time::Instant::now() < deadline {
        let sample = eval(main, SAMPLE).await?;
        if sample["theme"] == true {
            dark = !dark;
            main.window()
                .set_theme(Some(if dark {
                    tauri::Theme::Dark
                } else {
                    tauri::Theme::Light
                }))
                .map_err(transport)?;
        }
        for event in sample["entries"]
            .as_array()
            .ok_or_else(|| transport(&sample))?
        {
            eprintln!("NATIVE_INPUT {event}");
        }
        let session = serde_json::to_value(fixture.service.current_scan().map_err(transport)?)
            .map_err(transport)?;
        let session = &session["session"];
        let state = json!({"ui":sample["ui"],"mode":session["mode"],"state":session["state"],
            "workerActive":session["workerActive"],"stopReason":session["stopReason"],
            "logicalBytes":session["metrics"]["observedLogicalBytes"]});
        if state != previous {
            eprintln!("NATIVE_OBSERVATION {state}");
            previous = state;
        }
        if sample["finish"] == true && session["workerActive"] != true {
            main.window().set_theme(None).map_err(transport)?;
            require(fixture.snapshot()? == before, "fixture DB unchanged")?;
            return Ok(
                json!({"case":"interactive-acceptance","pageZoom":1,"database":"identical"}),
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(QaFailure::Timeout("interactive acceptance session"))
}
