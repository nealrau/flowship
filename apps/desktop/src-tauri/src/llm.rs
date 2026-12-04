//! Flow's own on-device language model (D80): an open model sized for the Mac
//! (Qwen3, Apache-2.0), run by `flowship-llm` with llama.cpp on the GPU, in a
//! process of its own so its memory goes back to the system when it closes,
//! like Flow's voice (D73).
//!
//! It polishes dictation, edits selected text by voice, plans Agent requests
//! without a key, and shapes spoken Code tasks, with the same params and
//! results the Swift engine used for Apple's model (crates/flowship-llm).
//!
//! The model for this Mac comes from its memory: 16 GB or more gets Qwen3 4B
//! Instruct (2.5 GB, the best quality that still answers a dictation in about a
//! second); less gets Qwen3 1.7B (1.1 GB). The worker starts on first use,
//! keeps the model loaded while Flow is busy, and closes after five quiet minutes.

use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::oneshot;

/// The larger model, for Macs with 16 GB of memory or more.
pub const QWEN3_4B: &str = "qwen3-4b-instruct-2507";
/// The smaller one, for Macs with less.
pub const QWEN3_1_7B: &str = "qwen3-1.7b";
/// Below this much memory the smaller model runs instead.
const LARGE_MODEL_GB: u32 = 12;
/// Loading reads the whole file from disk the first time.
const LOAD_WAIT: Duration = Duration::from_secs(90);
/// The worker closes after this long without a request.
const IDLE: Duration = Duration::from_secs(300);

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
            if !cfg!(target_os = "macos") {
                return None;
            }
            let mut candidates: Vec<PathBuf> = std::env::var_os("FLOWSHIP_LLM_PATH").map(PathBuf::from).into_iter().collect();
            if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
                candidates.push(dir.join("flowship-llm"));
            }
            if cfg!(debug_assertions) {
                candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(concat!("flowship-llm-", env!("FLOWSHIP_TARGET_TRIPLE"))));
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

/// The downloaded model file for this Mac, when it is all there.
pub fn model_path(models_dir: &Path) -> Option<PathBuf> {
    crate::models::ready_path(models_dir, model_for_this_mac())
}

/// Flow's model can run now: the worker ships and the model is downloaded.
pub fn ready(models_dir: &Path) -> bool {
    available() && model_path(models_dir).is_some()
}

struct Worker {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
    loaded: Mutex<Option<PathBuf>>,
}

impl Worker {
    async fn start() -> Result<Arc<Worker>, String> {
        let binary = worker_binary().ok_or("This build of FlowShip has no on-device model worker.")?;
        let mut child = Command::new(binary)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("the model worker could not start: {e}"))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("the model worker could not start".into());
        };
        let worker = Arc::new(Worker {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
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
        let Some(done) = lock(&worker.pending).remove(&id) else { continue };
        let result = match (message.get("result"), message.get("error")) {
            (Some(result), _) => Ok(result.clone()),
            (None, Some(error)) => Err(format!(
                "{}: {}",
                error.get("code").and_then(Value::as_str).unwrap_or("failed"),
                error.get("message").and_then(Value::as_str).unwrap_or("the on-device model failed")
            )),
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

/// Runs one task (`llm.polish`, `llm.edit`, `llm.plan`, `llm.shapeTask`) on
/// Flow's model, starting the worker and loading the model as needed.
pub async fn request(models_dir: &Path, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
    let path = model_path(models_dir).ok_or("Flow's on-device model is not downloaded yet.")?;
    let worker = {
        let mut slot = WORKER.lock().await;
        match slot.as_ref() {
            Some(w) => w.clone(),
            None => {
                let w = Worker::start().await?;
                *slot = Some(w.clone());
                w
            }
        }
    };
    *lock(&LAST_USE) = Some(Instant::now());
    worker.load(&path).await?;
    let result = worker.call(method, params, wait).await;
    *lock(&LAST_USE) = Some(Instant::now());
    // Close after a quiet spell, unless something used it meanwhile.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(IDLE).await;
        let quiet = lock(&LAST_USE).is_some_and(|t| t.elapsed() >= IDLE);
        if quiet && let Some(w) = WORKER.lock().await.take() {
            let _ = w.call("shutdown", json!({}), Duration::from_secs(2)).await;
            w.kill();
            log::info!("llm: closed the model worker (idle)");
        }
    });
    result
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_model_follows_the_macs_memory() {
        assert_eq!(model_for(8), QWEN3_1_7B);
        assert_eq!(model_for(16), QWEN3_4B);
        assert_eq!(model_for(64), QWEN3_4B);
        assert_eq!(model_for(0), QWEN3_4B, "unknown memory gets the better model");
    }
}
