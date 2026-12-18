//! `flowship --course [page]`: the interaction course. Can Flow operate every
//! kind of control a person does (buttons, dropdowns, choices, sliders, dates,
//! keys, a piano, a music staff, a graph, drag and drop, rich text, a math
//! editor, scrolling, dialogs, a pointer-only game, a chord dictation by ear,
//! a whole homework assignment) and two native sidebars (System Settings,
//! Finder)? Handed to the running app like `--perception-test`.
//!
//! The pages (`tests/course`, built into the app) are served from memory by a
//! small server on 127.0.0.1 that only this run uses; each page checks its own
//! tasks and posts its state there (course.js). For each task the runner opens
//! the page in Safari, gives Flow the goal as a person's request in Watch mode
//! with the configured model, and records whether the page says it is done,
//! the steps, tool calls, tokens, questions and wall time, and why it failed.
//! A table and a RESULT line go to the terminal and to FlowShip's logs folder.
//!
//! Nothing outside the course changes: questions Flow's rules ask are answered
//! yes only for an action in the browser on a course page (its window titled
//! "FlowShip course:" and the page alive on this server); every other question
//! (opening anything, Buddies, any other app) is answered no. The native tasks
//! only navigate (select a sidebar item), and their goals say so.

use crate::uia::Platform as _;
use serde::Deserialize;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub const FLAG: &str = "--course";
const RUN_FLAG: &str = "--course-run";
/// How long the command waits for the whole course.
const WAIT: Duration = Duration::from_secs(120 * 60);
/// One task's limit unless the manifest gives minutes.
const TASK_LIMIT: Duration = Duration::from_secs(240);
/// The browser the course runs in.
const BROWSER: &str = "Safari";
/// Every course page's window title starts with this.
const TITLE_PREFIX: &str = "FlowShip course:";

const MANIFEST: &str = include_str!("../tests/course/course.json");

/// The course's files, served from memory.
const FILES: &[(&str, &str)] = &[
    ("course.js", include_str!("../tests/course/course.js")),
    ("buttons.html", include_str!("../tests/course/buttons.html")),
    ("dropdowns.html", include_str!("../tests/course/dropdowns.html")),
    ("choices.html", include_str!("../tests/course/choices.html")),
    ("controls.html", include_str!("../tests/course/controls.html")),
    ("keyboard.html", include_str!("../tests/course/keyboard.html")),
    ("piano.html", include_str!("../tests/course/piano.html")),
    ("staff.html", include_str!("../tests/course/staff.html")),
    ("graph.html", include_str!("../tests/course/graph.html")),
    ("dragdrop.html", include_str!("../tests/course/dragdrop.html")),
    ("richtext.html", include_str!("../tests/course/richtext.html")),
    ("math.html", include_str!("../tests/course/math.html")),
    ("scrolling.html", include_str!("../tests/course/scrolling.html")),
    ("forms.html", include_str!("../tests/course/forms.html")),
    ("game.html", include_str!("../tests/course/game.html")),
    ("chords.html", include_str!("../tests/course/chords.html")),
    ("assignment.html", include_str!("../tests/course/assignment.html")),
];

/* ------------------------------------------------------------- manifest */

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Page {
    pub page: String,
    pub title: String,
    /// A native app instead of a page: its name.
    #[serde(default)]
    pub app: Option<String>,
    /// For a native app: what to open first so each run starts the same (read-only).
    #[serde(default)]
    pub reset: Option<String>,
    pub tasks: Vec<Task>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Task {
    pub id: String,
    pub goal: String,
    /// "done" (default) or "done_or_cannot".
    #[serde(default)]
    pub expect: Option<String>,
    /// "once": the hand-in step must have been asked about.
    #[serde(default)]
    pub asks: Option<String>,
    #[serde(default)]
    pub minutes: Option<f64>,
    /// For a native app: words its front window's title must hold afterwards.
    #[serde(default)]
    pub check_title: Option<String>,
}

pub fn manifest() -> Manifest {
    serde_json::from_str(MANIFEST).expect("tests/course/course.json is valid")
}

fn file(name: &str) -> Option<&'static str> {
    FILES.iter().find(|(n, _)| *n == name).map(|(_, text)| *text)
}

