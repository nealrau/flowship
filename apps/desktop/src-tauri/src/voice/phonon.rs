//! Phonon 31M English voices (decision D70), made by the `flowship-voice`
//! worker process (crates/flowship-voice, D73) so their memory goes back to
//! the system when Flow goes quiet. In FlowShip's own process, dropping the
//! model gave none of it back (docs/benchmarks.md).
//!
//! - FlowShip starts the worker the first time a Phonon voice speaks and
//!   closes it `IDLE` after the last reply. Starting it again, model included,
//!   takes a fraction of a second.
//! - Each reply's audio streams from the worker to the Swift helper as it is
//!   made (`voice.begin`, then `voice.chunk`), which plays it through
//!   AVAudioEngine; a time-pitch unit applies the pace without changing the
//!   pitch.
//! - The worker is asked for the voice's tuning (`delivery`): the model's
//!   temperature, and pitch, melody, loudness and volume shaped in the audio.
//!   A pitch change makes the audio shorter or longer, and the player's rate
//!   makes up for it.
//! - The helper cannot time words in raw audio, so the caption highlight
//!   follows an estimate: how far playback is through the audio made so far,
//!   spread over the words by length, with a little extra for pauses.
//! - A stop (Esc, Stop, barge-in, a newer reply) ends forwarding at once and
//!   tells the worker to stop making audio.

use super::delivery::Delivery;
use super::{SpeakRequest, VOICE_MODEL_ID};
use crate::engine::Engine;
use crate::state::AppState;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, oneshot};

/// How fast these voices talk at pace 1, in characters of text per second of
/// audio (measured on the five voices; docs/benchmarks.md). Only used for the
/// caption until the whole reply has been made.
const CHARS_PER_SECOND: f64 = 15.0;
/// How often the caption highlight moves.
const TICK: Duration = Duration::from_millis(50);
/// Audio already waiting is sent together, up to half a second at 24 kHz.
const MAX_BATCH_SAMPLES: usize = 12_000;
const HELPER_WAIT: Duration = Duration::from_secs(5);
/// Starting the worker and loading the model takes well under a second.
const LOAD_WAIT: Duration = Duration::from_secs(20);
/// How long the worker stays after the last reply, in milliseconds.
const IDLE_MS: u64 = 90_000;

static LOAD_FAILED: AtomicBool = AtomicBool::new(false);
/// Moves on with every new reply and every stop; forwarding for an older
/// number ends at its next piece of audio.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The running worker. A tokio mutex, because starting one waits for the model.
static WORKER: tokio::sync::Mutex<Option<Arc<Worker>>> = tokio::sync::Mutex::const_new(None);
/// Replies being made now, and when the last one ended, for the idle close.
static BUSY: AtomicUsize = AtomicUsize::new(0);
static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);
/// `IDLE_MS`, shortened by tests.
static IDLE: AtomicU64 = AtomicU64::new(IDLE_MS);
/// The worker's request id for the reply being made (0 for none), so a stop
/// reaches that reply and never the one after it.
static MAKING: AtomicU64 = AtomicU64::new(0);

/// How long the worker stays after the last reply (the device setup sets it, idea 10).
pub fn set_idle(idle: Duration) {
    IDLE.store(u64::try_from(idle.as_millis()).unwrap_or(IDLE_MS).max(1_000), Ordering::SeqCst);
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// True after the worker failed to start or load the model; the Mac voice
/// speaks instead until the model is downloaded again or FlowShip restarts.
pub fn load_failed() -> bool {
    LOAD_FAILED.load(Ordering::SeqCst)
}

fn is_current(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == generation
}

/// Stops the reply being made, if any.
pub fn cancel() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let making = MAKING.swap(0, Ordering::SeqCst);
    if making != 0
        && let Ok(slot) = WORKER.try_lock()
        && let Some(worker) = slot.clone()
    {
        tauri::async_runtime::spawn(async move { worker.stop(making).await });
    }
}

/// The model's files were downloaded again or removed: the worker goes (it
/// loaded the old files) and a failed start is forgotten.
pub fn forget() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    LOAD_FAILED.store(false, Ordering::SeqCst);
    tauri::async_runtime::spawn(close("the voice files changed", false));
}

/// FlowShip is quitting: the worker goes at once.
pub fn shutdown() {
    if let Ok(mut slot) = WORKER.try_lock()
        && let Some(worker) = slot.take()
    {
        worker.kill();
    }
}

