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
//! - A reply is made sentence by sentence, each with its own tone, by a task of
//!   its own (`make`) that runs ahead of the sound: the worker makes audio many
//!   times faster than it plays. One sentence is made at a time (`TURN`).
//! - The next reply of the same speaker can be made while one plays and follows
//!   it with no gap (`SpeakRequest::after`), and a line can be made before
//!   anyone asks to hear it (`prepare`). A stop drops both.

use super::delivery::Line;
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
/// The replies being made, waiting or prepared: true while each is still wanted. A stop clears them all.
static WANTED: Mutex<Vec<Arc<AtomicBool>>> = Mutex::new(Vec::new());
/// Held while a sentence is being made: the worker makes one at a time, and a second would end the first.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// The line made ahead of its time, if any.
static PREPARED: Mutex<Option<Prepared>> = Mutex::new(None);
/// The sample rate of the model, remembered so playback can be readied while the worker starts.
static SAMPLE_RATE: AtomicU64 = AtomicU64::new(24_000);
/// The running worker. A tokio mutex, because starting one waits for the model.
static WORKER: tokio::sync::Mutex<Option<Arc<Worker>>> = tokio::sync::Mutex::const_new(None);
/// Replies being made now, and when the last one ended, for the idle close.
static BUSY: AtomicUsize = AtomicUsize::new(0);
static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);
/// `IDLE_MS`, shortened by tests.
static IDLE: AtomicU64 = AtomicU64::new(IDLE_MS);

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

/// A new reply's mark: true until it is stopped.
fn wanted() -> Arc<AtomicBool> {
    let mark = Arc::new(AtomicBool::new(true));
    let mut all = lock(&WANTED);
    // Marks nobody else holds belong to replies long over.
    all.retain(|m| Arc::strong_count(m) > 1);
    all.push(mark.clone());
    mark
}

/// Stops every reply being made and drops what was prepared. Each maker tells the worker at its next piece.
pub fn cancel() {
    for mark in lock(&WANTED).drain(..) {
        mark.store(false, Ordering::SeqCst);
    }
    lock(&PREPARED).take();
}