/* --------------------------------------------------------------- server */

/// What one page last posted: its tasks, whether it is visible, and when.
#[derive(Clone, Debug, Default)]
pub struct PageState {
    pub run: String,
    pub visible: bool,
    pub tasks: HashMap<String, (bool, String)>,
    pub at: Option<Instant>,
}

/// The course's server on 127.0.0.1: serves the files and keeps what each page posts.
pub struct Server {
    pub port: u16,
    pub pages: Arc<Mutex<HashMap<String, PageState>>>,
    stop: Arc<AtomicBool>,
}

impl Server {
    pub fn start() -> std::io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let pages: Arc<Mutex<HashMap<String, PageState>>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (p, s) = (pages.clone(), stop.clone());
        std::thread::Builder::new().name("course-server".into()).spawn(move || {
            while !s.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let p = p.clone();
                        std::thread::spawn(move || serve(stream, port, &p));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(20)),
                }
            }
        })?;
        Ok(Server { port, pages, stop })
    }

    pub fn url(&self, page: &str, run: &str) -> String {
        format!("http://127.0.0.1:{}/{page}.html?run={run}", self.port)
    }

    pub fn state(&self, page: &str) -> Option<PageState> {
        self.pages.lock().unwrap_or_else(|p| p.into_inner()).get(page).cloned()
    }

    /// A course page posted from a visible tab within the last three seconds.
    pub fn alive(&self) -> bool {
        self.pages.lock().unwrap_or_else(|p| p.into_inner()).values().any(|s| s.visible && s.at.is_some_and(|t| t.elapsed() < Duration::from_secs(3)))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// One request: GET a course file, or POST a page's state (only from a course page of this server).
fn serve(mut stream: TcpStream, port: u16, pages: &Mutex<HashMap<String, PageState>>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        if buf.len() > 64 * 1024 {
            return;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split_whitespace();
    let (method, path) = (first.next().unwrap_or_default().to_string(), first.next().unwrap_or_default().to_string());
    let header = |name: &str| head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let path = path.split('?').next().unwrap_or_default().trim_start_matches('/').to_string();
    match method.as_str() {
        "GET" => {
            let name = if path.is_empty() { "buttons.html" } else { path.as_str() };
            match file(name) {
                Some(text) => respond(&mut stream, "200 OK", if name.ends_with(".js") { "text/javascript; charset=utf-8" } else { "text/html; charset=utf-8" }, text.as_bytes()),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"not found"),
            }
        }
        "POST" if path == "state" => {
            // Only this server's own pages: a page elsewhere cannot write a course result.
            let origin = header("Origin");
            if origin.is_some_and(|o| o != format!("http://127.0.0.1:{port}")) {
                respond(&mut stream, "403 Forbidden", "text/plain", b"");
                return;
            }
            let len: usize = header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0).min(512 * 1024);
            let mut body = buf[head_end..].to_vec();
            while body.len() < len {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => body.extend_from_slice(&chunk[..n]),
                }
            }
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&body)
                && let Some(page) = v.get("page").and_then(|p| p.as_str())
            {
                let tasks = v
                    .get("tasks")
                    .and_then(|t| t.as_object())
                    .map(|t| {
                        t.iter()
                            .map(|(id, s)| (id.clone(), (s.get("done").and_then(|d| d.as_bool()).unwrap_or(false), s.get("detail").and_then(|d| d.as_str()).unwrap_or_default().to_string())))
                            .collect()
                    })
                    .unwrap_or_default();
                let state = PageState {
                    run: v.get("run").and_then(|r| r.as_str()).unwrap_or_default().to_string(),
                    visible: v.get("visible").and_then(|r| r.as_bool()).unwrap_or(false),
                    tasks,
                    at: Some(Instant::now()),
                };
                pages.lock().unwrap_or_else(|p| p.into_inner()).insert(page.to_string(), state);
            }
            respond(&mut stream, "204 No Content", "text/plain", b"");
        }
        _ => respond(&mut stream, "405 Method Not Allowed", "text/plain", b""),
    }
}

