//! The Swift engine sidecar (`flowship-engine`, macOS): microphone capture,
//! Apple on-device speech, interface sounds, and Apple Foundation Models.
//!
//! Protocol: JSON lines over stdio. Requests `{"id","method","params"}`,
//! responses `{"id","result"}` or `{"id","error":{"code","message","data"?}}`,
//! events `{"event","data"}`. Requests run concurrently in the engine, so
//! responses can arrive out of order; each carries its request id.
//!
//! A supervisor task spawns the engine, restarts it with backoff if it exits,
//! and fails every pending request when it does. On other systems (and when the
//! binary is missing) the engine is "unavailable" and every request fails
//! fast, so callers never need platform checks. On Windows the same requests
//! are answered in process by `platform::windows::engine` (idea 9).

use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{ChildStderr, ChildStdin, Command};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

/// How long callers wait for the engine to (re)start before giving up.
const READY_WAIT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug)]
pub struct EngineEvent {
    pub name: String,
    pub data: Value,
}

#[derive(Clone, Debug, thiserror::Error)]
pub enum EngineError {
    #[error("{0}")]
    Unavailable(String),
    #[error("The speech engine did not answer in time.")]
    Timeout,
    #[error("The speech engine stopped while working. It restarts on its own.")]
    Exited,
    #[error("{message}")]
    Remote { code: String, message: String, data: Option<Value> },
}

impl EngineError {
    pub fn code(&self) -> &str {
        match self {
            EngineError::Unavailable(_) => "unavailable",
            EngineError::Timeout => "timeout",
            EngineError::Exited => "exited",
            EngineError::Remote { code, .. } => code,
        }
    }