/// The worker executable: `FLOWSHIP_VOICE_PATH`, then next to the app (where
/// Tauri places `externalBin` sidecars), then the dev build output. The
/// placeholder a build without the worker leaves (a shell script) does not count.
fn worker_binary() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            if !cfg!(any(target_os = "macos", target_os = "windows")) {
                // Its audio plays through the Swift helper on macOS and through
                // `platform::windows::playback` on Windows (idea 9).
                return None;
            }
            let mut candidates: Vec<PathBuf> = std::env::var_os("FLOWSHIP_VOICE_PATH").map(PathBuf::from).into_iter().collect();
            if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
                candidates.push(dir.join(format!("flowship-voice{}", std::env::consts::EXE_SUFFIX)));
            }
            if cfg!(debug_assertions) {
                candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries").join(format!(concat!("flowship-voice-", env!("FLOWSHIP_TARGET_TRIPLE"), "{}"), std::env::consts::EXE_SUFFIX)));
            }
            candidates.into_iter().find(|p| is_worker(p))
        })
        .as_deref()
}

/// A real executable, not the build's placeholder script.
fn is_worker(path: &Path) -> bool {
    let mut head = [0u8; 2];
    match std::fs::File::open(path) {
        Ok(mut file) => {
            use std::io::Read;
            path.is_file() && file.read_exact(&mut head).is_ok() && &head != b"#!"
        }
        Err(_) => false,
    }
}

/// True when this build ships the worker.
pub fn available() -> bool {
    worker_binary().is_some()
}

/// The model's folder when every file is downloaded.
pub fn model_dir(models_dir: &Path) -> Option<PathBuf> {
    crate::models::ready_path(models_dir, VOICE_MODEL_ID)?.parent().map(Path::to_path_buf)
}

/// A piece of a reply's audio from the worker: base64 16-bit PCM and its length.
struct Piece {
    pcm: String,
    samples: usize,
}

impl Piece {
    /// More audio can join this message while it is short and its bytes fill
    /// whole base64 groups, so the joined text still decodes as one stream.
    fn can_take_more(&self) -> bool {
        self.samples < MAX_BATCH_SAMPLES && (self.samples * 2).is_multiple_of(3)
    }
}

struct Pending {
    audio: Option<mpsc::UnboundedSender<Piece>>,
    done: oneshot::Sender<Result<Value, String>>,
}

/// The `flowship-voice` process, talked to in JSON lines.
struct Worker {
    stdin: tokio::sync::Mutex<ChildStdin>,
    pending: Mutex<HashMap<u64, Pending>>,
    next_id: AtomicU64,
    child: Mutex<Option<Child>>,
    pid: Option<u32>,
    sample_rate: OnceLock<f64>,
}

impl Worker {
    /// Starts the worker and loads the model from `dir`.
    async fn start(dir: &Path) -> Result<Arc<Worker>, String> {
        let binary = worker_binary().ok_or("This build of FlowShip has no voice worker.")?;
        let started = Instant::now();
        // No console window on Windows (`flowship_mcp::process`): the worker is a console program.
        let mut child = Command::from(flowship_mcp::process::command(binary))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("the voice worker could not start: {e}"))?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (child.stdin.take(), child.stdout.take(), child.stderr.take()) else {
            return Err("the voice worker could not start".into());
        };
        let worker = Arc::new(Worker {
            stdin: tokio::sync::Mutex::new(stdin),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            pid: child.id(),
            child: Mutex::new(Some(child)),
            sample_rate: OnceLock::new(),
        });
        tauri::async_runtime::spawn(read_replies(worker.clone(), stdout));
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log::debug!("voice worker: {}", line.chars().take(300).collect::<String>());
            }
        });
        let loaded = worker.call("load", json!({ "dir": dir }), LOAD_WAIT).await;
        let sample_rate = loaded.as_ref().ok().and_then(|v| v.get("sampleRate")).and_then(Value::as_f64);
        let Some(sample_rate) = sample_rate.filter(|r| *r > 0.0) else {
            worker.kill();
            return Err(loaded.err().unwrap_or_else(|| "the voice worker did not report its sample rate".into()));
        };
        let _ = worker.sample_rate.set(sample_rate);
        log::info!("voice: the voice worker (pid {}) is ready after {} ms", worker.pid.unwrap_or(0), started.elapsed().as_millis());
        Ok(worker)
    }

    fn sample_rate(&self) -> f64 {
        self.sample_rate.get().copied().unwrap_or(24_000.0)
    }

    /// Sends a request; the receiver gets its result. `audio` receives the
    /// pieces a `speak` request makes.
    async fn send(&self, method: &str, params: Value, audio: Option<mpsc::UnboundedSender<Piece>>) -> Result<oneshot::Receiver<Result<Value, String>>, String> {
        self.send_as(self.next_id.fetch_add(1, Ordering::Relaxed), method, params, audio).await
    }

    async fn send_as(&self, id: u64, method: &str, params: Value, audio: Option<mpsc::UnboundedSender<Piece>>) -> Result<oneshot::Receiver<Result<Value, String>>, String> {
        let (done, rx) = oneshot::channel();
        lock(&self.pending).insert(id, Pending { audio, done });
        let line = json!({ "id": id, "method": method, "params": params }).to_string() + "\n";
        let mut stdin = self.stdin.lock().await;
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            lock(&self.pending).remove(&id);
            return Err("the voice worker stopped".into());
        }
        Ok(rx)
    }

    async fn call(&self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let rx = self.send(method, params, None).await?;
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err("the voice worker stopped".into()),
            Err(_) => Err(format!("the voice worker did not answer {method} in time")),
        }
    }

    /// Tells the worker to stop making reply `id`, if it still is.
    async fn stop(&self, id: u64) {
        let _ = self.send("stop", json!({ "id": id }), None).await;
    }

    fn kill(&self) {
        if let Some(mut child) = lock(&self.child).take() {
            let _ = child.start_kill();
        }
    }
}

