//! The speech bubble: the snapshot the UI renders (`BubbleSnapshot` in
//! bridge/types.ts), the "bubble" event, and showing or hiding the overlay
//! window. Overlay calls run on the main thread.

use crate::db::AppRef;
use crate::settings::BubbleMode;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const LABEL: &str = "bubble";
pub const WIDTH: f64 = 380.0;
pub const HEIGHT: f64 = 140.0;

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

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BubbleSnapshot {
    pub state: BubbleState,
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
}

pub struct Bubble {
    app: AppHandle,
    snap: Mutex<BubbleSnapshot>,
    started: Mutex<Option<Instant>>,
    /// Bumped on every state change so a delayed hide never hides a newer state.
    generation: AtomicU64,
    window_shown: AtomicBool,
    mode: Mutex<BubbleMode>,
    last_second: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Bubble {
    pub fn new(app: AppHandle, mode: BubbleMode) -> Bubble {
        Bubble {
            app,
            snap: Mutex::new(BubbleSnapshot::default()),
            started: Mutex::new(None),
            generation: AtomicU64::new(0),
            window_shown: AtomicBool::new(false),
            mode: Mutex::new(mode),
            last_second: AtomicU64::new(u64::MAX),
        }
    }

    /// "always" currently behaves like "while-dictating": the bubble page has no
    /// resting state yet, and an empty interactive panel would block clicks.
    pub fn set_mode(&self, mode: BubbleMode) {
        *lock(&self.mode) = mode;
        if mode == BubbleMode::Never || lock(&self.snap).state == BubbleState::Hidden {
            self.hide_window();
        }
    }

    pub fn snapshot(&self) -> BubbleSnapshot {
        lock(&self.snap).clone()
    }

    fn emit(&self, snap: &BubbleSnapshot) {
        if let Err(e) = self.app.emit("bubble", snap) {
            log::debug!("bubble event failed: {e}");
        }
    }

    fn update(&self, f: impl FnOnce(&mut BubbleSnapshot)) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let snap = {
            let mut s = lock(&self.snap);
            f(&mut s);
            s.clone()
        };
        self.emit(&snap);
        generation
    }

    /// A new recording: listening, with the target app and Smart mode label.
    pub fn begin(&self, target_app: Option<AppRef>, smart_label: Option<String>) {
        *lock(&self.started) = Some(Instant::now());
        self.last_second.store(0, Ordering::SeqCst);
        self.update(|s| {
            *s = BubbleSnapshot {
                state: BubbleState::Listening,
                partial: Some(String::new()),
                elapsed_ms: Some(0),
                target_app,
                smart_label,
                message: None,
                action: None,
            };
        });
        self.show_window();
    }

    /// Fills in the target app once the field context has been read.
    pub fn set_target(&self, target_app: Option<AppRef>, smart_label: Option<String>) {
        self.update(|s| {
            s.target_app = target_app;
            s.smart_label = smart_label;
        });
    }

    pub fn set_state(&self, state: BubbleState) {
        self.update(|s| {
            s.state = state;
            s.message = None;
            s.action = None;
            if !state.is_recording() {
                s.partial = None;
                s.elapsed_ms = None;
            }
        });
        if state != BubbleState::Hidden {
            self.show_window();
        }
    }

    /// A note under the current state (time limit warning, device problem).
    pub fn set_message(&self, message: impl Into<String>) {
        let message = message.into();
        self.update(|s| s.message = Some(message));
    }

    pub fn set_partial(&self, text: String) {
        let mut snap = lock(&self.snap);
        if !snap.state.is_recording() {
            return;
        }
        snap.partial = Some(text);
        let copy = snap.clone();
        drop(snap);
        self.emit(&copy);
    }

    /// Updates the elapsed time while recording; emits once per displayed second.
    pub fn tick(&self) {
        let Some(started) = *lock(&self.started) else { return };
        let elapsed = started.elapsed().as_millis() as u64;
        let second = elapsed / 1000;
        if self.last_second.swap(second, Ordering::SeqCst) == second {
            return;
        }
        let mut snap = lock(&self.snap);
        if !snap.state.is_recording() {
            return;
        }
        snap.elapsed_ms = Some(elapsed);
        let copy = snap.clone();
        drop(snap);
        self.emit(&copy);
    }