    pub fn data(&self) -> Option<&Value> {
        match self {
            EngineError::Remote { data, .. } => data.as_ref(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Status {
    Starting,
    Running,
    Stopped,
    Unavailable(String),
}

struct Inner {
    binary: Option<PathBuf>,
    audio_dir: PathBuf,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, EngineError>>>>,
    writer: Mutex<Option<mpsc::UnboundedSender<String>>>,
    events: broadcast::Sender<EngineEvent>,
    status: watch::Sender<Status>,
    info: Mutex<Option<Value>>,
    /// The helper's process id while it runs, 0 otherwise.
    pid: std::sync::atomic::AtomicU32,
    shutdown: AtomicBool,
    shutdown_signal: watch::Sender<bool>,
}

/// A cheap, cloneable handle to the engine.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

enum RunOutcome {
    Exited(Option<i32>),
    SpawnFailed(String),
    NotBuilt(String),
    Shutdown,
}

impl Engine {
    /// Starts the supervisor. `audio_dir` is where the engine writes recordings.
    pub fn start(audio_dir: PathBuf) -> Engine {
        let binary = resolve_binary();
        let initial = match &binary {
            Some(_) => Status::Starting,
            None if cfg!(target_os = "macos") => Status::Unavailable("The FlowShip speech engine is missing from this build. Reinstall FlowShip.".into()),
            // Windows answers the helper's requests in process (`platform::windows::engine`, idea 9).
            None if cfg!(target_os = "windows") => Status::Running,
            None => Status::Unavailable("The Apple speech engine is only available on macOS.".into()),
        };
        let (events, _) = broadcast::channel(512);
        let (status, _) = watch::channel(initial);
        let (shutdown_signal, _) = watch::channel(false);
        let engine = Engine {
            inner: Arc::new(Inner {
                binary,
                audio_dir,
                next_id: AtomicU64::new(1),
                pending: Mutex::new(HashMap::new()),
                writer: Mutex::new(None),
                events,
                status,
                info: Mutex::new(None),
                pid: std::sync::atomic::AtomicU32::new(0),
                shutdown: AtomicBool::new(false),
                shutdown_signal,
            }),
        };
        if engine.inner.binary.is_some() {
            let supervisor = engine.clone();
            tauri::async_runtime::spawn(async move { supervisor.supervise().await });
        } else if cfg!(target_os = "macos") {
            log::warn!("flowship-engine was not found next to the app; dictation is unavailable");
        }
        engine
    }

    /// Sends a request and waits for its result.
    pub async fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, EngineError> {
        #[cfg(target_os = "windows")]
        if self.inner.binary.is_none() {
            return self.native(method, params, timeout).await;
        }
        let deadline = Instant::now() + timeout;
        self.wait_running(timeout.min(READY_WAIT)).await?;
        let id = self.inner.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.inner.pending).insert(id, tx);
        let line = json!({ "id": id, "method": method, "params": params }).to_string();
        let sent = lock(&self.inner.writer).as_ref().is_some_and(|w| w.send(line).is_ok());
        if !sent {
            lock(&self.inner.pending).remove(&id);
            return Err(EngineError::Exited);
        }
        let remaining = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(50));
        match tokio::time::timeout(remaining, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(EngineError::Exited),
            Err(_) => {
                lock(&self.inner.pending).remove(&id);
                log::warn!("engine request {method} timed out after {} ms", timeout.as_millis());
                Err(EngineError::Timeout)
            }
        }
    }

    /// Windows: the request answered in FlowShip's own process, with events on
    /// the same channel the helper's would use (idea 9).
    #[cfg(target_os = "windows")]
    async fn native(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, EngineError> {
        let events = self.inner.events.clone();
        let emit: crate::platform::windows::engine::Emit = Arc::new(move |name: &'static str, id: &str| {
            let _ = events.send(EngineEvent { name: name.to_string(), data: json!({ "id": id }) });
        });
        let method = method.to_string();
        let work = tauri::async_runtime::spawn_blocking(move || crate::platform::windows::engine::request(&method, &params, emit));
        match tokio::time::timeout(timeout.max(Duration::from_millis(50)), work).await {
            Ok(Ok(Ok(value))) => Ok(value),
            Ok(Ok(Err((code, message)))) => Err(EngineError::Remote { code, message, data: None }),
            Ok(Err(_)) => Err(EngineError::Exited),
            Err(_) => Err(EngineError::Timeout),
        }
    }

    /// Sends a request without waiting for the answer (sounds, prewarming).
    pub fn fire(&self, method: &'static str, params: Value, timeout: Duration) {
        let engine = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = engine.request(method, params, timeout).await {
                log::debug!("engine {method} failed: {}", e.code());
            }
        });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EngineEvent> {
        self.inner.events.subscribe()
    }

    /// True when an engine binary exists and has not reported that it is unusable.
    pub fn is_available(&self) -> bool {
        !matches!(*self.inner.status.borrow(), Status::Unavailable(_))
    }

    /// The engine's answer to `hello` (version, macOS version, Apple Intelligence state, speech locales).
    pub fn info(&self) -> Option<Value> {
        lock(&self.inner.info).clone()
    }

    /// Apple Intelligence availability as the engine reports it:
    /// "available", "notEnabled", "notReady", "unsupported", or None when unknown.
    pub fn apple_intelligence(&self) -> Option<String> {
        self.info().and_then(|i| i.get("appleIntelligence").and_then(Value::as_str).map(str::to_string))
    }

    /// Refreshes the cached Apple Intelligence state with `llm.status`.
    pub async fn refresh_llm_status(&self) -> Option<String> {
        let status = self.request("llm.status", json!({}), Duration::from_secs(3)).await.ok()?;
        let availability = status.get("availability").and_then(Value::as_str)?.to_string();
        if let Some(info) = lock(&self.inner.info).as_mut() {
            info["appleIntelligence"] = Value::String(availability.clone());
        }
        Some(availability)
    }

    pub fn llm_available(&self) -> bool {
        self.apple_intelligence().as_deref() == Some("available")
    }

    /// Asks the engine to stop and closes its input. Does not wait.
    pub fn shutdown(&self) {
        if self.inner.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        let line = json!({ "id": 0, "method": "shutdown", "params": {} }).to_string();
        if let Some(writer) = lock(&self.inner.writer).take() {
            let _ = writer.send(line);
        }
        self.inner.shutdown_signal.send_replace(true);
    }

    /// Ends the helper's process now, without asking it or the async runtime: the microphone and any sound it plays
    /// end with it. The supervisor starts it again. For the emergency stop, when the helper does not answer.
    pub fn end_now(&self) {
        let pid = self.inner.pid.load(Ordering::SeqCst);
        #[cfg(unix)]
        if pid != 0 {
            log::warn!("ending the speech engine; it starts again by itself");
            // SAFETY: a plain signal to this app's own child, which is not reaped before `pid` goes back to 0.
            unsafe { libc::kill(pid as i32, libc::SIGKILL) };
        }
        #[cfg(not(unix))]
        let _ = pid;
    }

    async fn wait_running(&self, max: Duration) -> Result<(), EngineError> {
        let mut rx = self.inner.status.subscribe();
        let wait = async {
            loop {
                let status = rx.borrow_and_update().clone();
                match status {
                    Status::Running => return Ok(()),
                    Status::Unavailable(reason) => return Err(EngineError::Unavailable(reason)),
                    Status::Starting | Status::Stopped => {}
                }
                if self.inner.shutdown.load(Ordering::SeqCst) {
                    return Err(EngineError::Exited);
                }
                if rx.changed().await.is_err() {
                    return Err(EngineError::Exited);
                }
            }
        };
        match tokio::time::timeout(max, wait).await {
            Ok(result) => result,
            Err(_) => Err(EngineError::Unavailable("The speech engine is starting. Try again in a moment.".into())),
        }
    }

    fn set_status(&self, status: Status) {
        self.inner.status.send_replace(status);
    }

    fn fail_pending(&self) {
        let pending: Vec<_> = lock(&self.inner.pending).drain().collect();
        for (_, tx) in pending {
            let _ = tx.send(Err(EngineError::Exited));
        }
    }

    async fn supervise(self) {
        let mut backoff = Duration::from_millis(500);
        loop {
            if self.inner.shutdown.load(Ordering::SeqCst) {
                break;
            }
            self.set_status(Status::Starting);
            let started = Instant::now();
            let outcome = self.run_once().await;
            *lock(&self.inner.writer) = None;
            self.fail_pending();
            let _ = self.inner.events.send(EngineEvent { name: "engine-exited".into(), data: Value::Null });
            match outcome {
                RunOutcome::Shutdown => break,
                RunOutcome::NotBuilt(message) => {
                    log::warn!("the speech engine is a build placeholder; dictation is unavailable");
                    self.set_status(Status::Unavailable(message));
                    return;
                }
                RunOutcome::SpawnFailed(e) => log::warn!("could not start the speech engine: {e}"),
                RunOutcome::Exited(code) => log::warn!("the speech engine exited (code {code:?}); restarting"),
            }
            if self.inner.shutdown.load(Ordering::SeqCst) {
                break;
            }
            self.set_status(Status::Stopped);
            if started.elapsed() > Duration::from_secs(60) {
                backoff = Duration::from_millis(500);
            }
            let mut stop = self.inner.shutdown_signal.subscribe();
            tokio::select! {
                _ = tokio::time::sleep(backoff) => {}
                _ = stop.wait_for(|s| *s) => break,
            }
            backoff = (backoff * 2).min(Duration::from_secs(30));
        }
        self.set_status(Status::Stopped);
    }

    async fn run_once(&self) -> RunOutcome {
        let Some(binary) = self.inner.binary.clone() else {
            return RunOutcome::NotBuilt("The FlowShip speech engine is missing.".into());
        };
        // No arguments: the engine speaks the protocol on stdio (docs/engine-protocol.md).
        let mut cmd = Command::from(flowship_mcp::process::command(&binary));
        cmd.env("FLOWSHIP_AUDIO_DIR", &self.inner.audio_dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return RunOutcome::SpawnFailed(e.to_string()),
        };
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill().await;
            return RunOutcome::SpawnFailed("the engine's pipes could not be opened".into());
        };

        self.inner.pid.store(child.id().unwrap_or(0), Ordering::SeqCst);
        let (wtx, wrx) = mpsc::unbounded_channel::<String>();
        *lock(&self.inner.writer) = Some(wtx);
        tauri::async_runtime::spawn(write_loop(stdin, wrx));
        tauri::async_runtime::spawn(stderr_loop(stderr));
        self.set_status(Status::Running);

        // Say hello once the reader below is running.
        let probe = self.clone();
        tauri::async_runtime::spawn(async move { probe.hello().await });

        let mut not_built: Option<String> = None;
        let mut lines = BufReader::new(stdout).lines();
        let mut stop = self.inner.shutdown_signal.subscribe();
        let mut shutting_down = false;
        loop {
            tokio::select! {
                line = lines.next_line() => match line {
                    Ok(Some(line)) => {
                        if let Some(message) = self.handle_line(&line) {
                            not_built = Some(message);
                        }
                    }
                    Ok(None) | Err(_) => break,
                },
                _ = stop.wait_for(|s| *s), if !shutting_down => {
                    // Keep reading so the shutdown reply and last events drain; the closed stdin ends the engine.
                    shutting_down = true;
                    *lock(&self.inner.writer) = None;
                }
            }
        }

        // Before the process is reaped: its id may belong to another one after.
        self.inner.pid.store(0, Ordering::SeqCst);
        let code = match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
            Ok(Ok(status)) => status.code(),
            _ => {
                let _ = child.kill().await;
                None
            }
        };
        if shutting_down || self.inner.shutdown.load(Ordering::SeqCst) {
            RunOutcome::Shutdown
        } else if let Some(message) = not_built {
            RunOutcome::NotBuilt(message)
        } else {
            RunOutcome::Exited(code)
        }
    }

    async fn hello(&self) {
        match self.request("hello", json!({}), Duration::from_secs(20)).await {
            Ok(info) => {
                log::info!(
                    "speech engine ready (version {}, protocol {})",
                    info.get("version").and_then(Value::as_str).unwrap_or("?"),
                    info.get("protocolVersion").and_then(Value::as_i64).unwrap_or(0)
                );
                *lock(&self.inner.info) = Some(info);
                let _ = self.inner.events.send(EngineEvent { name: "engine-ready".into(), data: Value::Null });
            }
            Err(e) => log::warn!("speech engine hello failed: {}", e.code()),
        }
    }

    /// Routes one line from the engine. Returns a message when the engine is a build placeholder.
    fn handle_line(&self, line: &str) -> Option<String> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            log::debug!("engine wrote a line that is not JSON ({} bytes)", line.len());
            return None;
        };
        if let Some(name) = v.get("event").and_then(Value::as_str) {
            let data = v.get("data").cloned().unwrap_or(Value::Null);
            let _ = self.inner.events.send(EngineEvent { name: name.to_string(), data });
            return None;
        }
        let outcome = match v.get("error") {
            Some(e) => Err(EngineError::Remote {
                code: e.get("code").and_then(Value::as_str).unwrap_or("error").to_string(),
                message: e.get("message").and_then(Value::as_str).unwrap_or("The speech engine reported an error.").to_string(),
                data: e.get("data").cloned(),
            }),
            None => Ok(v.get("result").cloned().unwrap_or(Value::Null)),
        };
        match v.get("id").and_then(Value::as_u64) {
            Some(id) => {
                if let Some(tx) = lock(&self.inner.pending).remove(&id) {
                    let _ = tx.send(outcome);
                }
            }
            None => {
                if let Err(EngineError::Remote { code, message, .. }) = outcome {
                    if code == "engine_not_built" {
                        return Some(message);
                    }
                    log::warn!("engine reported {code} outside a request");
                }
            }
        }
        None
    }
}