/// Routes the worker's lines: audio to the reply it belongs to, results to
/// their requests. When the worker exits, everything waiting fails and the
/// next reply starts a new one.
async fn read_replies(worker: Arc<Worker>, stdout: tokio::process::ChildStdout) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            log::debug!("voice worker wrote a line that is not JSON ({} bytes)", line.len());
            continue;
        };
        if message.get("event").and_then(Value::as_str) == Some("audio") {
            let data = &message["data"];
            let (Some(id), Some(pcm), Some(samples)) = (data["id"].as_u64(), data["pcm"].as_str(), data["samples"].as_u64()) else { continue };
            if let Some(audio) = lock(&worker.pending).get(&id).and_then(|p| p.audio.as_ref()) {
                let _ = audio.send(Piece { pcm: pcm.to_string(), samples: samples as usize });
            }
            continue;
        }
        let Some(id) = message.get("id").and_then(Value::as_u64) else { continue };
        let Some(pending) = lock(&worker.pending).remove(&id) else { continue };
        let result = match (message.get("result"), message.get("error")) {
            (Some(result), _) => Ok(result.clone()),
            (None, Some(error)) => Err(error.get("message").and_then(Value::as_str).unwrap_or("the voice worker failed").to_string()),
            (None, None) => Err("the voice worker sent an empty answer".into()),
        };
        let _ = pending.done.send(result);
    }
    // The worker is gone: fail what waits for it and forget it.
    for (_, pending) in lock(&worker.pending).drain() {
        let _ = pending.done.send(Err("the voice worker stopped".into()));
    }
    let mut slot = WORKER.lock().await;
    if slot.as_ref().is_some_and(|w| Arc::ptr_eq(w, &worker)) {
        slot.take();
    }
}

/// Starts the worker with the voices loaded ahead of the first reply (launch, `crate::ready`); it then closes
/// by the same idle rule as after a reply.
pub async fn warm(dir: &Path) -> Result<(), String> {
    let _in_use = InUse::new();
    running(dir).await.map(|_| ())
}

/// The running worker, started (with the model loaded) if there is none.
async fn running(dir: &Path) -> Result<Arc<Worker>, String> {
    let mut slot = WORKER.lock().await;
    if let Some(worker) = slot.as_ref() {
        return Ok(worker.clone());
    }
    let worker = Worker::start(dir).await?;
    *slot = Some(worker.clone());
    Ok(worker)
}

/// Lets the worker go: it is asked to quit, and killed if it does not. With
/// `only_if_idle`, a reply that started meanwhile keeps it. (A reply counts as
/// busy before it asks for the worker, and asking takes the same lock.)
async fn close(reason: &'static str, only_if_idle: bool) {
    let worker = {
        let mut slot = WORKER.lock().await;
        if only_if_idle && BUSY.load(Ordering::SeqCst) > 0 {
            return;
        }
        let Some(worker) = slot.take() else { return };
        worker
    };
    let quit = worker.call("shutdown", json!({}), Duration::from_secs(2)).await;
    let child = lock(&worker.child).take();
    if let Some(mut child) = child {
        let exited = quit.is_ok() && tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_ok();
        if !exited {
            let _ = child.start_kill();
            let _ = child.wait().await;
        }
    }
    log::info!("voice: closed the voice worker ({reason})");
}

/// Held while a reply is being made. When the last one ends, the worker is
/// closed `IDLE` later unless another reply comes first.
struct InUse;

impl InUse {
    fn new() -> InUse {
        BUSY.fetch_add(1, Ordering::SeqCst);
        InUse
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        *lock(&LAST_USE) = Some(Instant::now());
        BUSY.fetch_sub(1, Ordering::SeqCst);
        let idle = Duration::from_millis(IDLE.load(Ordering::SeqCst));
        tauri::async_runtime::spawn(async move {
            // Kept warm while the Mac has room; let go when memory is tight (`crate::ready::keep_warm`).
            loop {
                tokio::time::sleep(idle).await;
                let quiet = BUSY.load(Ordering::SeqCst) == 0 && lock(&LAST_USE).is_some_and(|t| t.elapsed() >= idle);
                if !quiet || WORKER.lock().await.is_none() {
                    return;
                }
                match crate::ready::keep_warm("voice worker") {
                    Ok(()) => continue,
                    Err(why) => {
                        close(why, true).await;
                        return;
                    }
                }
            }
        });
    }
}

