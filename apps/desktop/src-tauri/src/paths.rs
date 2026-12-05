//! Where FlowShip keeps its files.
//!
//! * Data: `~/Library/Application Support/FlowShip` (macOS) or
//!   `%LOCALAPPDATA%\FlowShip` (Windows): `settings.json`, `flowship.sqlite`,
//!   `models/`, `logs/`. Never the roaming `%APPDATA%`: with roaming profiles
//!   that folder is copied to the domain's servers, and transcripts and models
//!   must stay on the device (idea 9). A folder an earlier build left in
//!   `%APPDATA%` is moved over at startup (`move_roaming_data`): renamed, or
//!   copied then deleted when the roaming folder is on another volume.
//!   Settings and history move together or not at all; when they cannot move,
//!   that launch uses the old folder rather than start empty, and the next
//!   start tries again.
//! * Cache: `~/Library/Caches/FlowShip` (macOS) or `%LOCALAPPDATA%\FlowShip\Cache`
//!   (Windows): `audio/` holds recordings kept for undo and retry; files older
//!   than 14 days are deleted at launch and every day after.
//!
//! The folder name comes from `brand.json`. The Swift engine writes its WAV
//! files to the same `audio/` folder (passed as `FLOWSHIP_AUDIO_DIR`).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Audio kept for undo and retry is deleted after this long.
pub const AUDIO_MAX_AGE: Duration = Duration::from_secs(14 * 24 * 60 * 60);

#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
}

impl Paths {
    /// Builds the paths from the per-user base folders and the app name.
    pub fn from_bases(data_base: &Path, cache_base: &Path, app_name: &str, windows: bool) -> Paths {
        let data = data_base.join(app_name);
        // On Windows the local app data folder is shared by data and cache, so the cache gets its own subfolder.
        let cache = if windows { cache_base.join(app_name).join("Cache") } else { cache_base.join(app_name) };
        Paths { data, cache }
    }

    /// Resolves the folders for the current user from the environment. On
    /// Windows the first call (`lib.rs` `run`, at startup) also moves an
    /// earlier build's roaming folder; later calls (the consent file) reuse
    /// that answer and touch nothing.
    pub fn detect() -> Paths {
        let name = crate::brand::app_name();
        let fallback = std::env::temp_dir();
        #[cfg(target_os = "windows")]
        {
            static DATA_BASE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(fallback);
            let data_base = DATA_BASE.get_or_init(|| match std::env::var_os("APPDATA").map(PathBuf::from) {
                Some(roaming) if move_roaming_data(&roaming.join(name), &local.join(name)) == DataHome::Roaming => roaming,
                _ => local.clone(),
            });
            Paths::from_bases(data_base, &local, name, true)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or(fallback);
            let (data_base, cache_base) = if cfg!(target_os = "macos") {
                (home.join("Library").join("Application Support"), home.join("Library").join("Caches"))
            } else {
                (home.join(".local").join("share"), home.join(".cache"))
            };
            Paths::from_bases(&data_base, &cache_base, name, false)
        }
    }

    pub fn settings_file(&self) -> PathBuf {
        self.data.join("settings.json")
    }

    pub fn database(&self) -> PathBuf {
        self.data.join("flowship.sqlite")
    }

    pub fn models(&self) -> PathBuf {
        self.data.join("models")
    }

    pub fn logs(&self) -> PathBuf {
        self.data.join("logs")
    }

    pub fn audio(&self) -> PathBuf {
        self.cache.join("audio")
    }

    /// Creates every folder FlowShip writes to.
    pub fn ensure(&self) -> std::io::Result<()> {
        for dir in [self.data.clone(), self.models(), self.logs(), self.audio()] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

/// Deletes files in `dir` last modified more than `max_age` ago. Returns how many were removed.
pub fn sweep_old_files(dir: &Path, max_age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let old = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age > max_age);
        if old && std::fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

// The move out of the roaming folder runs only on Windows (`Paths::detect`); its tests run everywhere.

/// Which folder holds FlowShip's data for this launch on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub enum DataHome {
    /// `%LOCALAPPDATA%\FlowShip`.
    Local,
    /// An earlier build's `%APPDATA%\FlowShip`: its settings and history could
    /// not move this time, so FlowShip uses them where they are rather than
    /// start empty, and tries again at the next start.
    Roaming,
}

/// Moves what an earlier Windows build kept in the roaming folder into the
/// local one (see `move_roaming_data_with`).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn move_roaming_data(roaming: &Path, local: &Path) -> DataHome {
    move_roaming_data_with(roaming, local, &|from, to| std::fs::rename(from, to))
}

