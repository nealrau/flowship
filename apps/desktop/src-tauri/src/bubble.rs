//! The speech bubble: the snapshot the UI renders (`BubbleSnapshot` in
//! bridge/types.ts), the "bubble" event, and showing or hiding the overlay
//! window. Overlay calls run on the main thread.

use crate::db::AppRef;
use crate::settings::BubbleMode;
use serde::Serialize;

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const LABEL: &str = "bubble";
pub const WIDTH: f64 = 380.0;
pub const HEIGHT: f64 = 140.0;
/// The window while the live transcript is on: a 400 px popup with a header
/// row, a three-line box and a row of buttons needs about 402 by 170 with its
/// tail and shadow and the page's own 12 px bottom padding (`LIVE_LAYOUT` in
/// components/speech-bubble.tsx, checked by a fit test). The window itself sits
/// `BUBBLE_GAP` (8 px) above the Dock on macOS (platform/macos/overlay.rs).
/// One fixed size for as long as the setting is on, so the window never
/// resizes while it is on screen.
pub const LIVE_WIDTH: f64 = 440.0;
pub const LIVE_HEIGHT: f64 = 200.0;
/// How long a final state with a transcript stays at least, so the words can
/// flow in and the struck ones be read. The text was inserted before; nothing
/// waits for this.
pub const TRANSCRIPT_HOLD: Duration = Duration::from_millis(2400);
/// How long the window stays after the bubble is hidden, so its pixel out
/// (100 ms in the page, `POPUP_WINDOW_HIDE_MS` in components/popup-motion.tsx)
/// can play. Never more than 120 ms. A new show in this time keeps the window.
pub const LEAVE_MS: u64 = 120;
/// How often the pointer is checked while the popup has buttons (as the agent overlay does).
const POINTER_POLL: Duration = Duration::from_millis(50);
// The page's pixel out takes two 50 ms frames; the window waits for them, and never more than 120 ms.
const _: () = assert!(LEAVE_MS >= 100 && LEAVE_MS <= 120);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum BubbleState {
    #[default]
    Hidden,
    Listening,
    Handsfree,
    Command,
    Processing,
    Inserted,
    Copied,
    Cancelled,
    Error,
}

impl BubbleState {
    pub fn is_recording(self) -> bool {
        matches!(self, BubbleState::Listening | BubbleState::Handsfree | BubbleState::Command)
    }
}

/// What a button on an error does (`BubbleAction` in bridge/types.ts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActionKind {
    /// Download the speech model (`modelId`); its progress shows in Settings.
    Download,
    /// Load the speech model again and, when a recording was waiting, finish it.
    Retry,
    /// Stop a request the wake word listener heard before it runs (idea 1).
    StopHeard,
}

/// A button on the error bubble; the bubble calls `dictation_action` for it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BubbleAction {
    pub kind: ActionKind,
    /// The button's text.
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
}

/// What the person's voice is for, so the popup and the notch show it
/// unmistakably (`voice-mode.ts` maps it to an icon, a label and a tint).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceKind {
    /// Words typed where the cursor is (hold fn).
    #[default]
    Dictation,
    /// A request to Flow (fn + Control, or "Hey Flow" while dictating).
    Flow,
    /// An edit of the selected text by voice (fn + Option).
    Editing,
}

impl VoiceKind {
    fn is_dictation(&self) -> bool {
        *self == VoiceKind::Dictation
    }
}

/// The kind a state change leaves: a voice edit is Editing; anything else keeps the kind.
pub fn kind_after(state: BubbleState, kind: VoiceKind) -> VoiceKind {
    if state == BubbleState::Command { VoiceKind::Editing } else { kind }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BubbleSnapshot {
    pub state: BubbleState,
    /// What the voice is for: dictation (a new recording, left out), Flow, or editing.
    #[serde(skip_serializing_if = "VoiceKind::is_dictation")]
    pub kind: VoiceKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_app: Option<AppRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smart_label: Option<String>,
    /// A button on an error that fixes it (Download or Retry).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<BubbleAction>,
    /// The live transcript is on: the popup shows the transcript box.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live: bool,
    /// The text after each step that changed it, from what was heard to what
    /// is inserted (live transcript only). The last stage is the text inserted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<Vec<TranscriptStage>>,
    /// The words will appear while the person speaks (live words from the
    /// recognizer or the open model); without it they appear at the end.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub live_words: bool,
    /// The field is a password field: no word is ever sent, and `message` says so.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub secure: bool,
}

impl BubbleSnapshot {
    /// What the other windows get: everything but the transcript's stages,
    /// which only the popup shows (and only it listens to "bubble-popup").
    pub fn for_other_windows(&self) -> BubbleSnapshot {
        BubbleSnapshot { transcript: None, ..self.clone() }
    }
}

/// One step of a dictation (`TranscriptStage` in bridge/types.ts).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TranscriptStage {
    /// "heard", "wake word", or the edit (`flowship_core::pipeline::Stage::kind`, "polish", "prompt mode").
    pub kind: String,
    pub text: String,
}

impl TranscriptStage {
    pub fn new(kind: &str, text: impl Into<String>) -> TranscriptStage {
        TranscriptStage { kind: kind.to_string(), text: text.into() }
    }
}

/// A pending hide's ticket. It goes ahead only when no show came after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Ticket(u64);

