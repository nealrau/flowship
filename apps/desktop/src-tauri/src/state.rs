//! Everything the commands and background tasks share, managed by Tauri.

use crate::bubble::Bubble;
use crate::db::Db;
use crate::dictation::DictationHandle;
use crate::engine::Engine;
use crate::knowledge::Knowledge;
use crate::models::Models;
use crate::paths::Paths;
use crate::settings::SettingsStore;
use crate::speech::Speech;
use crate::updater::Updates;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct AppState {
    pub paths: Paths,
    pub settings: Arc<SettingsStore>,
    pub db: Arc<Db>,
    pub engine: Engine,
    pub speech: Arc<Speech>,
    pub bubble: Arc<Bubble>,
    pub dictation: DictationHandle,
    pub models: Arc<Models>,
    pub updates: Updates,
    /// What Flow knows from this Mac (D83).
    pub knowledge: Arc<Knowledge>,
    offline: AtomicBool,
    last_text: Mutex<Option<String>>,
}

impl AppState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        paths: Paths,
        settings: Arc<SettingsStore>,
        db: Arc<Db>,
        engine: Engine,
        speech: Arc<Speech>,
        bubble: Arc<Bubble>,
        dictation: DictationHandle,
        models: Arc<Models>,
        updates: Updates,
        knowledge: Arc<Knowledge>,
    ) -> AppState {
        AppState { paths, settings, db, engine, speech, bubble, dictation, models, updates, knowledge, offline: AtomicBool::new(false), last_text: Mutex::new(None) }
    }

    /// True after a download or update check failed to connect, until one succeeds.
    pub fn offline(&self) -> bool {
        self.offline.load(Ordering::SeqCst)
    }

    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::SeqCst);
    }

    pub fn set_last_text(&self, text: String) {
        if let Ok(mut last) = self.last_text.lock() {
            *last = Some(text);
        }
    }

    pub fn clear_last_text(&self) {
        if let Ok(mut last) = self.last_text.lock() {
            *last = None;
        }
    }

    /// The last transcript: from this session, or the newest history entry.
    pub fn last_text(&self) -> Option<String> {
        if let Some(text) = self.last_text.lock().ok().and_then(|l| l.clone()) {
            return Some(text);
        }
        let query = crate::db::HistoryQuery { limit: Some(1), ..Default::default() };
        self.db.history_list(&query).ok()?.into_iter().next().map(|e| e.text)
    }
}
