//! `flowship --fade-test` (Step 4): times every frame of the Agent-mode fade
//! on the installed app's real overlays, once in and once out.
//!
//! One pass, whatever number follows the flag (`MAX_RUNS`): the test puts
//! the ring, the notch's wings and the companion on the person's real screen,
//! so it must stay short, end by itself, take down what it showed, and never
//! repeat. A hand-over the app has already run (the same id) is ignored, and
//! each page ends its part by itself if the app's last word never comes
//! (components/fade-test.ts).
//!
//! The command itself starts nothing: it hands `--fade-test-run N <id>` to
//! the running FlowShip (through the single-instance plugin, like `--notch`)
//! and waits for the result file in FlowShip's logs folder, then prints it.
//! The running app tells the overlay page and the notch page to enter Agent
//! mode and leave it once (`fade-test` events): the overlay puts the ring
//! up, the notch shows its listening wings, and the wings bring the pointer
//! companion, the same paths as fn and Control. No task starts and the
//! microphone stays closed. Each page times its fades with
//! requestAnimationFrame (components/fade-test.ts) and reports each one
//! (`fade_test_report`); this module writes the table to the log and the
//! file. A frame longer than 1.5 times the page's frame interval at rest
//! counts as dropped; the test passes with none in any fade.
//!
//! If FlowShip is not running, the hand-over starts it and the test runs
//! once its windows are up; FlowShip then stays open.

use serde::{Deserialize, Serialize};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const FLAG: &str = "--fade-test";
const RUN_FLAG: &str = "--fade-test-run";
/// Runs when the command line gives no number.
pub const DEFAULT_RUNS: u32 = 1;
/// The most runs, whatever the command line asks: one pass.
pub const MAX_RUNS: u32 = 1;
/// Before the first run: each page times its frames at rest.
const REST: Duration = Duration::from_millis(1200);
/// Agent mode on: the entrance (420 ms) and a moment fully in.
const ON_FOR: Duration = Duration::from_millis(700);
/// Agent mode off: the notch keeps its shape 700 ms after listening ends (Step 2), then the exit (220 ms).
const OFF_FOR: Duration = Duration::from_millis(1300);
/// After the last run, for the last reports.
const TAIL: Duration = Duration::from_millis(500);
/// A launch that had to start FlowShip waits this long for its windows first.
const FIRST_LAUNCH_WAIT: Duration = Duration::from_secs(4);

/// One fade's frame timing from a page (`FadeTestReport` in bridge/areas/ghost.ts).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub window: String,
    pub run: i64,
    /// enter, exit, or rest (the page's frame interval before the runs).
    pub dir: String,
    pub duration_ms: f64,
    pub frames: u32,
    pub interval_ms: f64,
    pub worst_ms: f64,
    pub dropped: u32,
}