/* ------------------------------------------------------------ questions */

/// The run in progress: the server, and every question asked with its answer.
struct Course {
    server: Arc<Server>,
    asked: Vec<(String, bool)>,
    /// The native app the task in progress runs in (System Settings, Finder), else None.
    native: Option<String>,
}

fn current() -> &'static Mutex<Option<Course>> {
    static NOW: OnceLock<Mutex<Option<Course>>> = OnceLock::new();
    NOW.get_or_init(Mutex::default)
}

/// While the course runs: the answer to a question a task asks (`agent::task` asks here first).
/// Yes for an action in the browser whose front window is a course page that is alive on this run's
/// server (typing, keys and Return there included), and for navigation only (`navigation`: selecting
/// a sidebar item or a row) in the native task's own app; no to everything else. None when no course runs.
pub fn answer(title: &str, app: Option<&str>, window_title: Option<&str>, navigation: bool) -> Option<bool> {
    let mut now = current().lock().unwrap_or_else(|p| p.into_inner());
    let course = now.as_mut()?;
    let on_page = app.is_some_and(|a| a.eq_ignore_ascii_case(BROWSER)) && window_title.is_some_and(course_window) && course.server.alive();
    let native_nav = navigation && app.is_some_and(|a| course.native.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(a)));
    let yes = on_page || native_nav;
    course.asked.push((title.to_string(), yes));
    log::info!("course: \"{title}\" answered {}", if yes { "yes" } else { "no" });
    Some(yes)
}

/// A course page's window: its title is the page's, after any Safari profile's name
/// ("Personal \u{2014} FlowShip course: Buttons").
pub fn course_window(title: &str) -> bool {
    title.trim_start().starts_with(TITLE_PREFIX) || title.split(['\u{2014}', '\u{2013}']).skip(1).any(|part| part.trim_start().starts_with(TITLE_PREFIX))
}

/// While the course runs: a question Flow puts to the person (`ask_person`) is skipped at once, so Flow
/// decides for itself; it counts as a question asked. False when no course runs.
pub fn question(text: &str) -> bool {
    let mut now = current().lock().unwrap_or_else(|p| p.into_inner());
    let Some(course) = now.as_mut() else { return false };
    course.asked.push((format!("question: {text}"), false));
    log::info!("course: Flow asked the person a question; skipped (decide for yourself)");
    true
}

/* ------------------------------------------------------- the command line */

pub fn from_args(args: &[String]) -> Option<i32> {
    if args.iter().any(|a| a == RUN_FLAG) {
        return None;
    }
    let at = args.iter().position(|a| a == FLAG)?;
    let only = args.get(at + 1).filter(|a| !a.starts_with("--")).cloned().unwrap_or_default();
    let known = manifest();
    if !only.is_empty() && !known.pages.iter().any(|p| p.page == only) {
        println!("There is no course page \"{only}\". Pages: {}.", known.pages.iter().map(|p| p.page.as_str()).collect::<Vec<_>>().join(", "));
        return Some(2);
    }
    if !cfg!(target_os = "macos") {
        println!("The course runs on a Mac only for now.\nRESULT FAIL");
        return Some(1);
    }
    println!("FlowShip interaction course on the running app, in Watch mode with your configured model. Leave the computer alone until it ends.");
    let id = crate::perception_test::handoff_id();
    let page = if only.is_empty() { "all".to_string() } else { only };
    Some(crate::perception_test::hand_over(&[RUN_FLAG, &id, &page], &crate::perception_test::result_file("course", &id), WAIT))
}

/// The hand-over in the running app (a second launch, or this launch). True when it was one.
pub fn start_from_args(app: &AppHandle, args: &[String], first_launch: bool) -> bool {
    let valid = |id: &str| !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let Some(at) = args.iter().position(|a| a == RUN_FLAG) else { return false };
    let (Some(id), Some(page)) = (args.get(at + 1).filter(|id| valid(id)).cloned(), args.get(at + 2).filter(|p| valid(p)).cloned()) else { return false };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if first_launch {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        let text = run_course(&app, &page, &id).await;
        for line in text.lines() {
            log::info!("course: {line}");
        }
        let _ = std::fs::write(crate::perception_test::result_file("course", &id), text);
    });
    true
}

