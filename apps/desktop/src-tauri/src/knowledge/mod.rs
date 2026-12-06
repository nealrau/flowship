//! What Flow knows (D83). With the user's permission, Flow learns names and
//! words from this computer, so dictation spells them right and Agent knows
//! what a request is about without being told.
//!
//! | Source | What it reads | When |
//! |---|---|---|
//! | Contacts | first, last, nick and company names (macOS asks first; on Windows, where nothing asks, FlowShip asks the first time) | scan |
//! | Apps | installed app names and bundle ids (Start menu names on Windows) | scan |
//! | Folders | folder names, and names in file names, in the approved folders and project folders (never what is inside a file) | scan, and a quiet look every 20 minutes |
//! | Browser | site names from history (Safari needs Full Disk Access; on Windows FlowShip asks the first time) | scan |
//! | Dictation | the app and site the user dictates in, names on screen they say | each dictation |
//! | Tasks | names an Agent request mentions | each request |
//!
//! Nothing is read until the user allows it. Scans run when they allow it,
//! once a day after that, and on "Look again"; the folders are looked at
//! again every 20 minutes in the background, at the lowest priority, so new
//! and changed files are learned the same day.
//!
//! Learning builds up over time: every name keeps how often it came up and
//! when it last did, and dictation ranks names by both
//! (`flowship_core::known::rank`). A spelling the user fixes after a
//! dictation counts for more (`learn_from_correction`), and a word that
//! sounds like a known name is spelled its way ("Crillion" for Krillion).
//! Names the folders no longer show are kept for 30 days, so a drive that is
//! not plugged in, or a folder macOS did not let FlowShip read once, is not
//! forgotten at once. Everything is kept in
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

use crate::db::{Db, KnownEntry, KnownInput, KnownPage, Replaced, now_iso};
use crate::settings::{ContextSettings, SettingsStore};
use flowship_core::known::{Known, KnownKind, Lexicon, mentions, rank};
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
/// The folders are looked at again this often while Folders is on.
const FOLDER_REFRESH: Duration = Duration::from_secs(20 * 60);
/// Names the folders no longer show are kept this long after they last did.
const FOLDER_GRACE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// A spelling the user fixed counts as this many uses: they said it, and it
/// mattered enough to fix.
const CORRECTION_USES: u32 = 3;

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
    /// One folder walk at a time (a scan's, or the quiet refresh's).
    folders: Mutex<()>,
    /// What the last folder walk found, to skip writing when nothing changed.
    folders_seen: Mutex<Option<u64>>,
}

fn kind_of(id: &str) -> KnownKind {
    KnownKind::parse(id).unwrap_or(KnownKind::Word)
}

/// Days since an ISO time; None when there is none or it does not parse.
fn days_since(iso: Option<&str>, now: time::OffsetDateTime) -> Option<f64> {
    let t = time::OffsetDateTime::parse(iso?, &time::format_description::well_known::Rfc3339).ok()?;
    Some(((now - t).as_seconds_f64() / 86_400.0).max(0.0))
}

fn to_known(e: KnownEntry, now: time::OffsetDateTime) -> Known {
    let weight = rank(e.uses, days_since(e.touched.as_deref(), now));
    Known { kind: kind_of(&e.kind), name: e.name, detail: e.detail, app: e.app, uses: e.uses, weight }
}

/// Everything known, likeliest first (`rank`).
fn ranked(entries: Vec<KnownEntry>) -> Vec<Known> {
    let now = time::OffsetDateTime::now_utc();
    let mut all: Vec<Known> = entries.into_iter().map(|e| to_known(e, now)).collect();
    all.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.uses.cmp(&a.uses)).then_with(|| a.name.cmp(&b.name)));
    all
}

/// An ISO time `ago` before now: names last found before it may be forgotten.
fn before_now(ago: Duration) -> String {
    crate::db::iso(time::OffsetDateTime::now_utc() - ago)
}

/// Stores what one walk of the folders found (`scan::folders`), keeping
/// names it no longer finds for `FOLDER_GRACE`.
pub(crate) fn store_folders(db: &Db, found: &[KnownInput]) -> Result<Replaced, String> {
    db.known_refresh_source(Source::Folders.id(), found, Some(&before_now(FOLDER_GRACE)))
}

/// A fingerprint of a walk's names, how often each came up, and when.
fn digest(found: &[KnownInput]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    for item in found {
        (&item.kind, &item.name, &item.detail, item.uses, &item.touched).hash(&mut h);
    }
    h.finish()
}

