//! The Kill Switch: the emergency exit. It asks nothing. On its own thread,
//! which never waits on the window or the async runtime, it writes a small
//! continuation record (what Flow was doing) and then ends every FlowShip
//! process: the helpers (flowship-engine, flowship-llm, flowship-voice,
//! flowship-mcp) get SIGTERM, then SIGKILL after at most 150 ms, and the app
//! itself goes last with SIGKILL. Nothing of FlowShip is left on screen:
//! overlays, the cursor and the lesson window are windows of these processes, event
//! taps and the microphone end with the process that holds them, and macOS
//! gives the keyboard to the app the person was in.
//!
//! The continuation record holds the request, the goal, how far Flow got,
//! the last few lines of the task's feed, the model and provider, and when.
//! No screenshots, no audio, no keys: a line that looks like a credential is
//! left out. It is written atomically to FlowShip's folder in Application
//! Support (`continuation.json`). At the next launch the notch offers to
//! continue (a new task with the same request and that context, which reads
//! the screen fresh) or to discard it. It is deleted when used, discarded, or
//! older than 24 hours (deleted at launch).
//!
//! The same record and card serve a task that had to stop for another reason
//! (`Reason`): an app took the Mac into a controlled session, or a permission
//! was taken away (`crate::restricted`). FlowShip is still running then, so
//! the card comes up when Flow may work again (`offer`).

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The record's file name in FlowShip's data folder.
pub const FILE: &str = "continuation.json";
/// A record older than this is deleted at launch.
pub const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
/// How long the helpers get to end after SIGTERM before SIGKILL.
pub const GRACE: Duration = Duration::from_millis(150);
/// Lines of the task's feed the record keeps.
pub const FEED_LINES: usize = 8;
/// Characters kept of one line.
const LINE_CHARS: usize = 240;
/// The helper programs FlowShip starts or ships (dev builds add a target suffix).
pub const HELPERS: &[&str] = &["flowship-engine", "flowship-llm", "flowship-voice", "flowship-mcp"];

/// Why the task stopped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    #[default]
    Kill,
    /// An app held this Mac in a controlled session.
    Controlled,
    /// A permission was taken away.
    Permission,
}

/// What the record says about the task the Kill Switch ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Continuation {
    pub version: u32,
    /// Seconds since 1970 when the Kill Switch was pressed.
    pub at: u64,
    pub request: String,
    /// The goal's outcome, when the model had set one.
    pub goal: String,
    pub checks: Vec<String>,
    /// How far Flow got, in a line.
    pub progress: String,
    /// The last few lines of the task's feed.
    pub feed: Vec<String>,
    pub model: String,
    pub provider: String,
    pub reason: Reason,
    /// The app or the permission behind `reason`.
    pub about: String,
}

