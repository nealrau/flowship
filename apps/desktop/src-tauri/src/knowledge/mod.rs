//! What Flow knows (D83). With the user's permission, Flow learns names and
//! words from this computer, so dictation spells them right and Agent knows
//! what a request is about without being told.
//!
//! | Source | What it reads | When |
//! |---|---|---|
//! | Contacts | first, last, nick and company names (macOS asks first; on Windows, where nothing asks, FlowShip asks the first time) | scan |
//! | Apps | installed app names and bundle ids (Start menu names on Windows) | scan |
//! | Folders | folder names in the approved folders and project folders | scan |
//! | Browser | site names from history (Safari needs Full Disk Access; on Windows FlowShip asks the first time) | scan |
//! | Dictation | the app and site the user dictates in, names on screen they say | each dictation |
//! | Tasks | names an Agent request mentions | each request |
//!
//! Nothing is read until the user allows it. Scans run when they allow it,
//! once a day after that, and on "Look again". Everything is kept in
//! FlowShip's database on this Mac; turning a source off forgets what it
//! found, and turning learning off forgets everything. When a task runs on
//! the user's own API key in the cloud, the few names its request mentions go
//! with it only after the user says yes (`crate::disclosure`, idea 14).
//! Dictation uses the names on this Mac only (`flowship_core::known`).

mod contacts;
pub mod scan;

// Used by the macOS permission pass only; Windows has no Contacts permission to ask for.
#[cfg_attr(not(target_os = "macos"), allow(unused_imports))]
pub use contacts::permission as contacts_permission;

use crate::db::{Db, KnownEntry, KnownInput, KnownPage, now_iso};
use crate::settings::{ContextSettings, SettingsStore};
use flowship_core::known::{Known, KnownKind, Lexicon, mentions};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

/// The key-value entry with the time of the last full scan.
const LAST_SCAN: &str = "context.last-scan";
/// Scans repeat this often while learning is on.
const RESCAN_AFTER: Duration = Duration::from_secs(24 * 60 * 60);
/// The first look after launch waits, so it never slows the start.
const FIRST_CHECK: Duration = Duration::from_secs(45);
const CHECK_EVERY: Duration = Duration::from_secs(60 * 60);
/// Most hints from what Flow knows given to the speech recognizer.
pub const MAX_HINTS: usize = 40;

/// Where names come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Contacts,
    Apps,
    Folders,
    Browser,
    Dictation,
    Tasks,
}

impl Source {
    /// The sources a scan reads, in order: quick ones first.
    pub const SCANS: [Source; 4] = [Source::Apps, Source::Folders, Source::Browser, Source::Contacts];

    pub fn id(self) -> &'static str {
        match self {
            Source::Contacts => "contacts",
            Source::Apps => "apps",
            Source::Folders => "folders",
            Source::Browser => "browser",
            Source::Dictation => "dictation",
            Source::Tasks => "tasks",
        }
    }

    fn on(self, s: &ContextSettings) -> bool {
        s.allowed
            && match self {
                Source::Contacts => s.contacts,
                Source::Apps => s.apps,
                Source::Folders => s.folders,
                Source::Browser => s.browser,
                Source::Dictation => s.dictation,
                Source::Tasks => s.tasks,
            }
    }
}

/// Something the user should know about a source after a scan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    pub source: Source,
    pub text: String,
    /// The System Settings page that would fix it: "contacts" or "full-disk".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub person: u32,
    pub app: u32,
    pub site: u32,
    pub place: u32,
    pub word: u32,
    pub total: u32,
}

/// The 'context-status' event and `context_status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextStatus {
    pub allowed: bool,
    pub asked: bool,
    pub scanning: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_scan: Option<String>,
    pub counts: Counts,
    pub notes: Vec<Note>,
}

/// Managed state: the names Flow knows, kept in memory for dictation.
pub struct Knowledge {
    app: AppHandle,
    db: Arc<Db>,
    settings: Arc<SettingsStore>,
    scratch: PathBuf,
    cache: RwLock<Arc<Vec<Known>>>,
    scanning: AtomicBool,
    notes: Mutex<Vec<Note>>,
}

