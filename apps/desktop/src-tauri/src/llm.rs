//! Flow's own on-device language model (D80): an open model sized for the Mac
//! (Qwen3, Apache-2.0), run by `flowship-llm` with llama.cpp on the GPU, in a
//! process of its own so its memory goes back to the system when it closes,
//! like Flow's voice (D73).
//!
//! It polishes dictation, edits selected text by voice, plans Agent requests
//! without a key, and shapes spoken Code tasks, with the same params and
//! results the Swift engine used for Apple's model (crates/flowship-llm).
//!
//! The model for this Mac comes from its memory: 12 GB or more gets Qwen3 4B
//! Instruct (2.5 GB, the best quality that still answers a dictation in about a
//! second); less gets Qwen3 1.7B (1.1 GB). The device setup (`crate::device`,
//! ideas 10 and 11) can choose the smaller one on a bigger Mac for the battery
//! preference, and sets how large a context the worker keeps and how long it
//! stays open (`tune`); the defaults are the ones D80 and D86 measured. The
//! worker starts on first use, keeps the model loaded while Flow is busy, and
//! closes after five quiet minutes (balanced).

use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;

/// The larger model, for Macs with 12 GB of memory or more (D80).
pub const QWEN3_4B: &str = "qwen3-4b-instruct-2507";
/// The smaller one, for Macs with less.
pub const QWEN3_1_7B: &str = "qwen3-1.7b";
/// Below this much memory the smaller model runs instead.
const LARGE_MODEL_GB: u32 = 12;
/// Loading reads the whole file from disk the first time.
const LOAD_WAIT: Duration = Duration::from_secs(90);
/// Flow's model can run on this system at all. Not on Windows yet (idea 9):
/// the worker is built there without llama.cpp and answers every request with
/// an error (crates/flowship-llm/Cargo.toml). It is in the Windows bundle
/// (tauri.windows.conf.json) but FlowShip never starts it there: with this
/// false, `worker_binary` finds none and `available` is false.
pub const RUNS_HERE: bool = cfg!(target_os = "macos");
/// The worker closes after this long without a request (balanced, D80).
const IDLE: Duration = Duration::from_secs(300);
/// The kept context's first and largest size in tokens (D86).
const CONTEXT: (u32, u32) = (2_048, 4_096);

/// What the device setup chose for the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tuning {
    /// None: the model for this Mac's memory.
    pub model: Option<&'static str>,
    /// The kept context's first and largest size in tokens.
    pub context: (u32, u32),
    /// How many tokens a request may take before the worker handles it alone: it lets go of the kept
    /// context, runs the request, and takes the kept context back. A longer request is never refused,
    /// up to the worker's own limit of 16,384 tokens.
    pub request_max: u32,
    /// The kept context is let go while a request with a context of its own runs.
    pub release_kept: bool,
    pub idle: Duration,
}

impl Tuning {
    /// What the worker did before the device setup, which is what it keeps doing until the user chooses (D80, D86).
    pub const DEFAULT: Tuning = Tuning { model: None, context: CONTEXT, request_max: 16_384, release_kept: false, idle: IDLE };

    /// What a device profile asks of the worker.
    pub fn of(profile: &flowship_core::device::Profile) -> Tuning {
        Tuning {
            model: Some(known_model(profile.language.id())),
            context: (profile.context_start, profile.context_max),
            request_max: profile.request_max,
            release_kept: profile.release_kept,
            idle: profile.language_idle,
        }
    }

    /// What a running worker was started with: the things only a start can set.
    fn start_settings(&self) -> StartSettings {
        (self.context.0, self.context.1, self.request_max, self.release_kept)
    }
}

/// The kept context's two sizes, the request limit and the release switch, as the worker was started with them.
type StartSettings = (u32, u32, u32, bool);

static TUNING: Mutex<Tuning> = Mutex::new(Tuning::DEFAULT);

fn tuning() -> Tuning {
    *lock(&TUNING)
}

/// The id as one of this module's two constants (the default when it is neither).
pub fn known_model(id: &str) -> &'static str {
    if id == QWEN3_4B {
        QWEN3_4B
    } else if id == QWEN3_1_7B {
        QWEN3_1_7B
    } else {
        model_for_this_mac()
    }
}