/// Settings and history (with SQLite's write-ahead log), which move together
/// or not at all: FlowShip never starts with one and not the other.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const CORE: &[&str] = &["settings.json", "flowship.sqlite", "flowship.sqlite-wal", "flowship.sqlite-shm"];
/// The history: the database, its write-ahead log and its shared memory. One piece.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const HISTORY: [&str; 3] = ["flowship.sqlite", "flowship.sqlite-wal", "flowship.sqlite-shm"];

/// Which settings and history files move, from what each folder has (W40). Settings move when the local
/// folder has none. The history moves as one piece, and only when the roaming folder has the database and the
/// local one has none: a write-ahead log is never put next to another database, since SQLite would replay
/// it into that one. Returns the files to move, and the local log files without a database (left by a
/// database that is gone) to remove first, for the same reason.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn core_to_move(roaming_has: &dyn Fn(&str) -> bool, local_has: &dyn Fn(&str) -> bool) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut moving: Vec<&'static str> = Vec::new();
    if roaming_has(CORE[0]) && !local_has(CORE[0]) {
        moving.push(CORE[0]);
    }
    let mut strays = Vec::new();
    if roaming_has(HISTORY[0]) && !local_has(HISTORY[0]) {
        moving.extend(HISTORY.iter().copied().filter(|n| roaming_has(n)));
        strays.extend(HISTORY[1..].iter().copied().filter(|n| local_has(n)));
    }
    (moving, strays)
}

/// The move, with the rename from the roaming folder to the local one passed
/// in (tests pass one that fails as it does across volumes).
///
/// 1. Settings and history that the local folder does not have yet are copied
///    in under temporary names, put in place only when every copy succeeded,
///    and only then deleted from the roaming folder. If any step fails, the
///    copies are removed, nothing else moves, and this launch uses the roaming
///    folder (`DataHome::Roaming`).
/// 2. Everything else moves entry by entry, never over an entry that is
///    already there: renamed, or copied then deleted when the rename fails
///    (another volume). What cannot move stays and is tried at the next start.
/// 3. The roaming folder is removed once it is empty.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn move_roaming_data_with(roaming: &Path, local: &Path, rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>) -> DataHome {
    let Ok(entries) = std::fs::read_dir(roaming) else { return DataHome::Local };
    let names: Vec<std::ffi::OsString> = entries.flatten().map(|e| e.file_name()).collect();
    let (core, strays) = core_to_move(&|n| roaming.join(n).exists(), &|n| local.join(n).exists());
    if let Err(e) = std::fs::create_dir_all(local) {
        log::warn!("could not create the local data folder: {e}");
        return if core.is_empty() { DataHome::Local } else { DataHome::Roaming };
    }
    for stray in &strays {
        if let Err(e) = std::fs::remove_file(local.join(stray)) {
            log::warn!("settings and history stay in the roaming folder: an old {stray} in the local folder could not be removed ({e})");
            return DataHome::Roaming;
        }
    }
    if let Err(e) = move_together(roaming, local, &core) {
        log::warn!("settings and history could not move out of the roaming folder ({e}); using it for now, trying again at the next start");
        return DataHome::Roaming;
    }
    for name in names.iter().filter(|n| !CORE.iter().any(|c| std::ffi::OsStr::new(c) == n.as_os_str())) {
        let (from, to) = (roaming.join(name), local.join(name));
        if to.exists() {
            continue;
        }
        if let Err(e) = move_entry(&from, &to, rename) {
            log::warn!("could not move {} out of the roaming folder ({e}); trying again at the next start", name.to_string_lossy());
        }
    }
    let _ = std::fs::remove_dir(roaming);
    DataHome::Local
}