#[derive(Default)]
pub struct FadeTestState {
    running: AtomicBool,
    reports: Mutex<Vec<Report>>,
    /// The hand-overs already run: the same one again does nothing.
    seen: Mutex<Vec<String>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[derive(Clone, Debug, Serialize)]
struct Phase {
    phase: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    run: Option<u32>,
}

/* ------------------------------------------------------- the command line */

/// `--fade-test [N]`: how many runs, at most `MAX_RUNS` (one). None when the flag is not there.
pub fn parse(args: &[String]) -> Option<u32> {
    let at = args.iter().position(|a| a == FLAG)?;
    let runs = args.get(at + 1).and_then(|s| s.parse::<u32>().ok()).unwrap_or(DEFAULT_RUNS);
    Some(runs.clamp(1, MAX_RUNS))
}

/// `--fade-test-run N <id>`: what the running app is handed.
pub fn parse_run(args: &[String]) -> Option<(u32, String)> {
    let at = args.iter().position(|a| a == RUN_FLAG)?;
    let runs = args.get(at + 1)?.parse::<u32>().ok()?.clamp(1, MAX_RUNS);
    let id = args.get(at + 2)?.clone();
    // The id names a file: letters, digits and dashes only.
    (!id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then_some((runs, id))
}

fn result_file(id: &str) -> PathBuf {
    crate::paths::Paths::detect().logs().join(format!("fade-test-{id}.txt"))
}

/// How long the command waits for the result.
pub fn wait_for(runs: u32) -> Duration {
    REST + (ON_FOR + OFF_FOR) * runs + TAIL + FIRST_LAUNCH_WAIT + Duration::from_secs(20)
}

/// The command: hands the test to the running app, waits for its result, prints it. The exit code: 0 on PASS.
pub fn from_args(args: &[String]) -> Option<i32> {
    if parse_run(args).is_some() {
        return None;
    }
    let runs = parse(args)?;
    if !cfg!(target_os = "macos") {
        println!("--fade-test times the notch and overlay, which are on a Mac only for now.");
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
    if args.iter().skip_while(|a| a.as_str() != FLAG).nth(1).and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n > MAX_RUNS) {
        println!("The fade test runs once, whatever number is given.");
    }
    println!("Fade test: one pass on the running FlowShip, about {} seconds. The ring will show on the screen and then go.", (REST + (ON_FOR + OFF_FOR) * runs + TAIL).as_secs_f64().ceil());
    // The hand-over: a second launch with the run flag; the single-instance plugin passes it to the running app and exits.
    if let Err(e) = flowship_mcp::process::command(exe).arg(RUN_FLAG).arg(runs.to_string()).arg(&id).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return Some(2);
    }
    let began = Instant::now();
    let limit = wait_for(runs);
    while began.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(250));
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            println!("Saved to {}", file.display());
            return Some(if text.contains("\nRESULT PASS") { 0 } else { 1 });
        }
    }
    println!("No result after {} seconds. Is FlowShip running, with the notch on? See its log.", limit.as_secs());
    Some(1)
}

/* ------------------------------------------------------- in the app */

/// A `--fade-test-run` handed to this app (a second launch, or this launch). True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String], first_launch: bool) -> bool {
    let Some((runs, id)) = parse_run(args) else { return false };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if first_launch {
            tokio::time::sleep(FIRST_LAUNCH_WAIT).await;
        }
        run(app, runs, id).await;
    });
    true
}

async fn run(app: AppHandle, runs: u32, id: String) {
    let Some(state) = app.try_state::<FadeTestState>() else { return };
    let runs = runs.clamp(1, MAX_RUNS);
    if !first_time(&mut lock(&state.seen), &id) {
        log::info!("fade test: {id} has already run; not again");
        return;
    }
    let file = result_file(&id);
    if state.running.swap(true, Ordering::SeqCst) {
        let _ = std::fs::write(&file, "Another fade test is running.\nRESULT FAIL\n");
        return;
    }
    if app.get_webview_window(crate::notch::LABEL).is_none() {
        let _ = std::fs::write(&file, "There is no notch surface on this Mac, so there is no Agent-mode fade to time.\nRESULT FAIL\n");
        state.running.store(false, Ordering::SeqCst);
        return;
    }
    // The overlay is off the screen at idle; it stays on for the test's fades, and goes when the test ends.
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.hold_overlay_for_test(true);
    }
    lock(&state.reports).clear();
    let hz = tauri::async_runtime::spawn_blocking(crate::platform::main_display_hz).await.ok().flatten();
    log::info!("fade test: {runs} runs, main display {}", hz.map(|h| format!("{h} Hz")).unwrap_or_else(|| "at an unknown rate".into()));
    let began = Instant::now();
    let _ = app.emit("fade-test", Phase { phase: "begin", run: None });
    tokio::time::sleep(REST).await;
    for run in 0..runs {
        let _ = app.emit("fade-test", Phase { phase: "enter", run: Some(run) });
        tokio::time::sleep(ON_FOR).await;
        let _ = app.emit("fade-test", Phase { phase: "exit", run: Some(run) });
        tokio::time::sleep(OFF_FOR).await;
    }
    tokio::time::sleep(TAIL).await;
    let _ = app.emit("fade-test", Phase { phase: "end", run: None });
    if let Some(agent) = app.try_state::<crate::agent::AgentState>() {
        agent.hold_overlay_for_test(false);
    }
    let reports = std::mem::take(&mut *lock(&state.reports));
    let text = table(&reports, runs, hz, began.elapsed());
    for line in text.lines() {
        log::info!("fade test: {line}");
    }
    if let Err(e) = std::fs::write(&file, &text) {
        log::warn!("fade test: could not write the result: {e}");
    }
    state.running.store(false, Ordering::SeqCst);
}