/// What a spelling fix after a dictation teaches Flow: `corrected` is a name
/// when it is not an ordinary word. A known name with that spelling (a
/// person's first name included) counts `CORRECTION_USES` more; a new one is
/// learned as a word. None when it is an ordinary word, or when there is no
/// word list to tell.
pub(crate) fn learn_from_correction(corrected: &str, known: &[Known], lexicon: Option<&Lexicon>) -> Option<KnownInput> {
    let corrected = corrected.trim();
    let lexicon = lexicon?;
    let plain = corrected.chars().any(char::is_alphabetic) && corrected.chars().all(|c| c.is_alphanumeric() || c == '\'' || c == '-');
    if corrected.chars().count() < 3 || !plain || lexicon.is_word(corrected) {
        return None;
    }
    let same = |k: &&Known| k.name.eq_ignore_ascii_case(corrected) || (k.kind == KnownKind::Person && k.name.split_whitespace().next().is_some_and(|f| f.eq_ignore_ascii_case(corrected)));
    Some(match known.iter().find(same) {
        Some(k) => KnownInput { kind: k.kind.id().into(), name: k.name.clone(), detail: k.detail.clone(), app: k.app.clone(), uses: CORRECTION_USES, touched: None },
        None => KnownInput { kind: KnownKind::Word.id().into(), name: corrected.to_string(), uses: CORRECTION_USES, ..KnownInput::default() },
    })
}

/// The names worth biasing speech toward, likeliest first: people, apps and
/// sites the user actually used, and folder names and names from files that
/// are not ordinary words ("Krillion", not "Projects").
pub(crate) fn hint_names(known: &[Known], lexicon: Option<&Lexicon>) -> Vec<String> {
    let mut sorted: Vec<&Known> = known.iter().collect();
    sorted.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.uses.cmp(&a.uses)));
    let distinct = |k: &Known| lexicon.is_some_and(|l| k.name.split_whitespace().any(|w| !l.is_word(w)));
    let mut out: Vec<String> = Vec::new();
    for k in sorted {
        let worth = match k.kind {
            KnownKind::Place | KnownKind::Word => distinct(k),
            _ => k.uses > 0,
        };
        if worth && !out.iter().any(|o| o.eq_ignore_ascii_case(&k.name)) {
            out.push(k.name.clone());
            if out.len() >= MAX_HINTS {
                break;
            }
        }
    }
    out
}