fn kind_of(id: &str) -> KnownKind {
    KnownKind::parse(id).unwrap_or(KnownKind::Word)
}

fn to_known(e: KnownEntry) -> Known {
    Known { kind: kind_of(&e.kind), name: e.name, detail: e.detail, app: e.app, uses: e.uses }
}

fn home() -> PathBuf {
    let var = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Ordinary English words, so a known name never replaces one (D83). Read
/// once from the system's word list; none on systems without one.
pub fn lexicon() -> Option<Arc<Lexicon>> {
    static LEXICON: OnceLock<Option<Arc<Lexicon>>> = OnceLock::new();
    LEXICON
        .get_or_init(|| {
            let started = Instant::now();
            let list = std::fs::read_to_string("/usr/share/dict/words").ok()?;
            let lexicon = Lexicon::from_lines(&list);
            log::info!("context: {} ordinary words read in {} ms", lexicon.len(), started.elapsed().as_millis());
            Some(Arc::new(lexicon))
        })
        .clone()
}

impl Knowledge {
    pub fn new(app: AppHandle, db: Arc<Db>, settings: Arc<SettingsStore>, scratch: PathBuf) -> Arc<Knowledge> {
        let knowledge = Arc::new(Knowledge { app, db, settings, scratch, cache: RwLock::default(), scanning: AtomicBool::new(false), notes: Mutex::default() });
        knowledge.reload();
        knowledge
    }

    fn context(&self) -> ContextSettings {
        self.settings.get().context
    }

    /// Everything Flow knows, most used first; empty unless the user allowed it.
    pub fn known(&self) -> Arc<Vec<Known>> {
        if !self.context().allowed {
            return Arc::default();
        }
        self.cache.read().map(|c| c.clone()).unwrap_or_default()
    }

    fn reload(&self) {
        let all: Vec<Known> = self.db.known_all().unwrap_or_default().into_iter().map(to_known).collect();
        if let Ok(mut cache) = self.cache.write() {
            *cache = Arc::new(all);
        }
    }

    pub fn status(&self) -> ContextStatus {
        let s = self.context();
        let mut counts = Counts::default();
        for (kind, n) in self.db.known_counts().unwrap_or_default() {
            match kind.as_str() {
                "person" => counts.person = n,
                "app" => counts.app = n,
                "site" => counts.site = n,
                "place" => counts.place = n,
                _ => counts.word += n,
            }
            counts.total += n;
        }
        ContextStatus {
            allowed: s.allowed,
            asked: s.asked,
            scanning: self.scanning.load(Ordering::SeqCst),
            last_scan: self.db.kv_get(LAST_SCAN).ok().flatten(),
            counts,
            notes: self.notes.lock().map(|n| n.clone()).unwrap_or_default(),
        }
    }

    fn emit_status(&self) {
        if let Err(e) = self.app.emit("context-status", self.status()) {
            log::warn!("context: could not send the status: {e}");
        }
    }

    /// Reads the sources that are on (or just `only`), in the background,
    /// one scan at a time.
    pub fn scan(self: &Arc<Self>, only: Option<Source>) {
        if !self.context().allowed || self.scanning.swap(true, Ordering::SeqCst) {
            return;
        }
        self.emit_status();
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("context-scan".into()).spawn(move || {
            let mut notes: Vec<Note> = me.notes.lock().map(|n| n.clone()).unwrap_or_default();
            for source in Source::SCANS.into_iter().filter(|s| only.is_none_or(|o| o == *s)) {
                notes.retain(|n| n.source != source);
                if !source.on(&me.context()) {
                    continue;
                }
                // Windows has no system prompt for these: FlowShip asks once itself (idea 9).
                #[cfg(target_os = "windows")]
                if let Some(what) = crate::platform::windows::consent::for_scan(source.id())
                    && !tauri::async_runtime::block_on(crate::platform::windows::consent::ask_once(&me.app, what))
                {
                    notes.push(Note { source, text: what.not_allowed().into(), fix: None });
                    continue;
                }
                let started = Instant::now();
                let found = match source {
                    Source::Apps => Ok(scan::apps(&scan::app_roots(&home()))),
                    Source::Folders => Ok(scan::folders(&scan::folder_roots(&home(), &me.settings.get().agent_folders), &home())),
                    Source::Browser => {
                        let (sites, browser_notes) = scan::browsers(&home(), &me.scratch);
                        notes.extend(browser_notes);
                        Ok(sites)
                    }
                    Source::Contacts => contacts::names(),
                    Source::Dictation | Source::Tasks => continue,
                };
                match found {
                    Ok(found) => match me.db.known_replace_source(source.id(), &found) {
                        Ok(n) => log::info!("context: {n} names from {} in {} ms", source.id(), started.elapsed().as_millis()),
                        Err(e) => log::warn!("context: could not save the names from {}: {e}", source.id()),
                    },
                    Err(note) => {
                        log::info!("context: {}: {}", source.id(), note.text);
                        notes.push(note);
                    }
                }
                // Turned off while it was being read: what it found goes.
                if !source.on(&me.context()) {
                    let _ = me.db.known_clear_source(source.id());
                }
                // Each source shows up as soon as it is read: macOS's Contacts
                // question can wait minutes for an answer.
                if let Ok(mut n) = me.notes.lock() {
                    n.clone_from(&notes);
                }
                me.reload();
                me.emit_status();
            }
            if !me.context().allowed {
                let _ = me.db.known_clear();
                notes.clear();
            } else if only.is_none() {
                let _ = me.db.kv_set(LAST_SCAN, &now_iso());
            }
            if let Ok(mut n) = me.notes.lock() {
                *n = notes;
            }
            me.reload();
            me.scanning.store(false, Ordering::SeqCst);
            me.emit_status();
        });
        if let Err(e) = spawned {
            log::warn!("context: could not start a scan: {e}");
            self.scanning.store(false, Ordering::SeqCst);
        }
    }

    /// Settings changed: allowing learning reads the Mac, turning it off
    /// forgets everything, and a source turned off forgets what it found.
    pub fn settings_changed(self: &Arc<Self>, previous: &ContextSettings, next: &ContextSettings) {
        // Windows: a source turned on again forgets the user's no, so its next scan asks again (idea 9).
        #[cfg(target_os = "windows")]
        for source in Source::SCANS.into_iter().filter(|s| next.allowed && s.on(next) && !(previous.allowed && s.on(previous))) {
            crate::platform::windows::consent::turned_on(source.id());
        }
        if previous.allowed && !next.allowed {
            if let Err(e) = self.db.known_clear() {
                log::warn!("context: could not forget: {e}");
            }
            if let Ok(mut n) = self.notes.lock() {
                n.clear();
            }
            log::info!("context: learning turned off; everything learned is forgotten");
            self.reload();
            self.emit_status();
            return;
        }
        if !next.allowed {
            self.emit_status();
            return;
        }
        if !previous.allowed {
            log::info!("context: learning allowed");
            std::thread::spawn(|| {
                lexicon();
            });
            self.scan(None);
            return;
        }
        let all = [Source::Contacts, Source::Apps, Source::Folders, Source::Browser, Source::Dictation, Source::Tasks];
        let mut changed = false;
        for source in all {
            match (source.on(previous), source.on(next)) {
                (true, false) => {
                    let _ = self.db.known_clear_source(source.id());
                    if let Ok(mut n) = self.notes.lock() {
                        n.retain(|note| note.source != source);
                    }
                    changed = true;
                }
                (false, true) if Source::SCANS.contains(&source) => self.scan(Some(source)),
                _ => {}
            }
        }
        if changed {
            self.reload();
        }
        self.emit_status();
    }

    /// Scans when learning is on and the last scan is a day old, now and then
    /// every hour after (D83).
    pub fn start_background(self: &Arc<Self>) {
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK).await;
            loop {
                if me.context().allowed {
                    lexicon();
                    let stale = me
                        .db
                        .kv_get(LAST_SCAN)
                        .ok()
                        .flatten()
                        .and_then(|t| time::OffsetDateTime::parse(&t, &time::format_description::well_known::Rfc3339).ok())
                        .is_none_or(|t| (time::OffsetDateTime::now_utc() - t).unsigned_abs() >= RESCAN_AFTER);
                    if stale {
                        me.scan(None);
                    }
                }
                tokio::time::sleep(CHECK_EVERY).await;
            }
        });
    }

    fn bump(&self, source: Source, item: KnownInput) {
        match self.db.known_bump(source.id(), &item) {
            Ok(true) => {
                if let Ok(mut cache) = self.cache.write() {
                    let list = Arc::make_mut(&mut cache);
                    match list.iter_mut().find(|k| k.kind.id() == item.kind && k.name.eq_ignore_ascii_case(&item.name)) {
                        Some(k) => k.uses = k.uses.saturating_add(1),
                        None => list.push(Known { kind: kind_of(&item.kind), name: item.name, detail: item.detail, app: item.app, uses: 1 }),
                    }
                }
            }
            Ok(false) => {}
            Err(e) => log::warn!("context: could not learn a name: {e}"),
        }
    }

    /// Learns from one dictation: the app and site it went to, and names on
    /// screen (recipients, chat names) that the user said.
    pub fn learn_dictation(&self, app_name: &str, bundle_id: &str, url: Option<&str>, title: &str, names_on_screen: &[String], said: &str) {
        if !Source::Dictation.on(&self.context()) {
            return;
        }
        let app_name = app_name.trim();
        if !app_name.is_empty() && app_name != crate::brand::app_name() {
            self.bump(Source::Dictation, KnownInput { kind: "app".into(), name: app_name.into(), detail: Some(bundle_id.to_string()).filter(|b| !b.is_empty()), app: None, uses: 1 });
        }
        if let Some(host) = url.and_then(scan::host_of)
            && let Some(name) = scan::site_name(&host, &[(title.to_string(), 1)])
        {
            let origin = url.and_then(|u| u.split("://").nth(1)).and_then(|r| r.split(['/', '?', '#']).next()).map(|h| format!("https://{}", h.to_lowercase()));
            self.bump(Source::Dictation, KnownInput { kind: "site".into(), name, detail: origin, app: Some(app_name.to_string()).filter(|a| !a.is_empty()), uses: 1 });
        }
        let lexicon = lexicon();
        let words: std::collections::HashSet<&str> = said.split(|c: char| !c.is_alphanumeric() && c != '\'').collect();
        for name in names_on_screen {
            let ordinary = lexicon.as_ref().is_none_or(|l| l.is_word(name));
            if !ordinary && words.contains(name.as_str()) {
                self.bump(Source::Dictation, KnownInput { kind: "person".into(), name: name.clone(), detail: None, app: None, uses: 1 });
            }
        }
    }

    /// The names an Agent request mentions; each counts as used once more.
    pub fn learn_request(&self, request: &str) -> Vec<Known> {
        let known = self.known();
        let lexicon = lexicon();
        let found: Vec<Known> = mentions(request, &known, lexicon.as_deref()).into_iter().cloned().collect();
        if Source::Tasks.on(&self.context()) {
            for k in &found {
                self.bump(Source::Tasks, KnownInput { kind: k.kind.id().into(), name: k.name.clone(), detail: k.detail.clone(), app: k.app.clone(), uses: 1 });
            }
        }
        found
    }

    /// The names a text mentions, without counting a use.
    pub fn mentions(&self, text: &str) -> Vec<Known> {
        let known = self.known();
        let lexicon = lexicon();
        mentions(text, &known, lexicon.as_deref()).into_iter().cloned().collect()
    }

    /// Hints for the speech recognizer: the names used most.
    pub fn hints(&self) -> Vec<String> {
        self.known().iter().filter(|k| k.uses > 0 && k.kind != KnownKind::Place).take(MAX_HINTS).map(|k| k.name.clone()).collect()
    }
}

