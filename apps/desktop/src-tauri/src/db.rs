//! SQLite storage: history, dictionary, snippets, provider key hints, and a
//! small key-value table. One connection behind a mutex; every query is short.
//!
//! Row types serialize exactly like the TypeScript bridge types (camelCase).

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

const SCHEMA_VERSION: i64 = 1;

const SCHEMA_V1: &str = r#"
CREATE TABLE IF NOT EXISTS history (
    id           TEXT PRIMARY KEY,
    created_at   TEXT NOT NULL,
    app_name     TEXT,
    app_id       TEXT,
    mode         TEXT NOT NULL,
    raw          TEXT NOT NULL,
    text         TEXT NOT NULL,
    duration_ms  INTEGER NOT NULL DEFAULT 0,
    words        INTEGER NOT NULL DEFAULT 0,
    language     TEXT NOT NULL DEFAULT '',
    inserted_via TEXT NOT NULL,
    edits        TEXT NOT NULL DEFAULT '[]',
    app_kind     TEXT,
    audio_path   TEXT
);
CREATE INDEX IF NOT EXISTS history_created_at ON history (created_at DESC);

CREATE TABLE IF NOT EXISTS dictionary (
    id         TEXT PRIMARY KEY,
    term       TEXT NOT NULL,
    heard_as   TEXT,
    source     TEXT NOT NULL CHECK (source IN ('manual', 'learned')),
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS dictionary_term ON dictionary (term COLLATE NOCASE);

-- Learned words the user deleted are never learned again.
CREATE TABLE IF NOT EXISTS learned_tombstones (
    term TEXT PRIMARY KEY COLLATE NOCASE
);

CREATE TABLE IF NOT EXISTS snippets (
    id         TEXT PRIMARY KEY,
    trigger    TEXT NOT NULL,
    expansion  TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS snippets_trigger ON snippets (trigger COLLATE NOCASE);

-- Code mode: masked hints only. Keys themselves live in the Keychain.
CREATE TABLE IF NOT EXISTS provider_keys (
    provider   TEXT PRIMARY KEY,
    hint       TEXT NOT NULL,
    base_url   TEXT,
    model      TEXT,
    verified   INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS kv (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// Per-day dictation totals for the streak (decision D76). Kept apart from history, so
/// clearing history or its retention never resets the streak. Created on every open, so
/// databases from earlier builds gain it without a version bump.
const USAGE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS usage_days (
    date    TEXT PRIMARY KEY,
    words   INTEGER NOT NULL DEFAULT 0,
    tokens  INTEGER NOT NULL DEFAULT 0,
    seconds INTEGER NOT NULL DEFAULT 0
);
"#;

/// What Flow knows (D83): names and words learned from the user's Mac, only
/// after they allowed it. Created on every open, like `usage_days`.
const KNOWN_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS known (
    id         TEXT PRIMARY KEY,
    kind       TEXT NOT NULL,
    name       TEXT NOT NULL COLLATE NOCASE,
    detail     TEXT,
    app        TEXT,
    source     TEXT NOT NULL,
    uses       INTEGER NOT NULL DEFAULT 0,
    first_seen TEXT NOT NULL,
    last_seen  TEXT NOT NULL,
    touched    TEXT,
    UNIQUE (kind, name)
);
CREATE INDEX IF NOT EXISTS known_source ON known (source);

-- Names the user removed are never learned again.
CREATE TABLE IF NOT EXISTS known_tombstones (
    kind TEXT NOT NULL,
    name TEXT NOT NULL COLLATE NOCASE,
    PRIMARY KEY (kind, name)
);
"#;

/// Sources that learn over time; a scan of the Mac takes their names over.
const LEARNED_SOURCES: &str = "('dictation', 'tasks')";

/// The columns of a known name, in `Db::known_row`'s order.
const KNOWN_COLUMNS: &str = "id, kind, name, detail, app, source, uses, first_seen, last_seen, touched";

/// The later of two optional times in SQL: `a` is the row's, `b` the new one's.
const LATER_TOUCHED: &str = "CASE WHEN excluded.touched IS NULL THEN known.touched WHEN known.touched IS NULL OR excluded.touched > known.touched THEN excluded.touched ELSE known.touched END";

/* ------------------------------------------------------------------ types */

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppRef {
    pub name: String,
    pub bundle_id: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEntry {
    pub id: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<AppRef>,
    /// "dictation" | "command" | "agent" | "code"
    pub mode: String,
    pub raw: String,
    pub text: String,
    pub duration_ms: u64,
    pub words: u32,
    pub language: String,
    /// "paste" | "accessibility" | "typing" | "clipboard"
    pub inserted_via: String,
    pub edits: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_kind: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryQuery {
    pub query: Option<String>,
    pub limit: Option<u32>,
    pub before: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub id: String,
    pub term: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heard_as: Option<String>,
    /// "manual" | "learned"
    pub source: String,
    pub created_at: String,
}

/// What the UI sends to `dictionary_upsert`.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryInput {
    #[serde(default)]
    pub id: Option<String>,
    pub term: String,
    #[serde(default)]
    pub heard_as: Option<String>,
    #[serde(default = "manual")]
    pub source: String,
}

/// A name Flow knows (D83), as the UI lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownEntry {
    pub id: String,
    /// "person" | "app" | "site" | "place" | "word"
    pub kind: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// "contacts" | "apps" | "folders" | "browser" | "dictation" | "tasks"
    pub source: String,
    pub uses: u32,
    pub first_seen: String,
    pub last_seen: String,
    /// When it last came up: the newest file or folder carrying it, the last
    /// visit, the last dictation. None when its source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touched: Option<String>,
}

/// A name found by a scan or learned in use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KnownInput {
    pub kind: String,
    pub name: String,
    pub detail: Option<String>,
    pub app: Option<String>,
    pub uses: u32,
    /// When it last came up, as `now_iso` writes it; None when unknown.
    pub touched: Option<String>,
}

/// What one scan changed for its source.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Replaced {
    /// Names the source holds now.
    pub total: usize,
    /// Names it did not hold before.
    pub added: usize,
}

/// One page of known names and how many match in all.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KnownPage {
    pub items: Vec<KnownEntry>,
    pub total: u32,
}

fn manual() -> String {
    "manual".into()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snippet {
    pub id: String,
    pub trigger: String,
    pub expansion: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetInput {
    #[serde(default)]
    pub id: Option<String>,
    pub trigger: String,
    pub expansion: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderKeyStatus {
    pub provider: String,
    pub hint: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub verified: bool,
}

/* ------------------------------------------------------------------ limits */

/// Same caps Wispr documents: 60 characters for a term or trigger, 4,000 for an expansion.
pub const MAX_TERM: usize = 60;
pub const MAX_EXPANSION: usize = 4000;

/* --------------------------------------------------------------------- db */

pub struct Db {
    conn: Mutex<Connection>,
}

pub type DbResult<T> = Result<T, String>;

fn err(e: rusqlite::Error) -> String {
    format!("Storage error: {e}")
}

/// Current time as an ISO 8601 UTC string with millisecond precision
/// ("2026-12-02T11:20:00.123Z"), the same shape as JavaScript's toISOString.
/// Fixed precision keeps string order equal to time order.
pub fn now_iso() -> String {
    iso(time::OffsetDateTime::now_utc())
}

pub fn iso(t: time::OffsetDateTime) -> String {
    let t = t.to_offset(time::UtcOffset::UTC);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z", t.year(), u8::from(t.month()), t.day(), t.hour(), t.minute(), t.second(), t.millisecond())
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn clean_opt(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The file itself is damaged or is no database, as SQLite says.
fn is_broken(e: &rusqlite::Error) -> bool {
    matches!(e.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase))
}

impl Db {
    /// Opens (or creates) the database. A file that is not a whole database any
    /// more is moved aside as `flowship.sqlite.bad`, its write-ahead log with it
    /// (left behind, that log would be read into the new file), and a fresh one
    /// is created. Any other trouble (another process holds it, the disk is
    /// full) leaves the file where it is and is an error: the history in it is fine.
    pub fn open(path: &Path) -> DbResult<Db> {
        let conn = match Connection::open(path).and_then(Db::prepare) {
            Ok(c) => c,
            Err(first) if !is_broken(&first) => return Err(err(first)),
            Err(first) => {
                log::warn!("the database is broken ({first}); it is kept beside a new one");
                for part in ["", "-wal", "-shm"] {
                    let with = |base: &Path| {
                        let mut name = base.as_os_str().to_owned();
                        name.push(part);
                        std::path::PathBuf::from(name)
                    };
                    let _ = std::fs::rename(with(path), with(&path.with_extension("sqlite.bad")));
                }
                Connection::open(path).and_then(Db::prepare).map_err(err)?
            }
        };
        Ok(Db { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> DbResult<Db> {
        let conn = Connection::open_in_memory().and_then(Db::prepare).map_err(err)?;
        Ok(Db { conn: Mutex::new(conn) })
    }

    fn prepare(conn: Connection) -> rusqlite::Result<Connection> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(3))?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            conn.execute_batch(SCHEMA_V1)?;
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        conn.execute_batch(USAGE_SCHEMA)?;
        conn.execute_batch(KNOWN_SCHEMA)?;
        // Databases from before recency was kept gain the column (empty).
        let has_touched: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('known') WHERE name = 'touched')", [], |r| r.get(0))?;
        if !has_touched {
            conn.execute_batch("ALTER TABLE known ADD COLUMN touched TEXT")?;
        }
        Ok(conn)
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        match self.conn.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        }
    }

    /* ------------------------------------------------------------ history */

    pub fn history_insert(&self, e: &HistoryEntry, audio_path: Option<&str>) -> DbResult<()> {
        let edits = serde_json::to_string(&e.edits).unwrap_or_else(|_| "[]".into());
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO history (id, created_at, app_name, app_id, mode, raw, text, duration_ms, words, language, inserted_via, edits, app_kind, audio_path)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    e.id,
                    e.created_at,
                    e.app.as_ref().map(|a| a.name.clone()),
                    e.app.as_ref().map(|a| a.bundle_id.clone()),
                    e.mode,
                    e.raw,
                    e.text,
                    e.duration_ms as i64,
                    e.words as i64,
                    e.language,
                    e.inserted_via,
                    edits,
                    e.app_kind,
                    audio_path,
                ],
            )
            .map(|_| ())
            .map_err(err)
    }

    fn history_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HistoryEntry> {
        let app_name: Option<String> = r.get("app_name")?;
        let app_id: Option<String> = r.get("app_id")?;
        let edits: String = r.get("edits")?;
        let duration: i64 = r.get("duration_ms")?;
        let words: i64 = r.get("words")?;
        Ok(HistoryEntry {
            id: r.get("id")?,
            created_at: r.get("created_at")?,
            app: match (app_name, app_id) {
                (Some(name), id) => Some(AppRef { name, bundle_id: id.unwrap_or_default() }),
                (None, Some(id)) => Some(AppRef { name: id.clone(), bundle_id: id }),
                (None, None) => None,
            },
            mode: r.get("mode")?,
            raw: r.get("raw")?,
            text: r.get("text")?,
            duration_ms: duration.max(0) as u64,
            words: words.clamp(0, u32::MAX as i64) as u32,
            language: r.get("language")?,
            inserted_via: r.get("inserted_via")?,
            edits: serde_json::from_str(&edits).unwrap_or_default(),
            app_kind: r.get("app_kind")?,
        })
    }

    /// Newest first. `query` matches text, raw text, and app name (case-insensitive for ASCII).
    pub fn history_list(&self, q: &HistoryQuery) -> DbResult<Vec<HistoryEntry>> {
        let limit = q.limit.unwrap_or(200).clamp(1, 1000) as i64;
        let needle = q.query.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| format!("%{}%", escape_like(s)));
        let before = q.before.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT * FROM history
                 WHERE (?1 IS NULL OR text LIKE ?1 ESCAPE '\\' OR raw LIKE ?1 ESCAPE '\\' OR app_name LIKE ?1 ESCAPE '\\')
                   AND (?2 IS NULL OR created_at < ?2)
                 ORDER BY created_at DESC
                 LIMIT ?3",
            )
            .map_err(err)?;
        let rows = stmt.query_map(params![needle, before, limit], Db::history_row).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn history_get(&self, id: &str) -> DbResult<Option<HistoryEntry>> {
        self.lock().query_row("SELECT * FROM history WHERE id = ?1", [id], Db::history_row).optional().map_err(err)
    }

    /// Removes an entry and returns its saved audio path, if any.
    pub fn history_remove(&self, id: &str) -> DbResult<Option<String>> {
        let conn = self.lock();
        let audio: Option<String> = conn.query_row("SELECT audio_path FROM history WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(err)?.flatten();
        conn.execute("DELETE FROM history WHERE id = ?1", [id]).map_err(err)?;
        Ok(audio)
    }

    /// Removes everything and returns the saved audio paths.
    pub fn history_clear(&self) -> DbResult<Vec<String>> {
        let conn = self.lock();
        let audio = {
            let mut stmt = conn.prepare("SELECT audio_path FROM history WHERE audio_path IS NOT NULL").map_err(err)?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
            rows.filter_map(Result::ok).collect::<Vec<_>>()
        };
        conn.execute("DELETE FROM history", []).map_err(err)?;
        Ok(audio)
    }

    /// Deletes entries older than `days` (0 keeps everything). Returns how many were deleted.
    pub fn history_purge(&self, days: u32) -> DbResult<usize> {
        if days == 0 {
            return Ok(0);
        }
        let cutoff = iso(time::OffsetDateTime::now_utc() - time::Duration::days(days as i64));
        self.history_purge_before(&cutoff)
    }

    pub fn history_purge_before(&self, cutoff_iso: &str) -> DbResult<usize> {
        self.lock().execute("DELETE FROM history WHERE created_at < ?1", [cutoff_iso]).map_err(err)
    }

    /* --------------------------------------------------------- dictionary */

    fn dictionary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DictionaryEntry> {
        Ok(DictionaryEntry { id: r.get("id")?, term: r.get("term")?, heard_as: r.get("heard_as")?, source: r.get("source")?, created_at: r.get("created_at")? })
    }

    pub fn dictionary_list(&self) -> DbResult<Vec<DictionaryEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM dictionary ORDER BY created_at DESC").map_err(err)?;
        let rows = stmt.query_map([], Db::dictionary_row).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    /// Adds or updates an entry. Without an id, an entry with the same term and
    /// "heard as" (ignoring case) is updated instead of duplicated.
    pub fn dictionary_upsert(&self, input: DictionaryInput) -> DbResult<DictionaryEntry> {
        let term = input.term.trim().to_string();
        if term.is_empty() {
            return Err("Add a word or phrase first.".into());
        }
        if term.chars().count() > MAX_TERM {
            return Err(format!("Keep entries to {MAX_TERM} characters or fewer."));
        }
        let heard_as = clean_opt(input.heard_as);
        if heard_as.as_ref().is_some_and(|h| h.chars().count() > MAX_TERM) {
            return Err(format!("Keep entries to {MAX_TERM} characters or fewer."));
        }
        let source = if input.source == "learned" { "learned" } else { "manual" }.to_string();
        let conn = self.lock();
        let existing: Option<DictionaryEntry> = match input.id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => conn.query_row("SELECT * FROM dictionary WHERE id = ?1", [id], Db::dictionary_row).optional().map_err(err)?,
            None => conn
                .query_row("SELECT * FROM dictionary WHERE term = ?1 COLLATE NOCASE AND IFNULL(heard_as, '') = IFNULL(?2, '') COLLATE NOCASE", params![term, heard_as], Db::dictionary_row)
                .optional()
                .map_err(err)?,
        };
        let entry = DictionaryEntry {
            id: existing.as_ref().map(|e| e.id.clone()).or(input.id.filter(|s| !s.is_empty())).unwrap_or_else(new_id),
            term,
            heard_as,
            source,
            created_at: existing.as_ref().map(|e| e.created_at.clone()).unwrap_or_else(now_iso),
        };
        conn.execute(
            "INSERT OR REPLACE INTO dictionary (id, term, heard_as, source, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![entry.id, entry.term, entry.heard_as, entry.source, entry.created_at],
        )
        .map_err(err)?;
        Ok(entry)
    }

    /// Removes an entry. A learned word that is removed is never learned again.
    pub fn dictionary_remove(&self, id: &str) -> DbResult<()> {
        let conn = self.lock();
        let removed: Option<(String, String)> = conn.query_row("SELECT term, source FROM dictionary WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(err)?;
        conn.execute("DELETE FROM dictionary WHERE id = ?1", [id]).map_err(err)?;
        if let Some((term, source)) = removed
            && source == "learned"
        {
            conn.execute("INSERT OR IGNORE INTO learned_tombstones (term) VALUES (?1)", [term]).map_err(err)?;
        }
        Ok(())
    }

    /// Adds a learned word unless it is already known or was deleted before.
    /// Returns the new entry when one was added.
    pub fn dictionary_learn(&self, term: &str) -> DbResult<Option<DictionaryEntry>> {
        let term = term.trim();
        if term.is_empty() || term.chars().count() > MAX_TERM {
            return Ok(None);
        }
        {
            let conn = self.lock();
            let known: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM dictionary WHERE term = ?1 COLLATE NOCASE)", [term], |r| r.get(0)).map_err(err)?;
            let tombstoned: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM learned_tombstones WHERE term = ?1)", [term], |r| r.get(0)).map_err(err)?;
            if known || tombstoned {
                return Ok(None);
            }
        }
        self.dictionary_upsert(DictionaryInput { id: None, term: term.to_string(), heard_as: None, source: "learned".into() }).map(Some)
    }

    /// Learns how a word was misheard: the next time speech gives `heard`,
    /// `term` is written. Not when `heard` already leads somewhere, differs
    /// only in its capitals, or the user deleted the learned word before.
    pub fn dictionary_learn_heard(&self, term: &str, heard: &str) -> DbResult<Option<DictionaryEntry>> {
        let (term, heard) = (term.trim(), heard.trim());
        if term.is_empty() || heard.is_empty() || term.chars().count() > MAX_TERM || heard.chars().count() > MAX_TERM || term.to_lowercase() == heard.to_lowercase() {
            return Ok(None);
        }
        {
            let conn = self.lock();
            let taken: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM dictionary WHERE heard_as = ?1 COLLATE NOCASE)", [heard], |r| r.get(0)).map_err(err)?;
            let tombstoned: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM learned_tombstones WHERE term = ?1)", [term], |r| r.get(0)).map_err(err)?;
            if taken || tombstoned {
                return Ok(None);
            }
        }
        self.dictionary_upsert(DictionaryInput { id: None, term: term.to_string(), heard_as: Some(heard.to_string()), source: "learned".into() }).map(Some)
    }

    /* ----------------------------------------------------------- snippets */

    fn snippet_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Snippet> {
        Ok(Snippet { id: r.get("id")?, trigger: r.get("trigger")?, expansion: r.get("expansion")?, created_at: r.get("created_at")? })
    }

    pub fn snippets_list(&self) -> DbResult<Vec<Snippet>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM snippets ORDER BY created_at DESC").map_err(err)?;
        let rows = stmt.query_map([], Db::snippet_row).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn snippets_upsert(&self, input: SnippetInput) -> DbResult<Snippet> {
        let trigger = input.trigger.trim().to_string();
        if trigger.is_empty() {
            return Err("Add a trigger phrase first.".into());
        }
        if trigger.chars().count() > MAX_TERM {
            return Err(format!("Keep triggers to {MAX_TERM} characters or fewer."));
        }
        if input.expansion.trim().is_empty() {
            return Err("Add the text the trigger should expand to.".into());
        }
        if input.expansion.chars().count() > MAX_EXPANSION {
            return Err(format!("Keep snippets to {MAX_EXPANSION} characters or fewer."));
        }
        let conn = self.lock();
        let existing: Option<Snippet> = match input.id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => conn.query_row("SELECT * FROM snippets WHERE id = ?1", [id], Db::snippet_row).optional().map_err(err)?,
            None => conn.query_row("SELECT * FROM snippets WHERE trigger = ?1 COLLATE NOCASE", [&trigger], Db::snippet_row).optional().map_err(err)?,
        };
        let snippet = Snippet {
            id: existing.as_ref().map(|e| e.id.clone()).or(input.id.filter(|s| !s.is_empty())).unwrap_or_else(new_id),
            trigger,
            expansion: input.expansion,
            created_at: existing.as_ref().map(|e| e.created_at.clone()).unwrap_or_else(now_iso),
        };
        conn.execute("INSERT OR REPLACE INTO snippets (id, trigger, expansion, created_at) VALUES (?1, ?2, ?3, ?4)", params![snippet.id, snippet.trigger, snippet.expansion, snippet.created_at])
            .map_err(err)?;
        Ok(snippet)
    }

    pub fn snippets_remove(&self, id: &str) -> DbResult<()> {
        self.lock().execute("DELETE FROM snippets WHERE id = ?1", [id]).map(|_| ()).map_err(err)
    }

    /* -------------------------------------------------------- key hints */

    pub fn keys_list(&self) -> DbResult<Vec<ProviderKeyStatus>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT provider, hint, base_url, model, verified FROM provider_keys ORDER BY updated_at DESC").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok(ProviderKeyStatus { provider: r.get(0)?, hint: r.get(1)?, base_url: r.get(2)?, model: r.get(3)?, verified: r.get::<_, i64>(4)? != 0 })).map_err(err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(err)
    }

    pub fn keys_upsert(&self, status: &ProviderKeyStatus) -> DbResult<()> {
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO provider_keys (provider, hint, base_url, model, verified, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![status.provider, status.hint, status.base_url, status.model, status.verified as i64, now_iso()],
            )
            .map(|_| ())
            .map_err(err)
    }

    /// Makes a saved key the newest, so it is the one in use (D95).
    pub fn keys_touch(&self, provider: &str) -> DbResult<()> {
        let changed = self.lock().execute("UPDATE provider_keys SET updated_at = ?2 WHERE provider = ?1", params![provider, now_iso()]).map_err(err)?;
        if changed == 0 { Err("That key is not saved.".into()) } else { Ok(()) }
    }

    pub fn keys_set_model(&self, provider: &str, model: &str) -> DbResult<()> {
        let changed = self.lock().execute("UPDATE provider_keys SET model = ?2 WHERE provider = ?1", params![provider, model]).map_err(err)?;
        if changed == 0 { Err("That key is not saved.".into()) } else { Ok(()) }
    }

    pub fn keys_remove(&self, provider: &str) -> DbResult<()> {
        self.lock().execute("DELETE FROM provider_keys WHERE provider = ?1", [provider]).map(|_| ()).map_err(err)
    }

    /* ----------------------------------------------------------------- kv */

    pub fn kv_get(&self, key: &str) -> DbResult<Option<String>> {
        self.lock().query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0)).optional().map_err(err)
    }

    pub fn kv_set(&self, key: &str, value: &str) -> DbResult<()> {
        self.lock().execute("INSERT OR REPLACE INTO kv (key, value) VALUES (?1, ?2)", params![key, value]).map(|_| ()).map_err(err)
    }

    /* -------------------------------------------------------------- known */

    fn known_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<KnownEntry> {
        Ok(KnownEntry {
            id: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            detail: r.get(3)?,
            app: r.get(4)?,
            source: r.get(5)?,
            uses: u32::try_from(r.get::<_, i64>(6)?).unwrap_or(u32::MAX),
            first_seen: r.get(7)?,
            last_seen: r.get(8)?,
            touched: r.get(9)?,
        })
    }

    /// Stores what one scan of `source` found. Names the scan no longer
    /// finds (an app removed, a contact deleted) are dropped, names learned
    /// in use are taken over, and names the user removed stay removed.
    /// Returns how many names the source holds now.
    pub fn known_replace_source(&self, source: &str, found: &[KnownInput]) -> DbResult<usize> {
        self.known_refresh_source(source, found, None).map(|r| r.total)
    }

    /// Like `known_replace_source`, but a name the scan no longer finds is
    /// kept while it was last found after `keep_since` (an ISO time): a folder
    /// on a drive that is not plugged in, or one macOS did not let FlowShip
    /// read this time, is not forgotten at once.
    pub fn known_refresh_source(&self, source: &str, found: &[KnownInput], keep_since: Option<&str>) -> DbResult<Replaced> {
        let now = now_iso();
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(err)?;
        let mut added = 0usize;
        {
            let mut removed = tx.prepare("SELECT 1 FROM known_tombstones WHERE kind = ?1 AND name = ?2").map_err(err)?;
            let mut held = tx.prepare("SELECT 1 FROM known WHERE kind = ?1 AND name = ?2 AND source = ?3").map_err(err)?;
            let mut upsert = tx
                .prepare(&format!(
                    "INSERT INTO known (id, kind, name, detail, app, source, uses, first_seen, last_seen, touched)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)
                     ON CONFLICT(kind, name) DO UPDATE SET
                        name = CASE WHEN known.source IN {LEARNED_SOURCES} OR known.source = excluded.source THEN excluded.name ELSE known.name END,
                        detail = COALESCE(excluded.detail, known.detail),
                        app = COALESCE(excluded.app, known.app),
                        source = CASE WHEN known.source IN {LEARNED_SOURCES} THEN excluded.source ELSE known.source END,
                        uses = MAX(known.uses, excluded.uses),
                        last_seen = excluded.last_seen,
                        touched = {LATER_TOUCHED}"
                ))
                .map_err(err)?;
            for item in found {
                let name = item.name.trim();
                if name.is_empty() || removed.exists(params![item.kind, name]).map_err(err)? {
                    continue;
                }
                if !held.exists(params![item.kind, name, source]).map_err(err)? {
                    added += 1;
                }
                upsert.execute(params![new_id(), item.kind, name, item.detail, item.app, source, i64::from(item.uses), now, item.touched]).map_err(err)?;
            }
        }
        // Not found this time (names compare without case, like the table does), and not kept.
        let found: HashSet<(String, String)> = found.iter().map(|i| (i.kind.clone(), i.name.trim().to_lowercase())).collect();
        let unseen: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id, kind, name, last_seen FROM known WHERE source = ?1").map_err(err)?;
            let rows = stmt.query_map([source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))).map_err(err)?;
            let rows = rows.collect::<Result<Vec<_>, _>>().map_err(err)?;
            rows.into_iter()
                .filter(|(_, kind, name, last_seen)| !found.contains(&(kind.clone(), name.to_lowercase())) && keep_since.is_none_or(|since| last_seen.as_str() < since))
                .map(|(id, ..)| id)
                .collect()
        };
        for id in unseen {
            tx.execute("DELETE FROM known WHERE id = ?1", [id]).map_err(err)?;
        }
        let count: i64 = tx.query_row("SELECT COUNT(*) FROM known WHERE source = ?1", [source], |r| r.get(0)).map_err(err)?;
        tx.commit().map_err(err)?;
        // A name taken over from dictation or a request counts as new to the source.
        Ok(Replaced { total: usize::try_from(count).unwrap_or(0), added })
    }

    /// One more use of a name, from dictation or a request (`item.uses` more
    /// when it says so: a correction counts for more); adds it when it is
    /// new. It came up now. False when the user removed it before.
    pub fn known_bump(&self, source: &str, item: &KnownInput) -> DbResult<bool> {
        let name = item.name.trim();
        if name.is_empty() {
            return Ok(false);
        }
        let conn = self.lock();
        let removed = conn.query_row("SELECT 1 FROM known_tombstones WHERE kind = ?1 AND name = ?2", params![item.kind, name], |_| Ok(())).optional().map_err(err)?.is_some();
        if removed {
            return Ok(false);
        }
        conn.execute(
            "INSERT INTO known (id, kind, name, detail, app, source, uses, first_seen, last_seen, touched)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?8, ?7, ?7, ?7)
             ON CONFLICT(kind, name) DO UPDATE SET
                uses = known.uses + excluded.uses,
                detail = COALESCE(known.detail, excluded.detail),
                app = COALESCE(excluded.app, known.app),
                last_seen = excluded.last_seen,
                touched = excluded.touched",
            params![new_id(), item.kind, name, item.detail, item.app, source, now_iso(), i64::from(item.uses.max(1))],
        )
        .map_err(err)?;
        Ok(true)
    }

    /// Everything known, most used first.
    pub fn known_all(&self) -> DbResult<Vec<KnownEntry>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(&format!("SELECT {KNOWN_COLUMNS} FROM known ORDER BY uses DESC, name")).map_err(err)?;
        let rows = stmt.query_map([], Db::known_row).map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }

    /// A page of known names: `kind` narrows to one kind, `query` matches the
    /// name, the address or path, or the app. Most used first.
    pub fn known_list(&self, query: Option<&str>, kind: Option<&str>, offset: u32, limit: u32) -> DbResult<KnownPage> {
        let like = query.map(str::trim).filter(|q| !q.is_empty()).map(|q| format!("%{}%", escape_like(q)));
        let kind = kind.filter(|k| !k.is_empty());
        let filter = "(?1 IS NULL OR name LIKE ?1 ESCAPE '\\' OR detail LIKE ?1 ESCAPE '\\' OR app LIKE ?1 ESCAPE '\\') AND (?2 IS NULL OR kind = ?2)";
        let conn = self.lock();
        let total: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM known WHERE {filter}"), params![like, kind], |r| r.get(0)).map_err(err)?;
        let mut stmt = conn
            .prepare(&format!(
                "SELECT {KNOWN_COLUMNS} FROM known WHERE {filter}
                 ORDER BY uses DESC, name LIMIT ?3 OFFSET ?4"
            ))
            .map_err(err)?;
        let rows = stmt.query_map(params![like, kind, i64::from(limit.clamp(1, 200)), i64::from(offset)], Db::known_row).map_err(err)?;
        let items = rows.collect::<Result<Vec<_>, _>>().map_err(err)?;
        Ok(KnownPage { items, total: u32::try_from(total).unwrap_or(0) })
    }

    /// How many names of each kind.
    pub fn known_counts(&self) -> DbResult<Vec<(String, u32)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT kind, COUNT(*) FROM known GROUP BY kind").map_err(err)?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, u32::try_from(r.get::<_, i64>(1)?).unwrap_or(0)))).map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }

    /// Removes a name and remembers not to learn it again.
    pub fn known_remove(&self, id: &str) -> DbResult<Option<KnownEntry>> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(err)?;
        let entry = tx.query_row(&format!("SELECT {KNOWN_COLUMNS} FROM known WHERE id = ?1"), [id], Db::known_row).optional().map_err(err)?;
        if let Some(e) = &entry {
            tx.execute("DELETE FROM known WHERE id = ?1", [id]).map_err(err)?;
            tx.execute("INSERT OR IGNORE INTO known_tombstones (kind, name) VALUES (?1, ?2)", params![e.kind, e.name]).map_err(err)?;
        }
        tx.commit().map_err(err)?;
        Ok(entry)
    }

    /// Puts a removed name back (Undo).
    pub fn known_restore(&self, entry: &KnownEntry) -> DbResult<()> {
        let mut conn = self.lock();
        let tx = conn.transaction().map_err(err)?;
        tx.execute("DELETE FROM known_tombstones WHERE kind = ?1 AND name = ?2", params![entry.kind, entry.name]).map_err(err)?;
        tx.execute(
            "INSERT OR IGNORE INTO known (id, kind, name, detail, app, source, uses, first_seen, last_seen, touched) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![entry.id, entry.kind, entry.name, entry.detail, entry.app, entry.source, i64::from(entry.uses), entry.first_seen, entry.last_seen, entry.touched],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }

    /// Forgets the names one source found or learned.
    pub fn known_clear_source(&self, source: &str) -> DbResult<usize> {
        self.lock().execute("DELETE FROM known WHERE source = ?1", [source]).map_err(err)
    }

    /// Forgets everything, removed names included.
    pub fn known_clear(&self) -> DbResult<()> {
        self.lock().execute_batch("DELETE FROM known; DELETE FROM known_tombstones;").map_err(err)
    }

    /* -------------------------------------------------------------- usage */

    /// Adds one finished dictation to its local day.
    pub fn usage_add(&self, date: &str, words: u64, tokens: u64, seconds: u64) -> DbResult<()> {
        let (w, t, s) = (i64::try_from(words).unwrap_or(i64::MAX), i64::try_from(tokens).unwrap_or(i64::MAX), i64::try_from(seconds).unwrap_or(i64::MAX));
        self.lock()
            .execute(
                "INSERT INTO usage_days (date, words, tokens, seconds) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(date) DO UPDATE SET words = words + excluded.words, tokens = tokens + excluded.tokens, seconds = seconds + excluded.seconds",
                params![date, w, t, s],
            )
            .map(|_| ())
            .map_err(err)
    }

    /// Every day with a dictation, oldest first, as (date, words, tokens, seconds).
    pub fn usage_days(&self) -> DbResult<Vec<(String, u64, u64, u64)>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT date, words, tokens, seconds FROM usage_days ORDER BY date").map_err(err)?;
        let rows = stmt
            .query_map([], |r| {
                let n = |i: usize| r.get::<_, i64>(i).map(|v| u64::try_from(v).unwrap_or(0));
                Ok((r.get::<_, String>(0)?, n(1)?, n(2)?, n(3)?))
            })
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }

    /// Clears the streak and totals; history is untouched.
    pub fn usage_reset(&self) -> DbResult<()> {
        self.lock().execute("DELETE FROM usage_days", []).map(|_| ()).map_err(err)
    }
}