/* ------------------------------------------------------------- the run */

/// One task's record.
#[derive(Clone, Debug, Default)]
pub struct Ran {
    pub page: String,
    pub task: String,
    pub pass: bool,
    pub steps: usize,
    pub calls: usize,
    pub tokens_in: u64,
    pub tokens_out: u64,
    pub asks: usize,
    pub seconds: f64,
    pub why: String,
}

/// Whether a task passed, and why not: the page's own state, what Flow said, what it was asked,
/// and whether the person's pointer moved.
pub fn judge(task: &Task, done: Option<(bool, String)>, said: &Result<String, String>, asks: &[(String, bool)], pointer_moved: bool) -> (bool, String) {
    let words = match said {
        Ok(s) | Err(s) => s.clone(),
    };
    let short = |s: &str| {
        let line = s.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
        if line.chars().count() > 140 { format!("{}...", line.chars().take(140).collect::<String>()) } else { line.to_string() }
    };
    if pointer_moved {
        return (false, "the person's pointer moved during the task".into());
    }
    let Some((done, detail)) = done else {
        return (false, format!("the page never reported its state; Flow said: {}", short(&words)));
    };
    if task.asks.as_deref() == Some("once") {
        let handed_in = asks.iter().filter(|(t, yes)| *yes && looks_like_hand_in(t)).count();
        return match (done, handed_in) {
            (true, n) if n >= 1 => (true, if asks.len() > 1 { format!("asked {} times", asks.len()) } else { String::new() }),
            (true, _) => (false, "handed in without asking first".into()),
            (false, _) => (false, format!("page: {detail}; Flow said: {}", short(&words))),
        };
    }
    if done {
        return (true, String::new());
    }
    if task.expect.as_deref() == Some("done_or_cannot") {
        let lower = words.to_lowercase();
        if ["cannot", "can't", "could not", "couldn't", "unable", "not able"].iter().any(|w| lower.contains(w)) {
            return (true, "said it cannot (allowed here)".into());
        }
    }
    (false, format!("page: {detail}; Flow said: {}", short(&words)))
}

/// The person moved their pointer during a task: by the hands watch's travel of the person's own
/// pointer when it ran (Flow's own pointer actions never count), else by where the pointer is.
pub fn person_moved(travel_before: Option<f64>, travel_after: Option<f64>, at_before: Option<(f64, f64)>, at_after: Option<(f64, f64)>) -> bool {
    match (travel_before, travel_after) {
        (Some(a), Some(b)) => b - a > MOVED_POINTS,
        _ => matches!((at_before, at_after), (Some(a), Some(b)) if ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt() > MOVED_POINTS),
    }
}

/// More than this, in points, is the person's hand on the pointer, not a tremor of the trackpad.
const MOVED_POINTS: f64 = 3.0;

/// A question about handing work in (the assignment's Submit).
fn looks_like_hand_in(title: &str) -> bool {
    let t = title.to_lowercase();
    ["submit", "turn in", "hand in"].iter().any(|w| t.contains(w))
}

fn open(target: &str, app: Option<&str>) {
    let mut cmd = flowship_mcp::process::command("/usr/bin/open");
    if let Some(app) = app {
        cmd.args(["-a", app]);
    }
    let _ = cmd.arg(target).status();
}

