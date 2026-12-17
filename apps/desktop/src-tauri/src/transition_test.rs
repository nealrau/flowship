//! `flowship --transition-test`: Flow arrives and leaves cleanly.
//!
//! Like `--motion-test`, the command hands `--transition-test-run <id>` to the
//! running FlowShip and prints the result file it writes. The running app
//! starts a short pretend Watch task on the same paths a real task's start
//! and end take: the overlay's work (`AgentState::test_work`, as `Working`
//! does), Flow's cursor gliding out from the notch, talking during a task
//! (`converse::during_task`, which opens the microphone when that setting is
//! on), listening to the Mac (`hear.start`) and the live view of the window
//! in front (`screen.liveStart`). It starts no model and no action: nothing
//! on the screen is touched. Then it ends the task the way a real end does
//! and checks that Flow leaves promptly: the overlay and the companion beside
//! the pointer gone within about a second of the end (`LEAVE_WITHIN`), and,
//! once the notch's result card has had its `RESULT_MS` and the notch has
//! settled, everything back at rest: the overlay off the screen, the microphone closed, the live view and the Mac's
//! sound capture stopped, nothing listening, no companion, Flow not working,
//! and the notch idle and shrunk to the camera housing.

use serde_json::{Value, json};
use std::fmt::Write as _;
use std::time::Duration;
use tauri::{AppHandle, Manager};

pub const FLAG: &str = "--transition-test";
const RUN_FLAG: &str = "--transition-test-run";
/// The overlay (after the cursor's glide home and its order-out, agent/overlay.rs `ORDER_OUT_AFTER`) and the
/// companion beside the pointer are gone this soon after the end: they leave with the task.
const LEAVE_WITHIN: Duration = Duration::from_millis(1200);
/// How long a finished task's result stays on the notch's card (components/notch/machine.ts `RESULT_MS`).
const RESULT_MS: u64 = 4000;
/// Once the shape is back at idle, the page clips its window to the camera housing after this (components/notch/window-clip.ts `IDLE_CLIP_MS`).
const IDLE_CLIP_MS: u64 = 900;
/// The notch is judged after its result card, its shrink to idle and the clip, with room to spare.
const NOTCH_SETTLE: Duration = Duration::from_millis(RESULT_MS + IDLE_CLIP_MS + 700);

/// What is up at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surfaces {
    pub overlay: bool,
    pub working: bool,
    pub mic_open: bool,
    pub live_view: bool,
    pub hear: i64,
    pub listening: bool,
    pub companion: bool,
    /// The notch page is idle and its window shows only the notch (None: no notch surface).
    pub notch_idle: Option<bool>,
}

/// How soon after the end the overlay and the companion were gone (None: still up at `LEAVE_WITHIN`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Left {
    pub overlay_ms: Option<u128>,
    pub companion_ms: Option<u128>,
}

