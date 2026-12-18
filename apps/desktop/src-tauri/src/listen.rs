//! The always-on wake word listener, app side: microphone, voice gate, speech model, and the indicator that shows the microphone is on (idea 1). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. The rules live in `flowship_core::listen`.
//!
//! Off until the user says yes (the setup's last question, or Settings), and
//! only where `crate::device::allows_wake_listening` says the device has room
//! and the system can tell when the person is away
//! (`platform::user_presence_known`; where it cannot, the switch cannot be
//! turned on). It stops while the screen is locked, the display sleeps, or
//! the user is switched out, and while a dictation records; it starts again
//! after.
//!
//! How it hears: the speech engine keeps one recording open for as long as the
//! listener hears, and cuts it into short pieces (`audio.split`; it has no way
//! to hand audio to FlowShip in memory, so each piece is a file). The
//! microphone stays on between pieces: opening and closing it every two
//! seconds made the microphone indicator flicker on and off, and each start
//! lagged while the device woke. The piece that ended is checked while the
//! next records, so nothing said in between is lost. An engine that cannot cut
//! a recording gets the old way: each piece its own recording. Each piece is
//! read and its file deleted at once, on every path: a normal end, an error,
//! a dictation that took the microphone, and at the next launch for a piece
//! a crash left behind (`listening-pieces.txt` lists the open ones). The end
//! of the previous piece is heard again with the next, so a wake word cut in
//! two is still heard. The voice gate decides when the speaker stopped: a
//! request is everything after the wake word until a pause, up to
//! `MAX_UTTERANCE_MS`. Only then does the speech model run.
//!
//! What it keeps: nothing. Words without the wake word are dropped at once,
//! never stored, logged, or sent. A request goes to `wake::hand_heard`, which
//! shows it, gives a moment to stop it, and runs it in Auto mode at most.
//!
//! The microphone indicator counts the sessions really open (a dictation, the
//! listener's piece): the menu bar icon shows it, the windows hear a `mic`
//! event, and the menu has "Stop listening".

use crate::state::AppState;
use flowship_core::device::WakeListening;
use flowship_core::listen::{self as rules, Listener, MAX_UTTERANCE_MS, RATE, Verdict};
use serde::Serialize;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// How long one piece of listening is.
const PIECE: Duration = Duration::from_millis(2_000);
/// How much of the previous piece is heard again with the next one.
const OVERLAP_SAMPLES: usize = RATE * 3 / 2;
/// How often a paused listener looks again (a dictation ended, the screen woke up).
const PAUSED_POLL: Duration = Duration::from_millis(400);
/// The file that lists listener pieces still on disk, for the sweep at launch.
const REGISTRY: &str = "listening-pieces.txt";

/* ------------------------------------------------------- the microphone */

/// Who has the microphone open, and what the indicator shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicState {
    /// A dictation (or an assistant chord) is recording.
    pub dictation: bool,
    /// The always-on listener has the microphone open for the wake word.
    pub listening: bool,
    /// Flow listens to the person while it works on a task (`crate::converse`).
    pub task: bool,
}

impl MicState {
    /// The indicator is on whenever the microphone is open, for any reason.
    pub fn on(self) -> bool {
        self.dictation || self.listening || self.task
    }

    /// The menu bar tooltip.
    pub fn label(self, app_name: &str, wake_word: &str) -> String {
        match (self.dictation, self.task, self.listening) {
            (true, _, _) => format!("{app_name}: recording"),
            (false, true, _) => format!("{app_name}: listening while {} works", crate::brand::assistant_name()),
            (false, false, true) => format!("{app_name}: listening for \"{wake_word}\""),
            (false, false, false) => app_name.to_string(),
        }
    }
}

/// Open sessions, counted: each open adds one and its close takes it away,
/// so an old loop's close never turns off a new loop's open.
#[derive(Default)]
struct Counts {
    dictation: u32,
    listening: u32,
    task: u32,
}

static MIC: Mutex<Counts> = Mutex::new(Counts { dictation: 0, listening: 0, task: 0 });
static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();

pub fn mic() -> MicState {
    let c = MIC.lock().unwrap_or_else(|e| e.into_inner());
    MicState { dictation: c.dictation > 0, listening: c.listening > 0, task: c.task > 0 }
}

fn change_mic(f: impl FnOnce(&mut Counts)) -> MicState {
    let next = {
        let mut c = MIC.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut c);
        MicState { dictation: c.dictation > 0, listening: c.listening > 0, task: c.task > 0 }
    };
    if let Some(app) = APP.get() {
        crate::tray::set_mic(app, next);
        let _ = app.emit("mic", next);
    }
    next
}

/// The dictation opened or closed the microphone (one recording at a time).
pub fn set_dictation_mic(app: &AppHandle, on: bool) {
    let _ = APP.set(app.clone());
    change_mic(|c| c.dictation = u32::from(on));
}

fn listening_opened() {
    change_mic(|c| c.listening += 1);
}

fn listening_closed() {
    change_mic(|c| c.listening = c.listening.saturating_sub(1));
}

/// Who opened a listener piece: the always-on listener, or Flow listening during a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Who {
    Wake,
    Task,
}

fn opened(who: Who) {
    match who {
        Who::Wake => listening_opened(),
        Who::Task => {
            change_mic(|c| c.task += 1);
        }
    }
}

fn closed(who: Who) {
    match who {
        Who::Wake => listening_closed(),
        Who::Task => {
            change_mic(|c| c.task = c.task.saturating_sub(1));
        }
    }
}

/// The microphone's state now, for the UI.
#[tauri::command]
pub async fn listen_mic_state() -> Result<MicState, String> {
    Ok(mic())
}

/* ------------------------------------------------- what the loop works with */

/// The speech engine, as the listener uses it. Real: `EngineMic`; tests use a fake.
pub trait Mic: Send + Sync {
    /// Opens the microphone for one piece; the session id. A busy engine is an error.
    fn start(&self) -> impl Future<Output = Result<String, String>> + Send;
    /// Ends the piece. Its audio file, which may already be gone.
    fn cancel(&self, id: &str) -> impl Future<Output = PathBuf> + Send;
    /// Cuts the open recording without closing the microphone: the file with what
    /// was heard since the last cut. None when the engine cannot (an older engine,
    /// or the recording already ended); the loop then ends it and starts a new one.
    fn split(&self, _id: &str) -> impl Future<Output = Option<PathBuf>> + Send {
        async { None }
    }
    /// The voice gate's speech ranges, or None without a gate.
    fn segments(&self, samples: Vec<f32>) -> impl Future<Output = Option<Vec<(usize, usize)>>> + Send;
    /// The speech model's words.
    fn transcribe(&self, samples: Vec<f32>) -> impl Future<Output = Result<String, String>> + Send;
}