/// The worker's own words when it refused a request as too long, which already say why and what to do
/// ("That selection is too long ... Select less text and try again."). None for any other failure.
pub fn too_long_message(error: &str) -> Option<&str> {
    error.strip_prefix("too_long: ").map(str::trim).filter(|m| !m.is_empty())
}

/// The model ran out of room before it finished its answer (`cut_off` from the worker); the part it wrote is not sent.
pub fn cut_off(error: &str) -> bool {
    error.starts_with("cut_off:")
}

/// The request did not finish in the time it was given (`Worker::call`).
pub fn timed_out(error: &str) -> bool {
    error.contains("did not answer")
}

/// Sets the model, the kept context, the request limit and the idle time for the worker. A worker
/// that is running with other start settings closes once its requests are done (never in the middle
/// of one), so the next request starts it with these; the model and the idle time apply at once.
pub fn tune(next: Tuning) {
    let stale = {
        let mut current = lock(&TUNING);
        let stale = current.start_settings() != next.start_settings();
        *current = next;
        stale
    };
    if stale {
        tauri::async_runtime::spawn(retire_stale_worker());
    }
}

/// Closes the running worker if it was started with other settings than the current ones, as soon as
/// no request is using it (waits up to a minute).
async fn retire_stale_worker() {
    for _ in 0..300 {
        {
            let mut slot = WORKER.lock().await;
            // A request takes its worker while holding this lock, so none can start between the check and the close.
            if BUSY.load(Ordering::SeqCst) == 0 {
                let stale = lock(&STARTED_WITH).is_some_and(|started| started != tuning().start_settings());
                if stale && let Some(w) = slot.take() {
                    let _ = w.call("shutdown", json!({}), Duration::from_secs(2)).await;
                    w.kill();
                    log::info!("llm: closed the model worker (its settings changed)");
                }
                return;
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Requests using the worker now.
static BUSY: AtomicUsize = AtomicUsize::new(0);

struct Busy;

impl Busy {
    fn new() -> Busy {
        BUSY.fetch_add(1, Ordering::SeqCst);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The model Flow uses now: the device setup's choice, else the one for this Mac's memory.
pub fn active_model() -> &'static str {
    tuning().model.unwrap_or_else(model_for_this_mac)
}

/// The model Flow uses on this Mac.
pub fn model_for(memory_gb: u32) -> &'static str {
    if memory_gb == 0 || memory_gb >= LARGE_MODEL_GB { QWEN3_4B } else { QWEN3_1_7B }
}

/// The model for this Mac, by its memory.
pub fn model_for_this_mac() -> &'static str {
    model_for(crate::commands::memory_gb())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The worker executable: `FLOWSHIP_LLM_PATH`, then next to the app (where
/// Tauri puts `externalBin` sidecars), then the dev build output. A build's
/// placeholder script does not count.
fn worker_binary() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            // macOS only: on Windows the worker is built without llama.cpp
            // (crates/flowship-llm/Cargo.toml) and answers every request with an
            // error, so it does not count as available there (idea 9, not yet).
            if !RUNS_HERE {
                return None;
            }
            let mut candidates: Vec<PathBuf> = std::env::var_os("FLOWSHIP_LLM_PATH").map(PathBuf::from).into_iter().collect();
            if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
                candidates.push(dir.join(format!("flowship-llm{}", std::env::consts::EXE_SUFFIX)));
            }
            if cfg!(debug_assertions) {
                candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(format!(concat!("flowship-llm-", env!("FLOWSHIP_TARGET_TRIPLE"), "{}"), std::env::consts::EXE_SUFFIX)));
            }
            candidates.into_iter().find(|p| is_worker(p))
        })
        .as_deref()
}

fn is_worker(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 2];
    std::fs::File::open(path).is_ok_and(|mut f| path.is_file() && f.read_exact(&mut head).is_ok() && &head != b"#!")
}

/// This build ships the worker.
pub fn available() -> bool {
    worker_binary().is_some()
}