/// True the first time a hand-over's id is seen; it is remembered (the last 16).
pub fn first_time(seen: &mut Vec<String>, id: &str) -> bool {
    if seen.iter().any(|s| s == id) {
        return false;
    }
    if seen.len() >= 16 {
        seen.remove(0);
    }
    seen.push(id.to_string());
    true
}

/// The result: a row per fade, a summary per page and direction, and PASS or FAIL.
pub fn table(reports: &[Report], runs: u32, hz: Option<i64>, took: Duration) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "FlowShip fade test: {runs} runs in {:.1} s, main display {}.", took.as_secs_f64(), hz.map(|h| format!("{h} Hz")).unwrap_or_else(|| "rate unknown".into()));
    for rest in reports.iter().filter(|r| r.dir == "rest") {
        let _ = writeln!(out, "{} page: frame interval at rest {:.1} ms ({:.0} frames a second).", rest.window, rest.interval_ms, if rest.interval_ms > 0.0 { 1000.0 / rest.interval_ms } else { 0.0 });
    }
    let _ = writeln!(out, "{:<8} {:>4} {:<5} {:>9} {:>6} {:>9} {:>8} {:>7}", "window", "run", "dir", "duration", "frames", "interval", "worst", "dropped");
    let fades: Vec<&Report> = reports.iter().filter(|r| r.dir != "rest").collect();
    for r in &fades {
        let _ = writeln!(out, "{:<8} {:>4} {:<5} {:>7.1}ms {:>6} {:>7.1}ms {:>6.1}ms {:>7}", r.window, r.run + 1, r.dir, r.duration_ms, r.frames, r.interval_ms, r.worst_ms, r.dropped);
    }
    let mut missing = Vec::new();
    for window in ["overlay", "notch"] {
        for dir in ["enter", "exit"] {
            let some: Vec<&&Report> = fades.iter().filter(|r| r.window == window && r.dir == dir).collect();
            let runs_seen = (0..runs as i64).filter(|run| some.iter().any(|r| r.run == *run)).count();
            if runs_seen < runs as usize {
                missing.push(format!("{window} {dir}: {} of {runs} runs", runs_seen));
            }
            let worst = some.iter().map(|r| r.worst_ms).fold(0.0, f64::max);
            let dropped: u32 = some.iter().map(|r| r.dropped).sum();
            let frames: u32 = some.iter().map(|r| r.frames).sum();
            let _ = writeln!(out, "{window} {dir}: {} fades, {frames} frames, worst {worst:.1} ms, dropped {dropped}.", some.len());
        }
    }
    let dropped: u32 = fades.iter().map(|r| r.dropped).sum();
    if !missing.is_empty() {
        let _ = writeln!(out, "Not every fade reported: {}.", missing.join("; "));
    }
    let pass = dropped == 0 && missing.is_empty() && !fades.is_empty();
    let _ = writeln!(out, "\nRESULT {}: {} dropped frames in {} fades.", if pass { "PASS" } else { "FAIL" }, dropped, fades.len());
    out
}