/// What the bubble asks of the page, the window and the clock. `BubbleCore`
/// decides; `Bubble` carries these out.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Effect {
    /// Send the snapshot to the page.
    Emit(BubbleSnapshot),
    /// Give the window this size (only ever while it is ordered out).
    Resize(f64, f64),
    /// Put the window of this size in its place and order it in.
    OrderIn(f64, f64),
    /// Order the window out.
    OrderOut,
    /// The panel takes the mouse (true) or lets every click through (false).
    TakeClicks(bool),
    /// Watch the pointer while the popup is up, so the panel takes clicks only over its buttons.
    WatchPointer,
    /// Call `fire_hide` with this ticket after `LEAVE_MS`.
    HideWindowAfter(Ticket),
    /// Call `fire_hold` with this ticket after this long.
    HoldFor(Ticket, Duration),
}

/// The bubble's state and every decision about its window, with no window
/// calls in it, so the order of events can be tested.
///
/// Only a show cancels a pending hide: `shows` counts shows and nothing else
/// (a new target app, a note or the live words never do). The panel lets
/// clicks through from the moment a hide starts, since the leave is only
/// decoration, and takes them again on the next show.
#[derive(Debug)]
pub(crate) struct BubbleCore {
    snap: BubbleSnapshot,
    started: Option<Instant>,
    last_second: u64,
    mode: BubbleMode,
    /// Bumped by every show, and only by a show.
    shows: u64,
    /// The window is ordered in (or will be once the main thread gets to it).
    shown: bool,
    /// The panel takes the mouse.
    interactive: bool,
    /// The bubble shows something: a show came and no hide since.
    visible: bool,
    /// The live transcript is on.
    live: bool,
    /// The window's size now; it changes only while the window is out.
    size: (f64, f64),
    /// The recording's field is a password field: no word goes out.
    secure: bool,
    /// The popup's buttons, in the window's own points: the only places it takes clicks.
    hits: Vec<HitRect>,
    /// A pointer watcher runs (one at a time).
    watching: bool,
}

/// A button's rectangle in the popup window, in points from its top-left (`bubbleHits` in the page).
#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
pub struct HitRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl HitRect {
    fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

impl BubbleCore {
    pub(crate) fn new(mode: BubbleMode) -> BubbleCore {
        BubbleCore {
            snap: BubbleSnapshot::default(),
            started: None,
            last_second: u64::MAX,
            mode,
            shows: 0,
            shown: false,
            interactive: false,
            visible: false,
            live: false,
            size: (WIDTH, HEIGHT),
            secure: false,
            hits: Vec::new(),
            watching: false,
        }
    }

    /// Where the popup's buttons are now (the page tells on every change). With none, the panel never takes the mouse.
    pub(crate) fn set_hits(&mut self, rects: Vec<HitRect>) -> Vec<Effect> {
        self.hits = rects.into_iter().filter(|r| r.width > 0.0 && r.height > 0.0).take(8).collect();
        let mut out = Vec::new();
        if self.hits.is_empty() && self.interactive {
            self.interactive = false;
            out.push(Effect::TakeClicks(false));
        }
        if !self.hits.is_empty() && self.visible && self.shown && !self.watching {
            self.watching = true;
            out.push(Effect::WatchPointer);
        }
        out
    }

    /// The pointer, in the window's points (None when off the window or unknown): the panel takes
    /// clicks only while it is over a button, so every other click goes to the app under it.
    pub(crate) fn pointer_at(&mut self, at: Option<(f64, f64)>) -> Vec<Effect> {
        let over = self.visible && self.shown && at.is_some_and(|p| self.hits.iter().any(|r| r.contains(p)));
        if over == self.interactive {
            return Vec::new();
        }
        self.interactive = over;
        vec![Effect::TakeClicks(over)]
    }

    /// Whether the pointer watcher should keep going; it ends (and lets clicks through) once nothing is up.
    pub(crate) fn keep_watching(&mut self) -> bool {
        let keep = self.visible && self.shown && !self.hits.is_empty();
        if !keep {
            self.watching = false;
        }
        keep
    }

    /// The recording is for a password field: no live word, no transcript, and the popup says so at once.
    pub(crate) fn set_secure(&mut self, message: String) -> Vec<Effect> {
        self.secure = true;
        let mut out = Vec::new();
        self.change(
            |s| {
                s.partial = None;
                s.transcript = None;
                s.message = Some(message);
            },
            &mut out,
        );
        out
    }

    /// Whether the words will appear while the person speaks (the page picks its line from it).
    pub(crate) fn set_live_words(&mut self, live_words: bool) -> Vec<Effect> {
        let mut out = Vec::new();
        self.change(|s| s.live_words = live_words, &mut out);
        out
    }

    pub(crate) fn snapshot(&self) -> &BubbleSnapshot {
        &self.snap
    }

    #[cfg(test)]
    pub(crate) fn window_shown(&self) -> bool {
        self.shown
    }

    #[cfg(test)]
    pub(crate) fn takes_clicks(&self) -> bool {
        self.interactive
    }

    fn change(&mut self, f: impl FnOnce(&mut BubbleSnapshot), out: &mut Vec<Effect>) {
        f(&mut self.snap);
        self.snap.live = self.live && self.snap.state != BubbleState::Hidden;
        if !self.snap.live {
            self.snap.transcript = None;
        }
        // A password field: whatever was asked, no word goes out.
        self.snap.secure = self.secure && self.snap.state != BubbleState::Hidden;
        if self.secure {
            self.snap.partial = self.snap.partial.as_ref().map(|_| String::new());
            self.snap.transcript = None;
        }
        out.push(Effect::Emit(self.snap.clone()));
    }