/// The downloaded model Flow runs now, with its file: the chosen one when it is all there; when it is
/// not (it is still downloading), a smaller one meanwhile, and a larger one only where D80 allows the
/// large model at all (`large_ok`: 12 GB or more). Never a larger model on a Mac below that line.
pub fn resolve(models_dir: &Path, chosen: &str, large_ok: bool) -> Option<(&'static str, PathBuf)> {
    let chosen = known_model(chosen);
    let other = if chosen == QWEN3_4B { QWEN3_1_7B } else { QWEN3_4B };
    let other_allowed = other == QWEN3_1_7B || large_ok;
    crate::models::ready_path(models_dir, chosen).map(|p| (chosen, p)).or_else(|| if other_allowed { crate::models::ready_path(models_dir, other).map(|p| (other, p)) } else { None })
}

/// The downloaded model file Flow uses now (`resolve`).
pub fn model_path(models_dir: &Path) -> Option<PathBuf> {
    resolve(models_dir, active_model(), model_for_this_mac() == QWEN3_4B).map(|(_, path)| path)
}

/// Flow's model can run now: the worker ships and the model is downloaded.
pub fn ready(models_dir: &Path) -> bool {
    available() && model_path(models_dir).is_some()
}

struct Worker {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    /// Requests that want to know when their answer begins (`stream`).
    begun: Mutex<HashMap<u64, oneshot::Sender<()>>>,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
    loaded: Mutex<Option<PathBuf>>,
}

impl Worker {
    async fn start() -> Result<Arc<Worker>, String> {
        let binary = worker_binary().ok_or("This build of FlowShip has no on-device model worker.")?;
        let tuned = tuning();
        // No console window on Windows (`flowship_mcp::process`): the worker is a console program.
        let child = Command::from(flowship_mcp::process::command(binary))
            .env("FLOWSHIP_LLM_CACHE_TOKENS", format!("{},{}", tuned.context.0, tuned.context.1))
            .env("FLOWSHIP_LLM_REQUEST_TOKENS", tuned.request_max.to_string())
            .env("FLOWSHIP_LLM_RELEASE_KEPT", if tuned.release_kept { "1" } else { "0" })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("the model worker could not start: {e}"))?;
        *lock(&STARTED_WITH) = Some(tuned.start_settings());
        Worker::adopt(child)
    }

    /// A worker around a running child process: its pipes are taken, and its answers are read as they come.
    fn adopt(mut child: Child) -> Result<Arc<Worker>, String> {
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("the model worker could not start".into());
        };
        let worker = Arc::new(Worker {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            begun: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            child: Mutex::new(Some(child)),
            loaded: Mutex::new(None),
        });
        tauri::async_runtime::spawn(read_replies(worker.clone(), stdout));
        Ok(worker)
    }

    async fn call(&self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        let line = json!({ "id": id, "method": method, "params": params }).to_string() + "\n";
        {
            let mut stdin = self.stdin.lock().await;
            if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                lock(&self.pending).remove(&id);
                return Err("the model worker stopped".into());
            }
        }
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("the model worker stopped".into()),
            Err(_) => Err(format!("the on-device model did not answer {method} in time")),
        }
    }

    /// `call` for an answer that has to begin soon: when nothing is written
    /// `first` after it was asked, it is given up on (`timed_out`), and the
    /// worker stops by itself at `wait`.
    async fn call_soon(&self, method: &str, mut params: Value, first: Duration, wait: Duration) -> Result<Value, String> {
        params["stream"] = json!(true);
        params["timeoutMs"] = json!(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX));
        // The id `call` takes next would be a guess with two requests at once, so the request is sent here.
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        let (began_tx, began) = oneshot::channel();
        lock(&self.pending).insert(id, tx);
        lock(&self.begun).insert(id, began_tx);
        let line = json!({ "id": id, "method": method, "params": params }).to_string() + "\n";
        let sent = {
            let mut stdin = self.stdin.lock().await;
            stdin.write_all(line.as_bytes()).await.is_ok() && stdin.flush().await.is_ok()
        };
        let late = || format!("the on-device model did not answer {method} in time");
        let result = if !sent {
            Err("the model worker stopped".to_string())
        } else {
            let answer = async { rx.await.unwrap_or_else(|_| Err("the model worker stopped".into())) };
            tokio::pin!(answer);
            tokio::select! {
                result = &mut answer => result,
                begun = tokio::time::timeout(first, began) => match begun {
                    // Writing (or its answer is already there, which dropped the sender).
                    Ok(_) => tokio::time::timeout(wait, answer).await.unwrap_or_else(|_| Err(late())),
                    Err(_) => Err(late()),
                },
            }
        };
        lock(&self.pending).remove(&id);
        lock(&self.begun).remove(&id);
        result
    }

    /// Loads `path` unless it is loaded already.
    async fn load(&self, path: &Path) -> Result<(), String> {
        if lock(&self.loaded).as_deref() == Some(path) {
            return Ok(());
        }
        let started = Instant::now();
        self.call("load", json!({ "path": path }), LOAD_WAIT).await?;
        *lock(&self.loaded) = Some(path.to_path_buf());
        log::info!("llm: loaded {} in {} ms", path.file_name().and_then(|n| n.to_str()).unwrap_or("the model"), started.elapsed().as_millis());
        Ok(())
    }

    fn kill(&self) {
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.start_kill();
        }
    }
}

