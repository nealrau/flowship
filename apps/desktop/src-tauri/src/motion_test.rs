//! `flowship --motion-test`: measures Flow's own cursor on the overlay. The
//! command hands `--motion-test-run <id>` to the running FlowShip (like
//! `--fade-test`); the app glides Flow's cursor through the corners of a box,
//! a hop to a small target, and a move retargeted halfway, on the same plans
//! the pointer tools send (flowship_core::motion). The overlay times every
//! frame of each glide and reports where it ended (components/motion-test.ts).
//! It passes when no gap between frames is longer than 1.5 frames at the
//! display's rate, every glide ends exactly on its target (0 pt), and the real
//! pointer did not move at all: Flow never touches it.

use flowship_core::motion::{Move, Speed};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

pub const FLAG: &str = "--motion-test";
const RUN_FLAG: &str = "--motion-test-run";

/// One glide as the overlay measured it (`MotionTestReport` in bridge/areas/ghost.ts).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Report {
    pub target: [f64; 2],
    pub ended: [f64; 2],
    pub frames: u32,
    /// The longest time between two frames, in milliseconds.
    pub worst_ms: f64,
    pub duration_ms: f64,
}

/// Reports from the overlay while a test runs.
#[derive(Default)]
pub struct MotionTestState {
    reports: Mutex<Option<Vec<Report>>>,
}

#[tauri::command]
pub fn motion_test_report(state: tauri::State<'_, MotionTestState>, report: Report) {
    if let Some(list) = state.reports.lock().unwrap_or_else(|p| p.into_inner()).as_mut()
        && list.len() < 64
    {
        list.push(report);
    }
}

/// The command: hands the test to the running app and prints its result.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG) || !args.iter().any(|a| a == FLAG) {
        return None;
    }
    if !cfg!(target_os = "macos") {
        println!("--motion-test measures Flow's cursor on a Mac only for now.");
        return Some(2);
    }
    let id = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let file = crate::paths::Paths::detect().logs().join(format!("motion-test-{id}.txt"));
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            println!("Could not find FlowShip's own program: {e}");
            return Some(2);
        }
    };
    println!("Motion test: Flow's cursor glides across the screen for about three seconds. The real pointer stays where it is.");
    if let Err(e) = flowship_mcp::process::command(exe).arg(RUN_FLAG).arg(&id).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return Some(2);
    }
    let began = std::time::Instant::now();
    while began.elapsed() < Duration::from_secs(40) {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            return Some(if text.contains("\nRESULT PASS") { 0 } else { 1 });
        }
    }
    println!("No result after 40 seconds. Is FlowShip running? See its log.");
    Some(1)
}

/// A `--motion-test-run` handed to this app. True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String], first_launch: bool) -> bool {
    let Some(at) = args.iter().position(|a| a == RUN_FLAG) else { return false };
    let Some(id) = args.get(at + 1).filter(|id| !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).cloned() else { return false };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if first_launch {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let text = run(&app).await;
        for line in text.lines() {
            log::info!("motion test: {line}");
        }
        let _ = std::fs::write(crate::paths::Paths::detect().logs().join(format!("motion-test-{id}.txt")), text);
    });
    true
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn show(app: &AppHandle, plan: &Move) {
    let visual = crate::agent::AgentVisual {
        active: true,
        mode: crate::agent::Mode::Watch,
        label: Some("Motion test".into()),
        cursor: Some(crate::agent::Cursor {
            x: plan.to.0,
            y: plan.to.1,
            action: crate::agent::CursorAction::Point,
            kind: None,
            glide: Some(crate::agent::Glide { from_x: plan.from.0, from_y: plan.from.1, ms: plan.ms, started_at: epoch_ms(), carry_x: plan.v0.0 * plan.ms, carry_y: plan.v0.1 * plan.ms }),
        }),
        ..crate::agent::AgentVisual::off(crate::agent::Mode::Watch)
    };
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.show_visual(&visual);
    }
}