/// What the loop needs to know each moment.
pub trait Control: Send + Sync {
    /// The listener should still run (the user did not turn it off).
    fn running(&self) -> bool;
    /// A dictation has the microphone.
    fn dictating(&self) -> bool;
    /// The user is here: the screen is unlocked and awake, and they are not switched out.
    fn present(&self) -> bool;
    /// Flow is speaking. The listener does not hear Flow's own voice: a
    /// reply, or words another agent has Flow say, can never become a request.
    fn speaking(&self) -> bool;
    /// How the device profile says the listener runs (`crate::device::wake_listening`).
    fn listening(&self) -> WakeListening;
    fn wake_word(&self) -> String;
    /// Flow is listening to the person during a task (`crate::converse`), which has the microphone: the wake word listener steps aside.
    fn yielded(&self) -> bool {
        false
    }
}

/// What came of what was heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The wake word alone: show that Flow listens for the request.
    Listening,
    /// The wake word was said alone and no request followed in time.
    ListeningEnded,
    /// A request for Flow, and whether it is coding work.
    Request { request: String, code: bool },
}

/* ------------------------------------------------------------ the pieces */

enum Gather {
    /// Waiting for speech; the end of the last piece, heard again with the next.
    Waiting { tail: Vec<f32> },
    /// Speech that has not ended yet.
    Speaking { audio: Vec<f32> },
}

/// Turns pieces of audio into what was heard. The words never leave it unless they are a request.
pub struct Pieces {
    gather: Gather,
    listener: Listener,
    epoch: Instant,
    /// How the device profile says the listener runs; the loop sets it for each piece.
    pub how: WakeListening,
}

impl Default for Pieces {
    fn default() -> Self {
        Pieces::new(WakeListening::Continuous)
    }
}

fn tail_of(samples: &[f32]) -> Vec<f32> {
    samples[samples.len() - samples.len().min(OVERLAP_SAMPLES)..].to_vec()
}

impl Pieces {
    pub fn new(how: WakeListening) -> Pieces {
        Pieces { gather: Gather::Waiting { tail: Vec::new() }, listener: Listener::default(), epoch: Instant::now(), how }
    }

    /// One piece more. Returns what was heard once the speaker stopped.
    pub async fn feed<M: Mic>(&mut self, mic: &M, samples: Vec<f32>, wake_word: &str) -> Option<Heard> {
        let now = self.epoch.elapsed().as_millis() as u64;
        let was_waiting_for_request = self.listener.state != rules::State::Waiting;
        self.listener.tick(now);
        let expired = was_waiting_for_request && self.listener.state == rules::State::Waiting;
        let audio = match std::mem::replace(&mut self.gather, Gather::Waiting { tail: Vec::new() }) {
            Gather::Waiting { mut tail } => {
                tail.extend_from_slice(&samples);
                tail
            }
            Gather::Speaking { mut audio } => {
                audio.extend_from_slice(&samples);
                audio
            }
        };
        // The voice gate first. A gated device never falls back to recognizing
        // every piece: without the gate model a plain loudness gate decides.
        let segments = match (mic.segments(audio.clone()).await, self.how) {
            (None, WakeListening::Gated) => Some(rules::loud_ranges(&audio)),
            (found, _) => found,
        };
        let speech = rules::recognizer_may_start(segments.as_deref(), self.how);
        if !speech {
            self.gather = Gather::Waiting { tail: tail_of(&audio) };
            return expired.then_some(Heard::ListeningEnded);
        }
        let talking = segments.as_ref().is_some_and(|s| rules::still_talking(s, audio.len()));
        if talking && audio.len() < MAX_UTTERANCE_MS * RATE / 1000 {
            self.gather = Gather::Speaking { audio };
            return None;
        }
        let words = mic.transcribe(audio.clone()).await.unwrap_or_default();
        let verdict = if words.trim().is_empty() { Verdict::Drop } else { self.listener.heard(&words, wake_word, now) };
        match verdict {
            Verdict::Drop => {
                self.gather = Gather::Waiting { tail: tail_of(&audio) };
                expired.then_some(Heard::ListeningEnded)
            }
            Verdict::Listen => Some(Heard::Listening),
            Verdict::Request(w) => Some(Heard::Request { request: w.request, code: w.code }),
        }
    }
}

/* ------------------------------------------------------- files on disk */

fn registry(dir: &Path) -> PathBuf {
    dir.join(REGISTRY)
}

fn register(dir: &Path, id: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(registry(dir)) {
        let _ = writeln!(f, "{id}");
    }
}

fn unregister(dir: &Path, id: &str) {
    let Ok(text) = std::fs::read_to_string(registry(dir)) else { return };
    let rest: Vec<&str> = text.lines().filter(|l| l.trim() != id && !l.trim().is_empty()).collect();
    if rest.is_empty() {
        let _ = std::fs::remove_file(registry(dir));
    } else {
        let _ = std::fs::write(registry(dir), rest.join("\n") + "\n");
    }
}

/// A piece id from the registry, only if it looks like the engine's (no paths).
fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')
}

/// Deletes listener pieces a crash left behind: the open recording (`<id>.wav`)
/// and any cut piece not read yet (`<id>-<n>.wav`). Run at launch.
pub fn sweep(dir: &Path) -> usize {
    let Ok(text) = std::fs::read_to_string(registry(dir)) else { return 0 };
    let ids: Vec<&str> = text.lines().map(str::trim).filter(|id| safe_id(id)).collect();
    let mut n = 0;
    for id in &ids {
        if std::fs::remove_file(dir.join(format!("{id}.wav"))).is_ok() {
            n += 1;
        }
    }
    let cut_of = |name: &str| {
        ids.iter()
            .any(|id| name.strip_prefix(id).and_then(|rest| rest.strip_prefix('-')).and_then(|rest| rest.strip_suffix(".wav")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
    };
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if cut_of(&name) && std::fs::remove_file(entry.path()).is_ok() {
            n += 1;
        }
    }
    let _ = std::fs::remove_file(registry(dir));
    n
}

/// Reads a piece and deletes its file, whatever happens.
pub(crate) fn take_piece(path: &Path) -> Vec<f32> {
    let samples = crate::audio::read_wav(path).unwrap_or_default();
    let _ = std::fs::remove_file(path);
    samples
}

/* ------------------------------------------------------------ the loop */

/// How long the loop waits; shorter in tests.
#[derive(Clone, Copy)]
pub struct Timing {
    pub piece: Duration,
    pub poll: Duration,
    pub tick: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { piece: PIECE, poll: PAUSED_POLL, tick: Duration::from_millis(100) }
    }
}

/// The piece open right now, so a dictation can take the microphone at once.
static OPEN_PIECE: Mutex<Option<String>> = Mutex::new(None);