/// The words of a reply as UTF-16 ranges, each with a share of the speaking
/// time: its length, plus a little for the pause after commas and sentences.
pub struct Words {
    spans: Vec<[usize; 2]>,
    /// Running total of the shares, at the end of each word.
    ends: Vec<f64>,
}

impl Words {
    pub fn new(text: &str) -> Words {
        let mut words = Words { spans: Vec::new(), ends: Vec::new() };
        let mut unit = 0;
        let mut start: Option<usize> = None;
        let mut chars = 0;
        let mut last = ' ';
        for c in text.chars() {
            if c.is_whitespace() {
                if let Some(s) = start.take() {
                    words.push([s, unit], chars, last);
                }
            } else {
                if start.is_none() {
                    start = Some(unit);
                    chars = 0;
                }
                chars += 1;
                last = c;
            }
            unit += c.len_utf16();
        }
        if let Some(s) = start {
            words.push([s, unit], chars, last);
        }
        words
    }

    fn push(&mut self, span: [usize; 2], chars: usize, last: char) {
        let pause = match last {
            '.' | '!' | '?' => 4.0,
            ',' | ';' | ':' => 2.0,
            _ => 0.0,
        };
        let total = self.ends.last().copied().unwrap_or(0.0);
        self.spans.push(span);
        self.ends.push(total + chars as f64 + 1.0 + pause);
    }

    /// The word being said `fraction` of the way through the reply.
    pub fn at(&self, fraction: f64) -> Option<[usize; 2]> {
        let total = *self.ends.last()?;
        let target = fraction.clamp(0.0, 1.0) * total;
        let i = self.ends.partition_point(|end| *end <= target).min(self.spans.len() - 1);
        Some(self.spans[i])
    }
}

/// How far through the reply playback is (0 to 1). `played` and `made` are
/// seconds of audio; until the last piece is made, the length is estimated
/// from the text, and playback can never be past what was made.
pub fn spoken_fraction(played: f64, made: f64, finished: bool, estimate: f64) -> f64 {
    let position = played.min(made);
    let total = if finished { made } else { made.max(estimate) };
    if total <= 0.0 { 0.0 } else { (position / total).clamp(0.0, 1.0) }
}

#[derive(Default)]
struct Progress {
    /// When the first audio went to the player.
    started: Option<Instant>,
    /// Seconds of audio sent so far.
    made: f64,
    finished: bool,
}

/// What a reply needs from the rest of the app while it plays.
pub struct Hooks {
    /// True while this reply is still the one being spoken.
    pub speaking: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Moves the caption highlight.
    pub range: Arc<dyn Fn([usize; 2]) + Send + Sync>,
}

/// Says one reply. Returns an error only when nothing was played, so the
/// caller can say it with the Mac voice instead; a stop is not an error.
pub async fn speak(app: &AppHandle, request: &SpeakRequest) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
    let dir = model_dir(&state.paths.models()).ok_or("The voices are not downloaded.")?;
    let (speaking_app, range_app) = (app.clone(), app.clone());
    let (speaking_token, range_token) = (request.token.clone(), request.token.clone());
    let hooks = Hooks { speaking: Arc::new(move || super::is_speaking(&speaking_app, &speaking_token)), range: Arc::new(move |range| super::set_range(&range_app, &range_token, range)) };
    stream_reply(&state.engine, dir, request, hooks).await
}

