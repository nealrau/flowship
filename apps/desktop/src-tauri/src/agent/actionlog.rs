//! The action log: one entry per step that ran or was declined, newest first,
//! kept in the database's key-value table (the last 200 entries). Entries for
//! file changes carry what is needed to undo them; the UI never sees that part.

use super::files::{self, UndoAction};
use super::types::{ActionLogEntry, Outcome};
use crate::db::{Db, new_id, now_iso};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};

const KEY: &str = "agent.actionLog";
const MAX_ENTRIES: usize = 200;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    entry: ActionLogEntry,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<UndoAction>,
}

#[derive(Clone)]
pub struct ActionLog {
    db: Arc<Db>,
    /// Every read-change-write of the stored list happens under this lock.
    lock: Arc<Mutex<()>>,
}

impl ActionLog {
    pub fn new(db: Arc<Db>) -> ActionLog {
        ActionLog { db, lock: Arc::new(Mutex::new(())) }
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn load(&self) -> Vec<Record> {
        match self.db.kv_get(KEY) {
            Ok(Some(text)) => serde_json::from_str(&text).unwrap_or_else(|e| {
                log::warn!("agent: the action log could not be read ({e}); starting a new one");
                Vec::new()
            }),
            Ok(None) => Vec::new(),
            Err(e) => {
                log::warn!("agent: the action log could not be loaded: {e}");
                Vec::new()
            }
        }
    }

    fn save(&self, records: &[Record]) -> Result<(), String> {
        let text = serde_json::to_string(records).map_err(|e| format!("The action log could not be saved: {e}"))?;
        self.db.kv_set(KEY, &text)
    }

    /// Adds an entry. A step's outcome never depends on the log being saved.
    pub fn record(&self, plan_id: &str, step_id: &str, description: &str, outcome: Outcome, undo: Option<UndoAction>) -> ActionLogEntry {
        self.add(plan_id, step_id, description, outcome, undo, None)
    }

    /// Adds an entry for an action on the interface (`uia`), naming the agent
    /// that asked for it through Flow MCP, if any. These cannot be undone.
    pub fn record_ui(&self, client: Option<&str>, tool: &str, description: &str, outcome: Outcome) -> ActionLogEntry {
        let plan = if client.is_some() { "mcp" } else { "ui" };
        self.add(plan, tool, description, outcome, None, client.map(str::to_string))
    }

    fn add(&self, plan_id: &str, step_id: &str, description: &str, outcome: Outcome, undo: Option<UndoAction>, client: Option<String>) -> ActionLogEntry {
        let entry = ActionLogEntry {
            id: new_id(),
            at: now_iso(),
            plan_id: plan_id.into(),
            step_id: step_id.into(),
            description: description.into(),
            outcome,
            undoable: undo.is_some() && outcome == Outcome::Done,
            client,
        };
        let _guard = self.guard();
        let mut records = self.load();
        records.insert(0, Record { entry: entry.clone(), undo });
        records.truncate(MAX_ENTRIES);
        if let Err(e) = self.save(&records) {
            log::warn!("agent: {e}");
        }
        entry
    }

    pub fn list(&self) -> Vec<ActionLogEntry> {
        let _guard = self.guard();
        self.load().into_iter().map(|r| r.entry).collect()
    }

    /// Reverses an entry's change if the files are still where it left them.
    pub fn undo(&self, id: &str) -> Result<ActionLogEntry, String> {
        let _guard = self.guard();
        let mut records = self.load();
        let record = records.iter_mut().find(|r| r.entry.id == id).ok_or("That entry is no longer in the action log.")?;
        if record.entry.outcome == Outcome::Undone {
            return Err("That was already undone.".into());
        }
        let action = match (&record.undo, record.entry.undoable) {
            (Some(action), true) => action.clone(),
            _ => return Err("That action cannot be undone.".into()),
        };
        let message = files::undo(&action)?;
        log::info!("agent: undid an action ({})", record.entry.step_id);
        record.entry.outcome = Outcome::Undone;
        record.entry.undoable = false;
        record.entry.description = format!("{} Undone: {message}", record.entry.description);
        let entry = record.entry.clone();
        self.save(&records)?;
        Ok(entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_newest_first_and_keeps_undo_private() {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let log = ActionLog::new(db.clone());
        let a = log.record("p", "s1", "Found Safari.", Outcome::Done, None);
        let b = log.record("p", "s2", "Skipped.", Outcome::Denied, None);
        let undo = UndoAction::RemoveFolder { path: "/nonexistent/flowship-test".into() };
        let c = log.record("p", "s3", "Made a folder.", Outcome::Done, Some(undo));
        assert!(!a.undoable && !b.undoable && c.undoable);
        let ids: Vec<String> = log.list().into_iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![c.id.clone(), b.id.clone(), a.id.clone()]);
        // The stored form keeps the undo data; the entries the UI gets do not.
        let stored = db.kv_get(KEY).unwrap().unwrap();
        assert!(stored.contains("removeFolder"));
        assert!(!serde_json::to_string(&log.list()).unwrap().contains("removeFolder"));
        assert!(log.undo(&a.id).unwrap_err().contains("cannot be undone"));
        assert!(log.undo(&c.id).unwrap_err().contains("already gone"));
        assert!(log.undo("missing").is_err());
    }

    #[test]
    fn keeps_the_last_two_hundred() {
        let log = ActionLog::new(Arc::new(Db::open_in_memory().unwrap()));
        for i in 0..205 {
            log.record("p", &format!("s{i}"), "x", Outcome::Done, None);
        }
        let entries = log.list();
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert_eq!(entries[0].step_id, "s204");
    }
}
