//! `flowship --latency-test [runs]`: how long a person waits for Flow when
//! they ask to be taught something. Handed to the running app like
//! `--transition-test`; prints one line per request and the medians.
//!
//! Each request runs with every question answered no and in Manual mode, with
//! FlowShip's own window in front (so no other app's window is read or sent).

use serde_json::Value;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Listener};

pub const FLAG: &str = "--latency-test";
const RUN_FLAG: &str = "--latency-test-run";
const LIMIT: Duration = Duration::from_secs(90);

const REQUESTS: [&str; 3] = ["Teach me what polyatomic ions are.", "Teach me the Pythagorean theorem and draw it.", "Teach me how a solar eclipse happens and show me."];

fn result_file(id: &str) -> std::path::PathBuf {
    crate::paths::Paths::detect().logs().join(format!("latency-test-{id}.txt"))
}

/// The command: hands the test to the running app and prints its result.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG) {
        return None;
    }
    let at = args.iter().position(|a| a == FLAG)?;
    let runs = args.get(at + 1).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).clamp(1, 10);
    let id = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0));
    let file = result_file(&id);
    let exe = std::env::current_exe().ok()?;
    if let Err(e) = flowship_mcp::process::command(exe).arg(RUN_FLAG).arg(&id).arg(runs.to_string()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn() {
        println!("Could not reach FlowShip: {e}");
        return Some(2);
    }
    let began = Instant::now();
    while began.elapsed() < LIMIT * (runs * REQUESTS.len()) as u32 + Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(500));
        if let Ok(text) = std::fs::read_to_string(&file)
            && text.contains("\nRESULT ")
        {
            print!("{text}");
            return Some(if text.contains("\nRESULT DONE") { 0 } else { 1 });
        }
    }
    println!("No result. Is FlowShip running? See its log.");
    Some(1)
}

pub fn start_from_args(app: &AppHandle, args: &[String], first: bool) -> bool {
    let Some(at) = args.iter().position(|a| a == RUN_FLAG) else { return false };
    let Some(id) = args.get(at + 1).filter(|id| id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).cloned() else { return false };
    let runs = args.get(at + 2).and_then(|n| n.parse::<usize>().ok()).unwrap_or(1).clamp(1, 10);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(if first { 15_000 } else { 500 })).await;
        let text = run(&app, runs).await;
        for line in text.lines() {
            log::info!("latency test: {line}");
        }
        let _ = std::fs::write(result_file(&id), &text);
    });
    true
}

/// When each thing first happened, in ms after the request.
#[derive(Clone, Copy, Debug, Default)]
struct Marks {
    first_text: Option<u64>,
    first_visual: Option<u64>,
}

fn median(mut v: Vec<u64>) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.sort_unstable();
    v[v.len() / 2].to_string()
}

async fn run(app: &AppHandle, runs: usize) -> String {
    let mut out = String::from("ms after the request\n");
    crate::ui::show_main(app);
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let _ = writeln!(out, "{:<50} {:>10} {:>12} {:>8} {:>6} {:>10}", "request", "first text", "first visual", "total", "turns", "tokens out");
    let (mut texts, mut visuals, mut totals) = (vec![], vec![], vec![]);
    for _ in 0..runs {
        for goal in REQUESTS {
            let marks: Arc<Mutex<Marks>> = Arc::default();
            let began = Instant::now();
            let m = marks.clone();
            let on_task = app.listen_any("agent-task", move |e| {
                let v: Value = serde_json::from_str(e.payload()).unwrap_or_default();
                if matches!(v["kind"].as_str(), Some("say" | "typing")) && v["text"].as_str().is_some_and(|t| !t.trim().is_empty()) {
                    m.lock().unwrap().first_text.get_or_insert(began.elapsed().as_millis() as u64);
                }
            });
            let m = marks.clone();
            let on_draw = app.listen_any("agent-drawings", move |e| {
                let v: Value = serde_json::from_str(e.payload()).unwrap_or_default();
                if v["drawings"].as_array().is_some_and(|d| !d.is_empty()) {
                    m.lock().unwrap().first_visual.get_or_insert(began.elapsed().as_millis() as u64);
                }
            });
            let stop = Arc::new(AtomicBool::new(false));
            let limit = {
                let stop = stop.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(LIMIT).await;
                    stop.store(true, Ordering::SeqCst);
                })
            };
            crate::agent::task::test_run(true);
            let start = crate::agent::task::TaskStart {
                plan_id: format!("latency-{}", crate::db::new_id()),
                goal: goal.to_string(),
                mode: crate::agent::Mode::Watch,
                origin: flowship_core::listen::Origin::Person,
                permission: flowship_core::permissions::PermissionMode::Manual,
                rules: Default::default(),
                stop,
            };
            let (result, timing, took) = crate::agent::task::run_measured(app.clone(), start).await;
            crate::agent::task::test_run(false);
            limit.abort();
            app.unlisten(on_task);
            app.unlisten(on_draw);
            let marks = *marks.lock().unwrap();
            texts.extend(marks.first_text);
            visuals.extend(marks.first_visual);
            totals.push(took.as_millis() as u64);
            let show = |v: Option<u64>| v.map_or("none".to_string(), |n| n.to_string());
            let _ = writeln!(
                out,
                "{:<50} {:>10} {:>12} {:>8} {:>6} {:>10}{}",
                goal,
                show(marks.first_text),
                show(marks.first_visual),
                took.as_millis(),
                timing.turns.len(),
                timing.turns.iter().map(|t| t.tokens_out).sum::<u64>(),
                if let Err(e) = result { format!("  ({e})") } else { String::new() }
            );
            crate::voice::stop(app);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    let _ = writeln!(out, "{:<50} {:>10} {:>12} {:>8}", "median", median(texts), median(visuals), median(totals));
    out.push_str("\nRESULT DONE\n");
    out
}