    fn show(&mut self, out: &mut Vec<Effect>) {
        self.shows += 1;
        self.visible = true;
        if self.mode == BubbleMode::Never {
            return;
        }
        // No clicks yet: the panel takes them only while the pointer is over one of its buttons.
        if !self.hits.is_empty() && !self.watching {
            self.watching = true;
            out.push(Effect::WatchPointer);
        }
        let wanted = if self.live { (LIVE_WIDTH, LIVE_HEIGHT) } else { (WIDTH, HEIGHT) };
        if !self.shown && self.size != wanted {
            self.size = wanted;
            out.push(Effect::Resize(wanted.0, wanted.1));
        }
        self.shown = true;
        out.push(Effect::OrderIn(self.size.0, self.size.1));
    }

    /// A new recording: listening, with the target app and Smart mode label.
    pub(crate) fn begin(&mut self, target_app: Option<AppRef>, smart_label: Option<String>) -> Vec<Effect> {
        let mut out = Vec::new();
        self.started = Some(Instant::now());
        self.last_second = 0;
        self.secure = false;
        self.change(|s| *s = BubbleSnapshot { state: BubbleState::Listening, partial: Some(String::new()), elapsed_ms: Some(0), target_app, smart_label, ..BubbleSnapshot::default() }, &mut out);
        self.show(&mut out);
        out
    }

    pub(crate) fn set_target(&mut self, target_app: Option<AppRef>, smart_label: Option<String>) -> Vec<Effect> {
        let mut out = Vec::new();
        self.change(
            |s| {
                s.target_app = target_app;
                s.smart_label = smart_label;
            },
            &mut out,
        );
        out
    }

    pub(crate) fn set_state(&mut self, state: BubbleState) -> Vec<Effect> {
        let mut out = Vec::new();
        self.change(
            |s| {
                s.state = state;
                s.kind = kind_after(state, s.kind);
                s.message = None;
                s.action = None;
                if !state.is_recording() {
                    s.partial = None;
                    s.elapsed_ms = None;
                }
            },
            &mut out,
        );
        if state != BubbleState::Hidden {
            self.show(&mut out);
        }
        out
    }

    /// The recording turned to Flow (fn + Control, or "Hey Flow" mid-utterance).
    pub(crate) fn set_kind(&mut self, kind: VoiceKind) -> Vec<Effect> {
        let mut out = Vec::new();
        if self.snap.kind != kind {
            self.change(|s| s.kind = kind, &mut out);
        }
        out
    }

    pub(crate) fn set_message(&mut self, message: String) -> Vec<Effect> {
        let mut out = Vec::new();
        self.change(|s| s.message = Some(message), &mut out);
        out
    }

    pub(crate) fn set_partial(&mut self, text: String) -> Vec<Effect> {
        let mut out = Vec::new();
        // A password field never shows a word.
        if self.snap.state.is_recording() && !self.secure {
            self.change(|s| s.partial = Some(text), &mut out);
        }
        out
    }

    /// The elapsed time while recording, once per displayed second.
    pub(crate) fn tick(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        let Some(started) = self.started else { return out };
        let elapsed = started.elapsed().as_millis() as u64;
        let second = elapsed / 1000;
        if std::mem::replace(&mut self.last_second, second) == second || !self.snap.state.is_recording() {
            return out;
        }
        self.change(|s| s.elapsed_ms = Some(elapsed), &mut out);
        out
    }

    /// A final state shown for `hold`, then the bubble hides. Only a later
    /// show (a new state, or a newer final state) cancels the hold.
    pub(crate) fn finish(&mut self, state: BubbleState, message: Option<String>, action: Option<BubbleAction>, hold: Duration) -> Vec<Effect> {
        self.finish_words(state, message, action, hold, None)
    }

    /// A final state with the stages of what was said, for the live
    /// transcript. With the setting on and words to show, it stays at least
    /// `TRANSCRIPT_HOLD`; with the setting off the words are not sent at all.
    pub(crate) fn finish_words(&mut self, state: BubbleState, message: Option<String>, action: Option<BubbleAction>, hold: Duration, transcript: Option<Vec<TranscriptStage>>) -> Vec<Effect> {
        let mut out = Vec::new();
        self.started = None;
        let transcript = transcript.filter(|t| self.live && !self.secure && !t.is_empty());
        let hold = if transcript.is_some() { hold.max(TRANSCRIPT_HOLD) } else { hold };
        self.change(
            |s| {
                s.state = state;
                s.message = message;
                s.partial = None;
                s.elapsed_ms = None;
                s.action = action;
                s.transcript = transcript;
            },
            &mut out,
        );
        self.show(&mut out);
        out.push(Effect::HoldFor(Ticket(self.shows), hold));
        out
    }

    /// Hides the bubble: the page plays its leave at once, clicks go through
    /// at once, and the window goes `LEAVE_MS` later unless a show came.
    pub(crate) fn hide(&mut self) -> Vec<Effect> {
        let mut out = Vec::new();
        self.started = None;
        self.visible = false;
        self.secure = false;
        self.hits.clear();
        self.change(|s| *s = BubbleSnapshot::default(), &mut out);
        if self.interactive {
            self.interactive = false;
            out.push(Effect::TakeClicks(false));
        }
        if self.shown {
            out.push(Effect::HideWindowAfter(Ticket(self.shows)));
        }
        out
    }

    /// A hide's timer ran out. Runs on the main thread, so no show can come
    /// between this check and ordering the window out.
    pub(crate) fn fire_hide(&mut self, ticket: Ticket) -> Vec<Effect> {
        if ticket.0 != self.shows || !self.shown {
            return Vec::new();
        }
        self.shown = false;
        vec![Effect::OrderOut]
    }