/// The table, and whether every glide passed.
pub fn table(reports: &[Report], hz: f64, real_moved: f64) -> (String, bool) {
    let frame = 1000.0 / hz;
    let mut out = String::new();
    let _ = writeln!(out, "FlowShip motion test: Flow's own cursor at {hz:.0} Hz (a frame is {frame:.1} ms).");
    let mut pass = !reports.is_empty() && real_moved < 0.01;
    for (i, r) in reports.iter().enumerate() {
        let gap = r.worst_ms / frame;
        let error = ((r.ended[0] - r.target[0]).powi(2) + (r.ended[1] - r.target[1]).powi(2)).sqrt();
        let ok = gap <= 1.5 && error < 0.01;
        pass &= ok;
        let _ = writeln!(out, "glide {}: {} frames in {:.0} ms, longest gap {gap:.2} frames, ended {error:.2} pt from the target {}", i + 1, r.frames, r.duration_ms, if ok { "ok" } else { "NOT OK" });
    }
    if reports.is_empty() {
        let _ = writeln!(out, "The overlay sent no reports: is Agent mode's overlay on?");
    }
    let _ = writeln!(out, "The real pointer moved {real_moved:.2} pt during the test (Flow never moves it).");
    let _ = writeln!(out, "\nRESULT {}", if pass { "PASS" } else { "FAIL" });
    (out, pass)
}

async fn run(app: &AppHandle) -> String {
    let Some(state) = app.try_state::<MotionTestState>() else { return "The app is still starting.\nRESULT FAIL\n".into() };
    let hz = tauri::async_runtime::spawn_blocking(crate::platform::main_display_hz).await.ok().flatten().unwrap_or(60) as f64;
    let uia = app.try_state::<crate::uia::UiaState>().map(|u| u.uia());
    let real = || {
        use crate::uia::Platform;
        uia.as_ref().and_then(|u| u.platform().pointer_location())
    };
    let before = real();
    *state.reports.lock().unwrap_or_else(|p| p.into_inner()) = Some(Vec::new());
    let _ = app.emit("motion-test", serde_json::json!({ "phase": "begin", "hz": hz }));
    tokio::time::sleep(Duration::from_millis(400)).await;
    let mut at = (120.0, 120.0);
    let still = Move { from: at, to: at, ms: 0.0, v0: (0.0, 0.0) };
    show(app, &still);
    tokio::time::sleep(Duration::from_millis(300)).await;
    for (to, width) in [((1300.5, 120.25), 24.0), ((1300.5, 760.75), 24.0), ((120.0, 760.0), 24.0), ((131.5, 771.5), 6.0)] {
        let plan = Move::plan(at, to, width, Speed::Balanced, (0.0, 0.0));
        show(app, &plan);
        tokio::time::sleep(Duration::from_millis(plan.ms as u64 + 250)).await;
        at = to;
    }
    // A new target halfway, from where the cursor is at the speed it has.
    let first = Move::plan(at, (1300.0, 130.0), 24.0, Speed::Balanced, (0.0, 0.0));
    show(app, &first);
    let half = first.ms / 2.0;
    tokio::time::sleep(Duration::from_millis(half as u64)).await;
    let second = Move::plan(first.at(half), (700.25, 440.5), 24.0, Speed::Balanced, first.velocity(half));
    show(app, &second);
    tokio::time::sleep(Duration::from_millis(second.ms as u64 + 400)).await;
    let _ = app.emit("motion-test", serde_json::json!({ "phase": "end", "hz": hz }));
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.show_visual(&crate::agent::AgentVisual::off(crate::agent::Mode::Watch));
    }
    let after = real();
    let moved = match (before, after) {
        (Some(a), Some(b)) => ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt(),
        _ => 0.0,
    };
    let reports = state.reports.lock().unwrap_or_else(|p| p.into_inner()).take().unwrap_or_default();
    table(&reports, hz, moved).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn motion_test_table_passes_only_even_exact_and_hands_off() {
        let good = Report { target: [700.25, 440.5], ended: [700.25, 440.5], frames: 40, worst_ms: 8.6, duration_ms: 330.0 };
        assert!(table(std::slice::from_ref(&good), 120.0, 0.0).1);
        assert!(!table(&[Report { worst_ms: 20.0, ..good.clone() }], 120.0, 0.0).1, "a gap of 2.4 frames");
        assert!(!table(&[Report { ended: [700.0, 440.5], ..good.clone() }], 120.0, 0.0).1, "a quarter point off");
        assert!(!table(std::slice::from_ref(&good), 120.0, 5.0).1, "the real pointer moved");
        assert!(!table(&[], 120.0, 0.0).1, "no reports");
        assert_eq!(from_args(&["flowship".into()]), None);
    }
}