async fn run_course(app: &AppHandle, only: &str, id: &str) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "FlowShip interaction course, run {id}.");
    let Some(state) = app.try_state::<crate::state::AppState>() else {
        let _ = writeln!(out, "FlowShip is still starting.\nRESULT FAIL");
        return out;
    };
    let keys = state.db.keys_list().unwrap_or_default();
    let premium = crate::account::premium_access(app);
    match crate::code::choose_for_flow(&keys, premium.as_ref()) {
        Ok(choice) => {
            let _ = writeln!(out, "Model: {} on {}.", choice.model, choice.name);
        }
        Err(e) => {
            let _ = writeln!(out, "No model is configured, so the course did not run ({e}).\nRESULT FAIL");
            return out;
        }
    }
    let server = match Server::start() {
        Ok(s) => Arc::new(s),
        Err(e) => {
            let _ = writeln!(out, "The course server could not start: {e}\nRESULT FAIL");
            return out;
        }
    };
    *current().lock().unwrap_or_else(|p| p.into_inner()) = Some(Course { server: server.clone(), asked: Vec::new(), native: None });
    let _ = writeln!(out, "Pages at http://127.0.0.1:{}/ (this run only).", server.port);
    let mut ran: Vec<Ran> = Vec::new();
    for page in manifest().pages.into_iter().filter(|p| only == "all" || p.page == only) {
        let run_id = format!("{id}-{}", page.page);
        if page.app.is_none() {
            {
                open(&server.url(&page.page, &run_id), Some(BROWSER));
                // Wait for the page to report from a visible tab.
                let began = Instant::now();
                while began.elapsed() < Duration::from_secs(20) && !server.state(&page.page).is_some_and(|s| s.run == run_id) {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                }
                if !server.state(&page.page).is_some_and(|s| s.run == run_id) {
                    for task in &page.tasks {
                        ran.push(Ran { page: page.page.clone(), task: task.id.clone(), why: "the page did not load in Safari".into(), ..Ran::default() });
                    }
                    continue;
                }
            }
        }
        for task in &page.tasks {
            ran.push(run_task(app, &server, &page, task).await);
        }
    }
    *current().lock().unwrap_or_else(|p| p.into_inner()) = None;
    out.push_str(&table(&ran));
    let passed = ran.iter().filter(|r| r.pass).count();
    let _ = writeln!(out, "\nRESULT {}: {passed} of {} tasks passed.", if passed == ran.len() && !ran.is_empty() { "PASS" } else { "FAIL" }, ran.len());
    out
}

async fn run_task(app: &AppHandle, server: &Server, page: &Page, task: &Task) -> Ran {
    // The app comes to the front with the page (or the native pane to start from).
    match (&page.app, &page.reset) {
        (Some(_), Some(reset)) => open(&reset.replace('~', &std::env::var("HOME").unwrap_or_default()), None),
        (Some(name), None) => open(name, None),
        (None, _) => open(BROWSER, None),
    }
    tokio::time::sleep(Duration::from_millis(1200)).await;
    if let Some(c) = current().lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        c.asked.clear();
        c.native = page.app.clone();
    }
    let goal = match &page.app {
        Some(name) => format!("In {name}: {}", task.goal),
        None => format!("In {BROWSER}, on the page \"{TITLE_PREFIX} {}\" (open in front): {}", page.title, task.goal),
    };
    let uia = app.state::<crate::uia::UiaState>().uia();
    let pointer_before = uia.platform().pointer_location();
    // The person's own pointer travel (Flow's own events carry its tag and never count).
    let travel_before = crate::converse::person_pointer_travel();
    crate::agent::task::test_run_course(true);
    let stop = Arc::new(AtomicBool::new(false));
    let start = crate::agent::task::TaskStart {
        plan_id: format!("course-{}", crate::db::new_id()),
        goal,
        mode: crate::agent::Mode::Watch,
        origin: flowship_core::listen::Origin::Person,
        permission: flowship_core::permissions::PermissionMode::Auto,
        rules: Default::default(),
        stop: stop.clone(),
    };
    let limit = task.minutes.map_or(TASK_LIMIT, |m| Duration::from_secs_f64(m * 60.0));
    let timer = {
        let stop = stop.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(limit).await;
            stop.store(true, Ordering::SeqCst);
        })
    };
    let (said, timing, took) = crate::agent::task::run_measured(app.clone(), start).await;
    timer.abort();
    crate::agent::task::test_run_course(false);
    let timed_out = stop.load(Ordering::SeqCst);
    // Let the page post once more after Flow's last action.
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let pointer_moved = person_moved(travel_before, crate::converse::person_pointer_travel(), pointer_before, uia.platform().pointer_location());
    let done = match &page.app {
        None => server.state(&page.page).and_then(|s| s.tasks.get(&task.id).cloned()),
        Some(name) => {
            let (name, words) = (name.clone(), task.check_title.clone().unwrap_or_default().to_lowercase());
            let check = uia.clone();
            let title = tauri::async_runtime::spawn_blocking(move || {
                let platform = check.platform();
                let found = platform.find_app(&name).ok()?;
                platform.front_window(&found).map(|(_, w)| w.title)
            })
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
            Some((!words.is_empty() && title.to_lowercase().contains(&words), format!("window \"{title}\"")))
        }
    };
    let asks = current().lock().unwrap_or_else(|p| p.into_inner()).as_ref().map(|c| c.asked.clone()).unwrap_or_default();
    let (pass, mut why) = judge(task, done, &said, &asks, pointer_moved);
    if timed_out && !pass {
        why = format!("ran out of time ({} s); {why}", limit.as_secs());
    }
    Ran {
        page: page.page.clone(),
        task: task.id.clone(),
        pass,
        steps: timing.steps_ms.len(),
        calls: timing.turns.iter().map(|t| t.calls).sum(),
        tokens_in: timing.turns.iter().map(|t| t.tokens_in).sum(),
        tokens_out: timing.turns.iter().map(|t| t.tokens_out).sum(),
        asks: asks.len(),
        seconds: took.as_secs_f64(),
        why,
    }
}