/// A page's timing for one fade.
#[tauri::command]
pub fn fade_test_report(state: tauri::State<'_, FadeTestState>, report: Report) {
    if !state.running.load(Ordering::SeqCst) {
        return;
    }
    let mut reports = lock(&state.reports);
    if reports.len() < 2000 {
        reports.push(report);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn report(window: &str, run: i64, dir: &str, worst: f64, dropped: u32) -> Report {
        Report { window: window.into(), run, dir: dir.into(), duration_ms: 430.0, frames: 26, interval_ms: 16.7, worst_ms: worst, dropped }
    }

    #[test]
    fn the_command_line_runs_one_pass_whatever_number_is_given() {
        assert_eq!((DEFAULT_RUNS, MAX_RUNS), (1, 1));
        for line in ["flowship --fade-test", "flowship --fade-test 20", "flowship --fade-test 100000", "flowship --fade-test 0", "flowship --fade-test -5", "flowship --fade-test many"] {
            assert_eq!(parse(&args(line)), Some(1), "{line}");
        }
        assert_eq!(parse(&args("flowship --layers")), None);
        // A hand-over asking for more is clamped too.
        assert_eq!(parse_run(&args("flowship --fade-test-run 5 123-456")), Some((1, "123-456".into())));
        // Roughly four seconds on screen, then it is over.
        assert!(REST + (ON_FOR + OFF_FOR) * MAX_RUNS + TAIL <= Duration::from_secs(4));
        assert_eq!(parse_run(&args("flowship --fade-test-run 5 ../../x")), None);
        assert_eq!(parse_run(&args("flowship --fade-test-run 5")), None);
        // The hand-over is not the command again.
        assert_eq!(from_args(&args("flowship --fade-test-run 5 1-2")), None);
    }

    #[test]
    fn the_table_passes_only_with_no_dropped_frame_and_every_fade() {
        let mut all = vec![report("overlay", -1, "rest", 0.0, 0), report("notch", -1, "rest", 0.0, 0)];
        for run in 0..2 {
            for w in ["overlay", "notch"] {
                for d in ["enter", "exit"] {
                    all.push(report(w, run, d, 17.2, 0));
                }
            }
        }
        let pass = table(&all, 2, Some(120), Duration::from_secs(4));
        assert!(pass.contains("\nRESULT PASS: 0 dropped frames in 8 fades."), "{pass}");
        assert!(pass.contains("main display 120 Hz"));
        assert!(pass.contains("overlay page: frame interval at rest 16.7 ms (60 frames a second)."));

        let mut dropped = all.clone();
        dropped.push(report("overlay", 1, "enter", 41.0, 2));
        assert!(table(&dropped, 2, None, Duration::from_secs(4)).contains("\nRESULT FAIL: 2 dropped"));

        let missing: Vec<Report> = all.iter().filter(|r| !(r.window == "notch" && r.dir == "exit" && r.run == 1)).cloned().collect();
        let text = table(&missing, 2, None, Duration::from_secs(4));
        assert!(text.contains("RESULT FAIL") && text.contains("notch exit: 1 of 2 runs"), "{text}");
    }

    #[test]
    fn a_hand_over_runs_once_and_never_again() {
        let mut seen = Vec::new();
        assert!(first_time(&mut seen, "1-2"));
        assert!(!first_time(&mut seen, "1-2"), "the same hand-over again does nothing");
        assert!(first_time(&mut seen, "1-3"));
        for i in 0..40 {
            first_time(&mut seen, &format!("x-{i}"));
        }
        assert!(seen.len() <= 16);
        // The run loop is bounded by the clamp, ends with the end phase, and the end hides what it showed on each page.
        let src = include_str!("fade_test.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        let run = code.split("async fn run(").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(run.contains("let runs = runs.clamp(1, MAX_RUNS);") && run.contains("for run in 0..runs") && run.contains("phase: \"end\""));
        assert!(!run.contains("loop {"), "no open-ended loop");
    }

    #[test]
    fn the_test_starts_no_task_and_opens_no_microphone() {
        let src = include_str!("fade_test.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for word in ["dictation", "begin_work", "hand_request", "set_dictation_mic", "agent_run", "speech"] {
            assert!(!code.contains(word), "the fade test must not reach {word}");
        }
    }
}