/* ------------------------------------------------------------------ tests */

#[cfg(test)]
mod tests {
    use super::*;

    /// The other half of the test below: FlowShip in the middle of writing, in a process of its own. It does nothing
    /// unless that test started it.
    #[test]
    fn writes_until_it_is_killed() {
        let Some(path) = std::env::var_os("FLOWSHIP_TEST_KILLED_DB") else { return };
        let db = Db::open(Path::new(&path)).unwrap();
        for i in 0..1_000_000u64 {
            let words = format!("entry {i} {}", "with enough words to fill a page of the log ".repeat(40));
            db.history_insert(&entry(&format!("h{i}"), &now_iso(), &words, "Notes"), None).unwrap();
            db.usage_add("2026-12-18", 1, 1, 1).unwrap();
            // What is written from here on is committed: the other process reads this line.
            println!("done {i}");
        }
    }

    /// The Kill Switch, Force Quit and a crash are SIGKILL: whatever was saved before is there after, the file is whole,
    /// and FlowShip never starts a new database over the old one.
    #[cfg(unix)]
    #[test]
    fn the_database_survives_being_killed_in_the_middle_of_a_write() {
        use std::io::BufRead;
        let dir = std::env::temp_dir().join(format!("flowship-killed-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flowship.sqlite");
        let mut saved = 0u64;
        for round in 1..=4u64 {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["db::tests::writes_until_it_is_killed", "--exact", "--nocapture", "--test-threads=1"])
                .env("FLOWSHIP_TEST_KILLED_DB", dir.join(format!("round-{round}.sqlite")))
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let mut lines = std::io::BufReader::new(child.stdout.take().unwrap()).lines();
            // Let it write for a while, then end it with no warning, as it goes on writing.
            let mut last = 0;
            while let Some(Ok(line)) = lines.next() {
                if let Some(n) = line.rsplit("done ").next().and_then(|n| n.trim().parse::<u64>().ok()) {
                    last = n;
                    if n >= 25 * round {
                        break;
                    }
                }
            }
            child.kill().unwrap();
            child.wait().unwrap();
            // Lines it had written before the kill count too.
            for line in lines.map_while(Result::ok) {
                last = line.rsplit("done ").next().and_then(|n| n.trim().parse().ok()).unwrap_or(last);
            }
            let file = dir.join(format!("round-{round}.sqlite"));
            let db = Db::open(&file).unwrap();
            assert!(!file.with_extension("sqlite.bad").exists(), "the old database was opened, not replaced");
            let whole: String = db.lock().query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
            assert_eq!(whole, "ok");
            for i in [0, last / 2, last] {
                assert!(db.history_get(&format!("h{i}")).unwrap().is_some(), "round {round}: entry {i} of {last} was saved before the kill");
            }
            // It goes on from there.
            db.usage_add("2026-12-18", 1, 1, 1).unwrap();
            saved += last;
        }
        assert!(saved > 0 && !path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A database another process holds for a moment is waited for, never moved aside as broken.
    #[test]
    fn a_busy_database_is_not_taken_for_a_broken_one() {
        let dir = std::env::temp_dir().join(format!("flowship-busy-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flowship.sqlite");
        Db::open(&path).unwrap().usage_add("2026-12-18", 7, 7, 7).unwrap();
        let held = Connection::open(&path).unwrap();
        held.execute_batch("BEGIN EXCLUSIVE").unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            held.execute_batch("COMMIT").unwrap();
        });
        let db = Db::open(&path).unwrap();
        free.join().unwrap();
        assert!(!path.with_extension("sqlite.bad").exists());
        assert_eq!(db.usage_days().unwrap(), vec![("2026-12-18".to_string(), 7, 7, 7)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_database_goes_aside_with_its_log() {
        let dir = std::env::temp_dir().join(format!("flowship-broken-db-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("flowship.sqlite");
        std::fs::write(&path, vec![b'x'; 8192]).unwrap();
        std::fs::write(dir.join("flowship.sqlite-wal"), b"an old log").unwrap();
        let db = Db::open(&path).unwrap();
        db.usage_add("2026-12-18", 1, 1, 1).unwrap();
        assert_eq!(std::fs::read(dir.join("flowship.sqlite.bad")).unwrap().len(), 8192);
        // Nothing of the old log is in the new file (SQLite may have dropped it, or it went aside).
        assert_ne!(std::fs::read(dir.join("flowship.sqlite-wal")).unwrap_or_default(), b"an old log");
        let whole: String = db.lock().query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(whole, "ok");
        // Trouble that is not damage never moves the file.
        assert!(!is_broken(&rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY), None)));
        assert!(!is_broken(&rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL), None)));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn usage_adds_up_per_day_and_survives_clearing_history() {
        let db = Db::open_in_memory().unwrap();
        db.usage_add("2026-12-01", 10, 13, 4).unwrap();
        db.usage_add("2026-12-02", 5, 7, 2).unwrap();
        db.usage_add("2026-12-02", 3, 4, 1).unwrap();
        db.history_clear().unwrap();
        assert_eq!(db.usage_days().unwrap(), vec![("2026-12-01".to_string(), 10, 13, 4), ("2026-12-02".to_string(), 8, 11, 3)]);
        db.usage_reset().unwrap();
        assert!(db.usage_days().unwrap().is_empty());
    }

    fn entry(id: &str, at: &str, text: &str, app: &str) -> HistoryEntry {
        HistoryEntry {
            id: id.into(),
            created_at: at.into(),
            app: Some(AppRef { name: app.into(), bundle_id: format!("com.example.{}", app.to_lowercase()) }),
            mode: "dictation".into(),
            raw: format!("um {text}"),
            text: text.into(),
            duration_ms: 1200,
            words: text.split_whitespace().count() as u32,
            language: "en-US".into(),
            inserted_via: "paste".into(),
            edits: vec!["filler words".into()],
            app_kind: Some("work-chat".into()),
        }
    }

    #[test]
    fn iso_has_fixed_precision() {
        let t = time::macros::datetime!(2026-12-02 11:20:00 UTC);
        assert_eq!(iso(t), "2026-12-02T11:20:00.000Z");
        assert_eq!(now_iso().len(), 24);
    }

    #[test]
    fn history_round_trips_and_searches() {
        let db = Db::open_in_memory().unwrap();
        db.history_insert(&entry("a", "2026-12-01T10:00:00.000Z", "Ship it on Friday.", "Slack"), None).unwrap();
        db.history_insert(&entry("b", "2026-12-02T10:00:00.000Z", "Budget review 100% done", "Mail"), Some("/tmp/b.wav")).unwrap();
        let all = db.history_list(&HistoryQuery::default()).unwrap();
        assert_eq!(all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        assert_eq!(all[1].edits, vec!["filler words".to_string()]);
        assert_eq!(all[1].app.as_ref().unwrap().name, "Slack");
        let hits = db.history_list(&HistoryQuery { query: Some("friday".into()), ..Default::default() }).unwrap();
        assert_eq!(hits.len(), 1);
        let by_app = db.history_list(&HistoryQuery { query: Some("mail".into()), ..Default::default() }).unwrap();
        assert_eq!(by_app[0].id, "b");
        let percent = db.history_list(&HistoryQuery { query: Some("100%".into()), ..Default::default() }).unwrap();
        assert_eq!(percent.len(), 1);
        let older = db.history_list(&HistoryQuery { before: Some("2026-12-02T00:00:00.000Z".into()), ..Default::default() }).unwrap();
        assert_eq!(older.len(), 1);
        assert_eq!(db.history_remove("b").unwrap(), Some("/tmp/b.wav".into()));
        assert_eq!(db.history_purge_before("2026-12-02T00:00:00.000Z").unwrap(), 1);
        assert!(db.history_list(&HistoryQuery::default()).unwrap().is_empty());
    }

    #[test]
    fn json_shape_matches_the_bridge() {
        let v = serde_json::to_value(entry("a", "2026-12-01T10:00:00.000Z", "Hi.", "Slack")).unwrap();
        for key in ["id", "createdAt", "app", "mode", "raw", "text", "durationMs", "words", "language", "insertedVia", "edits", "appKind"] {
            assert!(v.get(key).is_some(), "missing {key}");
        }
        assert_eq!(v["app"]["bundleId"], "com.example.slack");
    }

    #[test]
    fn dictionary_upserts_learns_and_remembers_deletions() {
        let db = Db::open_in_memory().unwrap();
        let a = db.dictionary_upsert(DictionaryInput { id: None, term: "kubectl".into(), heard_as: Some("cube cuddle".into()), source: "manual".into() }).unwrap();
        let again = db.dictionary_upsert(DictionaryInput { id: None, term: "Kubectl".into(), heard_as: Some("Cube Cuddle".into()), source: "manual".into() }).unwrap();
        assert_eq!(a.id, again.id);
        assert_eq!(db.dictionary_list().unwrap().len(), 1);
        assert!(db.dictionary_upsert(DictionaryInput { id: None, term: "  ".into(), heard_as: None, source: "manual".into() }).is_err());

        let learned = db.dictionary_learn("Ashlee").unwrap().unwrap();
        assert_eq!(learned.source, "learned");
        assert!(db.dictionary_learn("ashlee").unwrap().is_none());
        db.dictionary_remove(&learned.id).unwrap();
        assert!(db.dictionary_learn("Ashlee").unwrap().is_none(), "deleted learned words stay deleted");
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(v["heardAs"], "cube cuddle");
    }

    #[test]
    fn snippets_and_kv() {
        let db = Db::open_in_memory().unwrap();
        let s = db.snippets_upsert(SnippetInput { id: None, trigger: "my link".into(), expansion: "https://example.com".into() }).unwrap();
        let s2 = db.snippets_upsert(SnippetInput { id: None, trigger: "My Link".into(), expansion: "https://example.org".into() }).unwrap();
        assert_eq!(s.id, s2.id);
        assert_eq!(db.snippets_list().unwrap()[0].expansion, "https://example.org");
        db.snippets_remove(&s.id).unwrap();
        assert!(db.snippets_list().unwrap().is_empty());
        assert_eq!(db.kv_get("x").unwrap(), None);
        db.kv_set("x", "1").unwrap();
        assert_eq!(db.kv_get("x").unwrap().as_deref(), Some("1"));
    }

    #[test]
    fn known_names_scan_learn_and_forget() {
        let db = Db::open_in_memory().unwrap();
        let input = |kind: &str, name: &str, uses: u32| KnownInput { kind: kind.into(), name: name.into(), uses, ..Default::default() };
        // Learned in use first, then found by a scan: the scan takes it over.
        assert!(db.known_bump("dictation", &KnownInput { app: Some("Safari".into()), ..input("site", "deltamath", 0) }).unwrap());
        assert!(db.known_bump("dictation", &input("site", "DeltaMath", 0)).unwrap());
        let site = KnownInput { detail: Some("https://www.deltamath.com".into()), ..input("site", "DeltaMath", 40) };
        assert_eq!(db.known_replace_source("browser", &[site.clone(), input("site", "GitHub", 9)]).unwrap(), 2);
        let all = db.known_all().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].name.as_str(), all[0].source.as_str(), all[0].uses), ("DeltaMath", "browser", 40));
        assert_eq!(all[0].app.as_deref(), Some("Safari"), "what was learned in use is kept");
        // A later scan that no longer finds GitHub drops it.
        db.known_replace_source("browser", &[site]).unwrap();
        assert_eq!(db.known_all().unwrap().len(), 1);
        // Paging, kinds, and search.
        db.known_replace_source("apps", &[input("app", "Figma", 0), input("app", "Xcode", 0)]).unwrap();
        let page = db.known_list(Some("x"), None, 0, 10).unwrap();
        assert_eq!((page.total, page.items[0].name.as_str()), (1, "Xcode"));
        assert_eq!(db.known_list(None, Some("app"), 0, 1).unwrap().total, 2);
        assert_eq!(db.known_list(None, Some("app"), 0, 1).unwrap().items.len(), 1);
        let mut counts = db.known_counts().unwrap();
        counts.sort();
        assert_eq!(counts, vec![("app".to_string(), 2), ("site".to_string(), 1)]);
        // Removed names are not learned or found again, until Undo.
        let figma = db.known_list(Some("Figma"), None, 0, 1).unwrap().items.remove(0);
        let removed = db.known_remove(&figma.id).unwrap().unwrap();
        assert!(!db.known_bump("dictation", &input("app", "figma", 0)).unwrap());
        db.known_replace_source("apps", &[input("app", "Figma", 0), input("app", "Xcode", 0)]).unwrap();
        assert_eq!(db.known_list(None, Some("app"), 0, 10).unwrap().total, 1);
        db.known_restore(&removed).unwrap();
        assert_eq!(db.known_list(None, Some("app"), 0, 10).unwrap().total, 2);
        // Forgetting a source, then everything.
        assert_eq!(db.known_clear_source("apps").unwrap(), 2);
        db.known_clear().unwrap();
        assert!(db.known_all().unwrap().is_empty());
    }

    #[test]
    fn known_names_keep_when_they_came_up_and_folders_keep_a_while() {
        let db = Db::open_in_memory().unwrap();
        let place = |name: &str, uses: u32, touched: &str| KnownInput { kind: "place".into(), name: name.into(), uses, touched: Some(touched.into()), ..Default::default() };
        let first = db.known_refresh_source("folders", &[place("Krillion", 2, "2026-12-01T10:00:00.000Z"), place("Taxes", 1, "2025-01-01T10:00:00.000Z")], None).unwrap();
        assert_eq!(first, Replaced { total: 2, added: 2 });
        // An older time never replaces a newer one; a newer one does.
        db.known_refresh_source("folders", &[place("Krillion", 3, "2026-11-01T10:00:00.000Z"), place("Taxes", 1, "2026-12-05T10:00:00.000Z")], None).unwrap();
        let all = db.known_all().unwrap();
        let get = |n: &str| all.iter().find(|e| e.name == n).unwrap().clone();
        assert_eq!((get("Krillion").uses, get("Krillion").touched.as_deref()), (3, Some("2026-12-01T10:00:00.000Z")));
        assert_eq!(get("Taxes").touched.as_deref(), Some("2026-12-05T10:00:00.000Z"));
        // Not found this time, but found lately: kept. Found long ago: forgotten.
        let kept = db.known_refresh_source("folders", &[place("Krillion", 3, "2026-12-01T10:00:00.000Z")], Some("2000-01-01T00:00:00.000Z")).unwrap();
        assert_eq!(kept, Replaced { total: 2, added: 0 });
        let gone = db.known_refresh_source("folders", &[place("Krillion", 3, "2026-12-01T10:00:00.000Z")], Some("2999-01-01T00:00:00.000Z")).unwrap();
        assert_eq!(gone.total, 1);
        // A use in dictation counts as many uses as it says, and is now.
        let word = KnownInput { kind: "word".into(), name: "Zephyrly".into(), uses: 3, ..Default::default() };
        assert!(db.known_bump("dictation", &word).unwrap());
        assert!(db.known_bump("dictation", &KnownInput { uses: 0, ..word }).unwrap());
        let z = db.known_all().unwrap().into_iter().find(|e| e.name == "Zephyrly").unwrap();
        assert_eq!(z.uses, 4);
        assert!(z.touched.as_deref().is_some_and(|t| t > "2026-01-01"), "{:?}", z.touched);
        // Removing and restoring keeps the time.
        let removed = db.known_remove(&z.id).unwrap().unwrap();
        db.known_restore(&removed).unwrap();
        assert_eq!(db.known_all().unwrap().into_iter().find(|e| e.name == "Zephyrly").unwrap().touched, z.touched);
    }

    #[test]
    fn a_database_from_before_recency_gains_the_column() {
        let path = std::env::temp_dir().join(format!("flowship-known-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE known (id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE, detail TEXT, app TEXT, source TEXT NOT NULL,
                    uses INTEGER NOT NULL DEFAULT 0, first_seen TEXT NOT NULL, last_seen TEXT NOT NULL, UNIQUE (kind, name));
                 INSERT INTO known VALUES ('a', 'place', 'Krillion', '~/Desktop/Krillion', NULL, 'folders', 1, '2026-12-01T00:00:00.000Z', '2026-12-01T00:00:00.000Z');",
            )
            .unwrap();
        }
        let db = Db::open(&path).unwrap();
        let all = db.known_all().unwrap();
        assert_eq!((all[0].name.as_str(), all[0].touched.as_deref()), ("Krillion", None));
        assert!(db.known_bump("dictation", &KnownInput { kind: "place".into(), name: "Krillion".into(), ..Default::default() }).unwrap());
        assert!(db.known_all().unwrap()[0].touched.is_some());
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn a_misheard_word_is_learned_with_how_it_was_heard() {
        let db = Db::open_in_memory().unwrap();
        let e = db.dictionary_learn_heard("Krillion", "Crillion").unwrap().unwrap();
        assert_eq!((e.term.as_str(), e.heard_as.as_deref(), e.source.as_str()), ("Krillion", Some("Crillion"), "learned"));
        // Already heard that way, only capitals apart, or empty: nothing new.
        assert!(db.dictionary_learn_heard("Krilion", "crillion").unwrap().is_none());
        assert!(db.dictionary_learn_heard("Krillion", "krillion").unwrap().is_none());
        assert!(db.dictionary_learn_heard(" ", "x").unwrap().is_none());
        // Deleted, it stays deleted.
        db.dictionary_remove(&e.id).unwrap();
        assert!(db.dictionary_learn_heard("Krillion", "Krilian").unwrap().is_none());
    }
}