/// The model's files were downloaded again or removed: the worker goes (it
/// loaded the old files) and a failed start is forgotten.
pub fn forget() {
    cancel();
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
        let worker = Arc::new(Worker { stdin: tokio::sync::Mutex::new(stdin), pending: Mutex::new(HashMap::new()), next_id: AtomicU64::new(1), pid: child.id(), child: Mutex::new(Some(child)) });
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
        SAMPLE_RATE.store(sample_rate as u64, Ordering::SeqCst);
        log::info!("voice: the voice worker (pid {}) is ready after {} ms", worker.pid.unwrap_or(0), started.elapsed().as_millis());
        Ok(worker)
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

/// The shown words of a reply as UTF-16 ranges, each with a share of the
/// speaking time: how long its spoken form is, plus a little for the pause
/// after commas and sentences.
pub struct Words {
    spans: Vec<[usize; 2]>,
    /// Running total of the shares, at the end of each word.
    ends: Vec<f64>,
}

impl Words {
    pub fn new(lines: &[Line]) -> Words {
        let mut words = Words { spans: Vec::new(), ends: Vec::new() };
        for line in lines {
            let units: Vec<u16> = line.text.encode_utf16().collect();
            for span in &line.spans {
                let last = units.get(span.said[1].saturating_sub(1)).and_then(|u| char::from_u32(u32::from(*u))).unwrap_or(' ');
                words.push(span.shown, span.said[1] - span.said[0], last);
            }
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
/// seconds of playing; until the last piece is made, the length is estimated
/// from the text, and playback can never be past what was made.
pub fn spoken_fraction(played: f64, made: f64, finished: bool, estimate: f64) -> f64 {
    let position = played.min(made);
    let total = if finished { made } else { made.max(estimate) };
    if total <= 0.0 { 0.0 } else { (position / total).clamp(0.0, 1.0) }
}

#[derive(Default)]
struct Progress {
    /// Seconds of playing sent so far.
    made: f64,
    finished: bool,
}

/// What a reply needs from the rest of the app while it plays.
pub struct Hooks {
    /// True until this reply ended or was stopped; it may still be waiting behind another.
    pub alive: Arc<dyn Fn() -> bool + Send + Sync>,
    /// True while this reply is the one being heard.
    pub speaking: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Moves the caption highlight.
    pub range: Arc<dyn Fn([usize; 2]) + Send + Sync>,
}

/// What a maker hands over, in order.
enum Made {
    /// A piece of the sentence at this place.
    Audio(usize, Piece),
    /// Every sentence was made.
    Whole,
    /// The worker failed; nothing more comes.
    Failed(String),
}

/// A reply being made, or already made, and waiting to be played.
struct Making {
    parts: mpsc::UnboundedReceiver<Made>,
    wanted: Arc<AtomicBool>,
}

/// A line made before it is asked for.
struct Prepared {
    key: String,
    making: Making,
}

/// Starts making `lines` in `voice`, one after the other, ahead of the sound.
fn make(dir: PathBuf, voice_id: &str, lines: &[Line]) -> Making {
    let wanted = wanted();
    let (tx, parts) = mpsc::unbounded_channel();
    let voice = voice_id.strip_prefix("phonon-").unwrap_or(voice_id).to_string();
    let center = super::center_hz(voice_id);
    let asks: Vec<Value> = lines.iter().map(|l| l.delivery.speak_params(&l.text, &voice, center)).collect();
    let mark = wanted.clone();
    tauri::async_runtime::spawn(async move {
        let _in_use = InUse::new();
        for (place, ask) in asks.into_iter().enumerate() {
            let _turn = TURN.lock().await;
            if !mark.load(Ordering::SeqCst) {
                return;
            }
            match make_one(&dir, ask, place, &mark, &tx).await {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => {
                    let _ = tx.send(Made::Failed(e));
                    return;
                }
            }
        }
        let _ = tx.send(Made::Whole);
    });
    Making { parts, wanted }
}

/// Has the worker make one sentence. False when the reply is not wanted any more.
async fn make_one(dir: &Path, ask: Value, place: usize, wanted: &AtomicBool, to: &mpsc::UnboundedSender<Made>) -> Result<bool, String> {
    let worker = running(dir).await.inspect_err(|e| {
        log::warn!("voice: {e}");
        LOAD_FAILED.store(true, Ordering::SeqCst);
    })?;
    let (tx, mut pieces) = mpsc::unbounded_channel::<Piece>();
    let id = worker.next_id.fetch_add(1, Ordering::Relaxed);
    let done = worker.send_as(id, "speak", ask, Some(tx)).await?;
    while let Some(piece) = pieces.recv().await {
        if !wanted.load(Ordering::SeqCst) || to.send(Made::Audio(place, piece)).is_err() {
            worker.stop(id).await;
            return Ok(false);
        }
    }
    match done.await {
        Ok(result) => result.map(|_| true),
        Err(_) => Err("the voice worker stopped".into()),
    }
}

/// Makes a line before it is needed, so it starts at once when it is asked for with the same `key`.
/// Only the last one is kept.
pub fn prepare(dir: PathBuf, key: String, voice_id: &str, lines: &[Line]) {
    if lock(&PREPARED).as_ref().is_some_and(|p| p.key == key && p.making.wanted.load(Ordering::SeqCst)) {
        return;
    }
    let making = make(dir, voice_id, lines);
    if let Some(old) = lock(&PREPARED).replace(Prepared { key, making }) {
        old.making.wanted.store(false, Ordering::SeqCst);
    }
}

/// The line prepared under `key`, kept from the next `cancel`. Anything else prepared stays for that to drop.
pub fn take_prepared(key: &str) -> Option<Ready> {
    let mut slot = lock(&PREPARED);
    let making = slot.take_if(|p| p.key == key && p.making.wanted.load(Ordering::SeqCst))?.making;
    drop(slot);
    lock(&WANTED).retain(|m| !Arc::ptr_eq(m, &making.wanted));
    Some(Ready(making))
}

/// A prepared line taken out to be played.
pub struct Ready(Making);

impl Ready {
    /// Playing starts: a stop reaches it again.
    fn into_making(self) -> Making {
        lock(&WANTED).push(self.0.wanted.clone());
        self.0
    }
}

/// Says one reply, returning once all of it has been handed to the player. Returns an error only when
/// nothing was played, so the caller can say it with the Mac voice instead; a stop is not an error.
pub async fn speak(app: &AppHandle, request: &SpeakRequest, ready: Option<Ready>) -> Result<(), String> {
    let state = app.try_state::<AppState>().ok_or("The app is still starting.")?;
    let dir = model_dir(&state.paths.models()).ok_or("The voices are not downloaded.")?;
    let hook = |test: fn(&AppHandle, &str) -> bool| {
        let (app, token) = (app.clone(), request.token.clone());
        Arc::new(move || test(&app, &token)) as Arc<dyn Fn() -> bool + Send + Sync>
    };
    let (range_app, range_token) = (app.clone(), request.token.clone());
    let hooks = Hooks { alive: hook(super::is_speaking), speaking: hook(super::is_heard), range: Arc::new(move |range| super::set_range(&range_app, &range_token, range)) };
    stream_reply(&state.engine, dir, request, ready, hooks).await
}

/// Has the worker make the reply (or takes it ready made) and streams the audio to the helper as it comes.
pub async fn stream_reply(engine: &Engine, dir: PathBuf, request: &SpeakRequest, ready: Option<Ready>, hooks: Hooks) -> Result<(), String> {
    let Some(first) = request.lines.first() else { return Err("there is nothing to say".into()) };
    // The worker starts on the words while the player gets ready.
    let Making { mut parts, wanted } = ready.map_or_else(|| make(dir, &request.voice_id, &request.lines), Ready::into_making);
    let rate = SAMPLE_RATE.load(Ordering::SeqCst);
    let begin = |rate: u64| json!({ "id": request.token, "sampleRate": rate, "rate": first.delivery.rate, "after": request.after });
    let drop_it = |message: String| {
        wanted.store(false, Ordering::SeqCst);
        message
    };
    engine.request("voice.begin", begin(rate), HELPER_WAIT).await.map_err(|e| drop_it(format!("audio output could not start: {e}")))?;

    let progress = Arc::new(Mutex::new(Progress::default()));
    follow_words(request, progress.clone(), hooks);
    let mut sent: Option<usize> = None;
    let mut waiting = None;
    loop {
        let part = match waiting.take() {
            Some(part) => part,
            None => match parts.recv().await {
                Some(part) => part,
                // The maker ended early: stopped.
                None => return Ok(()),
            },
        };
        if !wanted.load(Ordering::SeqCst) {
            return Ok(());
        }
        let (place, mut batch) = match part {
            Made::Audio(place, piece) => (place, piece),
            Made::Whole => break,
            Made::Failed(e) if sent.is_none() => return Err(e),
            Made::Failed(e) => {
                log::warn!("voice: {e}");
                break;
            }
        };
        while batch.can_take_more() {
            match parts.try_recv() {
                Ok(Made::Audio(next, more)) if next == place => {
                    batch.pcm.push_str(&more.pcm);
                    batch.samples += more.samples;
                }
                Ok(other) => {
                    waiting = Some(other);
                    break;
                }
                Err(_) => break,
            }
        }
        let now = SAMPLE_RATE.load(Ordering::SeqCst);
        if sent.is_none() && now != rate {
            // A model with another rate than the last one: the player starts over for it.
            engine.request("voice.begin", begin(now), HELPER_WAIT).await.map_err(|e| drop_it(format!("audio output could not start: {e}")))?;
        }
        let pace = request.lines.get(place).map_or(first.delivery.rate, |l| l.delivery.rate);
        let mut chunk = json!({ "id": request.token, "pcm": batch.pcm, "final": false });
        if sent.is_some_and(|last| last != place) {
            chunk["rate"] = json!(pace);
        }
        if let Err(e) = engine.request("voice.chunk", chunk, HELPER_WAIT).await {
            // "voice_stopped": Esc, Stop, or a newer reply got there first.
            if e.code() != "voice_stopped" {
                log::info!("voice: the helper did not take the audio ({})", e.code());
            }
            wanted.store(false, Ordering::SeqCst);
            return Ok(());
        }
        sent = Some(place);
        lock(&progress).made += batch.samples as f64 / now as f64 / pace;
    }
    lock(&progress).finished = true;
    // The helper reports voiceDone once the last of it has played.
    engine.request("voice.chunk", json!({ "id": request.token, "final": true }), HELPER_WAIT).await.map_err(|e| format!("audio output stopped: {e}"))?;
    Ok(())
}

/// Moves the caption highlight while the reply plays, from the moment it is heard.
fn follow_words(request: &SpeakRequest, progress: Arc<Mutex<Progress>>, hooks: Hooks) {
    let words = Words::new(&request.lines);
    // As long as the voice's natural pace makes each sentence, at the sentence's own pace.
    let estimate: f64 = request.lines.iter().map(|l| (l.text.chars().count() as f64 / CHARS_PER_SECOND + l.delivery.after_ms / 1000.0) / (l.delivery.rate * 2f64.powf(l.delivery.pitch / 12.0))).sum();
    tauri::async_runtime::spawn(async move {
        let mut shown = None;
        let mut started: Option<Instant> = None;
        loop {
            tokio::time::sleep(TICK).await;
            if !(hooks.alive)() {
                break;
            }
            let (made, finished) = {
                let p = lock(&progress);
                (p.made, p.finished)
            };
            if made <= 0.0 || !(hooks.speaking)() {
                continue;
            }
            let played = started.get_or_insert_with(Instant::now).elapsed().as_secs_f64();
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

    fn lines(text: &str) -> Vec<Line> {
        Line::of(text, None, &VoiceTuning::default(), true)
    }

    /// The same reply with its sound turned all the way down: the whole path runs and nothing is heard.
    fn silent(token: &str, text: &str, voice: &str, tuning: VoiceTuning, after: bool) -> SpeakRequest {
        let mut lines = Line::of(text, None, &tuning, true);
        lines.iter_mut().for_each(|l| l.delivery.gain = 0.0);
        SpeakRequest { token: token.into(), lines, after, voice_id: voice.into(), tuning }
    }

    fn no_hooks() -> Hooks {
        Hooks { alive: Arc::new(|| false), speaking: Arc::new(|| false), range: Arc::new(|_| {}) }
    }

    #[test]
    fn words_are_utf16_ranges_weighted_by_length() {
        let words = Words::new(&lines("Hi, I'm Flow. \u{1F600} It's 5."));
        // The face says nothing, and "5" is marked while "five" is said.
        assert_eq!(words.spans, vec![[0, 3], [4, 7], [8, 13], [17, 21], [22, 24]]);
        assert_eq!(words.at(0.0), Some([0, 3]));
        assert_eq!(words.at(1.0), Some([22, 24]));
        // "Flow." carries a sentence pause, so it holds longer than "I'm".
        let share = |i: usize| words.ends[i] - if i == 0 { 0.0 } else { words.ends[i - 1] };
        assert!(share(2) > share(1));
        assert_eq!(Words::new(&[]).at(0.5), None);
    }

    #[test]
    fn a_stop_reaches_every_reply_but_a_line_taken_out_to_be_played() {
        let playing = wanted();
        let (_tx, parts) = mpsc::unbounded_channel();
        let making = Making { parts, wanted: wanted() };
        let mark = making.wanted.clone();
        *lock(&PREPARED) = Some(Prepared { key: "next".into(), making });
        assert!(take_prepared("another line").is_none());
        let ready = take_prepared("next").expect("the prepared line");
        cancel();
        assert!(!playing.load(Ordering::SeqCst), "the reply playing is stopped");
        assert!(mark.load(Ordering::SeqCst), "the line about to be played is kept");
        let _making = ready.into_making();
        cancel();
        assert!(!mark.load(Ordering::SeqCst), "once it plays, a stop reaches it too");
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
        let _turn = TURN.lock().await;
        let done = worker.send("speak", json!({ "text": text, "voice": voice }), Some(tx)).await.unwrap();
        let mut first = None;
        let mut samples = 0;
        while let Some(piece) = rx.recv().await {
            first.get_or_insert_with(|| started.elapsed());
            samples += piece.samples;
        }
        done.await.unwrap().unwrap();
        (first.unwrap(), samples as f64 / SAMPLE_RATE.load(Ordering::SeqCst) as f64)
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
    /// worker running, then warm. Played silently. Needs FLOWSHIP_PHONON_DIR,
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
                let hooks = no_hooks();
                let (engine_for_reply, dir) = (engine.clone(), dir.clone());
                let started = Instant::now();
                let reply = tokio::spawn(async move { stream_reply(&engine_for_reply, dir, &request, None, hooks).await });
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
        silent(token, text, voice, tuning, false)
    }

    /// Two replies one after the other, the second made while the first plays: how long after the first
    /// ends the second starts, how soon a stop cuts both off, and how soon a prepared line starts. Played
    /// silently. Needs FLOWSHIP_PHONON_DIR, FLOWSHIP_ENGINE_PATH and a built worker.
    /// `cargo test -p flowship phonon_follows_without_a_gap -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn phonon_follows_without_a_gap() {
        let dir = PathBuf::from(std::env::var("FLOWSHIP_PHONON_DIR").expect("FLOWSHIP_PHONON_DIR"));
        assert!(std::env::var_os("FLOWSHIP_ENGINE_PATH").is_some(), "set FLOWSHIP_ENGINE_PATH");
        assert!(available(), "no voice worker was built");
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();
            engine.request("voice.list", json!({}), HELPER_WAIT).await.unwrap();
            let median = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            let (mut gaps, mut stops, mut prepared) = (Vec::new(), Vec::new(), Vec::new());
            for n in 0..10 {
                let (a, b) = (format!("a{n}"), format!("b{n}"));
                // A plain sentence, then a calm one: the pace changes between them.
                let first = silent(&a, "It is open.", "phonon-hadley", VoiceTuning::default(), false);
                let second = silent(&b, "I could not save it.", "phonon-hadley", VoiceTuning::default(), true);
                stream_reply(&engine, dir.clone(), &first, None, no_hooks()).await.unwrap();
                stream_reply(&engine, dir.clone(), &second, None, no_hooks()).await.unwrap();
                let mut ended = None;
                loop {
                    let event = tokio::time::timeout(Duration::from_secs(20), events.recv()).await.expect("no event").expect("events closed");
                    match (event.name.as_str(), event.data.get("id").and_then(Value::as_str)) {
                        ("voiceDone", Some(id)) if id == a => ended = Some(Instant::now()),
                        ("voiceStart", Some(id)) if id == b => {
                            gaps.push(ended.expect("the first ends before the second is heard").elapsed().as_secs_f64() * 1000.0);
                            break;
                        }
                        ("voiceStopped", _) => panic!("a reply was cut off"),
                        _ => {}
                    }
                }
                // A third waits behind it; a stop ends both.
                let third = silent(&format!("c{n}"), "And that is all.", "phonon-hadley", VoiceTuning::default(), true);
                stream_reply(&engine, dir.clone(), &third, None, no_hooks()).await.unwrap();
                let asked = Instant::now();
                cancel();
                engine.request("voice.stop", json!({}), HELPER_WAIT).await.unwrap();
                let mut left = 2;
                while left > 0 {
                    let event = tokio::time::timeout(Duration::from_secs(5), events.recv()).await.expect("no event").expect("events closed");
                    assert_ne!(event.name, "voiceDone", "nothing plays on after a stop");
                    left -= usize::from(event.name == "voiceStopped");
                }
                stops.push(asked.elapsed().as_secs_f64() * 1000.0);
                // A line made ahead of its time.
                let line = silent(&format!("d{n}"), "Here is the next line of the lesson.", "phonon-hadley", VoiceTuning::default(), false);
                prepare(dir.clone(), "line".into(), &line.voice_id, &line.lines);
                tokio::time::sleep(Duration::from_millis(400)).await;
                let asked = Instant::now();
                let ready = take_prepared("line");
                assert!(ready.is_some(), "the line was prepared");
                stream_reply(&engine, dir.clone(), &line, ready, no_hooks()).await.unwrap();
                while tokio::time::timeout(Duration::from_secs(5), events.recv()).await.expect("no event").expect("events closed").name != "voiceStart" {}
                prepared.push(asked.elapsed().as_secs_f64() * 1000.0);
                cancel();
                engine.request("voice.stop", json!({}), HELPER_WAIT).await.unwrap();
                while tokio::time::timeout(Duration::from_secs(5), events.recv()).await.expect("no event").expect("events closed").name != "voiceStopped" {}
            }
            println!(
                "between replies: median {:.1} ms; a stop: median {:.1} ms, slowest {:.1} ms; a prepared line: median {:.0} ms",
                median(&mut gaps),
                median(&mut stops),
                stops[stops.len() - 1],
                median(&mut prepared)
            );
            assert!(stops[stops.len() - 1] < 50.0, "a stop cuts the sound within 50 ms");
            close("test", false).await;
            engine.shutdown();
        });
    }

    /// How long a short reply plays through the real helper at each end of
    /// Pace, and with the pitch moved: pace changes the time, pitch does not.
    /// Played silently. Needs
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
                let request = silent(&token, "All done.", "phonon-hadley", VoiceTuning { pace, pitch, expressiveness: 0.5, volume: 0.1 }, false);
                let hooks = no_hooks();
                let (engine_for_reply, dir) = (engine.clone(), dir.clone());
                let reply = tokio::spawn(async move { stream_reply(&engine_for_reply, dir, &request, None, hooks).await });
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
    /// helper, playback (silent), the caption clock, a stop partway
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
            let alive = speaking.clone();
            Hooks { alive: Arc::new(move || alive.load(Ordering::SeqCst)), speaking: Arc::new(move || speaking.load(Ordering::SeqCst)), range: Arc::new(move |r| lock(&ranges).push(r)) }
        };
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(std::env::temp_dir());
            let mut events = engine.subscribe();
            // Let the helper start, so the first timing is about the voice.
            engine.request("voice.list", json!({}), HELPER_WAIT).await.unwrap();

            let speak = |token: &'static str, text: &'static str, pace: f64, voice: &'static str, speaking: &Arc<AtomicBool>, ranges: &Arc<Mutex<Vec<[usize; 2]>>>| {
                let request = silent(token, text, voice, VoiceTuning { pace, ..VoiceTuning::default() }, false);
                let (engine, dir, hooks) = (engine.clone(), dir.clone(), hooks(speaking, ranges));
                tokio::spawn(async move { stream_reply(&engine, dir, &request, None, hooks).await })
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