/// Copies the `names` files from `from` into `to` under temporary names, puts
/// them in place once all are copied, then deletes the originals. On any
/// failure before the originals are touched, nothing is left in `to`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn move_together(from: &Path, to: &Path, names: &[&str]) -> std::io::Result<()> {
    let staged: Vec<(PathBuf, PathBuf)> = names.iter().map(|n| (to.join(moving_name(n)), to.join(n))).collect();
    let copied = names.iter().zip(&staged).try_for_each(|(n, (temp, _))| std::fs::copy(from.join(n), temp).map(|_| ()));
    let placed = copied.and_then(|()| staged.iter().try_for_each(|(temp, place)| std::fs::rename(temp, place)));
    if let Err(e) = placed {
        for (temp, place) in &staged {
            let _ = std::fs::remove_file(temp);
            let _ = std::fs::remove_file(place);
        }
        return Err(e);
    }
    for n in names {
        if let Err(e) = std::fs::remove_file(from.join(n)) {
            log::warn!("{n} was copied but could not be deleted from the roaming folder: {e}");
        }
    }
    Ok(())
}

/// Moves one file or folder: renamed, or copied under a temporary name, put
/// in place, then deleted when the rename fails (another volume).
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn move_entry(from: &Path, to: &Path, rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>) -> std::io::Result<()> {
    if rename(from, to).is_ok() {
        return Ok(());
    }
    let temp = to.with_file_name(moving_name(&to.file_name().unwrap_or_default().to_string_lossy()));
    let _ = remove_all(&temp);
    if let Err(e) = copy_all(from, &temp).and_then(|()| std::fs::rename(&temp, to)) {
        let _ = remove_all(&temp);
        return Err(e);
    }
    remove_all(from)
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn moving_name(name: &str) -> String {
    format!(".{name}.moving")
}

/// Copies a file, or a folder with everything in it.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn remove_all(path: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(path)?.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roaming_data_moves_to_the_local_folder_once() {
        let base = std::env::temp_dir().join(format!("flowship-move-{}", uuid::Uuid::new_v4()));
        let (roaming, local) = (base.join("Roaming/FlowShip"), base.join("Local/FlowShip"));
        std::fs::create_dir_all(roaming.join("models")).unwrap();
        std::fs::write(roaming.join("flowship.sqlite"), b"db").unwrap();
        std::fs::write(roaming.join("settings.json"), b"old").unwrap();
        std::fs::create_dir_all(local.join("Cache")).unwrap();
        std::fs::write(local.join("settings.json"), b"new").unwrap();
        assert_eq!(move_roaming_data(&roaming, &local), DataHome::Local);
        assert_eq!(std::fs::read(local.join("flowship.sqlite")).unwrap(), b"db");
        assert!(local.join("models").is_dir() && local.join("Cache").is_dir());
        // An entry already in the local folder is kept, and the old one stays where it was.
        assert_eq!(std::fs::read(local.join("settings.json")).unwrap(), b"new");
        assert!(roaming.join("settings.json").is_file());
        std::fs::remove_file(roaming.join("settings.json")).unwrap();
        assert_eq!(move_roaming_data(&roaming, &local), DataHome::Local);
        assert!(!roaming.exists(), "an empty roaming folder is removed");
        std::fs::remove_dir_all(&base).ok();
    }

    /// A rename that fails as it does from a roaming folder redirected to another volume.
    fn across_volumes(_: &Path, _: &Path) -> std::io::Result<()> {
        Err(std::io::Error::new(std::io::ErrorKind::CrossesDevices, "not the same device"))
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("flowship-{name}-{}", uuid::Uuid::new_v4()));
        (base.join("Roaming/FlowShip"), base.join("Local/FlowShip"), base)
    }

    #[test]
    fn roaming_data_is_copied_then_deleted_across_volumes() {
        let (roaming, local, base) = scratch("across");
        std::fs::create_dir_all(roaming.join("models/parakeet")).unwrap();
        std::fs::write(roaming.join("models/parakeet/model.gguf"), b"weights").unwrap();
        std::fs::write(roaming.join("flowship.sqlite"), b"db").unwrap();
        std::fs::write(roaming.join("flowship.sqlite-wal"), b"wal").unwrap();
        std::fs::write(roaming.join("settings.json"), b"old").unwrap();
        std::fs::write(roaming.join("consent.json"), b"{}").unwrap();
        assert_eq!(move_roaming_data_with(&roaming, &local, &across_volumes), DataHome::Local);
        assert_eq!(std::fs::read(local.join("flowship.sqlite")).unwrap(), b"db");
        assert_eq!(std::fs::read(local.join("flowship.sqlite-wal")).unwrap(), b"wal");
        assert_eq!(std::fs::read(local.join("settings.json")).unwrap(), b"old");
        assert_eq!(std::fs::read(local.join("consent.json")).unwrap(), b"{}");
        assert_eq!(std::fs::read(local.join("models/parakeet/model.gguf")).unwrap(), b"weights");
        assert!(!roaming.exists(), "the copied roaming folder is deleted");
        let leftovers: Vec<_> = std::fs::read_dir(&local).unwrap().flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy().contains("moving")).collect();
        assert!(leftovers.is_empty(), "no partial copies: {leftovers:?}");
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn never_starts_empty_while_the_old_data_is_there() {
        let (roaming, local, base) = scratch("stuck");
        std::fs::create_dir_all(roaming.join("models")).unwrap();
        std::fs::write(roaming.join("settings.json"), b"old").unwrap();
        std::fs::write(roaming.join("flowship.sqlite"), b"db").unwrap();
        // The history's WAL cannot be copied (a folder stands in for an unreadable file).
        std::fs::create_dir_all(roaming.join("flowship.sqlite-wal")).unwrap();
        assert_eq!(move_roaming_data_with(&roaming, &local, &across_volumes), DataHome::Roaming);
        // Settings and history stay together in the old folder; the new one has neither.
        for name in ["settings.json", "flowship.sqlite"] {
            assert!(roaming.join(name).is_file(), "{name} stays");
            assert!(!local.join(name).exists(), "{name} is not half moved");
        }
        let names: Vec<_> = std::fs::read_dir(&local).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
        assert!(names.is_empty(), "nothing else moved either: {names:?}");
        // Paths for that launch point at the old folder.
        let p = Paths::from_bases(&base.join("Roaming"), &base.join("Local"), "FlowShip", true);
        assert_eq!(p.database(), roaming.join("flowship.sqlite"));
        assert_eq!(p.audio(), local.join("Cache/audio"));
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_roaming_log_never_lands_next_to_another_database() {
        // The local folder already has a database (its log checkpointed away); the roaming one has an older
        // database with a log. That log belongs to the roaming database: next to the local one SQLite would replay it there.
        let (roaming, local, base) = scratch("wal");
        std::fs::create_dir_all(&roaming).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("flowship.sqlite"), b"local db").unwrap();
        for (name, data) in [("flowship.sqlite", &b"roaming db"[..]), ("flowship.sqlite-wal", b"roaming wal"), ("flowship.sqlite-shm", b"roaming shm"), ("settings.json", b"old")] {
            std::fs::write(roaming.join(name), data).unwrap();
        }
        for rename in [&across_volumes as &dyn Fn(&Path, &Path) -> std::io::Result<()>, &|a: &Path, b: &Path| std::fs::rename(a, b)] {
            assert_eq!(move_roaming_data_with(&roaming, &local, rename), DataHome::Local);
            assert_eq!(std::fs::read(local.join("flowship.sqlite")).unwrap(), b"local db");
            assert!(!local.join("flowship.sqlite-wal").exists() && !local.join("flowship.sqlite-shm").exists(), "no log from another database");
            // The roaming history stays whole where it was; the settings the local folder lacked moved.
            for name in ["flowship.sqlite", "flowship.sqlite-wal", "flowship.sqlite-shm"] {
                assert!(roaming.join(name).is_file(), "{name} stays");
            }
            assert_eq!(std::fs::read(local.join("settings.json")).unwrap(), b"old");
        }
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn a_log_without_its_database_is_removed_before_the_history_moves_in() {
        // The local folder has only a log, left by a database that is gone; the roaming history moves in whole.
        let (roaming, local, base) = scratch("stray");
        std::fs::create_dir_all(&roaming).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        std::fs::write(local.join("flowship.sqlite-wal"), b"stray wal").unwrap();
        std::fs::write(local.join("flowship.sqlite-shm"), b"stray shm").unwrap();
        std::fs::write(roaming.join("flowship.sqlite"), b"roaming db").unwrap();
        std::fs::write(roaming.join("flowship.sqlite-wal"), b"roaming wal").unwrap();
        assert_eq!(move_roaming_data_with(&roaming, &local, &across_volumes), DataHome::Local);
        assert_eq!(std::fs::read(local.join("flowship.sqlite")).unwrap(), b"roaming db");
        assert_eq!(std::fs::read(local.join("flowship.sqlite-wal")).unwrap(), b"roaming wal", "the database's own log, not the stray one");
        assert!(!local.join("flowship.sqlite-shm").exists(), "the stray shared memory is gone and the roaming one had none");
        assert!(!roaming.exists());
        std::fs::remove_dir_all(&base).ok();
    }

    #[test]
    fn the_history_moves_as_one_piece_or_not_at_all() {
        let has = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        // Nothing local: everything the roaming folder has moves.
        let all: &[&str] = &["settings.json", "flowship.sqlite", "flowship.sqlite-wal", "flowship.sqlite-shm"];
        assert_eq!(core_to_move(&has(all), &has(&[])), (all.to_vec(), vec![]));
        // A local database: its history stays, whatever the roaming folder has; settings still move.
        assert_eq!(core_to_move(&has(all), &has(&["flowship.sqlite"])), (vec!["settings.json"], vec![]));
        // A roaming log without its database is no history: it does not move.
        assert_eq!(core_to_move(&has(&["flowship.sqlite-wal"]), &has(&[])), (vec![], vec![]));
        // Local logs without a database are removed when the roaming history moves in.
        assert_eq!(core_to_move(&has(&["flowship.sqlite"]), &has(&["flowship.sqlite-wal", "settings.json"])), (vec!["flowship.sqlite"], vec!["flowship.sqlite-wal"]));
    }

    #[test]
    fn builds_macos_paths() {
        let p = Paths::from_bases(Path::new("/Users/sam/Library/Application Support"), Path::new("/Users/sam/Library/Caches"), "FlowShip", false);
        assert_eq!(p.data, PathBuf::from("/Users/sam/Library/Application Support/FlowShip"));
        assert_eq!(p.settings_file(), PathBuf::from("/Users/sam/Library/Application Support/FlowShip/settings.json"));
        assert_eq!(p.database(), PathBuf::from("/Users/sam/Library/Application Support/FlowShip/flowship.sqlite"));
        assert_eq!(p.models(), PathBuf::from("/Users/sam/Library/Application Support/FlowShip/models"));
        assert_eq!(p.audio(), PathBuf::from("/Users/sam/Library/Caches/FlowShip/audio"));
    }

    #[test]
    fn windows_cache_gets_its_own_folder() {
        let p = Paths::from_bases(Path::new("/local"), Path::new("/local"), "FlowShip", true);
        assert_eq!(p.data, PathBuf::from("/local/FlowShip"));
        assert_eq!(p.audio(), PathBuf::from("/local/FlowShip/Cache/audio"));
    }

    #[test]
    fn sweeps_only_old_files() {
        let dir = std::env::temp_dir().join(format!("flowship-sweep-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("new.wav"), b"x").unwrap();
        assert_eq!(sweep_old_files(&dir, Duration::from_secs(3600)), 0);
        assert_eq!(sweep_old_files(&dir, Duration::ZERO), 1);
        std::fs::remove_dir_all(&dir).ok();
    }
}