/// The listener's loop. `heard` gets what was heard; nothing else leaves it.
pub async fn run<M: Mic, C: Control>(mic: &M, ctl: &C, dir: &Path, timing: Timing, mut heard: impl FnMut(Heard)) {
    let mut pieces = Pieces::new(ctl.listening());
    let mut last: Option<Vec<f32>> = None;
    // The recording open now: one for as long as the listener hears, cut into pieces with the microphone left on.
    let mut open: Option<String> = None;
    let quiet = |ctl: &C| ctl.dictating() || !ctl.present() || ctl.speaking() || ctl.yielded();
    while ctl.running() {
        pieces.how = ctl.listening();
        if quiet(ctl) {
            if let Some(id) = open.take() {
                close(mic, dir, &id).await;
            }
            pieces = Pieces::new(ctl.listening());
            last = None;
            tokio::time::sleep(timing.poll).await;
            continue;
        }
        let id = match &open {
            Some(id) => id.clone(),
            None => match open_piece(mic, dir, Who::Wake).await {
                Some(id) => {
                    open = Some(id.clone());
                    id
                }
                None => {
                    tokio::time::sleep(timing.poll).await;
                    continue;
                }
            },
        };
        let started = Instant::now();
        // The piece before this one is checked while this one records.
        if let Some(samples) = last.take()
            && let Some(h) = pieces.feed(mic, samples, &ctl.wake_word()).await
        {
            heard(h);
        }
        while started.elapsed() < timing.piece && ctl.running() && !quiet(ctl) {
            tokio::time::sleep(timing.tick).await;
        }
        if !ctl.running() || quiet(ctl) {
            // What was gathered while Flow spoke, a dictation recorded, or nobody was there is dropped.
            if let Some(id) = open.take() {
                close(mic, dir, &id).await;
            }
            pieces = Pieces::new(ctl.listening());
            continue;
        }
        last = Some(match mic.split(&id).await {
            Some(path) => take_piece(&path),
            None => {
                // The engine could not cut the recording: end it, and the next piece starts a new one.
                open = None;
                close(mic, dir, &id).await
            }
        });
    }
    if let Some(id) = open.take() {
        close(mic, dir, &id).await;
    }
}

/// Opens the microphone for a listener: the piece is on the list of pieces on
/// disk (so a crash leaves nothing behind), a dictation can take the
/// microphone from it (`yield_mic`), and the indicator counts it. None when
/// the engine is busy or not ready.
pub(crate) async fn open_piece<M: Mic>(mic: &M, dir: &Path, who: Who) -> Option<String> {
    let id = mic.start().await.ok()?;
    register(dir, &id);
    opened(who);
    *OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner()) = Some(id.clone());
    Some(id)
}

/// Ends the listener's recording: the microphone closes, the audio not cut yet is read and its file deleted.
async fn close<M: Mic>(mic: &M, dir: &Path, id: &str) -> Vec<f32> {
    close_piece(mic, dir, id, Who::Wake).await
}

/// `close` for either listener.
pub(crate) async fn close_piece<M: Mic>(mic: &M, dir: &Path, id: &str, who: Who) -> Vec<f32> {
    {
        let mut open = OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner());
        if open.as_deref() == Some(id) {
            open.take();
        }
    }
    let path = mic.cancel(id).await;
    closed(who);
    let samples = take_piece(&path);
    unregister(dir, id);
    samples
}

/// The real engine.
pub(crate) struct EngineMic {
    app: AppHandle,
    backend: crate::speech::Backend,
    locale: String,
}

impl EngineMic {
    /// The engine, for Flow listening during a task: the open speech model only.
    pub(crate) fn for_task(app: &AppHandle) -> Option<EngineMic> {
        let state = app.try_state::<AppState>()?;
        let settings = state.settings.get();
        match state.speech.backend_for(&settings.speech_engine) {
            Ok(backend @ crate::speech::Backend::Open(_)) => Some(EngineMic { app: app.clone(), backend, locale: settings.language.clone() }),
            _ => None,
        }
    }

    fn speech(&self) -> Option<std::sync::Arc<crate::speech::Speech>> {
        self.app.try_state::<AppState>().map(|s| s.speech.clone())
    }
}

impl Mic for EngineMic {
    async fn start(&self) -> Result<String, String> {
        let speech = self.speech().ok_or("starting")?;
        speech.start_piece(&self.locale).await.map_err(|_| "busy".to_string())
    }
    async fn cancel(&self, id: &str) -> PathBuf {
        match self.speech() {
            Some(speech) => speech.cancel_piece(id).await,
            None => PathBuf::new(),
        }
    }
    async fn split(&self, id: &str) -> Option<PathBuf> {
        self.speech()?.split_piece(id).await
    }
    async fn segments(&self, samples: Vec<f32>) -> Option<Vec<(usize, usize)>> {
        self.speech()?.voice_segments(samples).await
    }
    async fn transcribe(&self, samples: Vec<f32>) -> Result<String, String> {
        let speech = self.speech().ok_or("starting")?;
        speech.transcribe_samples(self.backend, samples, &self.locale).await.map_err(|_| "failed".to_string())
    }
}

/// Bumped on every start and stop, so an older loop knows to end.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

struct AppControl {
    app: AppHandle,
    generation: u64,
}

impl Control for AppControl {
    fn running(&self) -> bool {
        GENERATION.load(Ordering::SeqCst) == self.generation
    }
    fn dictating(&self) -> bool {
        mic().dictation
    }
    fn present(&self) -> bool {
        crate::platform::user_present()
    }
    fn speaking(&self) -> bool {
        crate::escape::speaking()
    }
    fn listening(&self) -> WakeListening {
        self.app.try_state::<AppState>().map(|s| crate::device::wake_listening(&s.settings.get())).unwrap_or(WakeListening::Gated)
    }
    fn wake_word(&self) -> String {
        self.app.try_state::<AppState>().map(|s| s.settings.get().wake_word).unwrap_or_default()
    }
    fn yielded(&self) -> bool {
        crate::converse::has_mic()
    }
}

/// Why the always-on listener cannot be turned on here, when the system
/// cannot tell that the person is at the computer (L13: it must stop while
/// the screen is locked).
pub const NO_LOCK_CHECK: &str = "Not available on this computer yet: FlowShip cannot tell here when the screen is locked.";

/// The reason the listener cannot run on this system, or None when it can.
pub fn unavailable(presence_known: bool) -> Option<&'static str> {
    (!presence_known).then_some(NO_LOCK_CHECK)
}

/// The listener may run here: the device has room, and the system can tell
/// when the person is away. Asked before the switch and the setup question.
pub fn can_listen(settings: &crate::settings::Settings) -> bool {
    can_listen_on(settings, crate::platform::user_presence_known())
}

fn can_listen_on(settings: &crate::settings::Settings, presence_known: bool) -> bool {
    presence_known && crate::device::allows_wake_listening(settings)
}

/// Whether the listener should run: the user said yes, it may run here, and no app holds this Mac in a controlled session.
pub fn wanted(settings: &crate::settings::Settings) -> bool {
    settings.triggers.listen && can_listen(settings) && crate::restricted::refusal().is_none()
}

/// Whether the switch for the listener works on this computer, and if not, why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Availability {
    pub available: bool,
    pub reason: Option<String>,
}