    /// A final state shown for `hold`, then the bubble hides.
    pub fn finish(&self, state: BubbleState, message: Option<String>, hold: Duration) {
        *lock(&self.started) = None;
        let generation = self.update(|s| {
            s.state = state;
            s.message = message;
            s.partial = None;
            s.elapsed_ms = None;
            s.action = None;
        });
        self.show_window();
        self.hide_after(generation, hold);
    }

    pub fn error(&self, message: impl Into<String>) {
        self.finish(BubbleState::Error, Some(message.into()), Duration::from_millis(3500));
    }

    /// An error with a button that fixes it, shown long enough to reach it.
    pub fn error_with_action(&self, message: impl Into<String>, action: BubbleAction) {
        *lock(&self.started) = None;
        let message = message.into();
        let generation = self.update(|s| {
            s.state = BubbleState::Error;
            s.message = Some(message);
            s.partial = None;
            s.elapsed_ms = None;
            s.action = Some(action);
        });
        self.show_window();
        self.hide_after(generation, Duration::from_secs(8));
    }

    /// The button on the error showing now, if any.
    pub fn action(&self) -> Option<BubbleAction> {
        let snap = lock(&self.snap);
        (snap.state == BubbleState::Error).then(|| snap.action.clone()).flatten()
    }

    pub fn hide(&self) {
        *lock(&self.started) = None;
        self.update(|s| *s = BubbleSnapshot::default());
        self.hide_window();
    }

    fn hide_after(&self, generation: u64, delay: Duration) {
        let app = self.app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(state) = app.try_state::<crate::state::AppState>() {
                let bubble = &state.bubble;
                if bubble.generation.load(Ordering::SeqCst) == generation {
                    bubble.hide();
                }
            }
        });
    }

    fn show_window(&self) {
        if *lock(&self.mode) == BubbleMode::Never {
            return;
        }
        self.window_shown.store(true, Ordering::SeqCst);
        let app = self.app.clone();
        let result = self.app.run_on_main_thread(move || {
            let Some(window) = app.get_webview_window(LABEL) else { return };
            let (x, y) = crate::platform::bubble_position(WIDTH, HEIGHT);
            if let Err(e) = window.set_position(tauri::LogicalPosition::new(x, y)) {
                log::debug!("could not move the bubble: {e}");
            }
            if let Err(e) = crate::platform::show_overlay(&window) {
                log::warn!("could not show the bubble: {e}");
            }
        });
        if let Err(e) = result {
            log::debug!("could not schedule the bubble: {e}");
        }
    }

    fn hide_window(&self) {
        if !self.window_shown.swap(false, Ordering::SeqCst) {
            return;
        }
        let app = self.app.clone();
        let result = self.app.run_on_main_thread(move || {
            if let Some(window) = app.get_webview_window(LABEL)
                && let Err(e) = crate::platform::hide_overlay(&window)
            {
                log::debug!("could not hide the bubble: {e}");
            }
        });
        if let Err(e) = result {
            log::debug!("could not schedule hiding the bubble: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn snapshot_serializes_like_the_bridge() {
        let s = BubbleSnapshot {
            state: BubbleState::Handsfree,
            partial: Some("hey".into()),
            elapsed_ms: Some(1200),
            target_app: Some(AppRef { name: "Slack".into(), bundle_id: "com.tinyspeck.slackmacgap".into() }),
            smart_label: Some("prompt".into()),
            message: None,
            action: None,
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
            message: Some("Parakeet TDT 0.6B v2 is not downloaded yet.".into()),
            action: Some(BubbleAction { kind: ActionKind::Download, label: "Download".into(), model_id: Some("parakeet-tdt-0.6b-v2".into()) }),
            ..BubbleSnapshot::default()
        };
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({
                "state": "error",
                "message": "Parakeet TDT 0.6B v2 is not downloaded yet.",
                "action": { "kind": "download", "label": "Download", "modelId": "parakeet-tdt-0.6b-v2" }
            })
        );
        let retry = BubbleAction { kind: ActionKind::Retry, label: "Retry".into(), model_id: None };
        assert_eq!(serde_json::to_value(retry).unwrap(), json!({ "kind": "retry", "label": "Retry" }));
    }
}