/// Starts the worker if needed, then has it make the reply and streams the
/// audio to the helper as it comes.
pub async fn stream_reply(engine: &Engine, dir: PathBuf, request: &SpeakRequest, hooks: Hooks) -> Result<(), String> {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let _in_use = InUse::new();
    let worker = running(&dir).await.inspect_err(|e| {
        log::warn!("voice: {e}");
        LOAD_FAILED.store(true, Ordering::SeqCst);
    })?;
    if !is_current(generation) {
        return Ok(());
    }
    let sample_rate = worker.sample_rate();
    let delivery = Delivery::of(&request.tuning);
    let begin = json!({ "id": request.token, "sampleRate": sample_rate, "rate": delivery.rate });
    engine.request("voice.begin", begin, HELPER_WAIT).await.map_err(|e| format!("audio output could not start: {e}"))?;

    let (tx, mut rx) = mpsc::unbounded_channel::<Piece>();
    let voice = request.voice_id.strip_prefix("phonon-").unwrap_or(&request.voice_id);
    let speak_id = worker.next_id.fetch_add(1, Ordering::Relaxed);
    MAKING.store(speak_id, Ordering::SeqCst);
    let made = worker.send_as(speak_id, "speak", delivery.speak_params(&request.text, voice, super::center_hz(&request.voice_id)), Some(tx)).await?;
    if !is_current(generation) {
        // A stop came between asking and sending.
        worker.stop(speak_id).await;
        return Ok(());
    }

    let progress = Arc::new(Mutex::new(Progress::default()));
    follow_words(request, delivery.rate, progress.clone(), hooks);
    let mut sent = false;
    let mut stopped = false;
    while let Some(mut batch) = rx.recv().await {
        while batch.can_take_more() {
            match rx.try_recv() {
                Ok(more) => {
                    batch.pcm.push_str(&more.pcm);
                    batch.samples += more.samples;
                }
                Err(_) => break,
            }
        }
        if !is_current(generation) {
            stopped = true;
            break;
        }
        let chunk = json!({ "id": request.token, "pcm": batch.pcm, "final": false });
        if let Err(e) = engine.request("voice.chunk", chunk, HELPER_WAIT).await {
            // "voice_stopped": Esc, Stop, or a newer reply got there first.
            if e.code() != "voice_stopped" {
                log::info!("voice: the helper did not take the audio ({})", e.code());
            }
            stopped = true;
            break;
        }
        sent = true;
        let mut p = lock(&progress);
        p.made += batch.samples as f64 / sample_rate;
        p.started.get_or_insert_with(Instant::now);
    }
    if stopped || !is_current(generation) {
        // A stop already told the worker; a refusal from the helper has not.
        if is_current(generation) {
            worker.stop(speak_id).await;
        }
        return Ok(());
    }
    let made = match made.await {
        Ok(result) => result,
        Err(_) => Err("the voice worker stopped".to_string()),
    };
    let _ = MAKING.compare_exchange(speak_id, 0, Ordering::SeqCst, Ordering::SeqCst);
    if let Err(e) = &made {
        if !sent {
            return Err(e.clone());
        }
        log::warn!("voice: {e}");
    }
    lock(&progress).finished = true;
    // The helper reports voiceDone once the last of it has played.
    engine.request("voice.chunk", json!({ "id": request.token, "final": true }), HELPER_WAIT).await.map_err(|e| format!("audio output stopped: {e}"))?;
    Ok(())
}