async fn read_replies(worker: Arc<Worker>, stdout: tokio::process::ChildStdout) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = message.get("id").and_then(Value::as_u64) else { continue };
        if message.get("piece").is_some() {
            // A piece of an answer still being written: the first one says it began.
            if let Some(begun) = lock(&worker.begun).remove(&id) {
                let _ = begun.send(());
            }
            continue;
        }
        let Some(done) = lock(&worker.pending).remove(&id) else { continue };
        let result = match (message.get("result"), message.get("error")) {
            (Some(result), _) => Ok(result.clone()),
            (None, Some(error)) => {
                Err(format!("{}: {}", error.get("code").and_then(Value::as_str).unwrap_or("failed"), error.get("message").and_then(Value::as_str).unwrap_or("the on-device model failed")))
            }
            (None, None) => Err("the model worker sent an empty answer".into()),
        };
        let _ = done.send(result);
    }
    for (_, done) in lock(&worker.pending).drain() {
        let _ = done.send(Err("the model worker stopped".into()));
    }
    let mut slot = WORKER.lock().await;
    if slot.as_ref().is_some_and(|w| Arc::ptr_eq(w, &worker)) {
        slot.take();
    }
}

static WORKER: tokio::sync::Mutex<Option<Arc<Worker>>> = tokio::sync::Mutex::const_new(None);
static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);
/// The kept context size the running worker was started with.
static STARTED_WITH: Mutex<Option<StartSettings>> = Mutex::new(None);

/// Runs one task (`llm.polish`, `llm.edit`, `llm.plan`, `llm.shapeTask`) on
/// Flow's model, starting the worker and loading the model as needed.
pub async fn request(models_dir: &Path, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
    let path = model_path(models_dir).ok_or("Flow's on-device model is not downloaded yet.")?;
    // Counted while the worker is taken under its lock, so a change of settings waits for this request to end.
    let (worker, _busy) = {
        let mut slot = WORKER.lock().await;
        let worker = match slot.as_ref() {
            Some(w) => w.clone(),
            None => {
                let w = Worker::start().await?;
                *slot = Some(w.clone());
                w
            }
        };
        (worker, Busy::new())
    };
    *lock(&LAST_USE) = Some(Instant::now());
    worker.load(&path).await?;
    let result = worker.call(method, params, wait).await;
    *lock(&LAST_USE) = Some(Instant::now());
    // Close after a quiet spell, unless something used it meanwhile.
    let idle = tuning().idle;
    tauri::async_runtime::spawn(close_when_idle(idle));
    result
}

/// Flow's model is loaded, or is within `limit`. Obvious mode asks before it
/// takes a request to write something: without the model, with memory tight,
/// or with a load that takes longer, the request goes to the full agent
/// instead of waiting. The load then carries on, so the next request finds it.
pub async fn ready_within(models_dir: &Path, limit: Duration) -> Result<(), &'static str> {
    let path = if available() { model_path(models_dir) } else { None };
    let Some(path) = path else { return Err("the model is not here") };
    let loaded = || async { WORKER.lock().await.as_ref().is_some_and(|w| lock(&w.loaded).as_deref() == Some(path.as_path())) };
    let is_loaded = loaded().await;
    may_write(is_loaded, crate::ready::pressure())?;
    if is_loaded {
        return Ok(());
    }
    let dir = models_dir.to_path_buf();
    let load = tauri::async_runtime::spawn(async move { warm(&dir).await });
    let _ = tokio::time::timeout(limit, load).await;
    if loaded().await { Ok(()) } else { Err("the model is still loading") }
}