async fn write_loop(mut stdin: ChildStdin, mut rx: mpsc::UnboundedReceiver<String>) {
    while let Some(mut line) = rx.recv().await {
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            break;
        }
    }
    // Dropping stdin closes the pipe; the engine finishes its work and exits.
}

async fn stderr_loop(stderr: ChildStderr) {
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        // The engine logs states and errors, never transcripts. Keep lines short anyway.
        let short: String = line.chars().take(300).collect();
        log::debug!("engine: {short}");
    }
}

/// Finds the engine: `FLOWSHIP_ENGINE_PATH`, then next to the app executable
/// (where Tauri places `externalBin` sidecars), then the dev build output.
pub(crate) fn resolve_binary() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    if let Some(p) = std::env::var_os("FLOWSHIP_ENGINE_PATH").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.to_path_buf())) {
        let p = dir.join("flowship-engine");
        if p.is_file() {
            return Some(p);
        }
    }
    #[cfg(debug_assertions)]
    {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(concat!("flowship-engine-", env!("FLOWSHIP_TARGET_TRIPLE")));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Maps the engine's microphone status ("granted", "denied", "restricted", "notDetermined").
pub fn microphone_state(status: &str) -> crate::platform::PermissionState {
    use crate::platform::PermissionState;
    match status {
        "granted" => PermissionState::Granted,
        "restricted" => PermissionState::Restricted,
        "notDetermined" | "not-determined" => PermissionState::NotDetermined,
        _ => PermissionState::Denied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app has a Dock icon, so its bundle has no LSUIElement. The engine lives in the same bundle and
    /// talks to the window server when Flow looks at the screen; without its own LSUIElement it checks in as
    /// a second FlowShip in the Dock.
    #[test]
    fn the_engine_never_shows_in_the_dock() {
        let plist = include_str!("../../engine/Support/Info.plist");
        let at = plist.find("<key>LSUIElement</key>").expect("the engine's Info.plist sets LSUIElement");
        assert!(plist[at..].trim_start_matches("<key>LSUIElement</key>").trim_start().starts_with("<true/>"));
    }

    #[test]
    fn maps_microphone_states() {
        use crate::platform::PermissionState;
        assert_eq!(microphone_state("granted"), PermissionState::Granted);
        assert_eq!(microphone_state("notDetermined"), PermissionState::NotDetermined);
        assert_eq!(microphone_state("weird"), PermissionState::Denied);
    }

    /// Talks to the real engine when this build has one (macOS with Swift); skips otherwise.
    #[test]
    fn talks_to_the_built_engine() {
        if resolve_binary().is_none() {
            eprintln!("flowship-engine is not built here; skipping");
            return;
        }
        let dir = std::env::temp_dir().join(format!("flowship-engine-test-{}", uuid::Uuid::new_v4()));
        let engine = Engine::start(dir.clone());
        let hello = tauri::async_runtime::block_on(engine.request("hello", json!({}), Duration::from_secs(30)));
        let hello = match hello {
            Ok(v) => v,
            // A placeholder (the Swift build failed) or a system without macOS 26 frameworks
            // (CI runners): nothing to talk to. Protocol errors still fail the test.
            Err(e @ (EngineError::Unavailable(_) | EngineError::Exited | EngineError::Timeout)) => {
                eprintln!("the engine did not start here ({}); skipping", e.code());
                engine.shutdown();
                return;
            }
            Err(e) => panic!("hello failed: {e}"),
        };
        assert_eq!(hello.get("protocolVersion").and_then(Value::as_i64), Some(1));
        assert!(engine.apple_intelligence().is_some() || engine.info().is_none());

        let unknown = tauri::async_runtime::block_on(engine.request("no.such.method", json!({}), Duration::from_secs(5)));
        assert_eq!(unknown.map_err(|e| e.code().to_string()).err().as_deref(), Some("unknown_method"));

        let devices = tauri::async_runtime::block_on(engine.request("audio.devices", json!({}), Duration::from_secs(10))).unwrap();
        assert!(devices.get("devices").is_some_and(Value::is_array));

        let bad = tauri::async_runtime::block_on(engine.request("sound.play", json!({ "name": "nope" }), Duration::from_secs(5)));
        assert_eq!(bad.map_err(|e| e.code().to_string()).err().as_deref(), Some("invalid_params"));

        engine.shutdown();
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn errors_keep_codes_and_data() {
        let e = EngineError::Remote { code: "speech_error".into(), message: "x".into(), data: Some(json!({ "audioPath": "/a.wav" })) };
        assert_eq!(e.code(), "speech_error");
        assert_eq!(e.data().and_then(|d| d.get("audioPath")).and_then(Value::as_str), Some("/a.wav"));
        assert_eq!(EngineError::Timeout.code(), "timeout");
    }
}