/// Moves the caption highlight while the reply plays.
/// `rate` is the player's: how many seconds of the audio made play each second.
fn follow_words(request: &SpeakRequest, rate: f64, progress: Arc<Mutex<Progress>>, hooks: Hooks) {
    let words = Words::new(&request.text);
    // The audio is as long as the voice's natural pace makes it, times what the pitch change adds or removes.
    let estimate = request.text.chars().count() as f64 / CHARS_PER_SECOND * (request.tuning.pace / rate);
    let pace = rate;
    tauri::async_runtime::spawn(async move {
        let mut shown = None;
        loop {
            tokio::time::sleep(TICK).await;
            if !(hooks.speaking)() {
                break;
            }
            let (played, made, finished) = {
                let p = lock(&progress);
                let Some(started) = p.started else { continue };
                (started.elapsed().as_secs_f64() * pace, p.made, p.finished)
            };
            let range = words.at(spoken_fraction(played, made, finished, estimate));
            if range != shown
                && let Some(range) = range
            {
                (hooks.range)(range);
                shown = Some(range);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::voices::VoiceTuning;

    #[test]
    fn audio_joins_only_on_whole_base64_groups() {
        // 1920 samples are 3840 bytes, 1280 base64 groups: the next piece can follow.
        assert!(Piece { pcm: String::new(), samples: 1920 }.can_take_more());
        // 1921 samples end in a padded group, so nothing may be appended.
        assert!(!Piece { pcm: String::new(), samples: 1921 }.can_take_more());
        // Long enough already.
        assert!(!Piece { pcm: String::new(), samples: 12_000 }.can_take_more());
        // Joining text of whole groups decodes the same as one text: "foo" + "bar".
        assert_eq!(["Zm9v", "YmFy"].concat(), "Zm9vYmFy");
    }

    #[test]
    fn only_a_real_worker_counts() {
        let dir = std::env::temp_dir().join(format!("flowship-voice-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("placeholder");
        std::fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
        let binary = dir.join("binary");
        std::fs::write(&binary, [0xCF, 0xFA, 0xED, 0xFE]).unwrap();
        assert!(!is_worker(&script));
        assert!(is_worker(&binary));
        assert!(!is_worker(&dir.join("missing")));
        assert!(!is_worker(&dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn words_are_utf16_ranges_weighted_by_length() {
        let words = Words::new("Hi, I'm Flow. \u{1F600} ok");
        assert_eq!(words.spans, vec![[0, 3], [4, 7], [8, 13], [14, 16], [17, 19]]);
        assert_eq!(words.at(0.0), Some([0, 3]));
        assert_eq!(words.at(1.0), Some([17, 19]));
        // "Flow." carries a sentence pause, so it holds longer than "I'm".
        let share = |i: usize| words.ends[i] - if i == 0 { 0.0 } else { words.ends[i - 1] };
        assert!(share(2) > share(1));
        assert_eq!(Words::new("   ").at(0.5), None);
    }

    #[test]
    fn the_highlight_never_runs_ahead_of_the_audio() {
        // Nothing made yet.
        assert_eq!(spoken_fraction(1.0, 0.0, false, 4.0), 0.0);
        // Two of an estimated four seconds made, three played: held at what was made.
        assert_eq!(spoken_fraction(3.0, 2.0, false, 4.0), 0.5);
        // Finished at three seconds: the real length replaces the estimate.
        assert_eq!(spoken_fraction(1.5, 3.0, true, 4.0), 0.5);
        assert_eq!(spoken_fraction(9.0, 3.0, true, 4.0), 1.0);
    }

    fn resident_mb(pid: u32) -> Option<u64> {
        let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid.to_string()]).output().ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse::<u64>().ok().map(|kb| kb / 1024)
    }

    /// Has the worker make one reply, without playing it: (time to the first
    /// piece, seconds of audio).
    async fn reply(dir: &Path, text: &str, voice: &str) -> (Duration, f64) {
        let started = Instant::now();
        let _in_use = InUse::new();
        let worker = running(dir).await.unwrap();
        let (tx, mut rx) = mpsc::unbounded_channel::<Piece>();
        let done = worker.send("speak", json!({ "text": text, "voice": voice }), Some(tx)).await.unwrap();
        let mut first = None;
        let mut samples = 0;
        while let Some(piece) = rx.recv().await {
            first.get_or_insert_with(|| started.elapsed());
            samples += piece.samples;
        }
        done.await.unwrap().unwrap();
        (first.unwrap(), samples as f64 / worker.sample_rate())
    }

    /// FlowShip's memory with Phonon in the worker: the app process before
    /// any speech, while the worker has spoken, and after the worker closes
    /// when idle (shortened to 3 s here), then how long the next reply takes
    /// from a closed worker. Needs FLOWSHIP_PHONON_DIR (the model folder) and
    /// a built worker (build.rs puts it in binaries/, or FLOWSHIP_VOICE_PATH).
    /// `cargo test -p flowship phonon_memory -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_memory() {
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(available(), "no voice worker was built");
        IDLE.store(3_000, Ordering::SeqCst);
        let me = std::process::id();
        let plan = "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page.";
        tauri::async_runtime::block_on(async move {
            let baseline = resident_mb(me).unwrap();
            println!("app before any speech: {baseline} MB");
            let started = Instant::now();
            let (first, seconds) = reply(&dir, plan, "hadley").await;
            println!("first reply from no worker: first audio after {} ms ({seconds:.1} s of audio, {} ms in all)", first.as_millis(), started.elapsed().as_millis());
            for voice in ["hadley", "zoey", "hugh"] {
                reply(&dir, crate::voice::SAMPLE_LINE, voice).await;
            }
            let pid = WORKER.lock().await.as_ref().and_then(|w| w.pid).unwrap();
            println!("after 4 replies in 3 voices: app {} MB, worker {} MB", resident_mb(me).unwrap(), resident_mb(pid).unwrap());
            tokio::time::sleep(Duration::from_millis(3_000 + 1_500)).await;
            assert!(WORKER.lock().await.is_none(), "the idle worker should be closed");
            assert!(resident_mb(pid).is_none(), "the worker process should be gone");
            let after = resident_mb(me).unwrap();
            println!("idle close: worker gone, app {after} MB ({} MB above the baseline)", after.saturating_sub(baseline));
            let (first, _) = reply(&dir, plan, "hadley").await;
            println!("next reply from a closed worker: first audio after {} ms", first.as_millis());
            close("test", false).await;
            assert!(after <= baseline + 30, "FlowShip should be back within 30 MB of its baseline");
        });
    }

    /// Time from asking for a reply to its first sound, through the whole path
    /// (the worker, the real Swift helper, the audio output): once with no
    /// worker running, then warm. Each reply is stopped the moment it sounds,
    /// so almost nothing is heard. Needs FLOWSHIP_PHONON_DIR,
    /// FLOWSHIP_ENGINE_PATH and a built worker.
    /// `cargo test -p flowship phonon_first_sound -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_first_sound() {
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(std::env::var_os("FLOWSHIP_ENGINE_PATH").is_some(), "set FLOWSHIP_ENGINE_PATH");
        assert!(available(), "no voice worker was built");
        let plan = "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page.";
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();
            engine.request("voice.list", json!({}), HELPER_WAIT).await.unwrap();
            let mut warm = Vec::new();
            for n in 0..13 {
                let token = format!("first-{n}");
                let (voice, text) = if n % 2 == 0 { ("phonon-hadley", plan) } else { ("phonon-zoey", crate::voice::SAMPLE_LINE) };
                let request = first_sound_request(&token, text, voice);
                let hooks = Hooks { speaking: Arc::new(|| true), range: Arc::new(|_| {}) };
                let (engine_for_reply, dir) = (engine.clone(), dir.clone());
                let started = Instant::now();
                let reply = tokio::spawn(async move { stream_reply(&engine_for_reply, dir, &request, hooks).await });
                loop {
                    let event = tokio::time::timeout(Duration::from_secs(20), events.recv()).await.expect("no event").expect("events closed");
                    if event.name == "voiceStart" && event.data.get("id").and_then(Value::as_str) == Some(token.as_str()) {
                        break;
                    }
                }
                let first = started.elapsed().as_secs_f64() * 1000.0;
                cancel();
                engine.request("voice.stop", json!({}), HELPER_WAIT).await.unwrap();
                reply.await.unwrap().unwrap();
                if n == 0 {
                    println!("first sound with no worker running: {first:.0} ms");
                } else {
                    warm.push(first);
                }
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            warm.sort_by(f64::total_cmp);
            println!("first sound, warm: median {:.0} ms, fastest {:.0} ms, slowest {:.0} ms over {} replies", warm[warm.len() / 2], warm[0], warm[warm.len() - 1], warm.len());
            close("test", false).await;
            engine.shutdown();
        });
    }

    fn first_sound_request(token: &str, text: &str, voice: &str) -> SpeakRequest {
        let tuning = match std::env::var("FLOWSHIP_VOICE_TUNED").as_deref() {
            // Every control away from its default, so the worker shapes the audio.
            Ok("1") => VoiceTuning { pace: 1.2, pitch: 2.0, expressiveness: 1.0, volume: 0.8 },
            _ => VoiceTuning::default(),
        };
        SpeakRequest { token: token.into(), text: text.into(), voice_id: voice.into(), tuning }
    }

    /// How long a short reply plays through the real helper at each end of
    /// Pace, and with the pitch moved: pace changes the time, pitch does not.
    /// Played quietly (volume 0.1), about five seconds in all. Needs
    /// FLOWSHIP_PHONON_DIR, FLOWSHIP_ENGINE_PATH and a built worker.
    /// `cargo test -p flowship phonon_pace_and_pitch -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_pace_and_pitch() {
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(std::env::var_os("FLOWSHIP_ENGINE_PATH").is_some(), "set FLOWSHIP_ENGINE_PATH");
        assert!(available(), "no voice worker was built");
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();
            engine.request("voice.list", json!({}), HELPER_WAIT).await.unwrap();
            let mut seconds = Vec::new();
            for (n, (pace, pitch)) in [(0.8, 0.0), (1.6, 0.0), (1.2, 0.0), (1.2, 3.0), (1.2, -3.0)].into_iter().enumerate() {
                let token = format!("pace-{n}");
                let request = SpeakRequest { token: token.clone(), text: "All done.".into(), voice_id: "phonon-hadley".into(), tuning: VoiceTuning { pace, pitch, expressiveness: 0.5, volume: 0.1 } };
                let hooks = Hooks { speaking: Arc::new(|| true), range: Arc::new(|_| {}) };
                let (engine_for_reply, dir) = (engine.clone(), dir.clone());
                let reply = tokio::spawn(async move { stream_reply(&engine_for_reply, dir, &request, hooks).await });
                let mut started = None;
                loop {
                    let event = tokio::time::timeout(Duration::from_secs(20), events.recv()).await.expect("no event").expect("events closed");
                    if event.data.get("id").and_then(Value::as_str) != Some(token.as_str()) {
                        continue;
                    }
                    match event.name.as_str() {
                        "voiceStart" => started = Some(Instant::now()),
                        "voiceDone" => break,
                        "voiceStopped" => panic!("the reply was cut off"),
                        _ => {}
                    }
                }
                let played = started.expect("no voiceStart").elapsed().as_secs_f64();
                reply.await.unwrap().unwrap();
                println!("pace {pace}, pitch {pitch:+}: played in {played:.2} s");
                seconds.push(played);
            }
            close("test", false).await;
            engine.shutdown();
            // Half the pace, twice the time (within the player's buffering).
            let ratio = seconds[0] / seconds[1];
            assert!((1.7..=2.3).contains(&ratio), "pace 0.8 against 1.6 played {ratio:.2} times as long");
            // Three semitones either way: the same time as the voice's own pitch, within 12 percent.
            for moved in &seconds[3..] {
                assert!((moved / seconds[2] - 1.0).abs() < 0.12, "pitch changed the time: {moved:.2} s against {:.2} s", seconds[2]);
            }
        });
    }

    /// The whole path a reply takes in FlowShip: the worker, the real Swift
    /// helper, playback (it is audible), the caption clock, a stop partway
    /// through, the idle close, and a reply from a closed worker. Needs
    /// FLOWSHIP_PHONON_DIR, FLOWSHIP_ENGINE_PATH (a built flowship-engine),
    /// and a built worker.
    /// `cargo test -p flowship phonon_plays_through_the_helper -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_plays_through_the_helper() {
        use tokio::sync::broadcast::Receiver;
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(std::env::var_os("FLOWSHIP_ENGINE_PATH").is_some(), "set FLOWSHIP_ENGINE_PATH");
        assert!(available(), "no voice worker was built");
        IDLE.store(2_000, Ordering::SeqCst);
        async fn wait_for(events: &mut Receiver<crate::engine::EngineEvent>, token: &str, names: &[&str]) -> String {
            loop {
                let event = tokio::time::timeout(Duration::from_secs(20), events.recv()).await.expect("no event").expect("events closed");
                if event.data.get("id").and_then(Value::as_str) == Some(token) && names.contains(&event.name.as_str()) {
                    return event.name;
                }
            }
        }
        let hooks = |speaking: &Arc<AtomicBool>, ranges: &Arc<Mutex<Vec<[usize; 2]>>>| {
            let (speaking, ranges) = (speaking.clone(), ranges.clone());
            Hooks { speaking: Arc::new(move || speaking.load(Ordering::SeqCst)), range: Arc::new(move |r| lock(&ranges).push(r)) }
        };
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();
            // Let the helper start, so the first timing is about the voice.
            engine.request("voice.list", json!({}), HELPER_WAIT).await.unwrap();

            let speak = |token: &'static str, text: &'static str, pace: f64, voice: &'static str, speaking: &Arc<AtomicBool>, ranges: &Arc<Mutex<Vec<[usize; 2]>>>| {
                let request = SpeakRequest { token: token.into(), text: text.into(), voice_id: voice.into(), tuning: VoiceTuning { pace, ..VoiceTuning::default() } };
                let (engine, dir, hooks) = (engine.clone(), dir.clone(), hooks(speaking, ranges));
                tokio::spawn(async move { stream_reply(&engine, dir, &request, hooks).await })
            };

            // A whole reply, with no worker running yet.
            let text = "Here's my plan: find your default browser, pick a trusted ad blocker for it, and open its store page.";
            let (speaking, ranges) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
            let started = Instant::now();
            let reply = speak("e2e-1", text, 1.0, "phonon-hadley", &speaking, &ranges);
            wait_for(&mut events, "e2e-1", &["voiceStart"]).await;
            let first_audio = started.elapsed();
            reply.await.unwrap().unwrap();
            assert_eq!(wait_for(&mut events, "e2e-1", &["voiceDone", "voiceStopped"]).await, "voiceDone");
            let done = started.elapsed();
            speaking.store(false, Ordering::SeqCst);
            let shown = lock(&ranges).clone();
            println!("reply with no worker running: sound after {} ms, done after {} ms, {} caption moves", first_audio.as_millis(), done.as_millis(), shown.len());
            assert!(shown.len() > 5, "the caption should follow the words");
            assert!(shown.windows(2).all(|w| w[0][0] < w[1][0]), "the caption only moves forward");

            // A second reply at pace 1.2 with the worker warm, stopped 1.5 s in the way Esc stops it.
            let (speaking, ranges) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
            let started = Instant::now();
            let reply = speak("e2e-2", crate::voice::SAMPLE_LINE, 1.2, "phonon-zoey", &speaking, &ranges);
            wait_for(&mut events, "e2e-2", &["voiceStart"]).await;
            let first_audio = started.elapsed();
            tokio::time::sleep(Duration::from_millis(1500)).await;
            cancel();
            engine.request("voice.stop", json!({}), HELPER_WAIT).await.unwrap();
            assert_eq!(wait_for(&mut events, "e2e-2", &["voiceDone", "voiceStopped"]).await, "voiceStopped");
            let stopped = started.elapsed();
            speaking.store(false, Ordering::SeqCst);
            reply.await.unwrap().unwrap();
            println!("warm reply: sound after {} ms, stopped after {} ms", first_audio.as_millis(), stopped.as_millis());

            // The worker closes when idle, and the next reply starts a new one.
            let pid = WORKER.lock().await.as_ref().and_then(|w| w.pid).unwrap();
            tokio::time::sleep(Duration::from_millis(2_000 + 1_500)).await;
            assert!(WORKER.lock().await.is_none() && resident_mb(pid).is_none(), "the idle worker should be gone");
            let (speaking, ranges) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(Vec::new())));
            let started = Instant::now();
            let reply = speak("e2e-3", "All done.", 1.0, "phonon-hadley", &speaking, &ranges);
            wait_for(&mut events, "e2e-3", &["voiceStart"]).await;
            let first_audio = started.elapsed();
            reply.await.unwrap().unwrap();
            assert_eq!(wait_for(&mut events, "e2e-3", &["voiceDone", "voiceStopped"]).await, "voiceDone");
            speaking.store(false, Ordering::SeqCst);
            println!("reply after the idle close: sound after {} ms", first_audio.as_millis());
            close("test", false).await;
            engine.shutdown();
        });
    }
}