/// Whether the memory pressure leaves room: a loaded model works until it is
/// critical, and nothing is loaded while it is raised.
fn may_write(loaded: bool, pressure: crate::ready::Pressure) -> Result<(), &'static str> {
    use crate::ready::Pressure;
    match (pressure, loaded) {
        (Pressure::Critical, _) | (Pressure::Warn, false) => Err("memory is tight"),
        _ => Ok(()),
    }
}

/// `request` for a short answer that has to begin within `first` (`Worker::call_soon`).
pub async fn request_soon(models_dir: &Path, method: &str, params: Value, first: Duration, wait: Duration) -> Result<Value, String> {
    let path = model_path(models_dir).ok_or("Flow's on-device model is not downloaded yet.")?;
    let (worker, _busy) = {
        let slot = WORKER.lock().await;
        (slot.as_ref().cloned().ok_or("the model worker stopped")?, Busy::new())
    };
    if lock(&worker.loaded).as_deref() != Some(path.as_path()) {
        return Err("the model worker stopped".into());
    }
    *lock(&LAST_USE) = Some(Instant::now());
    let result = worker.call_soon(method, params, first, wait).await;
    *lock(&LAST_USE) = Some(Instant::now());
    tauri::async_runtime::spawn(close_when_idle(tuning().idle));
    result
}

/// After a quiet spell the worker stays while the Mac has room and closes when memory is tight
/// (`crate::ready::keep_warm`), unless something used it meanwhile.
async fn close_when_idle(idle: Duration) {
    loop {
        tokio::time::sleep(idle).await;
        let quiet = lock(&LAST_USE).is_some_and(|t| t.elapsed() >= idle);
        if !quiet || WORKER.lock().await.is_none() {
            return;
        }
        if let Err(why) = crate::ready::keep_warm("model worker") {
            if let Some(w) = WORKER.lock().await.take() {
                let _ = w.call("shutdown", json!({}), Duration::from_secs(2)).await;
                w.kill();
                log::info!("llm: closed the model worker ({why})");
            }
            return;
        }
    }
}

/// Loads the model ahead of the first dictation, so the first polish is not slow.
pub async fn warm(models_dir: &Path) {
    if !ready(models_dir) {
        return;
    }
    let Some(path) = model_path(models_dir) else { return };
    let worker = {
        let mut slot = WORKER.lock().await;
        match slot.as_ref() {
            Some(w) => w.clone(),
            None => match Worker::start().await {
                Ok(w) => {
                    *slot = Some(w.clone());
                    w
                }
                Err(e) => {
                    log::warn!("llm: {e}");
                    return;
                }
            },
        }
    };
    *lock(&LAST_USE) = Some(Instant::now());
    if let Err(e) = worker.load(&path).await {
        log::warn!("llm: {e}");
    }
    tauri::async_runtime::spawn(close_when_idle(tuning().idle));
}