/// One line about a known name, for a plan or a task: what it is, and where.
pub fn describe(k: &Known) -> String {
    match k.kind {
        KnownKind::Person => match &k.detail {
            Some(full) => format!("{} is a person the user knows ({full}).", k.name),
            None => format!("{} is a person the user knows.", k.name),
        },
        KnownKind::App => format!("{} is an app on this Mac.", k.name),
        KnownKind::Site => {
            let address = k.detail.as_deref().map(|d| format!(" at {d}")).unwrap_or_default();
            let browser = k.app.as_deref().map(|a| format!(", usually in {a}")).unwrap_or_default();
            format!("{} is a website the user visits{address}{browser}.", k.name)
        }
        KnownKind::Place => match &k.detail {
            Some(path) => format!("{} is a folder at {path}.", k.name),
            None => format!("{} is one of the user's folders.", k.name),
        },
        KnownKind::Word => format!("{} is a name the user uses.", k.name),
    }
}

/* --------------------------------------------------------------- commands */

#[tauri::command]
pub fn context_status(knowledge: State<'_, Arc<Knowledge>>) -> ContextStatus {
    knowledge.status()
}

/// Reads the Mac again now ("Look again").
#[tauri::command]
pub fn context_scan(knowledge: State<'_, Arc<Knowledge>>) -> ContextStatus {
    knowledge.scan(None);
    knowledge.status()
}