/// The running task, kept up to date as its events go out (`agent/task.rs` `emit`).
#[derive(Clone, Debug, Default)]
struct Snapshot {
    plan_id: String,
    request: String,
    goal: String,
    checks: Vec<String>,
    actions: usize,
    feed: VecDeque<String>,
    model: String,
    provider: String,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
/// Where the record goes; set at startup so the kill thread reads nothing else.
static PATH: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// One feed line for the record: one line, cut, and never anything that looks like a key or a password.
pub fn clean_line(text: &str) -> Option<String> {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() || flowship_core::ui_risk::holds_credential(&one) || flowship_core::ui_risk::names_a_secret(&one) {
        return None;
    }
    Some(if one.chars().count() > LINE_CHARS { format!("{}...", one.chars().take(LINE_CHARS).collect::<String>().trim_end()) } else { one })
}

/// A screen task started.
pub fn began(plan_id: &str, request: &str, model: &str, provider: &str) {
    *lock(&SNAPSHOT) = Some(Snapshot { plan_id: plan_id.into(), request: request.into(), model: model.into(), provider: provider.into(), ..Snapshot::default() });
}

/// A screen task ended by itself (done, failed, stopped): nothing to continue.
pub fn ended(plan_id: &str) {
    let mut s = lock(&SNAPSHOT);
    if s.as_ref().is_some_and(|x| x.plan_id == plan_id) {
        *s = None;
    }
}

/// One event of the running task: the goal, a line Flow said, an action that finished.
pub fn observe(event: &crate::agent::task::TaskEvent) {
    use crate::agent::task::TaskEvent;
    let mut guard = lock(&SNAPSHOT);
    let Some(s) = guard.as_mut() else { return };
    let push = |s: &mut Snapshot, line: String| {
        if let Some(line) = clean_line(&line) {
            s.feed.push_back(line);
            while s.feed.len() > FEED_LINES {
                s.feed.pop_front();
            }
        }
    };
    match event {
        TaskEvent::Goal { plan_id, outcome, done_when, .. } if *plan_id == s.plan_id => {
            s.goal = outcome.clone();
            s.checks = done_when.clone();
        }
        TaskEvent::Say { plan_id, text } if *plan_id == s.plan_id => push(s, text.clone()),
        TaskEvent::Step { plan_id, title, status, .. } if *plan_id == s.plan_id && *status != "running" => {
            if *status == "done" {
                s.actions += 1;
            }
            push(s, format!("{title} ({status})"));
        }
        _ => {}
    }
}

/// The record from what the task had done, at `at` (seconds since 1970).
fn record_of(s: &Snapshot, at: u64) -> Continuation {
    let progress = match s.actions {
        0 => "Flow had not finished an action yet.".to_string(),
        1 => "Flow had finished 1 action.".to_string(),
        n => format!("Flow had finished {n} actions."),
    };
    let request = if flowship_core::ui_risk::holds_credential(&s.request) { String::new() } else { s.request.clone() };
    Continuation {
        version: 1,
        at,
        request,
        goal: s.goal.clone(),
        checks: s.checks.clone(),
        progress,
        feed: s.feed.iter().cloned().collect(),
        model: s.model.clone(),
        provider: s.provider.clone(),
        ..Continuation::default()
    }
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Remembers where the record goes (FlowShip's data folder). Called once at startup.
pub fn install(data_dir: &Path) {
    *lock(&PATH) = Some(data_dir.join(FILE));
}

fn path() -> Option<PathBuf> {
    // Never wait for a lock another thread holds: the kill must go on.
    PATH.try_lock().ok().and_then(|p| p.clone()).or_else(|| Some(crate::paths::Paths::detect().data.join(FILE)))
}

/// Keeps the running task's record because Flow must stop it now (`Reason`), for `offer` later. Call it before the
/// task is stopped: its end forgets what it was doing. True when one was written.
pub fn keep(reason: Reason, about: &str) -> bool {
    write_record(reason, about)
}

/// Writes the record, when a task was running. True when one was written.
fn write_record(reason: Reason, about: &str) -> bool {
    // Up to 20 ms for the snapshot's lock; a task loop holds it for microseconds.
    let started = std::time::Instant::now();
    let snapshot = loop {
        match SNAPSHOT.try_lock() {
            Ok(g) => break g.clone(),
            Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner().clone(),
            Err(std::sync::TryLockError::WouldBlock) if started.elapsed() < Duration::from_millis(20) => std::thread::yield_now(),
            Err(_) => break None,
        }
    };
    let (Some(s), Some(path)) = (snapshot, path()) else { return false };
    let Ok(bytes) = serde_json::to_vec_pretty(&Continuation { reason, about: about.to_string(), ..record_of(&s, now_secs()) }) else { return false };
    crate::settings::write_atomic(&path, &bytes).is_ok()
}

/// The Kill Switch. Returns at once; a thread of its own writes the record and ends every FlowShip process.
pub fn kill_now() {
    let spawned = std::thread::Builder::new().name("kill-switch".into()).spawn(|| {
        let wrote = write_record(Reason::Kill, "");
        log::warn!("kill switch: pressed; continuation record {}", if wrote { "written" } else { "not needed" });
        end_everything();
    });
    if spawned.is_err() {
        // No thread to be had: do it here.
        write_record(Reason::Kill, "");
        end_everything();
    }
}

/// SIGTERM to every helper, SIGKILL to any left after `GRACE`, then SIGKILL to this app.
fn end_everything() {
    #[cfg(unix)]
    {
        let me = std::process::id() as i32;
        let first = helper_pids(me);
        for pid in &first {
            // SAFETY: plain signal to a process id found just now.
            unsafe { libc::kill(*pid, libc::SIGTERM) };
        }
        let until = std::time::Instant::now() + GRACE;
        while std::time::Instant::now() < until && first.iter().any(|p| alive(*p)) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Again, with any helper started meanwhile.
        for pid in first.into_iter().chain(helper_pids(me)) {
            if alive(pid) {
                // SAFETY: as above.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            }
        }
        // SAFETY: this process ends itself; nothing runs after it.
        unsafe { libc::kill(me, libc::SIGKILL) };
    }
    std::process::abort();
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

/// Whether a program's file name is one of FlowShip's helpers ("flowship-engine", or "flowship-llm-aarch64-apple-darwin" in a dev build).
pub fn is_helper(file_name: &str) -> bool {
    HELPERS.iter().any(|h| file_name == *h || file_name.strip_prefix(h).is_some_and(|rest| rest.starts_with('-') || rest.starts_with('.')))
}

/// The processes of this user that are FlowShip's helpers or this app's children, not this app itself.
#[cfg(target_os = "macos")]
fn helper_pids(me: i32) -> Vec<i32> {
    let mut pids = vec![0i32; 8192];
    // SAFETY: the buffer is as large as the size passed.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * std::mem::size_of::<i32>()) as i32) };
    if n <= 0 {
        return Vec::new();
    }
    pids.truncate(n as usize);
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    let children = children_of(me);
    pids.into_iter()
        .filter(|&pid| pid > 0 && pid != me)
        .filter(|&pid| {
            if children.contains(&pid) {
                return true;
            }
            let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
            // SAFETY: the buffer is as large as the size passed.
            let len = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
            if len <= 0 {
                return false;
            }
            let path = String::from_utf8_lossy(&buf[..len as usize]).to_string();
            let name = path.rsplit('/').next().unwrap_or_default();
            is_helper(name) && owner(pid) == Some(uid)
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn helper_pids(_me: i32) -> Vec<i32> {
    Vec::new()
}

/// This app's children and theirs.
#[cfg(target_os = "macos")]
fn children_of(root: i32) -> Vec<i32> {
    let mut out = Vec::new();
    let mut todo = vec![root];
    while let Some(parent) = todo.pop() {
        let mut kids = vec![0i32; 512];
        // SAFETY: the buffer is as large as the size passed.
        let n = unsafe { libc::proc_listchildpids(parent, kids.as_mut_ptr().cast(), (kids.len() * std::mem::size_of::<i32>()) as i32) };
        if n <= 0 {
            continue;
        }
        for &kid in kids.iter().take(n as usize) {
            if kid > 0 && !out.contains(&kid) && out.len() < 4096 {
                out.push(kid);
                todo.push(kid);
            }
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn owner(pid: i32) -> Option<u32> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: `info` is a proc_bsdinfo and its size is passed.
    let n = unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size) };
    (n == size).then_some(info.pbi_uid)
}

/* ------------------------------------------------------- at the next launch */

/// Reads the record at launch. A record older than `MAX_AGE`, from the future, or unreadable is deleted.
pub fn read_fresh(path: &Path, now: u64) -> Option<Continuation> {
    let bytes = std::fs::read(path).ok()?;
    let record = serde_json::from_slice::<Continuation>(&bytes).ok().filter(|c| c.at <= now + 60 && now.saturating_sub(c.at) < MAX_AGE.as_secs() && !c.request.trim().is_empty());
    if record.is_none() {
        let _ = std::fs::remove_file(path);
    }
    record
}

/// Deletes the record (used or discarded).
pub fn delete(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// What the new task reads with the same request: the goal, how far Flow got, and its last lines. It reads the screen fresh.
pub fn context_of(c: &Continuation) -> String {
    let stopped = match c.reason {
        Reason::Kill => "the person stopped with the Kill Switch",
        Reason::Controlled => "that stopped because another app limited this Mac",
        Reason::Permission => "that stopped because FlowShip lost a permission",
    };
    let mut out = format!("This continues a task {stopped}. Read the screen fresh before acting: do not repeat old actions blindly, and do not redo work that is already done.",);
    if !c.goal.is_empty() {
        out.push_str(&format!("\nThe goal then: {}", c.goal));
        for (i, check) in c.checks.iter().enumerate() {
            out.push_str(&format!("\n{}. {check}", i + 1));
        }
    }
    out.push_str(&format!("\n{}", c.progress));
    if !c.feed.is_empty() {
        out.push_str("\nThe last lines of the task:");
        for line in &c.feed {
            out.push_str(&format!("\n- {line}"));
        }
    }
    out
}

/// What the notch's card says.
pub fn card_line(c: &Continuation) -> String {
    let what = if c.goal.is_empty() { c.request.as_str() } else { c.goal.as_str() };
    let flow = crate::brand::assistant_name();
    match c.reason {
        Reason::Kill => format!("{flow} was stopped with the Kill Switch while: {}", what.trim()),
        Reason::Controlled => format!("{flow} stopped when {} took over this Mac, while: {}", c.about, what.trim()),
        Reason::Permission => format!("{flow} stopped when it lost {}, while: {}", c.about, what.trim()),
    }
}

/// The record waiting at this launch, for the notch.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuationCard {
    pub line: String,
    pub goal: String,
    pub request: String,
    /// Seconds since 1970.
    pub at: u64,
    /// The Kill Switch ended it; otherwise Flow had to stop.
    pub killed: bool,
}

/// Shows the card for a kept task, in FlowShip as it runs (a kept task at launch is asked for by the notch). Never starts it.
pub fn offer(app: &tauri::AppHandle) {
    use tauri::Emitter;
    let Some(card) = continuation_pending().filter(|c| !c.killed) else { return };
    log::info!("kill switch: offering to continue the task that had to stop");
    let _ = app.emit("continuation-offer", card);
}

fn data_path() -> PathBuf {
    path().unwrap_or_else(|| crate::paths::Paths::detect().data.join(FILE))
}

/// The notch asks at load whether a record waits (and the record is checked for age now).
#[tauri::command]
pub fn continuation_pending() -> Option<ContinuationCard> {
    let c = read_fresh(&data_path(), now_secs())?;
    Some(ContinuationCard { line: card_line(&c), goal: c.goal.clone(), request: c.request.clone(), at: c.at, killed: c.reason == Reason::Kill })
}

/// Discard: the record is deleted.
#[tauri::command]
pub fn continuation_discard() {
    delete(&data_path());
    log::info!("kill switch: the continuation was discarded");
}

/// Continue: a new screen task with the same request and the record as context. The record is deleted first.
#[tauri::command]
pub async fn continuation_continue(app: tauri::AppHandle) -> Result<(), String> {
    let path = data_path();
    let c = read_fresh(&path, now_secs()).ok_or_else(|| "There is nothing to continue.".to_string())?;
    delete(&path);
    log::info!("kill switch: continuing the task that was stopped");
    crate::agent::continue_task(&app, c.request.clone(), context_of(&c)).await.map(|_| ())
}

/// The Kill Switch button (notch, Agent screen, Ghost indicator). It hands off to its own thread and returns.
#[tauri::command]
pub async fn kill_switch() {
    kill_now();
}

/// At launch: a record older than 24 hours is deleted now.
pub fn at_launch(data_dir: &Path) {
    install(data_dir);
    let path = data_dir.join(FILE);
    if path.exists() && read_fresh(&path, now_secs()).is_none() {
        log::info!("kill switch: an old continuation record was deleted");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::task::TaskEvent;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-kill-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join(FILE)
    }

    #[test]
    fn the_record_holds_the_goal_progress_and_last_lines_and_no_secrets() {
        let mut s = Snapshot { plan_id: "p1".into(), request: "do my deltamath".into(), model: "claude-opus-5-5".into(), provider: "Anthropic".into(), ..Snapshot::default() };
        *lock(&SNAPSHOT) = Some(s.clone());
        observe(&TaskEvent::Goal {
            plan_id: "p1".into(),
            outcome: "Answer all 12 problems".into(),
            done_when: vec!["12 of 12 answered".into()],
            out_of_scope: vec![],
            style: vec![],
            met: vec![false],
        });
        observe(&TaskEvent::Say { plan_id: "p1".into(), text: "Problem 3: 3x + 5 = 20, so x = 5.".into() });
        observe(&TaskEvent::Say { plan_id: "p1".into(), text: "The key is sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGH".into() });
        observe(&TaskEvent::Step { plan_id: "p1".into(), id: "t1".into(), title: "Typing the answer".into(), status: "done", detail: None, action: None });
        observe(&TaskEvent::Say { plan_id: "other".into(), text: "another task".into() });
        s = lock(&SNAPSHOT).clone().unwrap();
        let c = record_of(&s, 1_000);
        assert_eq!(c.goal, "Answer all 12 problems");
        assert_eq!(c.checks, vec!["12 of 12 answered".to_string()]);
        assert_eq!(c.progress, "Flow had finished 1 action.");
        assert_eq!(c.feed, vec!["Problem 3: 3x + 5 = 20, so x = 5.".to_string(), "Typing the answer (done)".to_string()], "no key, no other task");
        assert_eq!((c.model.as_str(), c.provider.as_str(), c.at), ("claude-opus-5-5", "Anthropic", 1_000));
        let json = serde_json::to_string(&c).unwrap();
        assert!(!json.contains("sk-ant") && !json.contains("screenshot") && !json.contains("audio"));
        ended("p1");
        assert!(lock(&SNAPSHOT).is_none(), "a task that ends by itself leaves nothing to continue");
        // Only the last FEED_LINES lines are kept.
        began("p2", "r", "m", "p");
        for i in 0..20 {
            observe(&TaskEvent::Say { plan_id: "p2".into(), text: format!("line {i}") });
        }
        assert_eq!(lock(&SNAPSHOT).as_ref().unwrap().feed.len(), FEED_LINES);
        ended("p2");
    }

    #[test]
    fn the_record_is_written_atomically_and_read_once_fresh() {
        let path = tmp("fresh");
        let c = Continuation { version: 1, at: 10_000, request: "write the report".into(), goal: "The report has 5 bullets".into(), ..Continuation::default() };
        crate::settings::write_atomic(&path, &serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(read_fresh(&path, 10_100), Some(c.clone()));
        assert!(path.exists(), "reading does not use it up");
        assert!(context_of(&c).contains("Read the screen fresh") && context_of(&c).contains("The goal then: The report has 5 bullets"));
        assert!(card_line(&c).ends_with("stopped with the Kill Switch while: The report has 5 bullets"));
        delete(&path);
        assert!(!path.exists());
    }

    #[test]
    fn an_old_or_broken_record_is_deleted_at_launch() {
        let path = tmp("old");
        let c = Continuation { version: 1, at: 1_000, request: "r".into(), ..Continuation::default() };
        crate::settings::write_atomic(&path, &serde_json::to_vec(&c).unwrap()).unwrap();
        assert_eq!(read_fresh(&path, 1_000 + MAX_AGE.as_secs() + 1), None);
        assert!(!path.exists(), "older than 24 hours: deleted");
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(read_fresh(&path, 5), None);
        assert!(!path.exists(), "unreadable: deleted");
    }

    #[test]
    fn helpers_are_known_by_name_in_the_bundle_and_in_dev() {
        for name in ["flowship-engine", "flowship-llm", "flowship-voice", "flowship-mcp", "flowship-llm-aarch64-apple-darwin", "flowship-engine-x86_64-apple-darwin"] {
            assert!(is_helper(name), "{name}");
        }
        for name in ["flowship", "FlowShip", "flowship-engineer", "Safari", "flowship-desktop"] {
            assert!(!is_helper(name), "{name}");
        }
        assert!(GRACE <= Duration::from_millis(150));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_process_scan_finds_children_and_never_this_process() {
        let mut child = std::process::Command::new("/bin/sleep").arg("5").spawn().unwrap();
        let me = std::process::id() as i32;
        let found = helper_pids(me);
        assert!(found.contains(&(child.id() as i32)), "a child of the app is ended too");
        assert!(!found.contains(&me));
        let _ = child.kill();
        let _ = child.wait();
    }
}