/// A stand-in for the model worker, for tests of what the app does with an answer, without a model file: a shell
/// that answers each request with `reply`, the line the real worker would send (`{"id":1,"result":..}` or
/// `{"id":1,"error":..}`). Runs one call through the same reading of replies as the real worker.
#[cfg(all(test, unix))]
pub(crate) fn stand_in_call(reply: &Value, method: &str, params: Value) -> Result<Value, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let file = std::env::temp_dir().join(format!("flowship-llm-stand-in-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&file, format!("{reply}\n")).map_err(|e| e.to_string())?;
    let script = format!("while IFS= read -r line; do cat '{}'; done", file.display());
    let result = tauri::async_runtime::block_on(async {
        let child = Command::new("/bin/sh").arg("-c").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().map_err(|e| e.to_string())?;
        let worker = Worker::adopt(child)?;
        let result = worker.call(method, params, Duration::from_secs(5)).await;
        worker.kill();
        result
    });
    let _ = std::fs::remove_file(&file);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_start_settings_is_told_from_one_that_applies_at_once() {
        let base = Tuning::DEFAULT;
        // The idle time and the model apply without a restart; the kept context, the request limit and the release switch need one.
        assert_eq!(Tuning { idle: Duration::from_secs(60), model: Some(QWEN3_1_7B), ..base }.start_settings(), base.start_settings());
        assert_ne!(Tuning { context: (1_536, 3_072), ..base }.start_settings(), base.start_settings());
        assert_ne!(Tuning { request_max: 4_096, ..base }.start_settings(), base.start_settings());
        assert_ne!(Tuning { release_kept: true, ..base }.start_settings(), base.start_settings());
    }

    /// The worker's globals (the slot, the count of requests, the settings it was started with) are shared by
    /// the tests that use them, which therefore run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    /// Puts the worker's globals back as they were, even when a test fails.
    struct Reset;

    impl Drop for Reset {
        fn drop(&mut self) {
            *lock(&TUNING) = Tuning::DEFAULT;
            *lock(&STARTED_WITH) = None;
            if let Some(w) = tauri::async_runtime::block_on(WORKER.lock()).take() {
                w.kill();
            }
        }
    }

    #[test]
    fn low_power_a_request_in_progress_is_counted_so_a_restart_waits_for_it() {
        let _one = lock(&SERIAL);
        let before = BUSY.load(Ordering::SeqCst);
        let busy = Busy::new();
        assert_eq!(BUSY.load(Ordering::SeqCst), before + 1);
        drop(busy);
        assert_eq!(BUSY.load(Ordering::SeqCst), before);
    }

    /// A worker that is a shell script: it answers every line with `{"id":1,"result":{}}` (the first call's id, which is the
    /// only call these tests make) and writes the file `mark` when it is asked to shut down.
    #[cfg(unix)]
    fn fake_worker(mark: &Path) -> Arc<Worker> {
        let script = format!("while IFS= read -r line; do case \"$line\" in *shutdown*) : > '{}' ;; esac; printf '{{\"id\":1,\"result\":{{}}}}\\n'; done", mark.display());
        let child = Command::new("/bin/sh").arg("-c").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().expect("a shell starts");
        Worker::adopt(child).expect("its pipes are there")
    }

    #[cfg(unix)]
    fn mark_file(label: &str) -> PathBuf {
        let mark = std::env::temp_dir().join(format!("flowship-llm-test-{}-{label}", std::process::id()));
        let _ = std::fs::remove_file(&mark);
        mark
    }

    #[cfg(unix)]
    #[test]
    fn low_power_a_request_running_when_the_choice_changes_finishes_and_the_worker_restarts_only_after_it() {
        let _one = lock(&SERIAL);
        let _reset = Reset;
        let mark = mark_file("changed");
        tauri::async_runtime::block_on(async {
            let started_with = Tuning::DEFAULT;
            *lock(&TUNING) = started_with;
            *WORKER.lock().await = Some(fake_worker(&mark));
            *lock(&STARTED_WITH) = Some(started_with.start_settings());

            // A request is using the worker, and the person chooses another setting: a smaller kept context, requests handled alone.
            let request = Busy::new();
            tune(Tuning { context: (1_536, 3_072), request_max: 4_096, release_kept: true, ..started_with });
            // Several checks of the waiting loop (200 ms each) pass: the worker is neither closed nor asked to shut down.
            tokio::time::sleep(Duration::from_millis(900)).await;
            assert!(WORKER.lock().await.is_some(), "the worker stays open while a request is running");
            assert!(!mark.exists(), "and is not asked to shut down in the middle of the request");

            // The request ends: only now the worker is closed, so the next request starts it with the new settings.
            drop(request);
            let closed = tokio::time::timeout(Duration::from_secs(5), async {
                while WORKER.lock().await.is_some() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            })
            .await;
            assert!(closed.is_ok(), "the worker is closed once the request is done");
            assert!(mark.exists(), "after being asked to shut down");
        });
        let _ = std::fs::remove_file(&mark);
    }

    #[cfg(unix)]
    #[test]
    fn low_power_a_change_that_applies_at_once_does_not_restart_the_worker() {
        let _one = lock(&SERIAL);
        let _reset = Reset;
        let mark = mark_file("same");
        tauri::async_runtime::block_on(async {
            let started_with = Tuning::DEFAULT;
            *lock(&TUNING) = started_with;
            *WORKER.lock().await = Some(fake_worker(&mark));
            *lock(&STARTED_WITH) = Some(started_with.start_settings());
            // The idle time and the model apply without a restart.
            tune(Tuning { idle: Duration::from_secs(60), model: Some(QWEN3_1_7B), ..started_with });
            tokio::time::sleep(Duration::from_millis(700)).await;
            assert!(WORKER.lock().await.is_some(), "the worker keeps running");
            assert!(!mark.exists());
            assert_eq!(tuning().idle, Duration::from_secs(60), "and the new idle time applies");
        });
        let _ = std::fs::remove_file(&mark);
    }

    #[test]
    fn low_power_a_request_too_long_is_told_from_one_that_ran_out_of_time() {
        assert_eq!(
            too_long_message("too_long: That selection is too long for Flow's on-device model. Select less text and try again."),
            Some("That selection is too long for Flow's on-device model. Select less text and try again.")
        );
        assert_eq!(too_long_message("too_long: "), None);
        assert_eq!(too_long_message("model_failed: Making a context failed: out of memory"), None);
        assert_eq!(too_long_message("the model worker stopped"), None);
        assert!(timed_out("the on-device model did not answer llm.edit in time"));
        assert!(!timed_out("too_long: That selection is too long"));
        // An answer that ran out of room is its own case: not too long to start, not out of time.
        let cut = "cut_off: The answer ran out of room before it was finished.";
        assert!(cut_off(cut) && too_long_message(cut).is_none() && !timed_out(cut));
        assert!(!cut_off("too_long: That selection is too long") && !cut_off("the model worker stopped"));
    }

    #[test]
    fn writing_never_loads_the_model_while_memory_is_tight() {
        use crate::ready::Pressure;
        assert!(may_write(false, Pressure::Normal).is_ok() && may_write(true, Pressure::Warn).is_ok() && may_write(false, Pressure::Unknown).is_ok());
        assert!(may_write(false, Pressure::Warn).is_err() && may_write(true, Pressure::Critical).is_err());
        // No model here: at once, without starting anything.
        let empty = std::env::temp_dir().join("flowship-no-models-here");
        let started = Instant::now();
        assert!(tauri::async_runtime::block_on(ready_within(&empty, Duration::from_secs(5))).is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    /// The answer begins in time and is the result; one that does not begin is given up on.
    #[cfg(unix)]
    #[test]
    fn an_answer_that_does_not_begin_in_time_is_given_up_on() {
        let worker = |script: &str| {
            let child = Command::new("/bin/sh").arg("-c").arg(script).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true).spawn().expect("a shell starts");
            Worker::adopt(child).expect("its pipes are there")
        };
        tauri::async_runtime::block_on(async {
            let writes = worker(r#"read -r line; printf '{"id":1,"piece":"Hi"}\n'; sleep 0.3; printf '{"id":1,"result":{"text":"Hi there!"}}\n'; sleep 5"#);
            let answer = writes.call_soon("llm.write", json!({}), Duration::from_millis(200), Duration::from_secs(4)).await;
            assert_eq!(answer.expect("the answer")["text"], "Hi there!", "it began in time, so it may take longer");
            let silent = worker("read -r line; sleep 5");
            let why = silent.call_soon("llm.write", json!({}), Duration::from_millis(100), Duration::from_secs(4)).await.unwrap_err();
            assert!(timed_out(&why), "{why}");
            writes.kill();
            silent.kill();
        });
    }

    #[test]
    fn the_model_follows_the_macs_memory() {
        assert_eq!(model_for(8), QWEN3_1_7B);
        assert_eq!(model_for(11), QWEN3_1_7B);
        assert_eq!(model_for(12), QWEN3_4B, "D80 draws the line at 12 GB");
        assert_eq!(model_for(16), QWEN3_4B);
        assert_eq!(model_for(64), QWEN3_4B);
        assert_eq!(model_for(0), QWEN3_4B, "unknown memory gets the better model");
    }
}
