//! `flowship --latency-test [runs]`: how long a person waits for Flow when
//! they ask to be taught something. Handed to the running app like
//! `--transition-test`; prints one line per request and the medians.
//!
//! Each request opens the lesson window, as it does for a person; nothing else
//! on the Mac is read or touched. `--lesson-check` times the model alone, with no window.

use serde_json::Value;
use std::fmt::Write as _;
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
    window: Option<u64>,
    first_text: Option<u64>,
    first_stroke: Option<u64>,
    first_model: Option<u64>,
    written: Option<u64>,
    played: Option<u64>,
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
    let head = ["window", "first text", "first stroke", "first 3D", "written", "played"];
    let _ = writeln!(out, "{:<50} {}", "request", head.map(|h| format!("{h:>13}")).concat());
    let mut all: Vec<Marks> = Vec::new();
    for _ in 0..runs {
        for goal in REQUESTS {
            let marks: Arc<Mutex<Marks>> = Arc::default();
            let began = Instant::now();
            let m = marks.clone();
            crate::lesson::watch_marks(Some(Box::new(move |name, _| {
                let at = began.elapsed().as_millis() as u64;
                let mut m = m.lock().unwrap_or_else(|p| p.into_inner());
                let slot = match name {
                    "window" => &mut m.window,
                    "firstText" => &mut m.first_text,
                    "firstStroke" => &mut m.first_stroke,
                    "firstModel" => &mut m.first_model,
                    _ => &mut m.played,
                };
                slot.get_or_insert(at);
            })));
            let m = marks.clone();
            let written = app.listen_any("lesson", move |e| {
                let v: Value = serde_json::from_str(e.payload()).unwrap_or_default();
                if v["kind"] == "turnEnd" {
                    m.lock().unwrap_or_else(|p| p.into_inner()).written.get_or_insert(began.elapsed().as_millis() as u64);
                }
            });
            let topic = flowship_core::lesson::topic(goal).unwrap_or_else(|| goal.to_string());
            let opened = crate::lesson::start(app, &topic);
            while opened.is_ok() && began.elapsed() < LIMIT {
                tokio::time::sleep(Duration::from_millis(100)).await;
                // The first three minutes of playing are not waited for: what a person waits for is the start.
                let m = *marks.lock().unwrap_or_else(|p| p.into_inner());
                if m.written.is_some() && m.first_stroke.is_some() && (m.played.is_some() || began.elapsed() > Duration::from_secs(45)) {
                    break;
                }
            }
            crate::lesson::halt(app, crate::lesson::Halt::Closed);
            app.unlisten(written);
            crate::lesson::watch_marks(None);
            let m = *marks.lock().unwrap_or_else(|p| p.into_inner());
            let show = |v: Option<u64>| format!("{:>13}", v.map_or("none".to_string(), |n| n.to_string()));
            let _ = writeln!(out, "{goal:<50} {}", [m.window, m.first_text, m.first_stroke, m.first_model, m.written, m.played].map(show).concat());
            all.push(m);
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
    let of = |f: fn(&Marks) -> Option<u64>| format!("{:>13}", median(all.iter().filter_map(f).collect()));
    let _ = writeln!(out, "{:<50} {}", "median", [of(|m| m.window), of(|m| m.first_text), of(|m| m.first_stroke), of(|m| m.first_model), of(|m| m.written), of(|m| m.played)].concat());
    out.push_str("\nRESULT DONE\n");
    out
}