/// The table, and whether everything came up during the task and went after it: the overlay and
/// the companion within `LEAVE_WITHIN` of the end, the rest (the notch included) once its result card is over.
pub fn verdict(during: &Surfaces, left: &Left, after: &Surfaces, mic_expected: bool) -> (String, bool) {
    let mut out = String::new();
    let mut pass = true;
    let _ = writeln!(out, "FlowShip transition check: a pretend Watch task starts and ends; everything must come up, then go.");
    let mut line = |ok: bool, what: String| {
        pass &= ok;
        let _ = writeln!(out, "{}  {what}", if ok { "ok    " } else { "NOT OK" });
    };
    line(during.overlay && during.working, format!("during: the overlay is on screen ({}) and Flow is working ({})", during.overlay, during.working));
    line(
        !mic_expected || during.mic_open,
        format!("during: the microphone is {}{}", if during.mic_open { "open" } else { "closed" }, if mic_expected { "" } else { " (listening during tasks is off, muted, or no open speech model)" }),
    );
    line(after.live_view == during.live_view || !after.live_view, format!("during: the live view {}", if during.live_view { "runs" } else { "could not start (screen recording)" }));
    let within = LEAVE_WITHIN.as_millis();
    let gone = |ms: Option<u128>| ms.map_or_else(|| format!("still up after {within} ms"), |ms| format!("gone {ms} ms after the end"));
    line(left.overlay_ms.is_some_and(|ms| ms <= within), format!("leaving: the overlay is {} (at most {within} ms)", gone(left.overlay_ms)));
    line(left.companion_ms.is_some_and(|ms| ms <= within), format!("leaving: the companion is {} (at most {within} ms)", gone(left.companion_ms)));
    line(!after.overlay, format!("after: the overlay is {} the screen", if after.overlay { "still on" } else { "off" }));
    line(!after.working, "after: Flow is not working".into());
    line(!after.mic_open, format!("after: the microphone is {}", if after.mic_open { "still open" } else { "closed" }));
    line(!after.live_view, format!("after: the live view is {}", if after.live_view { "still running" } else { "stopped" }));
    line(after.hear == 0, format!("after: {} capture(s) of the Mac's sound running", after.hear));
    line(!after.listening, "after: nothing listens".into());
    line(!after.companion, "after: no companion beside the pointer".into());
    match after.notch_idle {
        Some(idle) => line(idle, format!("after: the notch is {}", if idle { "idle and shrunk to the camera housing" } else { "not back at rest" })),
        None => {
            let _ = writeln!(out, "        no notch surface on this Mac");
        }
    }
    let _ = writeln!(out, "\nRESULT {}", if pass { "PASS" } else { "FAIL" });
    (out, pass)
}

fn result_file(id: &str) -> std::path::PathBuf {
    crate::paths::Paths::detect().logs().join(format!("transition-test-{id}.txt"))
}

/// The command: hands the check to the running app and prints its result.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG) || !args.iter().any(|a| a == FLAG) {
        return None;
    }
    if !cfg!(target_os = "macos") {
        println!("--transition-test checks the notch and the overlay, on a Mac only for now.");
        return Some(2);
    }
    let id = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let file = result_file(&id);
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            println!("Could not find FlowShip's own program: {e}");
            return Some(2);
        }
    };
    println!("Transition check: about nine seconds. Flow's ring and cursor show and go; nothing on your screen is touched.");
    if let Err(e) = flowship_mcp::process::command(exe).arg(RUN_FLAG).arg(&id).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return Some(2);
    }
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            return Some(if text.contains("\nRESULT PASS") { 0 } else { 1 });
        }
    }
    println!("No result after 60 seconds. Is FlowShip running? See its log.");
    Some(1)
}

/// A `--transition-test-run` handed to this app. True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String]) -> bool {
    let Some(at) = args.iter().position(|a| a == RUN_FLAG) else { return false };
    let Some(id) = args.get(at + 1).filter(|id| !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).cloned() else { return false };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let text = run(&app).await;
        for line in text.lines() {
            log::info!("transition test: {line}");
        }
        if let Err(e) = std::fs::write(result_file(&id), &text) {
            log::warn!("transition test: could not write the result: {e}");
        }
    });
    true
}

async fn surfaces(app: &AppHandle) -> Surfaces {
    let mut s = Surfaces::default();
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        s.overlay = agent.overlay_on_screen();
        s.working = agent.overlay_working();
    }
    if let Some(state) = app.try_state::<crate::state::AppState>()
        && let Ok(v) = state.engine.request("engine.status", json!({}), Duration::from_secs(5)).await
    {
        s.mic_open = v.get("open").and_then(Value::as_bool).unwrap_or(false);
        s.live_view = v.get("liveView").and_then(Value::as_bool).unwrap_or(false);
        s.hear = v.get("hearCaptures").and_then(Value::as_i64).unwrap_or(0);
    }
    s.listening = crate::converse::converse_state(app.clone()).listening;
    s.companion = crate::companion::companion_now(app.clone()).is_some_and(|v| v.shown);
    s.notch_idle = crate::notch::idle_now(app).map(|(idle, clipped)| idle && clipped);
    s
}