#[tauri::command]
pub async fn listen_availability() -> Result<Availability, String> {
    let reason = unavailable(crate::platform::user_presence_known());
    Ok(Availability { available: reason.is_none(), reason: reason.map(str::to_string) })
}

/// The listener settings, the wake word, or the device profile changed: start or stop the listener.
pub fn settings_changed(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(state) = app.try_state::<AppState>() else { return };
    let settings = state.settings.get();
    let want = wanted(&settings) && crate::commands::onboarding_done(&state);
    if want && !RUNNING.load(Ordering::SeqCst) {
        start(app);
    } else if !want && RUNNING.load(Ordering::SeqCst) {
        stop();
    }
    crate::tray::refresh_menu(app);
}

/// Turns listening off in one click (the menu bar), and remembers it.
pub fn turn_off(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>()
        && let Err(e) = state.settings.apply_patch(&serde_json::json!({ "triggers": { "listen": false } }))
    {
        log::warn!("could not turn listening off: {e}");
    }
    settings_changed(app);
}

/// Drops what the listener is in the middle of hearing and starts it afresh, when it runs (`crate::emergency`).
pub fn start_over(app: &AppHandle) {
    if RUNNING.load(Ordering::SeqCst) {
        stop();
        settings_changed(app);
    }
}

fn stop() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    RUNNING.store(false, Ordering::SeqCst);
    log::info!("wake word listener off");
}