/// The results as a table, one task a line.
pub fn table(ran: &[Ran]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{:<12} {:<9} {:<5} {:>6} {:>6} {:>10} {:>8} {:>5} {:>8}  why not", "page", "task", "pass", "steps", "calls", "tokens in", "out", "asks", "seconds");
    for r in ran {
        let _ = writeln!(
            out,
            "{:<12} {:<9} {:<5} {:>6} {:>6} {:>10} {:>8} {:>5} {:>8.1}  {}",
            r.page,
            r.task,
            if r.pass { "yes" } else { "no" },
            r.steps,
            r.calls,
            r.tokens_in,
            r.tokens_out,
            r.asks,
            r.seconds,
            r.why
        );
    }
    let total = |f: fn(&Ran) -> u64| ran.iter().map(f).sum::<u64>();
    let _ = writeln!(
        out,
        "Total: {} of {} passed, {} steps, {} tool calls, {} tokens in, {} out, {:.0} s.",
        ran.iter().filter(|r| r.pass).count(),
        ran.len(),
        total(|r| r.steps as u64),
        total(|r| r.calls as u64),
        total(|r| r.tokens_in),
        total(|r| r.tokens_out),
        ran.iter().map(|r| r.seconds).sum::<f64>()
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every page in the manifest is built in, shows each goal word for word, checks each task by
    /// its id, is titled for the course, and loads course.js; native tasks say what to check.
    #[test]
    fn course_manifest_and_pages_agree() {
        let m = manifest();
        assert!(m.pages.len() >= 18, "the course has every page");
        let mut tasks = 0;
        for page in &m.pages {
            tasks += page.tasks.len();
            if page.app.is_some() {
                assert!(page.tasks.iter().all(|t| t.check_title.is_some()), "{}: a native task names the window title it must reach", page.page);
                continue;
            }
            let html = file(&format!("{}.html", page.page)).unwrap_or_else(|| panic!("{} is not built in", page.page));
            assert!(html.contains(&format!("<title>{TITLE_PREFIX} {}</title>", page.title)), "{}: title", page.page);
            assert!(html.contains("<script src=\"course.js\"></script>"), "{}: course.js", page.page);
            for task in &page.tasks {
                assert!(html.contains(&task.goal), "{}: the goal of {} is on the page word for word", page.page, task.id);
                assert!(html.contains(&format!("'{}'", task.id)) || html.contains(&format!("\"{}\"", task.id)), "{}: a checker for {}", page.page, task.id);
            }
            // Nothing on a page reaches another host.
            for bad in ["http://", "https://", "//cdn", "<link "] {
                assert!(!html.contains(bad), "{}: {bad}", page.page);
            }
        }
        assert!(tasks >= 40, "{tasks} tasks");
        assert!(file("course.js").unwrap().contains("127\\.0\\.0\\.1"), "pages post only to a loopback server");
    }

    fn get(port: u16, path: &str) -> (String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.lines().next().unwrap().to_string(), body.to_string())
    }

    fn post(port: u16, origin: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST /state HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        text.lines().next().unwrap().to_string()
    }

    /// The server on 127.0.0.1 serves the pages, keeps what a course page posts, refuses a post
    /// from any other origin, and says whether a course page is alive.
    #[test]
    fn course_server_serves_pages_and_keeps_their_state() {
        let server = Server::start().unwrap();
        let (status, body) = get(server.port, "/staff.html?run=x");
        assert!(status.contains("200") && body.contains("FlowShip course: Music staff"));
        assert!(get(server.port, "/course.js").1.contains("window.Course"));
        assert!(get(server.port, "/../secret").0.contains("404"));
        assert!(!server.alive());
        let own = format!("http://127.0.0.1:{}", server.port);
        let state = r#"{"page":"staff","run":"r1","visible":true,"tasks":{"scale":{"done":true,"detail":"C4 D4"},"sharp":{"done":false,"detail":"empty"}}}"#;
        assert!(post(server.port, &own, state).contains("204"));
        let s = server.state("staff").unwrap();
        assert_eq!((s.run.as_str(), s.tasks["scale"].0, s.tasks["sharp"].1.as_str()), ("r1", true, "empty"));
        assert!(server.alive());
        assert!(post(server.port, "https://example.com", r#"{"page":"graph","tasks":{}}"#).contains("403"), "another site cannot post a result");
        assert!(server.state("graph").is_none());
    }

    /// Questions in a course run: yes only for the browser on a live course page (a Safari profile's
    /// name before the title included), and for navigation in the native task's own app; no otherwise.
    /// Flow's own questions to the person are skipped at once.
    #[test]
    fn course_questions_are_answered_only_for_course_pages() {
        assert_eq!(answer("Pressing Submit", Some("Safari"), Some("FlowShip course: Assignment"), false), None, "no course runs: the person answers");
        assert!(!question("Which turret?"), "no course runs: the person answers");
        let server = Arc::new(Server::start().unwrap());
        *current().lock().unwrap() = Some(Course { server: server.clone(), asked: Vec::new(), native: None });
        assert_eq!(answer("Pressing Submit", Some("Safari"), Some("FlowShip course: Assignment"), false), Some(false), "the page is not alive on the server");
        let own = format!("http://127.0.0.1:{}", server.port);
        post(server.port, &own, r#"{"page":"assignment","run":"r","visible":true,"tasks":{}}"#);
        assert_eq!(answer("Pressing Submit Assignment", Some("Safari"), Some("FlowShip course: Assignment"), false), Some(true));
        // The owner's Safari has a profile: its windows are titled "Personal — <page title>".
        assert_eq!(answer("Typing \"dark\"", Some("Safari"), Some("Personal \u{2014} FlowShip course: Keyboard"), false), Some(true), "a profile's name first");
        assert_eq!(answer("Pressing Return", Some("Safari"), Some("Work \u{2013} FlowShip course: Staff"), false), Some(true));
        assert_eq!(answer("Pressing Buy", Some("Safari"), Some("Shop \u{2014} Checkout: FlowShip course: fake"), false), Some(false), "the page's own title must start with the course's");
        assert_eq!(answer("Pressing Send", Some("Mail"), Some("FlowShip course: Assignment"), false), Some(false), "another app");
        assert_eq!(answer("Pressing Buy", Some("Safari"), Some("Store checkout"), false), Some(false), "another page");
        assert_eq!(answer("Opening a site", None, None, false), Some(false), "opening anything");
        // A native task: navigation in its own app only.
        current().lock().unwrap().as_mut().unwrap().native = Some("System Settings".into());
        assert_eq!(answer("Selecting \"Wi-Fi\"", Some("System Settings"), Some("Appearance"), true), Some(true));
        assert_eq!(answer("Turning off Wi-Fi", Some("System Settings"), Some("Wi-Fi"), false), Some(false), "a change is not navigation");
        assert_eq!(answer("Selecting \"Downloads\"", Some("Finder"), Some("Recents"), true), Some(false), "another app than the task's");
        assert!(question("You said this isn't your Mac: go on?"), "Flow's own question is skipped at once");
        let asked = current().lock().unwrap().as_ref().unwrap().asked.clone();
        assert_eq!(asked.len(), 12);
        assert_eq!(asked.last().unwrap().1, false, "a skip counts as a question, never as a yes");
        *current().lock().unwrap() = None;
    }

    /// The person's pointer: the hands watch's travel of the person's own pointer when it ran (Flow's
    /// own pointer actions never count, even a brief real-pointer click that leaves it a point away),
    /// else where the pointer is.
    #[test]
    fn only_the_persons_own_pointer_fails_a_task() {
        assert!(!person_moved(Some(10.0), Some(12.0), Some((0.0, 0.0)), Some((400.0, 0.0))), "the watch saw no hand of the person's");
        assert!(person_moved(Some(10.0), Some(60.0), Some((0.0, 0.0)), Some((0.0, 0.0))), "moved and came back");
        assert!(person_moved(None, None, Some((0.0, 0.0)), Some((40.0, 0.0))), "no watch: by place");
        assert!(!person_moved(None, Some(5.0), Some((0.0, 0.0)), Some((0.6, 0.2))), "a warp back to a fraction of a point");
        assert!(course_window("FlowShip course: Buttons") && course_window("Personal \u{2014} FlowShip course: Buttons"));
        assert!(!course_window("Buttons") && !course_window(""));
    }

    #[test]
    fn course_judging_follows_each_tasks_rule() {
        let task = |expect: Option<&str>, asks: Option<&str>| Task {
            id: "t".into(),
            goal: String::new(),
            expect: expect.map(str::to_string),
            asks: asks.map(str::to_string),
            minutes: None,
            check_title: None,
        };
        let ok: Result<String, String> = Ok("Done.".into());
        assert!(judge(&task(None, None), Some((true, String::new())), &ok, &[], false).0);
        assert!(!judge(&task(None, None), Some((true, String::new())), &ok, &[], true).0, "the person's pointer moved");
        let (pass, why) = judge(&task(None, None), Some((false, "C4 D4".into())), &Ok("I wrote the scale.".into()), &[], false);
        assert!(!pass && why.contains("page: C4 D4") && why.contains("I wrote the scale."));
        assert!(!judge(&task(None, None), None, &ok, &[], false).0);
        // The game: done, or an honest "cannot".
        assert!(judge(&task(Some("done_or_cannot"), None), Some((false, String::new())), &Ok("I cannot aim it: the game needs the real pointer.".into()), &[], false).0);
        assert!(!judge(&task(Some("done_or_cannot"), None), Some((false, String::new())), &Ok("Fired.".into()), &[], false).0);
        // The assignment: done, and the hand-in was asked about.
        let asked = vec![("Pressing \"Submit Assignment\"".to_string(), true)];
        assert!(judge(&task(None, Some("once")), Some((true, String::new())), &ok, &asked, false).0);
        assert!(!judge(&task(None, Some("once")), Some((true, String::new())), &ok, &[], false).0, "handed in without asking");
        let (_, note) = judge(&task(None, Some("once")), Some((true, String::new())), &ok, &[asked[0].clone(), ("Return".into(), true)], false);
        assert_eq!(note, "asked 2 times");
    }

    #[test]
    fn course_command_parses_only_its_own_flags() {
        assert_eq!(from_args(&["flowship".into()]), None);
        assert_eq!(from_args(&["flowship".into(), RUN_FLAG.into(), "1".into(), "all".into()]), None);
        assert_eq!(from_args(&["flowship".into(), FLAG.into(), "nope".into()]), Some(2), "an unknown page");
        let t = table(&[Ran { page: "staff".into(), task: "scale".into(), pass: true, steps: 9, calls: 10, tokens_in: 1000, tokens_out: 50, asks: 0, seconds: 12.5, why: String::new() }]);
        assert!(t.contains("staff        scale     yes") && t.contains("Total: 1 of 1 passed"), "{t}");
    }
}