/// Runs the rest of this thread below the user's work: a scan or a refresh
/// never takes time from speech (macOS; elsewhere the system decides).
fn lower_priority(background: bool) {
    #[cfg(target_os = "macos")]
    {
        let class = if background { libc::qos_class_t::QOS_CLASS_BACKGROUND } else { libc::qos_class_t::QOS_CLASS_UTILITY };
        // SAFETY: sets the calling thread's own quality of service; no pointers.
        let _ = unsafe { libc::pthread_set_qos_class_self_np(class, 0) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = background;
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
        let knowledge = Arc::new(Knowledge {
            app,
            db,
            settings,
            scratch,
            cache: RwLock::default(),
            scanning: AtomicBool::new(false),
            notes: Mutex::default(),
            folders: Mutex::new(()),
            folders_seen: Mutex::new(None),
        });
        knowledge.reload();
        knowledge
    }

    fn context(&self) -> ContextSettings {
        self.settings.get().context
    }

    /// Everything Flow knows, likeliest first; empty unless the user allowed it.
    pub fn known(&self) -> Arc<Vec<Known>> {
        if !self.context().allowed {
            return Arc::default();
        }
        self.cache.read().map(|c| c.clone()).unwrap_or_default()
    }

    fn reload(&self) {
        let all = ranked(self.db.known_all().unwrap_or_default());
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
            lower_priority(false);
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
                    Source::Apps => Ok(Some(scan::apps(&scan::app_roots(&home())))),
                    // The folder walk stores what it found itself, as the quiet refresh does.
                    Source::Folders => {
                        me.walk_folders(true);
                        Ok(None)
                    }
                    Source::Browser => {
                        let (sites, browser_notes) = scan::browsers(&home(), &me.scratch);
                        notes.extend(browser_notes);
                        Ok(Some(sites))
                    }
                    Source::Contacts => contacts::names().map(Some),
                    Source::Dictation | Source::Tasks => continue,
                };
                match found {
                    Ok(Some(found)) => match me.db.known_replace_source(source.id(), &found) {
                        Ok(n) => log::info!("context: {n} names from {} in {} ms", source.id(), started.elapsed().as_millis()),
                        Err(e) => log::warn!("context: could not save the names from {}: {e}", source.id()),
                    },
                    Ok(None) => {}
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
        // The folders, again and again: new and changed files are learned the same day.
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK + FOLDER_REFRESH / 4).await;
            loop {
                me.refresh_folders();
                tokio::time::sleep(FOLDER_REFRESH).await;
            }
        });
    }

    /// Walks the folders and stores what it found, one walk at a time. A
    /// refresh that finds what the last walk did writes nothing; a scan
    /// (`full`) always writes, so the names it found count as seen today.
    fn walk_folders(&self, full: bool) {
        let Ok(_one) = self.folders.lock() else { return };
        let started = Instant::now();
        let roots = scan::folder_roots(&home(), &self.settings.get().agent_folders);
        let lexicon = lexicon();
        let found = scan::folders(&roots, &home(), lexicon.as_deref());
        let fingerprint = digest(&found);
        let same = self.folders_seen.lock().is_ok_and(|seen| *seen == Some(fingerprint));
        if same && !full {
            return;
        }
        let why = if full { "scan" } else { "refresh" };
        match store_folders(&self.db, &found) {
            Ok(r) => {
                if let Ok(mut seen) = self.folders_seen.lock() {
                    *seen = Some(fingerprint);
                }
                log::info!("context: {} names from folders ({} new, {why}) in {} ms", r.total, r.added, started.elapsed().as_millis());
            }
            Err(e) => log::warn!("context: could not save the names from folders: {e}"),
        }
    }

    /// The quiet look at the folders: in the background, at the lowest
    /// priority, never during a scan, and only while Folders is on.
    fn refresh_folders(self: &Arc<Self>) {
        if !Source::Folders.on(&self.context()) || self.scanning.load(Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        let spawned = std::thread::Builder::new().name("context-folders".into()).spawn(move || {
            lower_priority(true);
            let before = me.folders_seen.lock().ok().and_then(|s| *s);
            me.walk_folders(false);
            // Turned off while the folders were read: what was found goes.
            if !Source::Folders.on(&me.context()) {
                let _ = me.db.known_clear_source(Source::Folders.id());
            }
            if me.folders_seen.lock().ok().and_then(|s| *s) != before || !Source::Folders.on(&me.context()) {
                me.reload();
                me.emit_status();
            }
        });
        if let Err(e) = spawned {
            log::warn!("context: could not look at the folders: {e}");
        }
    }

    fn bump(&self, source: Source, item: KnownInput) {
        match self.db.known_bump(source.id(), &item) {
            Ok(true) => {
                let more = item.uses.max(1);
                if let Ok(mut cache) = self.cache.write() {
                    let list = Arc::make_mut(&mut cache);
                    // It came up just now: its weight is fresh.
                    match list.iter_mut().find(|k| k.kind.id() == item.kind && k.name.eq_ignore_ascii_case(&item.name)) {
                        Some(k) => {
                            k.uses = k.uses.saturating_add(more);
                            k.weight = rank(k.uses, Some(0.0));
                        }
                        None => list.push(Known { kind: kind_of(&item.kind), name: item.name, detail: item.detail, app: item.app, uses: more, weight: rank(more, Some(0.0)) }),
                    }
                    list.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.uses.cmp(&a.uses)).then_with(|| a.name.cmp(&b.name)));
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
            self.bump(Source::Dictation, KnownInput { kind: "app".into(), name: app_name.into(), detail: Some(bundle_id.to_string()).filter(|b| !b.is_empty()), uses: 1, ..KnownInput::default() });
        }
        if let Some(host) = url.and_then(scan::host_of)
            && let Some(name) = scan::site_name(&host, &[(title.to_string(), 1)])
        {
            let origin = url.and_then(|u| u.split("://").nth(1)).and_then(|r| r.split(['/', '?', '#']).next()).map(|h| format!("https://{}", h.to_lowercase()));
            self.bump(Source::Dictation, KnownInput { kind: "site".into(), name, detail: origin, app: Some(app_name.to_string()).filter(|a| !a.is_empty()), uses: 1, touched: None });
        }
        let lexicon = lexicon();
        let words: std::collections::HashSet<&str> = said.split(|c: char| !c.is_alphanumeric() && c != '\'').collect();
        for name in names_on_screen {
            let ordinary = lexicon.as_ref().is_none_or(|l| l.is_word(name));
            if !ordinary && words.contains(name.as_str()) {
                self.bump(Source::Dictation, KnownInput { kind: "person".into(), name: name.clone(), uses: 1, ..KnownInput::default() });
            }
        }
    }

    /// Learns from a spelling the user fixed after a dictation (`heard` became
    /// `corrected`; `crate::dictation`): the name counts for more, or is
    /// learned. Only while Dictation is on in What Flow knows. True when Flow
    /// learned something.
    pub fn learn_correction(&self, corrected: &str) -> bool {
        if !Source::Dictation.on(&self.context()) {
            return false;
        }
        let known = self.known();
        let Some(item) = learn_from_correction(corrected, &known, lexicon().as_deref()) else { return false };
        log::info!("context: learned a name from a correction");
        self.bump(Source::Dictation, item);
        true
    }

    /// The names an Agent request mentions; each counts as used once more.
    pub fn learn_request(&self, request: &str) -> Vec<Known> {
        let known = self.known();
        let lexicon = lexicon();
        let found: Vec<Known> = mentions(request, &known, lexicon.as_deref()).into_iter().cloned().collect();
        if Source::Tasks.on(&self.context()) {
            for k in &found {
                self.bump(Source::Tasks, KnownInput { kind: k.kind.id().into(), name: k.name.clone(), detail: k.detail.clone(), app: k.app.clone(), uses: 1, touched: None });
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

    /// Hints for the speech recognizer: the likeliest names (`hint_names`).
    pub fn hints(&self) -> Vec<String> {
        let known = self.known();
        if known.is_empty() {
            return Vec::new();
        }
        hint_names(&known, lexicon().as_deref())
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

    fn words() -> Lexicon {
        Lexicon::from_lines("send\nme\nthe\ndeck\npitch\nnotes\nplan\nfor\nnumbers\ntrillion\ntheir\nthere\nprojects\nclients")
    }

    /// What dictation writes for `said`, with what the database knows now.
    fn dictate(db: &Db, said: &str) -> String {
        let ctx = flowship_core::Context { known: Arc::new(ranked(db.known_all().unwrap())), lexicon: Some(Arc::new(words())), ..Default::default() };
        flowship_core::process(said, &flowship_core::Options::light(), &ctx).text
    }

    fn walk(db: &Db, home: &std::path::Path) -> Replaced {
        let roots = scan::folder_roots(home, &["~/Desktop".to_string()]);
        store_folders(db, &scan::folders(&roots, home, Some(&words()))).unwrap()
    }

    #[test]
    fn names_from_folders_build_up_across_sessions_and_fix_dictation() {
        let home = std::env::temp_dir().join(format!("flowship-learning-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("Desktop/Clients")).unwrap();
        std::fs::write(home.join("Desktop/Clients/Acme pitch.key"), "").unwrap();
        let file = home.join("flowship.sqlite");

        // Session one: Flow learns what is there. Krillion is not, so it stays misheard.
        let db = Db::open(&file).unwrap();
        let first = walk(&db, &home);
        assert_eq!(first.added, first.total);
        assert_eq!(dictate(&db, "send me the crillion deck"), "Send me the crillion deck.");
        drop(db);

        // Between sessions the person starts a project and saves a file for it.
        std::fs::create_dir_all(home.join("Desktop/Krillion")).unwrap();
        std::fs::write(home.join("Desktop/Clients/Krillion numbers.numbers"), "").unwrap();

        // Session two: the quiet refresh finds it, and what was known before is still known.
        let db = Db::open(&file).unwrap();
        let second = walk(&db, &home);
        assert!(second.total > first.total && second.added >= 1, "{first:?} then {second:?}");
        let names: Vec<String> = db.known_all().unwrap().into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"Acme".to_string()) && names.contains(&"Krillion".to_string()), "{names:?}");
        let krillion = ranked(db.known_all().unwrap()).into_iter().find(|k| k.name == "Krillion").unwrap();
        assert_eq!(krillion.uses, 2, "the folder and the file that names it");
        assert!(krillion.weight >= 5, "fresh names weigh more: {krillion:?}");
        // The misspelling is fixed now, however it was heard.
        assert_eq!(dictate(&db, "send me the crillion deck"), "Send me the Krillion deck.");
        assert_eq!(dictate(&db, "the krillian numbers"), "The Krillion numbers.");
        assert_eq!(dictate(&db, "a trillion numbers"), "A trillion numbers.", "an ordinary word stays");
        // A walk that finds nothing new adds nothing.
        assert_eq!(walk(&db, &home).added, 0);

        // The file is moved away: the name is kept for a while, not forgotten at once.
        std::fs::remove_dir_all(home.join("Desktop/Krillion")).unwrap();
        std::fs::remove_file(home.join("Desktop/Clients/Krillion numbers.numbers")).unwrap();
        let third = walk(&db, &home);
        assert_eq!(third.total, second.total);
        assert_eq!(dictate(&db, "send me the crillion deck"), "Send me the Krillion deck.");
        drop(db);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_correction_teaches_a_name_and_weighs_a_known_one_more() {
        let l = words();
        let known = vec![Known::new(KnownKind::Person, "Ashlee Smith").uses(1), Known::new(KnownKind::Place, "Krillion").detail("~/Desktop/Krillion")];
        // A known name counts for more, under its own kind and full name.
        let k = learn_from_correction("Krillion", &known, Some(&l)).unwrap();
        assert_eq!((k.kind.as_str(), k.name.as_str(), k.detail.as_deref(), k.uses), ("place", "Krillion", Some("~/Desktop/Krillion"), CORRECTION_USES));
        let a = learn_from_correction("Ashlee", &known, Some(&l)).unwrap();
        assert_eq!((a.kind.as_str(), a.name.as_str()), ("person", "Ashlee Smith"));
        // A new name is learned as a word.
        let z = learn_from_correction("Zephyrly", &known, Some(&l)).unwrap();
        assert_eq!((z.kind.as_str(), z.name.as_str()), ("word", "Zephyrly"));
        // Ordinary words, and anything without a word list to tell, teach nothing.
        assert!(learn_from_correction("there", &known, Some(&l)).is_none());
        assert!(learn_from_correction("Zephyrly", &known, None).is_none());
        assert!(learn_from_correction("a.b@c", &known, Some(&l)).is_none());

        // In the database: the fixed name now outweighs a name that sounds the same.
        let db = Db::open_in_memory().unwrap();
        db.known_replace_source(
            "folders",
            &[KnownInput { kind: "word".into(), name: "Krilian".into(), uses: 1, ..Default::default() }, KnownInput { kind: "place".into(), name: "Krillion".into(), uses: 1, ..Default::default() }],
        )
        .unwrap();
        assert_eq!(dictate(&db, "the crillion deck"), "The crillion deck.", "two names sound alike: nothing changes");
        let fixed = learn_from_correction("Krillion", &ranked(db.known_all().unwrap()), Some(&l)).unwrap();
        db.known_bump("dictation", &fixed).unwrap();
        assert_eq!(dictate(&db, "the crillion deck"), "The Krillion deck.");
    }

    #[test]
    fn speech_hints_are_the_likeliest_names_that_are_not_words() {
        let l = words();
        let known = vec![
            Known::new(KnownKind::Place, "Projects").uses(9),
            Known::new(KnownKind::Place, "Krillion").weight(6),
            Known::new(KnownKind::Word, "Acme").weight(3),
            Known::new(KnownKind::Site, "DeltaMath").uses(40),
            Known::new(KnownKind::Person, "Ashlee Smith"),
            Known::new(KnownKind::App, "Figma").uses(2),
        ];
        assert_eq!(hint_names(&known, Some(&l)), ["DeltaMath", "Krillion", "Acme", "Figma"]);
        // Without a word list, folder names and names from files are not hints.
        assert_eq!(hint_names(&known, None), ["DeltaMath", "Figma"]);
        let many: Vec<Known> = (0..60).map(|i| Known::new(KnownKind::App, &format!("Appname{i}")).uses(1)).collect();
        assert_eq!(hint_names(&many, Some(&l)).len(), MAX_HINTS);
    }

    #[test]
    fn weights_come_from_uses_and_when_a_name_last_came_up() {
        let now = time::OffsetDateTime::now_utc();
        let entry = |name: &str, uses: u32, touched: Option<String>| KnownEntry {
            id: name.into(),
            kind: "place".into(),
            name: name.into(),
            detail: None,
            app: None,
            source: "folders".into(),
            uses,
            first_seen: now_iso(),
            last_seen: now_iso(),
            touched,
        };
        let year_ago = crate::db::iso(now - time::Duration::days(365));
        let list = ranked(vec![entry("Oldproj", 3, Some(year_ago)), entry("Krillion", 1, Some(now_iso())), entry("Nodate", 2, None)]);
        let order: Vec<(&str, u32)> = list.iter().map(|k| (k.name.as_str(), k.weight)).collect();
        assert_eq!(order, [("Krillion", 5), ("Oldproj", 2), ("Nodate", 2)]);
        assert_eq!(days_since(Some("not a time"), now), None);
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