fn start(app: &AppHandle) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    RUNNING.store(true, Ordering::SeqCst);
    log::info!("wake word listener on");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(state) = app.try_state::<AppState>() {
            let settings = state.settings.get();
            // The speech model already loaded for dictation; an open model only.
            match state.speech.backend_for(&settings.speech_engine) {
                Ok(backend @ crate::speech::Backend::Open(_)) => {
                    let mic = EngineMic { app: app.clone(), backend, locale: settings.language.clone() };
                    let ctl = AppControl { app: app.clone(), generation };
                    let dir = state.speech.audio_dir().to_path_buf();
                    let hand = app.clone();
                    run(&mic, &ctl, &dir, Timing::default(), move |h| deliver(&hand, h)).await;
                    break;
                }
                _ => {
                    if GENERATION.load(Ordering::SeqCst) != generation {
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
        if GENERATION.load(Ordering::SeqCst) == generation {
            RUNNING.store(false, Ordering::SeqCst);
        }
    });
}

/// Whether what was heard may change the bubble. The wake word alone ("Flow
/// is listening") and its timeout never replace or hide a bubble that
/// carries a heard request's Stop button.
fn may_use_bubble(heard: &Heard, stop_on_bubble: bool) -> bool {
    !(stop_on_bubble && matches!(heard, Heard::Listening | Heard::ListeningEnded))
}

/// What the app does with what was heard. Never logs the words.
fn deliver(app: &AppHandle, heard: Heard) {
    let Some(state) = app.try_state::<AppState>() else { return };
    let flow = crate::brand::assistant_name();
    match heard {
        // The bubble shows a heard request with its Stop button: that stays (L13 c).
        Heard::Listening | Heard::ListeningEnded if !may_use_bubble(&heard, crate::wake::heard_on_bubble()) => {}
        Heard::Listening => {
            state.bubble.finish(crate::bubble::BubbleState::Inserted, Some(format!("{flow} is listening. Say what you need.")), Duration::from_millis(rules::FOLLOW_UP_MS));
            crate::dictation::play(&state, "start");
        }
        Heard::ListeningEnded => state.bubble.hide(),
        Heard::Request { request, code } => {
            log::info!("wake word heard; a request for {flow}");
            crate::wake::hand_heard(app, request, code);
        }
    }
}

/// A dictation is about to start: the listener's piece ends now and its file
/// is deleted, so the dictation never finds the engine busy.
pub async fn yield_mic(state: &AppState) {
    yield_piece(|id| async move { state.speech.cancel_piece(&id).await }, state.speech.audio_dir()).await;
}

/// `yield_mic` with the engine's cancel passed in: ends the piece open right
/// now, deletes its audio, and takes it off the list of pieces on disk.
async fn yield_piece<F, Fut>(cancel: F, dir: &Path)
where
    F: FnOnce(String) -> Fut,
    Fut: Future<Output = PathBuf>,
{
    let open = OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(id) = open {
        let path = cancel(id.clone()).await;
        let _ = std::fs::remove_file(&path);
        unregister(dir, &id);
    }
}

/// At launch: deletes pieces a crash left behind, and starts the listener
/// when the user turned it on before.
pub fn start_at_launch(app: &AppHandle) {
    let _ = APP.set(app.clone());
    if let Some(state) = app.try_state::<AppState>() {
        let n = sweep(state.speech.audio_dir());
        if n > 0 {
            log::info!("deleted {n} listening piece(s) left from the last run");
        }
    }
    settings_changed(app);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    /// Everything logged while the tests run. One capture serves the whole
    /// test binary (the `log` crate takes one logger per process), so this is
    /// the same one the other tests use; a second one here would lose the
    /// race to be installed and capture nothing.
    fn logged() -> String {
        crate::code::premium::tests::captured_logs().join("\n")
    }

    /// A speech engine in memory. Each piece is a real WAV file in a temporary folder;
    /// `lose_session` makes every cancel behave as if a dictation had ended the
    /// session first (the engine answers `unknown_session` and no path).
    struct FakeMic {
        dir: PathBuf,
        /// Words the model "hears", one per piece, in order.
        words: Mutex<Vec<String>>,
        starts: AtomicUsize,
        /// Pieces handed out: each start and each cut.
        pieces: AtomicUsize,
        /// Whether the microphone indicator was on at each cut.
        on_at_cuts: Mutex<Vec<bool>>,
        fail_start: AtomicBool,
        lose_session: bool,
        speech: bool,
        /// The engine can cut a recording (`audio.split`); false is an older engine.
        cuts: bool,
    }

    impl FakeMic {
        fn new(dir: &Path, words: &[&str]) -> FakeMic {
            FakeMic {
                dir: dir.to_path_buf(),
                words: Mutex::new(words.iter().rev().map(|w| w.to_string()).collect()),
                starts: AtomicUsize::new(0),
                pieces: AtomicUsize::new(0),
                on_at_cuts: Mutex::new(Vec::new()),
                fail_start: AtomicBool::new(false),
                lose_session: false,
                speech: true,
                cuts: true,
            }
        }
    }

    impl Mic for FakeMic {
        async fn start(&self) -> Result<String, String> {
            if self.fail_start.load(Ordering::SeqCst) {
                return Err("busy".into());
            }
            let n = self.starts.fetch_add(1, Ordering::SeqCst);
            self.pieces.fetch_add(1, Ordering::SeqCst);
            let id = format!("0000{n:04}-aaaa-bbbb");
            crate::audio::write_wav(&self.dir.join(format!("{id}.wav")), &vec![0.1f32; 2 * RATE]).unwrap();
            Ok(id)
        }
        async fn split(&self, id: &str) -> Option<PathBuf> {
            if !self.cuts {
                return None;
            }
            self.on_at_cuts.lock().unwrap().push(super::mic().listening);
            let n = self.pieces.fetch_add(1, Ordering::SeqCst);
            let path = self.dir.join(format!("{id}-{n}.wav"));
            crate::audio::write_wav(&path, &vec![0.1f32; 2 * RATE]).unwrap();
            Some(path)
        }
        async fn cancel(&self, id: &str) -> PathBuf {
            let path = self.dir.join(format!("{id}.wav"));
            if self.lose_session {
                // unknown_session: no path in the answer; the file is still where the engine wrote it.
                return self.dir.join(format!("{id}.wav"));
            }
            path
        }
        async fn segments(&self, samples: Vec<f32>) -> Option<Vec<(usize, usize)>> {
            Some(if self.speech { vec![(0, samples.len() / 4)] } else { Vec::new() })
        }
        async fn transcribe(&self, _samples: Vec<f32>) -> Result<String, String> {
            Ok(self.words.lock().unwrap().pop().unwrap_or_default())
        }
    }

    struct Ctl {
        pieces_left: AtomicUsize,
        dictating: AtomicBool,
        present: AtomicBool,
        speaking: AtomicBool,
        how: WakeListening,
    }

    impl Control for Ctl {
        fn running(&self) -> bool {
            self.pieces_left.load(Ordering::SeqCst) > 0
        }
        fn dictating(&self) -> bool {
            self.dictating.load(Ordering::SeqCst)
        }
        fn present(&self) -> bool {
            self.present.load(Ordering::SeqCst)
        }
        fn speaking(&self) -> bool {
            self.speaking.load(Ordering::SeqCst)
        }
        fn listening(&self) -> WakeListening {
            self.how
        }
        fn wake_word(&self) -> String {
            "Hey Flow".into()
        }
    }

    fn temp() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-listen-{}", crate::db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fast() -> Timing {
        Timing { piece: Duration::from_millis(20), poll: Duration::from_millis(5), tick: Duration::from_millis(2) }
    }

    /// Runs the loop for `pieces` pieces, with a deadline so it can never hang.
    fn run_pieces(mic: &FakeMic, pieces: usize) -> Vec<Heard> {
        let ctl = Arc::new(Ctl {
            pieces_left: AtomicUsize::new(pieces),
            dictating: AtomicBool::new(false),
            present: AtomicBool::new(true),
            speaking: AtomicBool::new(false),
            how: WakeListening::Continuous,
        });
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let c = ctl.clone();
        let pieces_before = mic.pieces.load(Ordering::SeqCst);
        tauri::async_runtime::block_on(async {
            let stopper = async {
                while mic.pieces.load(Ordering::SeqCst) < pieces_before + pieces {
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
                c.pieces_left.store(0, Ordering::SeqCst);
            };
            let looped = run(mic, ctl.as_ref(), &mic.dir, fast(), move |h| sink.lock().unwrap().push(h));
            let both = async { tokio::join!(looped, stopper) };
            tokio::time::timeout(Duration::from_secs(10), both).await.expect("the loop ends");
        });
        seen.lock().unwrap().clone()
    }

    fn wavs(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
    }

    /// The microphone counters are global: the tests that open pieces run one at a time.
    static SERIAL: Mutex<()> = Mutex::new(());

    #[test]
    fn listen_loop_leaves_no_audio_and_never_logs_the_words() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let _ = logged();
        let dir = temp();
        let mut mic = FakeMic::new(&dir, &["my bank pin is secret-words-1234", "Hey Flow, open Safari-canary-9d2"]);
        mic.lose_session = true;
        let heard = run_pieces(&mic, 4);
        assert!(wavs(&dir).is_empty(), "no piece is left on disk: {:?}", wavs(&dir));
        assert!(heard.iter().any(|h| matches!(h, Heard::Request { request, .. } if request.contains("Safari-canary-9d2"))), "{heard:?}");
        // A canary line proves the capture is the logger in use: without it this test could not fail.
        log::info!("listen-test-canary-7f3a: the loop ran");
        let logged = logged();
        assert!(logged.contains("listen-test-canary-7f3a"), "the capture did not record a line logged just now, so it proves nothing about the words");
        assert!(!logged.contains("secret-words-1234") && !logged.contains("Safari-canary-9d2"), "the words are never logged");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Check 10.4, the listener's half: on the 8 GB profile the listener
    /// runs gated. The voice gate must hear real speech before the
    /// recognizer starts, the recognizer runs once after the speech ends, and
    /// without the gate model it still never recognizes quiet audio.
    #[test]
    fn profile_is_followed_the_listener_runs_gated_on_the_8_gb_profile() {
        use flowship_core::device::{Power, fixtures};
        let neo = fixtures::mac("Apple A18 Pro", 8, 6, Power::Battery);
        let big = fixtures::mac("Apple M3", 16, 8, Power::Plugged);
        let settings_for = |p: crate::settings::device::Preference| {
            let mut s = crate::settings::Settings::default();
            s.device.preference = Some(p);
            s
        };
        use crate::settings::device::Preference;
        for p in [Preference::Quality, Preference::Balanced, Preference::Battery] {
            assert_eq!(crate::device::profile_on(&neo, &settings_for(p)).wake, WakeListening::Gated, "{p:?}");
        }
        let roomy = crate::device::profile_on(&big, &settings_for(Preference::Balanced)).wake;
        assert_eq!(roomy, WakeListening::Continuous, "a 16 GB Mac is not gated, so the way really comes from the device");

        /// What the voice gate finds in one piece (None: no gate model loaded).
        type Found = Option<Vec<(usize, usize)>>;
        /// A gate with a script: what it finds in each piece. Counts the recognizer's runs.
        struct Gate {
            finds: Mutex<Vec<Found>>,
            recognized: AtomicUsize,
        }
        impl Mic for Gate {
            async fn start(&self) -> Result<String, String> {
                Err("not used".into())
            }
            async fn cancel(&self, _: &str) -> PathBuf {
                PathBuf::new()
            }
            async fn segments(&self, _: Vec<f32>) -> Option<Vec<(usize, usize)>> {
                self.finds.lock().unwrap().remove(0)
            }
            async fn transcribe(&self, _: Vec<f32>) -> Result<String, String> {
                self.recognized.fetch_add(1, Ordering::SeqCst);
                Ok("Hey Flow, open the notes app".into())
            }
        }
        let gate = |finds: Vec<Found>| Gate { finds: Mutex::new(finds), recognized: AtomicUsize::new(0) };
        let neo_way = crate::device::profile_on(&neo, &settings_for(Preference::Balanced)).wake;
        let quiet = vec![0.0f32; 2 * RATE];
        tauri::async_runtime::block_on(async {
            // A click (0.1 s): the recognizer does not start on the 8 GB profile.
            let mic = gate(vec![Some(vec![(0, RATE / 10)])]);
            assert_eq!(Pieces::new(neo_way).feed(&mic, quiet.clone(), "Hey Flow").await, None);
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 0, "gated: a click is not speech");
            // The same click on the roomy Mac does start it.
            let mic = gate(vec![Some(vec![(0, RATE / 10)])]);
            let _ = Pieces::new(roomy).feed(&mic, quiet.clone(), "Hey Flow").await;
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 1, "continuous: any speech goes to the recognizer");
            // Speech that runs to the end of the piece: gathered, not recognized yet. Then quiet: recognized once.
            let mic = gate(vec![Some(vec![(RATE, 2 * RATE)]), Some(vec![(RATE, 2 * RATE + RATE / 2)])]);
            let mut pieces = Pieces::new(neo_way);
            assert_eq!(pieces.feed(&mic, quiet.clone(), "Hey Flow").await, None, "still talking");
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 0, "the recognizer waits for the end of the speech");
            assert!(matches!(pieces.feed(&mic, quiet.clone(), "Hey Flow").await, Some(Heard::Request { .. })));
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 1, "once, after the speech ended");
            // No gate model loaded: quiet audio is still never recognized on the 8 GB profile,
            let mic = gate(vec![None]);
            assert_eq!(Pieces::new(neo_way).feed(&mic, quiet.clone(), "Hey Flow").await, None);
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 0, "gated without the gate model: the loudness gate decides");
            // and loud audio is, so the wake word keeps working there.
            let mut loud = quiet.clone();
            for x in &mut loud[RATE / 4..RATE] {
                *x = 0.2;
            }
            let mic = gate(vec![None]);
            assert!(matches!(Pieces::new(neo_way).feed(&mic, loud, "Hey Flow").await, Some(Heard::Request { .. })));
            // Without a gate the roomy Mac recognizes every piece, quiet or not.
            let mic = gate(vec![None]);
            let _ = Pieces::new(roomy).feed(&mic, quiet.clone(), "Hey Flow").await;
            assert_eq!(mic.recognized.load(Ordering::SeqCst), 1);
        });
        // The loop asks the profile for each piece, and the app's answer is the device profile's.
        let ctl = Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(true), speaking: AtomicBool::new(false), how: neo_way };
        assert_eq!(ctl.listening(), WakeListening::Gated);
        let settings = crate::settings::Settings::default();
        assert_eq!(crate::device::wake_listening(&settings), crate::device::profile(&settings).wake);
    }

    #[test]
    fn listen_wake_word_alone_never_replaces_a_stop_button() {
        for heard in [Heard::Listening, Heard::ListeningEnded] {
            assert!(!may_use_bubble(&heard, true), "{heard:?} while a heard request shows its Stop button");
            assert!(may_use_bubble(&heard, false), "{heard:?} with the bubble free");
        }
        // A request is never shown by `deliver` itself: it goes to the heard flow, which drops it while the slot is taken.
        assert!(may_use_bubble(&Heard::Request { request: "open Safari".into(), code: false }, true));
        let source: String = include_str!("listen.rs").split("mod tests").next().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(source.contains("Heard::Listening | Heard::ListeningEnded if !may_use_bubble(&heard, crate::wake::heard_on_bubble()) => {}"));
    }

    #[test]
    fn listen_does_not_hear_while_flow_speaks() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp();
        let mic = FakeMic::new(&dir, &["Hey Flow, delete everything"]);
        let ctl = Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(true), speaking: AtomicBool::new(true), how: WakeListening::Continuous };
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = heard.clone();
        tauri::async_runtime::block_on(async {
            let _ = tokio::time::timeout(Duration::from_millis(80), run(&mic, &ctl, &dir, fast(), move |h| sink.lock().unwrap().push(h))).await;
        });
        assert_eq!(mic.starts.load(Ordering::SeqCst), 0, "no piece is recorded while Flow speaks");
        assert!(heard.lock().unwrap().is_empty(), "Flow's own voice is never a request");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A dictation that starts while the listener records: the piece ends at
    /// once, its audio is deleted, and nothing of it is left on disk or heard.
    #[test]
    fn listen_yield_mic_for_a_dictation_leaves_no_audio() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp();
        let engine = FakeMic::new(&dir, &["Hey Flow, read my mail"]);
        let cancel = &engine;
        let ctl = Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(true), speaking: AtomicBool::new(false), how: WakeListening::Continuous };
        let heard = Arc::new(Mutex::new(Vec::new()));
        let sink = heard.clone();
        // One long piece, so the dictation arrives in the middle of it.
        let timing = Timing { piece: Duration::from_secs(5), poll: Duration::from_millis(5), tick: Duration::from_millis(2) };
        let yielded = tauri::async_runtime::block_on(async {
            let dictation = async {
                // Wait for the piece to be open and on the list of pieces on disk.
                for _ in 0..500 {
                    if OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(2)).await;
                }
                let open = OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let on_disk = wavs(&dir);
                // The dictation takes the microphone: `yield_mic`, with the fake engine's cancel.
                yield_piece(|id| async move { cancel.cancel(&id).await }, &dir).await;
                let after = wavs(&dir);
                ctl.dictating.store(true, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(40)).await;
                ctl.pieces_left.store(0, Ordering::SeqCst);
                (open, on_disk, after)
            };
            let looped = run(&engine, &ctl, &dir, timing, move |h| sink.lock().unwrap().push(h));
            tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(looped, dictation).1 }).await.expect("the loop ends")
        });
        let (open, on_disk, after) = yielded;
        let id = open.expect("a piece was open when the dictation started");
        assert!(on_disk.iter().any(|f| f == &format!("{id}.wav")) && on_disk.iter().any(|f| f == REGISTRY), "the piece and its registry line were on disk: {on_disk:?}");
        assert!(after.is_empty(), "yield_mic deleted the audio and the registry line at once: {after:?}");
        assert!(wavs(&dir).is_empty(), "and nothing is left after the loop: {:?}", wavs(&dir));
        assert!(OPEN_PIECE.lock().unwrap_or_else(|e| e.into_inner()).is_none());
        assert!(heard.lock().unwrap().is_empty(), "the interrupted piece is never judged");
        assert!(!mic().listening, "the indicator is off");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The microphone opens once and stays on while the listener hears: the
    /// recording is cut into pieces, never closed and opened again, so the
    /// indicator does not flicker and no piece waits for the device to wake.
    #[test]
    fn listen_keeps_one_recording_open_and_cuts_it_into_pieces() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        change_mic(|c| *c = Counts::default());
        let dir = temp();
        let mic = FakeMic::new(&dir, &["", "", "Hey Flow, open Safari"]);
        let heard = run_pieces(&mic, 5);
        assert_eq!(mic.starts.load(Ordering::SeqCst), 1, "one recording for every piece");
        let cuts = mic.on_at_cuts.lock().unwrap().clone();
        assert!(cuts.len() >= 4 && cuts.iter().all(|on| *on), "the indicator stayed on at every cut: {cuts:?}");
        assert!(heard.iter().any(|h| matches!(h, Heard::Request { request, .. } if request.contains("Safari"))), "{heard:?}");
        assert!(wavs(&dir).is_empty(), "every piece and the recording itself are deleted: {:?}", wavs(&dir));
        assert!(!super::mic().listening, "off once the listener stops");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An engine without `audio.split`: each piece is a recording of its own, as before.
    #[test]
    fn listen_without_cuts_records_each_piece_on_its_own() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        change_mic(|c| *c = Counts::default());
        let dir = temp();
        let mut mic = FakeMic::new(&dir, &["", "Hey Flow, open Safari"]);
        mic.cuts = false;
        let heard = run_pieces(&mic, 3);
        assert!(mic.starts.load(Ordering::SeqCst) >= 3, "a recording per piece");
        assert!(heard.iter().any(|h| matches!(h, Heard::Request { request, .. } if request.contains("Safari"))), "{heard:?}");
        assert!(wavs(&dir).is_empty(), "{:?}", wavs(&dir));
        assert!(!super::mic().listening);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn listen_sweep_deletes_pieces_a_crash_left_behind() {
        let dir = temp();
        std::fs::write(dir.join("0000abcd-1.wav"), b"x").unwrap();
        std::fs::write(dir.join("0000abcd-1-7.wav"), b"x").unwrap();
        std::fs::write(dir.join("keep-me.wav"), b"x").unwrap();
        std::fs::write(dir.join("0000abcd-1-notes.wav"), b"x").unwrap();
        register(&dir, "0000abcd-1");
        register(&dir, "../../escape");
        assert_eq!(sweep(&dir), 2, "the recording and its cut piece");
        std::fs::remove_file(dir.join("0000abcd-1-notes.wav")).unwrap();
        let left = wavs(&dir);
        assert_eq!(left, vec!["keep-me.wav".to_string()], "only listed pieces, and no paths outside the folder");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn listen_request_is_everything_until_the_speaker_stops() {
        // Speech to the end of the piece: the loop gathers more pieces before it judges.
        let mut p = Pieces::default();
        struct Talking(AtomicUsize);
        impl Mic for Talking {
            async fn start(&self) -> Result<String, String> {
                Ok(String::new())
            }
            async fn cancel(&self, _id: &str) -> PathBuf {
                PathBuf::new()
            }
            async fn segments(&self, samples: Vec<f32>) -> Option<Vec<(usize, usize)>> {
                // Talking through the first three pieces, then a long pause.
                let n = self.0.fetch_add(1, Ordering::SeqCst);
                Some(if n < 2 { vec![(0, samples.len())] } else { vec![(0, samples.len() - RATE)] })
            }
            async fn transcribe(&self, samples: Vec<f32>) -> Result<String, String> {
                Ok(if samples.len() >= 3 * RATE { "Hey Flow, close all windows except Safari".into() } else { "Hey Flow, close all windows".into() })
            }
        }
        let mic = Talking(AtomicUsize::new(0));
        tauri::async_runtime::block_on(async {
            assert_eq!(p.feed(&mic, vec![0.0; RATE], "Hey Flow").await, None, "still talking");
            assert_eq!(p.feed(&mic, vec![0.0; RATE], "Hey Flow").await, None, "still talking");
            match p.feed(&mic, vec![0.0; 2 * RATE], "Hey Flow").await {
                Some(Heard::Request { request, .. }) => assert!(request.ends_with("except Safari"), "{request}"),
                other => panic!("{other:?}"),
            }
        });
    }

    #[test]
    fn listen_stops_while_the_user_is_away_or_dictating() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp();
        let mic = FakeMic::new(&dir, &[]);
        let ctl = Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(false), speaking: AtomicBool::new(false), how: WakeListening::Continuous };
        tauri::async_runtime::block_on(async {
            let looped = run(&mic, &ctl, &dir, fast(), |_| {});
            let _ = tokio::time::timeout(Duration::from_millis(60), looped).await;
        });
        assert_eq!(mic.starts.load(Ordering::SeqCst), 0, "no microphone while the screen is locked");
        ctl.present.store(true, Ordering::SeqCst);
        ctl.dictating.store(true, Ordering::SeqCst);
        tauri::async_runtime::block_on(async {
            let looped = run(&mic, &ctl, &dir, fast(), |_| {});
            let _ = tokio::time::timeout(Duration::from_millis(60), looped).await;
        });
        assert_eq!(mic.starts.load(Ordering::SeqCst), 0, "a dictation has the microphone");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn mic_state_is_on_whenever_the_microphone_is_open() {
        let closed = MicState::default();
        assert!(!closed.on());
        assert!(MicState { dictation: true, listening: false, task: false }.on());
        assert!(MicState { dictation: false, listening: true, task: false }.on());
        assert!(MicState { dictation: false, listening: false, task: true }.on(), "Flow listening during a task is the microphone open too");
        assert_eq!(MicState { dictation: false, listening: true, task: false }.label("FlowShip", "Hey Flow"), "FlowShip: listening for \"Hey Flow\"");
        let flow = crate::brand::assistant_name();
        assert_eq!(MicState { dictation: false, listening: true, task: true }.label("FlowShip", "Hey Flow"), format!("FlowShip: listening while {flow} works"));
        assert_eq!(MicState { dictation: true, listening: false, task: true }.label("FlowShip", "Hey Flow"), "FlowShip: recording");
        assert_eq!(closed.label("FlowShip", "Hey Flow"), "FlowShip");
        let json = serde_json::to_value(MicState { dictation: false, listening: true, task: false }).unwrap();
        assert_eq!(json, serde_json::json!({ "dictation": false, "listening": true, "task": false }));
    }

    #[test]
    fn mic_state_follows_open_and_close_counted() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        change_mic(|c| *c = Counts::default());
        listening_opened();
        assert!(mic().on());
        // A quick off and on: the old loop's close comes after the new loop's open.
        listening_opened();
        listening_closed();
        assert!(mic().listening, "still on: the new loop's piece is open");
        listening_closed();
        assert!(!mic().on(), "off when it is closed");
        listening_closed();
        assert!(!mic().on(), "an extra close never goes below zero");
        change_mic(|c| c.dictation = 1);
        assert!(mic().on());
        change_mic(|c| c.dictation = 0);
        assert!(!mic().on());
    }

    #[test]
    fn mic_state_through_the_loop_when_the_engine_fails_or_hangs() {
        let _g = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        change_mic(|c| *c = Counts::default());
        let dir = temp();
        // A start that fails: the microphone never shows open.
        let failing = FakeMic::new(&dir, &[]);
        failing.fail_start.store(true, Ordering::SeqCst);
        let ctl = Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(true), speaking: AtomicBool::new(false), how: WakeListening::Continuous };
        tauri::async_runtime::block_on(async {
            let _ = tokio::time::timeout(Duration::from_millis(50), run(&failing, &ctl, &dir, fast(), |_| {})).await;
        });
        assert!(!mic().listening);
        // A start that never returns: still not shown open, and the loop can be dropped.
        struct Hangs;
        impl Mic for Hangs {
            async fn start(&self) -> Result<String, String> {
                std::future::pending().await
            }
            async fn cancel(&self, _: &str) -> PathBuf {
                PathBuf::new()
            }
            async fn segments(&self, _: Vec<f32>) -> Option<Vec<(usize, usize)>> {
                None
            }
            async fn transcribe(&self, _: Vec<f32>) -> Result<String, String> {
                Ok(String::new())
            }
        }
        tauri::async_runtime::block_on(async {
            let _ = tokio::time::timeout(Duration::from_millis(50), run(&Hangs, &ctl, &dir, fast(), |_| {})).await;
        });
        assert!(!mic().listening);
        // A working loop: open while a piece records, closed after it stops.
        let mic_ok = FakeMic::new(&dir, &[]);
        let ctl2 =
            Arc::new(Ctl { pieces_left: AtomicUsize::new(1), dictating: AtomicBool::new(false), present: AtomicBool::new(true), speaking: AtomicBool::new(false), how: WakeListening::Continuous });
        let c2 = ctl2.clone();
        let seen_open = Arc::new(AtomicBool::new(false));
        let s = seen_open.clone();
        tauri::async_runtime::block_on(async {
            let watch = async {
                for _ in 0..200 {
                    if mic().listening {
                        s.store(true, Ordering::SeqCst);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                c2.pieces_left.store(0, Ordering::SeqCst);
            };
            let _ = tokio::time::timeout(Duration::from_secs(5), async { tokio::join!(run(&mic_ok, ctl2.as_ref(), &dir, fast(), |_| {}), watch) }).await;
        });
        assert!(seen_open.load(Ordering::SeqCst), "on while the piece is open");
        assert!(!mic().listening, "off after the loop stopped");
        assert!(wavs(&dir).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn listen_cannot_be_turned_on_where_the_lock_check_is_missing() {
        let mut settings = crate::settings::Settings::default();
        settings.triggers.listen = true;
        let room = crate::device::allows_wake_listening(&settings);
        assert!(!can_listen_on(&settings, false), "no lock check, no listener");
        assert_eq!(can_listen_on(&settings, true), room);
        assert_eq!(unavailable(false), Some(NO_LOCK_CHECK));
        assert_eq!(unavailable(true), None);
        // Both systems check the lock screen now (Windows since part B: the session's lock and connection state).
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            assert!(crate::platform::user_presence_known(), "macOS and Windows check the lock screen");
            assert_eq!(wanted(&settings), room, "so only the device decides");
        }
    }

    #[test]
    fn listen_wake_word_alone_shows_listening_then_hides() {
        let mut p = Pieces::default();
        let dir = temp();
        let mic = FakeMic::new(&dir, &["Hey Flow."]);
        tauri::async_runtime::block_on(async {
            assert_eq!(p.feed(&mic, vec![0.0; RATE], "Hey Flow").await, Some(Heard::Listening));
        });
        p.epoch -= Duration::from_millis(rules::FOLLOW_UP_MS + 1_000);
        let quiet = FakeMic { speech: false, ..FakeMic::new(&dir, &[]) };
        tauri::async_runtime::block_on(async {
            assert_eq!(p.feed(&quiet, vec![0.0; RATE], "Hey Flow").await, Some(Heard::ListeningEnded));
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A recorded "Hey Flow" phrase through the voice gate and the speech model on this Mac.
    /// Needs the open speech model in ~/Library/Application Support/FlowShip/models.
    #[cfg(all(target_os = "macos", feature = "open-asr"))]
    #[test]
    #[ignore]
    fn wake_audio_opens_the_assistant_on_this_mac() {
        use crate::engine::Engine;
        use crate::speech::{Backend, Speech, SpeechSink};
        let models_dir =
            std::env::var_os("FLOWSHIP_MODELS_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap()).join("Library/Application Support/FlowShip/models"));
        let model = crate::settings::PARAKEET_V2;
        assert!(crate::models::ready_path(&models_dir, model).is_some(), "download {model} first");
        let dir = temp();
        let say = |name: &str, text: &str| -> Vec<f32> {
            let aiff = dir.join(format!("{name}.aiff"));
            let wav = dir.join(format!("{name}.wav"));
            assert!(std::process::Command::new("say").args(["-v", "Samantha", "-o"]).arg(&aiff).arg(text).status().unwrap().success());
            assert!(std::process::Command::new("afconvert").args(["--no-filler", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1"]).arg(&aiff).arg(&wav).status().unwrap().success());
            crate::audio::read_wav(&wav).unwrap()
        };
        let mut wake = say("wake", "Hey Flow, open Safari and check the weather.");
        wake.extend(vec![0.0f32; RATE * 2]);
        let mut other = say("other", "I will send the slides to the team after lunch.");
        other.extend(vec![0.0f32; RATE * 2]);
        let work = dir.clone();
        tauri::async_runtime::block_on(async move {
            let engine = Engine::start(work.clone());
            let sink: SpeechSink = std::sync::Arc::new(|_| {});
            let speech = Speech::new(engine.clone(), models_dir, work.clone(), sink);
            speech.reload(model).await.expect("the model loads");
            struct Real<'a>(&'a Speech);
            impl Mic for Real<'_> {
                async fn start(&self) -> Result<String, String> {
                    Err("not used".into())
                }
                async fn cancel(&self, _: &str) -> PathBuf {
                    PathBuf::new()
                }
                async fn segments(&self, samples: Vec<f32>) -> Option<Vec<(usize, usize)>> {
                    self.0.voice_segments(samples).await
                }
                async fn transcribe(&self, samples: Vec<f32>) -> Result<String, String> {
                    self.0.transcribe_samples(Backend::Open(crate::settings::PARAKEET_V2), samples, "en-US").await.map_err(|_| "failed".into())
                }
            }
            let mic = Real(&speech);
            let mut pieces = Pieces::default();
            assert_eq!(pieces.feed(&mic, vec![0.0f32; RATE * 2], "Hey Flow").await, None, "the gate stops silence");
            let mut pieces = Pieces::default();
            assert_eq!(pieces.feed(&mic, other, "Hey Flow").await, None, "speech without the wake word is dropped");
            let mut pieces = Pieces::default();
            match pieces.feed(&mic, wake, "Hey Flow").await {
                Some(Heard::Request { request, .. }) => {
                    // Lengths only: what was heard is never printed.
                    println!("request: {} characters, {} words", request.chars().count(), request.split_whitespace().count());
                    assert!(request.to_lowercase().contains("safari"), "the request did not name Safari ({} characters)", request.chars().count());
                }
                other => panic!("the wake word was not heard: {other:?}"),
            }
            engine.shutdown();
            speech.shutdown();
        });
        std::fs::remove_dir_all(&dir).ok();
    }
}
