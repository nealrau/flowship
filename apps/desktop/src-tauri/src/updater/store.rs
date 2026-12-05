//! What updates keep on disk, in `<data folder>/updates/`: `state.txt` (what the
//! app remembers between launches), `pending.txt` (the record of an install that
//! has not been confirmed yet), and `confirmed` (the new version's "I started").
//! The formats are the plain `key=value` text of `flowship_core::updates`.

// The install record and its lock are used by the macOS install and rollback only.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use flowship_core::updates::{Memory, Pending};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn state_file(dir: &Path) -> PathBuf {
    dir.join("state.txt")
}

pub fn marker_file(dir: &Path) -> PathBuf {
    dir.join("pending.txt")
}

pub fn confirmed_file(dir: &Path) -> PathBuf {
    dir.join("confirmed")
}

/// Writes the whole file or none of it: the other process reading it never sees half.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(&temp, path)
}

pub fn load_memory(dir: &Path) -> Memory {
    std::fs::read_to_string(state_file(dir)).map(|t| Memory::parse(&t)).unwrap_or_default()
}

pub fn save_memory(dir: &Path, memory: &Memory) {
    if let Err(e) = write_atomically(&state_file(dir), &memory.to_text()) {
        log::debug!("update state not saved: {e}");
    }
}

/// Remembers that a version did not work here, so the rules never offer it again.
pub fn mark_bad(dir: &Path, version: &str) {
    let mut memory = load_memory(dir);
    memory.mark_bad(version);
    save_memory(dir, &memory);
}

pub fn load_pending(dir: &Path) -> Option<Pending> {
    Pending::parse(&std::fs::read_to_string(marker_file(dir)).ok()?)
}

pub fn save_pending(dir: &Path, pending: &Pending) -> io::Result<()> {
    write_atomically(&marker_file(dir), &pending.to_text())
}

pub fn clear_pending(dir: &Path) {
    let _ = std::fs::remove_file(marker_file(dir));
}

/// The lock the install record is read and changed under. The new version's report and the watchdog's decision to
/// roll back both take it, so neither can happen in the middle of the other. It is a folder, because making a
/// folder either works or fails in one step, and the watchdog (a shell script) can do the same.
pub fn lock_dir(dir: &Path) -> PathBuf {
    dir.join("lock")
}

/// Runs `f` while holding the lock. Waits up to ten seconds; a lock left by a process that died is removed after
/// thirty. `None` when the lock could not be had.
pub fn with_lock<T>(dir: &Path, f: impl FnOnce() -> T) -> Option<T> {
    let lock = lock_dir(dir);
    let _ = std::fs::create_dir_all(dir);
    for attempt in 0..100 {
        if std::fs::create_dir(&lock).is_ok() {
            let out = f();
            let _ = std::fs::remove_dir(&lock);
            return Some(out);
        }
        let stale = std::fs::metadata(&lock).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age.as_secs() > 30);
        if stale {
            let _ = std::fs::remove_dir_all(&lock);
        } else if attempt < 99 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-store-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn updater_a_version_that_was_not_this_app_is_remembered_across_launches() {
        let dir = scratch();
        mark_bad(&dir, "0.1.3");
        mark_bad(&dir, "0.1.3");
        assert_eq!(load_memory(&dir).known_bad, vec!["0.1.3"]);
    }

    #[test]
    fn updater_the_lock_is_held_by_one_at_a_time_and_released() {
        let dir = scratch();
        let inside = with_lock(&dir, || {
            // Taking it again from inside would wait the full ten seconds; just look at the folder.
            assert!(lock_dir(&dir).exists());
            7
        });
        assert_eq!(inside, Some(7));
        assert!(!lock_dir(&dir).exists());
        // A lock left behind by a process that died is cleared once it is old enough.
        std::fs::create_dir_all(lock_dir(&dir)).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
        std::fs::File::open(lock_dir(&dir)).unwrap().set_modified(old).unwrap();
        assert_eq!(with_lock(&dir, || 1), Some(1));
    }
}