    /// A final state's hold ran out: hide, unless a show came since.
    pub(crate) fn fire_hold(&mut self, ticket: Ticket) -> Vec<Effect> {
        if ticket.0 != self.shows || !self.visible {
            return Vec::new();
        }
        self.hide()
    }

    /// "always" currently behaves like "while-dictating": the bubble page has no
    /// resting state yet, and an empty interactive panel would block clicks.
    /// A change of mode while the bubble is hidden orders the window out at
    /// once, which cuts a leave that is still playing short; that is fine, the
    /// leave is only decoration.
    /// The live transcript on or off. The window takes its size at the next
    /// show while it is ordered out, never while it is on screen.
    pub(crate) fn set_live(&mut self, live: bool) {
        self.live = live;
    }

    pub(crate) fn set_mode(&mut self, mode: BubbleMode) -> Vec<Effect> {
        self.mode = mode;
        if (mode == BubbleMode::Never || self.snap.state == BubbleState::Hidden) && self.shown {
            self.shown = false;
            return vec![Effect::OrderOut];
        }
        Vec::new()
    }
}

pub struct Bubble {
    app: AppHandle,
    core: Mutex<BubbleCore>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Bubble {
    pub fn new(app: AppHandle, mode: BubbleMode) -> Bubble {
        Bubble { app, core: Mutex::new(BubbleCore::new(mode)) }
    }

    /// Runs one decision and carries out its effects while the state is
    /// locked, so the page and the main thread get them in decision order.
    fn with(&self, f: impl FnOnce(&mut BubbleCore) -> Vec<Effect>) {
        let mut core = lock(&self.core);
        let effects = f(&mut core);
        for effect in effects {
            self.apply(effect);
        }
    }

    pub fn set_mode(&self, mode: BubbleMode) {
        self.with(|c| c.set_mode(mode));
    }

    pub fn snapshot(&self) -> BubbleSnapshot {
        lock(&self.core).snapshot().clone()
    }

    /// A new recording: listening, with the target app and Smart mode label.
    pub fn begin(&self, target_app: Option<AppRef>, smart_label: Option<String>) {
        self.with(|c| c.begin(target_app, smart_label));
    }

    /// Fills in the target app once the field context has been read.
    pub fn set_target(&self, target_app: Option<AppRef>, smart_label: Option<String>) {
        self.with(|c| c.set_target(target_app, smart_label));
    }

    pub fn set_state(&self, state: BubbleState) {
        self.with(|c| c.set_state(state));
    }

    /// What the voice is for now (Flow after "Hey Flow" or fn + Control).
    pub fn set_kind(&self, kind: VoiceKind) {
        self.with(|c| c.set_kind(kind));
    }

    /// A note under the current state (time limit warning, device problem).
    pub fn set_message(&self, message: impl Into<String>) {
        let message = message.into();
        self.with(|c| c.set_message(message));
    }

    pub fn set_partial(&self, text: String) {
        self.with(|c| c.set_partial(text));
    }

    /// Updates the elapsed time while recording; emits once per displayed second.
    pub fn tick(&self) {
        self.with(BubbleCore::tick);
    }

    /// A final state shown for `hold`, then the bubble hides.
    pub fn finish(&self, state: BubbleState, message: Option<String>, hold: Duration) {
        self.with(|c| c.finish(state, message, None, hold));
    }

    /// A final state with what was said, step by step, for the live
    /// transcript. Called after the text is in: nothing waits for the page.
    pub fn finish_with_transcript(&self, state: BubbleState, message: Option<String>, hold: Duration, transcript: Vec<TranscriptStage>) {
        self.with(|c| c.finish_words(state, message, None, hold, Some(transcript)));
    }

    /// The live transcript on or off (Settings, Speech).
    pub fn set_live(&self, live: bool) {
        lock(&self.core).set_live(live);
    }

    /// The recording is for a password field: no word of it reaches the screen, and the popup says why.
    pub fn set_secure(&self, message: impl Into<String>) {
        let message = message.into();
        self.with(|c| c.set_secure(message));
    }

    /// Whether the words will appear while the person speaks.
    pub fn set_live_words(&self, live_words: bool) {
        self.with(|c| c.set_live_words(live_words));
    }

    /// Where the popup's buttons are (from the page).
    pub fn set_hits(&self, rects: Vec<HitRect>) {
        self.with(|c| c.set_hits(rects));
    }

    /// The pointer watcher: while the popup is up and has buttons, the panel takes clicks only over them.
    fn watch_pointer(&self) {
        let app = self.app.clone();
        let spawned = std::thread::Builder::new().name("bubble-pointer".into()).spawn(move || {
            loop {
                std::thread::sleep(POINTER_POLL);
                let Some(state) = app.try_state::<crate::state::AppState>() else { break };
                let at = app.get_webview_window(LABEL).and_then(|w| {
                    let scale = w.scale_factor().ok()?;
                    let origin = w.outer_position().ok()?.to_logical::<f64>(scale);
                    let (x, y) = crate::platform::pointer_location()?;
                    Some((x - origin.x, y - origin.y))
                });
                let bubble = &state.bubble;
                let mut core = lock(&bubble.core);
                if !core.keep_watching() {
                    let effects = core.pointer_at(None);
                    for e in effects {
                        bubble.apply(e);
                    }
                    break;
                }
                for e in core.pointer_at(at) {
                    bubble.apply(e);
                }
            }
        });
        if let Err(e) = spawned {
            log::debug!("could not watch the pointer for the bubble: {e}");
        }
    }

    pub fn error(&self, message: impl Into<String>) {
        self.finish(BubbleState::Error, Some(message.into()), Duration::from_millis(3500));
    }

    /// An error with a button that fixes it, shown long enough to reach it.
    pub fn error_with_action(&self, message: impl Into<String>, action: BubbleAction) {
        let message = message.into();
        self.with(|c| c.finish(BubbleState::Error, Some(message), Some(action), Duration::from_secs(8)));
    }

    /// The button on the error showing now, if any.
    pub fn action(&self) -> Option<BubbleAction> {
        let core = lock(&self.core);
        let snap = core.snapshot();
        (snap.state == BubbleState::Error).then(|| snap.action.clone()).flatten()
    }

    /// Hides the bubble: the page plays its pixel out at once, and the window
    /// goes `LEAVE_MS` later unless a show came meanwhile.
    pub fn hide(&self) {
        self.with(BubbleCore::hide);
    }

    /// The full snapshot goes to the popup only ("bubble-popup", which only it listens to); the
    /// other windows get it without the transcript's stages ("bubble").
    fn emit(&self, snap: &BubbleSnapshot) {
        if let Err(e) = self.app.emit("bubble-popup", snap) {
            log::debug!("bubble event failed: {e}");
        }
        if let Err(e) = self.app.emit("bubble", snap.for_other_windows()) {
            log::debug!("bubble event failed: {e}");
        }
    }

    fn on_main(&self, what: &'static str, f: impl FnOnce(tauri::WebviewWindow) + Send + 'static) {
        let app = self.app.clone();
        let result = self.app.run_on_main_thread(move || {
            if let Some(window) = app.get_webview_window(LABEL) {
                f(window);
            }
        });
        if let Err(e) = result {
            log::debug!("could not schedule {what}: {e}");
        }
    }

    fn apply(&self, effect: Effect) {
        match effect {
            Effect::Emit(snap) => self.emit(&snap),
            Effect::Resize(width, height) => self.on_main("sizing the bubble", move |window| {
                if let Err(e) = window.set_size(tauri::LogicalSize::new(width, height)) {
                    log::debug!("could not size the bubble: {e}");
                }
            }),
            Effect::OrderIn(width, height) => self.on_main("showing the bubble", move |window| {
                let (x, y) = crate::platform::bubble_position(width, height);
                if let Err(e) = window.set_position(tauri::LogicalPosition::new(x, y)) {
                    log::debug!("could not move the bubble: {e}");
                }
                if let Err(e) = crate::platform::show_overlay(&window) {
                    log::warn!("could not show the bubble: {e}");
                }
            }),
            Effect::OrderOut => self.on_main("hiding the bubble", |window| {
                if let Err(e) = crate::platform::hide_overlay(&window) {
                    log::debug!("could not hide the bubble: {e}");
                }
            }),
            Effect::TakeClicks(on) => self.on_main("the bubble's clicks", move |window| {
                if let Err(e) = crate::platform::set_bubble_interactive(&window, on) {
                    log::debug!("could not set the bubble's clicks: {e}");
                }
            }),
            Effect::HideWindowAfter(ticket) => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(LEAVE_MS)).await;
                    let main = app.clone();
                    // The check and the hide run together on the main thread.
                    let result = app.run_on_main_thread(move || {
                        if let Some(state) = main.try_state::<crate::state::AppState>() {
                            state.bubble.with(|c| c.fire_hide(ticket));
                        }
                    });
                    if let Err(e) = result {
                        log::debug!("could not schedule hiding the bubble: {e}");
                    }
                });
            }
            Effect::WatchPointer => self.watch_pointer(),
            Effect::HoldFor(ticket, hold) => {
                let app = self.app.clone();
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(hold).await;
                    if let Some(state) = app.try_state::<crate::state::AppState>() {
                        state.bubble.with(|c| c.fire_hold(ticket));
                    }
                });
            }
        }
    }
}

