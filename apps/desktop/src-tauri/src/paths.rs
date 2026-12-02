//! Where FlowShip keeps its files.
//!
//! * Data: `~/Library/Application Support/FlowShip` (macOS) or `%APPDATA%\FlowShip`
//!   (Windows): `settings.json`, `flowship.sqlite`, `models/`, `logs/`.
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

    /// Resolves the folders for the current user from the environment.
    pub fn detect() -> Paths {
        let name = crate::brand::app_name();
        let fallback = std::env::temp_dir();
        #[cfg(target_os = "windows")]
        {
            let roaming = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| fallback.clone());
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or(fallback);
            Paths::from_bases(&roaming, &local, name, true)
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

#[cfg(test)]
mod tests {
    use super::*;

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
        let p = Paths::from_bases(Path::new("/roaming"), Path::new("/local"), "FlowShip", true);
        assert_eq!(p.data, PathBuf::from("/roaming/FlowShip"));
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