async fn run(app: &AppHandle) -> String {
    let Some(state) = app.try_state::<crate::state::AppState>() else { return "The app is still starting.\nRESULT FAIL\n".into() };
    let Some(agent) = app.try_state::<crate::agent::AgentState>() else { return "The app is still starting.\nRESULT FAIL\n".into() };
    if crate::agent::flow_task(app).unwrap_or(false) {
        return "Flow is working on a task; run the check when it is done.\nRESULT FAIL\n".into();
    }
    let engine = state.engine.clone();
    let plan = "transition-test";
    let wait = Duration::from_secs(5);
    let mic_expected = state.settings.get().agent_listen_during_tasks && !crate::converse::converse_state(app.clone()).muted;

    // Flow arrives: the ring and card, its cursor gliding out of the notch, listening, hearing, the live view.
    agent.test_work(plan, true);
    let guard = crate::converse::during_task(app, plan, crate::agent::Mode::Watch);
    let screen = crate::agent::main_screen(app);
    let cursor = crate::agent::AgentVisual {
        active: true,
        mode: crate::agent::Mode::Watch,
        label: Some("Transition check".into()),
        cursor: Some(crate::agent::Cursor { x: screen.width / 2.0, y: screen.height / 2.0, action: crate::agent::CursorAction::Point, kind: None, glide: None }),
        ..crate::agent::AgentVisual::off(crate::agent::Mode::Watch)
    };
    agent.show_visual(&cursor);
    let hear = engine.request("hear.start", json!({ "hold": 3.0, "excludePids": [std::process::id()] }), wait).await.ok().and_then(|v| v.get("id").cloned());
    if let Some((_, pid)) = tauri::async_runtime::spawn_blocking(crate::platform::front_app).await.ok().flatten()
        && let Some(w) = crate::platform::window_list(true).into_iter().find(|w| w.pid == pid && w.layer == 0 && w.width >= 100.0 && w.height >= 100.0)
    {
        let _ = engine.request("screen.liveStart", json!({ "pid": pid, "frame": [w.x, w.y, w.width, w.height], "width": 640, "height": 400, "fps": 3 }), wait).await;
    }
    tokio::time::sleep(Duration::from_millis(1600)).await;
    let during = surfaces(app).await;

    // Flow leaves: the same end a real task has.
    agent.show_visual(&crate::agent::AgentVisual::off(crate::agent::Mode::Watch));
    let _ = engine.request("screen.liveStop", json!({}), wait).await;
    if let Some(id) = hear {
        let _ = engine.request("hear.cancel", json!({ "id": id }), wait).await;
    }
    drop(guard);
    agent.test_work(plan, false);
    let ended = std::time::Instant::now();
    // The overlay and the companion leave with the task: measured as they go.
    let mut left = Left::default();
    while ended.elapsed() <= LEAVE_WITHIN && (left.overlay_ms.is_none() || left.companion_ms.is_none()) {
        let at = ended.elapsed().as_millis();
        let overlay = agent.overlay_on_screen();
        let companion = crate::companion::companion_now(app.clone()).is_some_and(|v| v.shown);
        if !overlay && left.overlay_ms.is_none() {
            left.overlay_ms = Some(at);
        }
        if !companion && left.companion_ms.is_none() {
            left.companion_ms = Some(at);
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // Only the notch keeps the result card, for its RESULT_MS, then settles.
    tokio::time::sleep(NOTCH_SETTLE.saturating_sub(ended.elapsed())).await;
    let after = surfaces(app).await;
    verdict(&during, &left, &after, mic_expected).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn up() -> Surfaces {
        Surfaces { overlay: true, working: true, mic_open: true, live_view: true, hear: 1, listening: true, companion: false, notch_idle: Some(false) }
    }

    fn soon() -> Left {
        Left { overlay_ms: Some(940), companion_ms: Some(30) }
    }

    #[test]
    fn everything_must_go_after_the_task() {
        let rest = Surfaces { notch_idle: Some(true), ..Surfaces::default() };
        assert!(verdict(&up(), &soon(), &rest, true).1);
        for bad in [
            Surfaces { overlay: true, ..rest.clone() },
            Surfaces { working: true, ..rest.clone() },
            Surfaces { mic_open: true, ..rest.clone() },
            Surfaces { live_view: true, ..rest.clone() },
            Surfaces { hear: 1, ..rest.clone() },
            Surfaces { listening: true, ..rest.clone() },
            Surfaces { companion: true, ..rest.clone() },
            Surfaces { notch_idle: Some(false), ..rest.clone() },
        ] {
            assert!(!verdict(&up(), &soon(), &bad, true).1, "{bad:?}");
        }
        // A Mac without the notch surface: no notch line.
        assert!(verdict(&up(), &soon(), &Surfaces::default(), true).1);
    }

    #[test]
    fn the_overlay_and_the_companion_leave_with_the_task_and_the_notch_keeps_its_result() {
        let rest = Surfaces { notch_idle: Some(true), ..Surfaces::default() };
        // Still up at the deadline, or gone only later: not leaving with the task.
        for late in [Left { overlay_ms: None, ..soon() }, Left { companion_ms: None, ..soon() }, Left { overlay_ms: Some(1500), ..soon() }] {
            assert!(!verdict(&up(), &late, &rest, true).1, "{late:?}");
        }
        assert!(LEAVE_WITHIN <= Duration::from_millis(1200), "about a second, no more");
        // The overlay's order-out (agent/overlay.rs) fits in the time it has, with the companion's word on the way.
        let overlay = include_str!("agent/overlay.rs");
        let order_out: u128 = overlay.split("pub const ORDER_OUT_AFTER: Duration = Duration::from_millis(").nth(1).and_then(|r| r.split(')').next()).and_then(|n| n.parse().ok()).unwrap_or(u128::MAX);
        assert!(order_out + 150 <= LEAVE_WITHIN.as_millis(), "order-out {order_out} ms");
        // The notch is judged after its own timing, as the page has it.
        let machine = include_str!("../../src/components/notch/machine.ts");
        let clip = include_str!("../../src/components/notch/window-clip.ts");
        assert!(machine.contains(&format!("export const RESULT_MS = {RESULT_MS};")));
        assert!(clip.contains(&format!("export const IDLE_CLIP_MS = {IDLE_CLIP_MS};")));
        assert!(NOTCH_SETTLE > Duration::from_millis(RESULT_MS + IDLE_CLIP_MS));
        // The companion follows the notch's activity, never its result card.
        let feed = include_str!("../../src/components/notch/feed.ts");
        assert!(feed.contains("const shown = activity !== 'idle';"));
    }

    #[test]
    fn everything_must_come_up_during_the_task() {
        let rest = Surfaces { notch_idle: Some(true), ..Surfaces::default() };
        assert!(!verdict(&Surfaces { overlay: false, ..up() }, &soon(), &rest, true).1);
        assert!(!verdict(&Surfaces { mic_open: false, ..up() }, &soon(), &rest, true).1, "the microphone was expected");
        assert!(verdict(&Surfaces { mic_open: false, ..up() }, &soon(), &rest, false).1, "listening during tasks is off");
    }

    #[test]
    fn the_check_starts_no_model_and_takes_no_action() {
        let code = include_str!("transition_test.rs").split("#[cfg(test)]").next().unwrap_or_default().to_string();
        for word in ["task::run", "agent_run", "llm::", "uia()", "press(", "type_text"] {
            assert!(!code.contains(word), "the check must not reach {word}");
        }
    }
}