/// The popup page says where its buttons are, so the panel takes clicks only there.
#[tauri::command]
pub fn bubble_hits(state: tauri::State<'_, crate::state::AppState>, rects: Vec<HitRect>) {
    state.bubble.set_hits(rects);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn app() -> Option<AppRef> {
        Some(AppRef { name: "Notes".into(), bundle_id: "com.apple.Notes".into() })
    }

    /// The ticket of the window hide a hide asked for.
    fn hide_ticket(effects: &[Effect]) -> Ticket {
        effects
            .iter()
            .find_map(|e| match e {
                Effect::HideWindowAfter(t) => Some(*t),
                _ => None,
            })
            .expect("a hide asks for the window to go after the leave")
    }

    fn hold_ticket(effects: &[Effect]) -> Ticket {
        effects
            .iter()
            .find_map(|e| match e {
                Effect::HoldFor(t, _) => Some(*t),
                _ => None,
            })
            .expect("a final state holds")
    }

    #[test]
    fn voice_kind_says_dictating_flow_or_editing_and_a_new_recording_starts_as_dictating() {
        let mut c = BubbleCore::new(BubbleMode::Always);
        c.begin(None, None);
        assert_eq!(c.snapshot().kind, VoiceKind::Dictation);
        assert_eq!(serde_json::to_value(c.snapshot()).unwrap().get("kind"), None, "left out: the bridge reads it as dictation");
        // "Hey Flow" mid-utterance, or fn + Control: Flow, through processing.
        assert!(!c.set_kind(VoiceKind::Flow).is_empty());
        assert!(c.set_kind(VoiceKind::Flow).is_empty(), "no change, no update");
        c.set_state(BubbleState::Processing);
        assert_eq!(serde_json::to_value(c.snapshot()).unwrap()["kind"], json!("flow"));
        // The next recording is plain dictation again; a voice edit is Editing.
        c.begin(None, None);
        assert_eq!(c.snapshot().kind, VoiceKind::Dictation);
        c.set_state(BubbleState::Command);
        assert_eq!(serde_json::to_value(c.snapshot()).unwrap()["kind"], json!("editing"));
        assert_eq!(kind_after(BubbleState::Listening, VoiceKind::Flow), VoiceKind::Flow);
    }

    fn orders_out(effects: &[Effect]) -> usize {
        effects.iter().filter(|e| **e == Effect::OrderOut).count()
    }

    #[test]
    fn bubble_hide_then_set_target_still_hides_the_window() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let t = hide_ticket(&c.hide());
        // The key came up before the microphone started; the target app lands after the hide.
        c.set_target(app(), None);
        assert_eq!(orders_out(&c.fire_hide(t)), 1);
        assert!(!c.window_shown());
    }

    #[test]
    fn bubble_hide_then_set_message_still_hides_the_window() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let t = hide_ticket(&c.hide());
        c.set_message("The microphone stopped.".into());
        assert_eq!(orders_out(&c.fire_hide(t)), 1);
        assert!(!c.window_shown());
    }

    #[test]
    fn bubble_hide_then_set_state_hidden_still_hides_the_window() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let t = hide_ticket(&c.hide());
        c.set_state(BubbleState::Hidden);
        c.set_partial("late words".into());
        c.tick();
        assert_eq!(orders_out(&c.fire_hide(t)), 1);
    }

    #[test]
    fn bubble_new_show_during_the_leave_keeps_the_window() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let t = hide_ticket(&c.hide());
        let again = c.begin(app(), None);
        assert!(again.iter().any(|e| matches!(e, Effect::OrderIn(..))));
        assert!(c.fire_hide(t).is_empty());
        assert!(c.window_shown());
        assert_eq!(c.snapshot().state, BubbleState::Listening);
    }

    #[test]
    fn bubble_two_hides_order_the_window_out_once() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let first = hide_ticket(&c.hide());
        let second = hide_ticket(&c.hide());
        let total = orders_out(&c.fire_hide(first)) + orders_out(&c.fire_hide(second));
        assert_eq!(total, 1);
    }

    #[test]
    fn bubble_quick_show_hide_show_hide_ends_hidden() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let first = hide_ticket(&c.hide());
        c.begin(None, None);
        let second = hide_ticket(&c.hide());
        let total = orders_out(&c.fire_hide(first)) + orders_out(&c.fire_hide(second));
        assert_eq!(total, 1);
        assert!(!c.window_shown());
        assert_eq!(c.snapshot().state, BubbleState::Hidden);
    }

    #[test]
    fn bubble_lets_clicks_through_from_the_start_of_the_leave() {
        // Corrected with the review of ca48b14: the panel no longer takes clicks on every show, only over a button.
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        c.set_hits(vec![button()]);
        assert_eq!(c.pointer_at(Some((330.0, 170.0))), vec![Effect::TakeClicks(true)]);
        assert!(c.takes_clicks());
        let hide = c.hide();
        // Clicks go through before the window is even asked to go.
        let through = hide.iter().position(|e| *e == Effect::TakeClicks(false)).expect("click-through at once");
        let later = hide.iter().position(|e| matches!(e, Effect::HideWindowAfter(_))).expect("the window goes later");
        assert!(through < later);
        assert!(!c.takes_clicks());
        // A new popup takes no clicks until the pointer is over one of its buttons again.
        assert!(!c.begin(None, None).contains(&Effect::TakeClicks(true)));
        assert!(!c.takes_clicks());
    }

    fn button() -> HitRect {
        HitRect { x: 300.0, y: 150.0, width: 60.0, height: 24.0 }
    }

    #[test]
    fn bubble_takes_clicks_only_over_its_buttons() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        // No button on screen: the panel never takes the mouse, in any state.
        for effects in [c.begin(None, None), c.set_state(BubbleState::Processing), c.finish(BubbleState::Inserted, None, None, Duration::from_millis(1200))] {
            assert!(!effects.contains(&Effect::TakeClicks(true)));
        }
        assert!(c.pointer_at(Some((330.0, 170.0))).is_empty());
        assert!(!c.takes_clicks());
        // The Download or Stop button: clicks there reach it, everywhere else they go through.
        c.finish(
            BubbleState::Error,
            Some("The model is not downloaded yet.".into()),
            Some(BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: None }),
            Duration::from_secs(8),
        );
        assert_eq!(c.set_hits(vec![button()]), vec![Effect::WatchPointer]);
        assert_eq!(c.pointer_at(Some((10.0, 10.0))), Vec::<Effect>::new());
        assert_eq!(c.pointer_at(Some((330.0, 170.0))), vec![Effect::TakeClicks(true)]);
        assert_eq!(c.pointer_at(Some((330.0, 171.0))), Vec::<Effect>::new());
        assert_eq!(c.pointer_at(Some((100.0, 170.0))), vec![Effect::TakeClicks(false)]);
        assert_eq!(c.pointer_at(None), Vec::<Effect>::new());
        // The button goes away: clicks go through at once, and the watcher ends.
        c.pointer_at(Some((330.0, 170.0)));
        assert_eq!(c.set_hits(Vec::new()), vec![Effect::TakeClicks(false)]);
        assert!(!c.keep_watching());
    }

    #[test]
    fn bubble_off_never_orders_the_window_in() {
        let mut c = BubbleCore::new(BubbleMode::Never);
        let shown = c.begin(None, None);
        assert!(!shown.iter().any(|e| matches!(e, Effect::OrderIn(..))));
        assert!(!shown.contains(&Effect::TakeClicks(true)));
        let hidden = c.hide();
        assert!(!hidden.iter().any(|e| matches!(e, Effect::HideWindowAfter(_) | Effect::TakeClicks(_))));
    }

    #[test]
    fn bubble_final_state_hides_after_its_hold_even_after_a_note() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let hold = hold_ticket(&c.finish(BubbleState::Inserted, None, None, Duration::from_millis(1200)));
        c.set_message("Inserted".into());
        c.set_target(app(), None);
        let fired = c.fire_hold(hold);
        assert!(fired.contains(&Effect::Emit(BubbleSnapshot::default())));
        let t = hide_ticket(&fired);
        assert_eq!(orders_out(&c.fire_hide(t)), 1);
    }

    #[test]
    fn bubble_newer_show_or_final_state_cancels_a_hold() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let old = hold_ticket(&c.finish(BubbleState::Inserted, None, None, Duration::from_millis(1200)));
        let newer = hold_ticket(&c.finish(BubbleState::Error, Some("Try again.".into()), None, Duration::from_millis(3500)));
        assert!(c.fire_hold(old).is_empty());
        assert_eq!(c.snapshot().state, BubbleState::Error);
        c.begin(None, None);
        assert!(c.fire_hold(newer).is_empty());
        assert_eq!(c.snapshot().state, BubbleState::Listening);
    }

    #[test]
    fn bubble_hold_after_a_hide_does_nothing_more() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let hold = hold_ticket(&c.finish(BubbleState::Cancelled, None, None, Duration::from_millis(3000)));
        let t = hide_ticket(&c.hide());
        assert!(c.fire_hold(hold).is_empty());
        assert_eq!(orders_out(&c.fire_hide(t)), 1);
    }

    #[test]
    fn bubble_mode_change_while_hidden_orders_the_window_out_at_once() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let t = hide_ticket(&c.hide());
        assert_eq!(orders_out(&c.set_mode(BubbleMode::Always)), 1);
        assert!(c.fire_hide(t).is_empty());
    }

    fn stages(texts: &[(&str, &str)]) -> Vec<TranscriptStage> {
        texts.iter().map(|(k, t)| TranscriptStage::new(k, *t)).collect()
    }

    fn emitted(effects: &[Effect]) -> Vec<BubbleSnapshot> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Emit(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn live_transcript_snapshot_carries_what_the_pipeline_removed() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        c.begin(None, None);
        let words = stages(&[("heard", "um send it to Mark"), ("filler words", "send it to Mark"), ("punctuation", "Send it to Mark.")]);
        let effects = c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(words.clone()));
        let snap = emitted(&effects).pop().expect("the final state is sent");
        assert!(snap.live);
        assert_eq!(snap.transcript.as_deref(), Some(words.as_slice()));
        let json = serde_json::to_value(&snap).unwrap();
        assert_eq!(json["live"], json!(true));
        assert_eq!(json["transcript"][1], json!({ "kind": "filler words", "text": "send it to Mark" }));
        // It stays long enough to read, and only that changes.
        assert!(effects.contains(&Effect::HoldFor(Ticket(c.shows), TRANSCRIPT_HOLD)));
    }

    #[test]
    fn live_transcript_off_sends_no_words_and_keeps_the_hold() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.begin(None, None);
        let effects = c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(stages(&[("heard", "hello")])));
        let snap = emitted(&effects).pop().expect("the final state is sent");
        assert!(!snap.live);
        assert_eq!(snap.transcript, None);
        assert_eq!(serde_json::to_value(&snap).unwrap().get("transcript"), None);
        assert!(effects.contains(&Effect::HoldFor(Ticket(c.shows), Duration::from_millis(1200))));
    }

    #[test]
    fn live_transcript_password_field_sends_no_word() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        let mut sent = c.begin(None, None);
        sent.extend(c.set_secure("That is a password field, so FlowShip did not type there.".into()));
        sent.extend(c.set_partial("secret-canary-91 hunter2".into()));
        sent.extend(c.set_live_words(true));
        sent.extend(c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(stages(&[("heard", "secret-canary-91 hunter2")]))));
        let all = format!("{:?}", emitted(&sent));
        assert!(!all.contains("secret-canary-91") && !all.contains("hunter2"), "{all}");
        let last = emitted(&sent).pop().unwrap();
        assert!(last.secure && last.transcript.is_none());
        // The popup says why at once, from the start of the recording.
        let first_secure = emitted(&sent).into_iter().find(|s| s.secure).expect("marked secure");
        assert_eq!(first_secure.message.as_deref(), Some("That is a password field, so FlowShip did not type there."));
        // The next recording starts clean.
        c.hide();
        let next = emitted(&c.begin(None, None)).pop().unwrap();
        assert!(!next.secure);
        assert!(!emitted(&c.set_partial("ok".into())).is_empty());
    }

    #[test]
    fn live_transcript_the_bubble_never_holds_up_the_insert() {
        // What the insert path does with the bubble after the text is in: one decision under the
        // bubble's lock, whose effects only send (no answer from the page is ever awaited). With a
        // long transcript and nobody reading it, it still returns at once.
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        let long: String = (0..5_000).map(|i| format!("w{i} ")).collect();
        let words = stages(&[("heard", long.as_str()), ("punctuation", long.trim())]);
        let started = Instant::now();
        for _ in 0..100 {
            c.begin(None, None);
            let effects = c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(words.clone()));
            assert!(effects.iter().all(|e| matches!(e, Effect::Emit(_) | Effect::OrderIn(..) | Effect::Resize(..) | Effect::HoldFor(..) | Effect::WatchPointer)));
        }
        assert!(started.elapsed() < Duration::from_millis(1_000), "{:?} for 100 finishes", started.elapsed());
    }

    #[test]
    fn live_transcript_other_windows_never_get_the_stages() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        c.begin(None, None);
        let words = stages(&[("heard", "one two"), ("punctuation", "One two.")]);
        let full = emitted(&c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(words))).pop().unwrap();
        assert!(full.transcript.is_some());
        assert_eq!(full.for_other_windows().transcript, None);
        assert_eq!(full.for_other_windows().state, BubbleState::Inserted);
    }

    #[test]
    fn live_transcript_words_are_forgotten_on_hide() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        c.begin(None, None);
        c.set_partial("forget-me-canary-77 words".into());
        c.finish_words(BubbleState::Copied, Some("forget-me-canary-77 words".into()), None, Duration::from_secs(6), Some(stages(&[("heard", "forget-me-canary-77 words")])));
        let hidden = c.hide();
        assert_eq!(emitted(&hidden).pop(), Some(BubbleSnapshot::default()));
        // Nothing of the words is left anywhere in the bubble's state.
        assert!(!format!("{c:?}").contains("forget-me-canary-77"));
    }

    #[test]
    fn live_transcript_window_takes_its_size_only_while_out() {
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        let first = c.begin(None, None);
        assert!(first.contains(&Effect::OrderIn(WIDTH, HEIGHT)));
        assert!(!first.iter().any(|e| matches!(e, Effect::Resize(..))));
        // Turned on while the popup is up: no resize on screen.
        c.set_live(true);
        let during = c.set_state(BubbleState::Processing);
        assert!(!during.iter().any(|e| matches!(e, Effect::Resize(..))));
        assert!(during.contains(&Effect::OrderIn(WIDTH, HEIGHT)));
        let t = hide_ticket(&c.hide());
        c.fire_hide(t);
        // The next show, with the window out, takes the live size first.
        let next = c.begin(None, None);
        let resize = next.iter().position(|e| *e == Effect::Resize(LIVE_WIDTH, LIVE_HEIGHT)).expect("resized while out");
        let order = next.iter().position(|e| *e == Effect::OrderIn(LIVE_WIDTH, LIVE_HEIGHT)).expect("ordered in at the live size");
        assert!(resize < order);
        assert!(!c.set_state(BubbleState::Processing).iter().any(|e| matches!(e, Effect::Resize(..))));
    }

    #[test]
    fn live_transcript_words_are_never_logged() {
        let _ = crate::code::premium::tests::captured_logs();
        let mut c = BubbleCore::new(BubbleMode::WhileDictating);
        c.set_live(true);
        c.begin(None, None);
        c.set_partial("bubble-canary-3c9 pin 4421".into());
        c.finish_words(BubbleState::Inserted, None, None, Duration::from_millis(1200), Some(stages(&[("heard", "bubble-canary-3c9 pin 4421"), ("filler words", "bubble-canary-3c9")])));
        c.hide();
        // A canary line proves the capture is the logger in use: without it this test could not fail.
        log::info!("bubble-test-canary-8d1: the transcript ran");
        let logged = crate::code::premium::tests::captured_logs().join("\n");
        assert!(logged.contains("bubble-test-canary-8d1"), "the capture did not record a line logged just now");
        assert!(!logged.contains("bubble-canary-3c9") && !logged.contains("4421"), "the words are never logged");
    }

    #[test]
    fn snapshot_serializes_like_the_bridge() {
        let s = BubbleSnapshot {
            state: BubbleState::Handsfree,
            kind: VoiceKind::Dictation,
            partial: Some("hey".into()),
            elapsed_ms: Some(1200),
            target_app: Some(AppRef { name: "Slack".into(), bundle_id: "com.tinyspeck.slackmacgap".into() }),
            smart_label: Some("prompt".into()),
            message: None,
            action: None,
            live: false,
            transcript: None,
            live_words: false,
            secure: false,
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({ "state": "handsfree", "partial": "hey", "elapsedMs": 1200, "targetApp": { "name": "Slack", "bundleId": "com.tinyspeck.slackmacgap" }, "smartLabel": "prompt" })
        );
        assert_eq!(serde_json::to_value(BubbleSnapshot::default()).unwrap(), json!({ "state": "hidden" }));
    }

    #[test]
    fn error_actions_serialize_like_the_bridge() {
        let s = BubbleSnapshot {
            state: BubbleState::Error,
            message: Some("Sounder is not downloaded yet.".into()),
            action: Some(BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: Some("parakeet-tdt-0.6b-v2".into()) }),
            ..BubbleSnapshot::default()
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({
                "state": "error",
                "message": "Sounder is not downloaded yet.",
                "action": { "kind": "download", "label": "Download", "modelId": "parakeet-tdt-0.6b-v2" }
            })
        );
        let retry = BubbleAction { kind: ActionKind::Retry, label: "Retry".into(), model_id: None };
        assert_eq!(serde_json::to_value(retry).unwrap(), json!({ "kind": "retry", "label": "Retry" }));
    }
}