#[tauri::command(rename_all = "camelCase")]
pub fn context_list(knowledge: State<'_, Arc<Knowledge>>, query: Option<String>, kind: Option<String>, offset: u32, limit: u32) -> Result<KnownPage, String> {
    knowledge.db.known_list(query.as_deref(), kind.as_deref(), offset, limit)
}

/// Removes a name; Flow never learns it again (until Undo).
#[tauri::command]
pub fn context_remove(knowledge: State<'_, Arc<Knowledge>>, id: String) -> Result<Option<KnownEntry>, String> {
    let removed = knowledge.db.known_remove(&id)?;
    knowledge.reload();
    knowledge.emit_status();
    Ok(removed)
}

#[tauri::command]
pub fn context_restore(knowledge: State<'_, Arc<Knowledge>>, entry: KnownEntry) -> Result<(), String> {
    knowledge.db.known_restore(&entry)?;
    knowledge.reload();
    knowledge.emit_status();
    Ok(())
}

/// Opens the System Settings page that lets FlowShip read a source.
#[tauri::command]
pub fn context_open_privacy(pane: String) -> Result<(), String> {
    let anchor = match pane.as_str() {
        "contacts" => "Privacy_Contacts",
        "full-disk" => "Privacy_AllFiles",
        _ => return Err("Unknown settings page.".into()),
    };
    if cfg!(target_os = "macos") {
        flowship_mcp::process::command("open")
            .arg(format!("x-apple.systempreferences:com.apple.preference.security?{anchor}"))
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("System Settings did not open: {e}"))
    } else {
        Err("This setting is on macOS only.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_and_tasks_hear_what_a_name_is() {
        let site = Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com").app("Safari");
        assert_eq!(describe(&site), "DeltaMath is a website the user visits at https://www.deltamath.com, usually in Safari.");
        assert_eq!(describe(&Known::new(KnownKind::Person, "Ashlee Smith")), "Ashlee Smith is a person the user knows.");
        assert_eq!(describe(&Known::new(KnownKind::Person, "Bobby").detail("Robert Lee")), "Bobby is a person the user knows (Robert Lee).");
        assert_eq!(describe(&Known::new(KnownKind::Place, "Flowship").detail("~/Desktop/Projects/Flowship")), "Flowship is a folder at ~/Desktop/Projects/Flowship.");
        assert_eq!(describe(&Known::new(KnownKind::App, "Figma")), "Figma is an app on this Mac.");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_system_word_list_loads() {
        let lexicon = lexicon().expect("macOS ships /usr/share/dict/words");
        assert!(lexicon.len() > 100_000);
        assert!(lexicon.is_word("will") && lexicon.is_word("Mark") && lexicon.is_word("notes"));
        assert!(!lexicon.is_word("Ashley") && !lexicon.is_word("DeltaMath") && !lexicon.is_word("Neil"));
    }
}
