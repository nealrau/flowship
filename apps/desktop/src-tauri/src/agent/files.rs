//! The file tools (list, move, make a folder, move to the Trash) and their
//! undo. They act only inside folders the user approved. Every path is
//! resolved first (`~`, `..`, and symlinks in the folders above it), and a path
//! that ends up outside an approved folder is refused. An entry that is itself
//! a symlink is moved as a link; its target is never touched.

use crate::db::Db;
use crate::settings::SettingsStore;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// Where earlier builds kept the approved folders (a JSON array of paths).
/// They now live in the `agentFolders` setting (D71); see `migrate_folders`.
const OLD_KEY: &str = "agent.approvedFolders";
const MIGRATED_KEY: &str = "agent.approvedFolders.migrated";
const LIST_LIMIT: usize = 200;

#[derive(Clone, Debug)]
pub enum Trash {
    /// A folder items move into: ~/.Trash on macOS, a temporary folder in tests.
    Folder(PathBuf),
    /// The Recycle Bin on the item's drive for this Windows user (their SID).
    RecycleBin {
        sid: String,
    },
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct FileEnv {
    /// Approved folders, resolved. Folders that do not exist are left out.
    pub roots: Vec<PathBuf>,
    pub home: Option<PathBuf>,
    pub trash: Trash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum UndoAction {
    /// Move `from` (where the item is now) back to `to` (where it was).
    MoveBack { from: PathBuf, to: PathBuf },
    /// Remove a folder the step made, if it is still empty.
    RemoveFolder { path: PathBuf },
    /// Bring an item back from the Trash or the Recycle Bin.
    Untrash { trashed: PathBuf, original: PathBuf, info: Option<PathBuf> },
    /// Take a text Obvious mode typed out of its field. The text itself is in memory only (`write::take_out`).
    TakeOut { key: String },
    /// Take away a note Obvious mode made in Notes.
    RemoveNote { id: String },
    /// Take away a reminder Obvious mode made in Reminders.
    RemoveReminder { id: String },
}

pub fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// Moves approved folders saved by earlier builds into the `agentFolders`
/// setting, once. Returns true when it moved something.
pub fn migrate_folders(db: &Db, settings: &SettingsStore) -> bool {
    if db.kv_get(MIGRATED_KEY).ok().flatten().is_some() {
        return false;
    }
    let old = db.kv_get(OLD_KEY).ok().flatten().and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok());
    let moved = match old {
        Some(folders) => match settings.apply_patch(&serde_json::json!({ "agentFolders": folders })) {
            Ok(_) => true,
            Err(e) => {
                log::warn!("agent: the old approved folders could not be moved into settings: {e}");
                return false;
            }
        },
        None => false,
    };
    if let Err(e) = db.kv_set(MIGRATED_KEY, "1") {
        log::warn!("agent: could not record the folder migration: {e}");
    }
    moved
}

/// The real environment: the approved folders from settings, the user's Trash.
pub fn system_env(folders: &[String]) -> FileEnv {
    let home = home_dir();
    let trash = if cfg!(target_os = "windows") {
        windows_sid().map(|sid| Trash::RecycleBin { sid }).unwrap_or(Trash::Unavailable)
    } else {
        home.as_ref().map(|h| Trash::Folder(h.join(".Trash"))).unwrap_or(Trash::Unavailable)
    };
    FileEnv::new(folders, home, trash)
}

/// A path for people to read: the home folder shown as `~`, no `\\?\` prefix.
pub fn show(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text).to_string();
    if let Some(home) = home_dir() {
        let home_text = home.to_string_lossy();
        let home_text = home_text.strip_prefix(r"\\?\").unwrap_or(&home_text);
        if let Some(rest) = text.strip_prefix(home_text)
            && (rest.is_empty() || rest.starts_with(['/', '\\']))
        {
            return format!("~{rest}");
        }
    }
    text
}

fn name_of(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| show(path))
}

impl FileEnv {
    pub fn new(folders: &[String], home: Option<PathBuf>, trash: Trash) -> FileEnv {
        let roots = folders.iter().filter_map(|f| expand(f, home.as_deref()).ok()).filter_map(|p| std::fs::canonicalize(p).ok()).filter(|p| p.is_dir()).collect();
        FileEnv { roots, home, trash }
    }

    fn inside(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| path.starts_with(root))
    }

    fn is_root(&self, path: &Path) -> bool {
        self.roots.iter().any(|root| root == path)
    }

    fn outside(&self, path: &Path) -> String {
        if self.roots.is_empty() {
            return format!("{} has no approved folders yet, so it did not touch {}.", crate::brand::app_name(), show(path));
        }
        let roots: Vec<String> = self.roots.iter().map(|r| show(r)).collect();
        format!("{} is outside the folders {} may use ({}).", show(path), crate::brand::app_name(), roots.join(", "))
    }

    /// An existing folder to read. The approved folder itself is allowed.
    fn resolve_dir(&self, raw: &str) -> Result<PathBuf, String> {
        let path = expand(raw, self.home.as_deref())?;
        let dir = std::fs::canonicalize(&path).map_err(|_| format!("There is no folder at {}.", show(&path)))?;
        if !self.inside(&dir) {
            return Err(self.outside(&dir));
        }
        if !dir.is_dir() {
            return Err(format!("{} is a file, not a folder.", show(&dir)));
        }
        Ok(dir)
    }

    /// An existing file or folder inside an approved folder (not the folder itself).
    fn resolve_entry(&self, raw: &str) -> Result<PathBuf, String> {
        let path = expand(raw, self.home.as_deref())?;
        let (parent, name) = split(&path)?;
        let full = parent.join(name);
        if std::fs::symlink_metadata(&full).is_err() {
            return Err(format!("Nothing is at {}.", show(&full)));
        }
        if !self.inside(&full) {
            return Err(self.outside(&full));
        }
        if self.is_root(&full) {
            return Err(format!("{} will not move or remove an approved folder itself.", crate::brand::app_name()));
        }
        Ok(full)
    }

    /// A path that does not exist yet, inside an approved folder.
    fn resolve_new(&self, raw: &str) -> Result<PathBuf, String> {
        let path = expand(raw, self.home.as_deref())?;
        let (parent, name) = split(&path)?;
        let full = parent.join(name);
        if !self.inside(&full) || self.is_root(&full) {
            return Err(self.outside(&full));
        }
        if std::fs::symlink_metadata(&full).is_ok() {
            return Err(format!("Something is already at {}.", show(&full)));
        }
        Ok(full)
    }
}

/// `~`, `~/x`, absolute paths, and paths relative to the home folder.
fn expand(raw: &str, home: Option<&Path>) -> Result<PathBuf, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err("The step did not say which file or folder.".into());
    }
    if raw.chars().any(char::is_control) {
        return Err("That path has characters FlowShip does not accept.".into());
    }
    let home = || home.map(Path::to_path_buf).ok_or_else(|| "The home folder could not be found.".to_string());
    if raw == "~" {
        return home();
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        return Ok(home()?.join(rest));
    }
    let path = PathBuf::from(raw);
    if path.is_absolute() { Ok(path) } else { Ok(home()?.join(path)) }
}

/// Splits a path into its resolved parent folder and its last name. The last
/// part must be a plain name (not `..`), so the result cannot climb out.
fn split(path: &Path) -> Result<(PathBuf, OsString), String> {
    let mut parts: Vec<Component> = path.components().collect();
    let name = match parts.pop() {
        Some(Component::Normal(name)) => name.to_os_string(),
        _ => return Err(format!("{} does not name a file or folder.", show(path))),
    };
    let parent: PathBuf = parts.iter().collect();
    if parent.as_os_str().is_empty() {
        return Err(format!("{} does not name a file or folder.", show(path)));
    }
    let parent = std::fs::canonicalize(&parent).map_err(|_| format!("There is no folder at {}.", show(&parent)))?;
    Ok((parent, name))
}

pub fn list(env: &FileEnv, folder: &str) -> Result<String, String> {
    let dir = env.resolve_dir(folder)?;
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("Could not read {}: {e}.", show(&dir)))?;
    let mut names: Vec<(String, bool)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                return None;
            }
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            Some((name, is_dir))
        })
        .collect();
    if names.is_empty() {
        return Ok(format!("{} is empty.", show(&dir)));
    }
    names.sort_by_key(|(name, _)| name.to_lowercase());
    let total = names.len();
    let mut out = format!("{} has {} item{}:", show(&dir), total, if total == 1 { "" } else { "s" });
    for (name, is_dir) in names.iter().take(LIST_LIMIT) {
        out.push('\n');
        out.push_str(name);
        if *is_dir {
            out.push('/');
        }
    }
    if total > LIST_LIMIT {
        out.push_str(&format!("\n...and {} more.", total - LIST_LIMIT));
    }
    Ok(out)
}

pub fn move_entry(env: &FileEnv, from: &str, to: &str) -> Result<(String, UndoAction), String> {
    let src = env.resolve_entry(from)?;
    // Moving onto an existing approved folder means "into it".
    let into = expand(to, env.home.as_deref()).ok().and_then(|p| std::fs::canonicalize(p).ok()).filter(|p| p.is_dir() && env.inside(p));
    let dest = match into {
        Some(dir) => {
            let dest = dir.join(src.file_name().unwrap_or_default());
            if std::fs::symlink_metadata(&dest).is_ok() {
                return Err(format!("Something is already at {}.", show(&dest)));
            }
            dest
        }
        None => env.resolve_new(to)?,
    };
    if dest.starts_with(&src) {
        return Err("A folder cannot move into itself.".into());
    }
    std::fs::rename(&src, &dest).map_err(|e| format!("Could not move {}: {e}.", name_of(&src)))?;
    Ok((format!("Moved {} to {}.", show(&src), show(&dest)), UndoAction::MoveBack { from: dest, to: src }))
}

pub fn make_folder(env: &FileEnv, path: &str) -> Result<(String, UndoAction), String> {
    let dir = env.resolve_new(path)?;
    std::fs::create_dir(&dir).map_err(|e| format!("Could not make {}: {e}.", show(&dir)))?;
    Ok((format!("Made the folder {}.", show(&dir)), UndoAction::RemoveFolder { path: dir }))
}

pub fn trash(env: &FileEnv, path: &str) -> Result<(String, UndoAction), String> {
    let src = env.resolve_entry(path)?;
    match &env.trash {
        Trash::Folder(bin) => {
            std::fs::create_dir_all(bin).map_err(|e| format!("The Trash is not available: {e}."))?;
            let dest = unique_in(bin, &src);
            std::fs::rename(&src, &dest).map_err(|e| format!("Could not move {} to the Trash: {e}.", name_of(&src)))?;
            Ok((format!("Moved {} to the Trash.", show(&src)), UndoAction::Untrash { trashed: dest, original: src, info: None }))
        }
        Trash::RecycleBin { sid } => recycle(&src, sid),
        Trash::Unavailable => Err("The Trash is not available on this computer.".into()),
    }
}

/// A free name in `dir` for `src`'s name, Finder style: "notes 2.txt".
fn unique_in(dir: &Path, src: &Path) -> PathBuf {
    let name = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "item".into());
    let first = dir.join(&name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match (src.file_stem(), src.extension()) {
        (Some(stem), Some(ext)) if !src.is_dir() => (stem.to_string_lossy().into_owned(), format!(".{}", ext.to_string_lossy())),
        _ => (name.clone(), String::new()),
    };
    (2..10_000).map(|i| dir.join(format!("{stem} {i}{ext}"))).find(|p| std::fs::symlink_metadata(p).is_err()).unwrap_or_else(|| dir.join(format!("{stem} {}{ext}", crate::db::new_id())))
}

/// Windows: moves the item into `<drive>\$Recycle.Bin\<SID>` as `$R...` with
/// the `$I...` record Explorer reads, so Restore in the Recycle Bin also works.
fn recycle(src: &Path, sid: &str) -> Result<(String, UndoAction), String> {
    let drive = src.ancestors().last().ok_or("The drive of that item could not be found.")?;
    let bin = drive.join("$Recycle.Bin").join(sid);
    std::fs::create_dir_all(&bin).map_err(|e| format!("The Recycle Bin is not available: {e}."))?;
    let suffix: String = crate::db::new_id().chars().filter(char::is_ascii_alphanumeric).take(6).collect::<String>().to_uppercase();
    let ext = src.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let data = bin.join(format!("$R{suffix}{ext}"));
    let info = bin.join(format!("$I{suffix}{ext}"));
    let size = std::fs::symlink_metadata(src).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0);
    let deleted = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let original = src.to_string_lossy();
    let original = original.strip_prefix(r"\\?\").unwrap_or(&original);
    std::fs::write(&info, recycle_info(original, size, deleted)).map_err(|e| format!("The Recycle Bin is not available: {e}."))?;
    if let Err(e) = std::fs::rename(src, &data) {
        let _ = std::fs::remove_file(&info);
        return Err(format!("Could not move {} to the Recycle Bin: {e}.", name_of(src)));
    }
    Ok((format!("Moved {} to the Recycle Bin.", show(src)), UndoAction::Untrash { trashed: data, original: src.to_path_buf(), info: Some(info) }))
}

/// The `$I` record (version 2): version, size, deletion time as a FILETIME,
/// then the original path in UTF-16 with its length and a final NUL.
pub fn recycle_info(original: &str, size: u64, deleted_unix_secs: u64) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&2u64.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    let filetime = (deleted_unix_secs + 11_644_473_600).saturating_mul(10_000_000);
    out.extend_from_slice(&filetime.to_le_bytes());
    let wide: Vec<u16> = original.encode_utf16().chain(std::iter::once(0)).collect();
    out.extend_from_slice(&(wide.len() as u32).to_le_bytes());
    for unit in wide {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// The current Windows user's SID, from `whoami /user`, looked up once.
fn windows_sid() -> Option<String> {
    static SID: OnceLock<Option<String>> = OnceLock::new();
    SID.get_or_init(|| {
        // No console window (`flowship_mcp::process`): whoami is a console program.
        let out = flowship_mcp::process::command("whoami").args(["/user", "/fo", "csv", "/nh"]).output().ok()?;
        parse_sid(&String::from_utf8_lossy(&out.stdout))
    })
    .clone()
}

pub fn parse_sid(csv: &str) -> Option<String> {
    csv.split(',').map(|field| field.trim().trim_matches('"')).find(|field| field.starts_with("S-1-") && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).map(str::to_string)
}

/// Reverses a recorded action if the files are still where it left them.
pub fn undo(action: &UndoAction) -> Result<String, String> {
    let app = crate::brand::app_name();
    let exists = |p: &Path| std::fs::symlink_metadata(p).is_ok();
    match action {
        UndoAction::TakeOut { key } => super::write::take_out(key),
        UndoAction::RemoveNote { id } => super::quick::remove_note(&super::tools::SystemHost, id),
        UndoAction::RemoveReminder { id } => super::quick::remove_reminder(&super::tools::SystemHost, id),
        UndoAction::MoveBack { from, to } => {
            if !exists(from) {
                return Err(format!("{} is no longer at {}, so nothing was moved.", name_of(from), show(from)));
            }
            if exists(to) {
                return Err(format!("Something is already at {}, so {app} left {} where it is.", show(to), name_of(from)));
            }
            std::fs::rename(from, to).map_err(|e| format!("Could not move {} back: {e}.", name_of(from)))?;
            Ok(format!("Moved {} back to {}.", name_of(to), show(to)))
        }
        UndoAction::RemoveFolder { path } => {
            let mut entries = std::fs::read_dir(path).map_err(|_| format!("The folder {} is already gone.", show(path)))?;
            if entries.next().is_some() {
                return Err(format!("The folder {} has files in it now, so {app} kept it.", show(path)));
            }
            std::fs::remove_dir(path).map_err(|e| format!("Could not remove {}: {e}.", show(path)))?;
            Ok(format!("Removed the folder {}.", show(path)))
        }
        UndoAction::Untrash { trashed, original, info } => {
            if !exists(trashed) {
                return Err(format!("{} is no longer in the Trash, so it could not be put back.", name_of(original)));
            }
            if exists(original) {
                return Err(format!("Something is already at {}, so {app} left the item in the Trash.", show(original)));
            }
            if let Some(parent) = original.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("Could not recreate {}: {e}.", show(parent)))?;
            }
            std::fs::rename(trashed, original).map_err(|e| format!("Could not put {} back: {e}.", name_of(original)))?;
            if let Some(info) = info {
                let _ = std::fs::remove_file(info);
            }
            Ok(format!("Put {} back in {}.", name_of(original), original.parent().map(show).unwrap_or_default()))
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A temporary home with an approved Downloads folder, an unapproved
    /// Secrets folder next to it, and a Trash folder.
    pub struct Sandbox {
        pub dir: PathBuf,
        pub env: FileEnv,
    }

    impl Sandbox {
        pub fn new() -> Sandbox {
            let dir = std::env::temp_dir().join(format!("flowship-agent-files-{}", crate::db::new_id()));
            for sub in ["Downloads", "Secrets", "Trash"] {
                std::fs::create_dir_all(dir.join(sub)).unwrap();
            }
            let dir = std::fs::canonicalize(&dir).unwrap();
            let env = FileEnv::new(&["~/Downloads".to_string()], Some(dir.clone()), Trash::Folder(dir.join("Trash")));
            Sandbox { dir, env }
        }

        pub fn path(&self, rel: &str) -> PathBuf {
            self.dir.join(rel)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn refuses_paths_outside_approved_folders() {
        let s = Sandbox::new();
        std::fs::write(s.path("Secrets/key.txt"), "x").unwrap();
        std::fs::write(s.path("Downloads/a.txt"), "a").unwrap();
        assert!(list(&s.env, "~/Secrets").unwrap_err().contains("outside"));
        assert!(list(&s.env, "~/Downloads/../Secrets").unwrap_err().contains("outside"));
        assert!(trash(&s.env, "~/Downloads/../Secrets/key.txt").unwrap_err().contains("outside"));
        assert!(move_entry(&s.env, "~/Downloads/a.txt", "~/Secrets/a.txt").unwrap_err().contains("outside"));
        assert!(move_entry(&s.env, "~/Secrets/key.txt", "~/Downloads/key.txt").unwrap_err().contains("outside"));
        assert!(make_folder(&s.env, "~/Secrets/new").unwrap_err().contains("outside"));
        assert!(make_folder(&s.env, "~/Downloads/..").is_err());
        // The approved folder itself can be listed but never moved or trashed.
        assert!(list(&s.env, "~/Downloads").unwrap().contains("a.txt"));
        assert!(trash(&s.env, "~/Downloads").is_err());
        assert!(s.path("Secrets/key.txt").exists());
        assert!(s.path("Downloads").exists());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_reach_outside() {
        let s = Sandbox::new();
        std::fs::write(s.path("Secrets/key.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(s.path("Secrets"), s.path("Downloads/link")).unwrap();
        assert!(list(&s.env, "~/Downloads/link").unwrap_err().contains("outside"));
        assert!(trash(&s.env, "~/Downloads/link/key.txt").unwrap_err().contains("outside"));
        assert!(make_folder(&s.env, "~/Downloads/link/new").unwrap_err().contains("outside"));
        // Trashing the link moves the link, never what it points to.
        let (_, undo_action) = trash(&s.env, "~/Downloads/link").unwrap();
        assert!(s.path("Secrets/key.txt").exists());
        assert!(std::fs::symlink_metadata(s.path("Trash/link")).unwrap().file_type().is_symlink());
        undo(&undo_action).unwrap();
        assert!(std::fs::symlink_metadata(s.path("Downloads/link")).is_ok());
    }

    #[test]
    fn move_and_undo_in_a_temp_folder() {
        let s = Sandbox::new();
        std::fs::write(s.path("Downloads/report.pdf"), "pdf").unwrap();
        std::fs::create_dir(s.path("Downloads/Papers")).unwrap();
        let (message, action) = move_entry(&s.env, "~/Downloads/report.pdf", "~/Downloads/Papers").unwrap();
        assert!(message.starts_with("Moved "), "{message}");
        assert!(s.path("Downloads/Papers/report.pdf").exists());
        assert!(!s.path("Downloads/report.pdf").exists());
        assert_eq!(action, UndoAction::MoveBack { from: s.path("Downloads/Papers/report.pdf"), to: s.path("Downloads/report.pdf") });
        undo(&action).unwrap();
        assert_eq!(std::fs::read_to_string(s.path("Downloads/report.pdf")).unwrap(), "pdf");
        // A second undo finds nothing to move and says so.
        assert!(undo(&action).unwrap_err().contains("no longer"));
        // Renames work too, and never overwrite.
        std::fs::write(s.path("Downloads/other.pdf"), "other").unwrap();
        assert!(move_entry(&s.env, "~/Downloads/report.pdf", "~/Downloads/other.pdf").unwrap_err().contains("already"));
        assert!(move_entry(&s.env, "~/Downloads/Papers", "~/Downloads/Papers/inner").unwrap_err().contains("itself"));
    }

    #[test]
    fn make_folder_and_trash_undo() {
        let s = Sandbox::new();
        let (_, made) = make_folder(&s.env, "~/Downloads/Sorted").unwrap();
        assert!(s.path("Downloads/Sorted").is_dir());
        std::fs::write(s.path("Downloads/Sorted/keep.txt"), "k").unwrap();
        assert!(undo(&made).unwrap_err().contains("has files"));
        std::fs::remove_file(s.path("Downloads/Sorted/keep.txt")).unwrap();
        undo(&made).unwrap();
        assert!(!s.path("Downloads/Sorted").exists());

        std::fs::write(s.path("Downloads/old.zip"), "1").unwrap();
        std::fs::write(s.path("Trash/old.zip"), "already there").unwrap();
        let (message, trashed) = trash(&s.env, "~/Downloads/old.zip").unwrap();
        assert!(message.contains("Trash"), "{message}");
        assert!(s.path("Trash/old 2.zip").exists(), "a second item with the same name gets a number");
        undo(&trashed).unwrap();
        assert_eq!(std::fs::read_to_string(s.path("Downloads/old.zip")).unwrap(), "1");
        assert_eq!(std::fs::read_to_string(s.path("Trash/old.zip")).unwrap(), "already there");
    }

    #[test]
    fn lists_without_hidden_files() {
        let s = Sandbox::new();
        std::fs::write(s.path("Downloads/b.txt"), "").unwrap();
        std::fs::write(s.path("Downloads/.DS_Store"), "").unwrap();
        std::fs::create_dir(s.path("Downloads/A")).unwrap();
        let out = list(&s.env, &s.path("Downloads").to_string_lossy()).unwrap();
        assert!(out.ends_with("2 items:\nA/\nb.txt"), "{out}");
    }

    #[test]
    fn old_approved_folders_move_into_settings_once() {
        let dir = std::env::temp_dir().join(format!("flowship-folders-{}", crate::db::new_id()));
        let settings = SettingsStore::load(dir.join("settings.json"));
        let db = Db::open_in_memory().unwrap();
        db.kv_set(OLD_KEY, r#"["~/Projects", "~/Music"]"#).unwrap();
        assert!(migrate_folders(&db, &settings));
        assert_eq!(settings.get().agent_folders, vec!["~/Projects".to_string(), "~/Music".to_string()]);
        // Later changes in Settings are never overwritten by the old value.
        settings.apply_patch(&serde_json::json!({ "agentFolders": ["~/Desktop"] })).unwrap();
        assert!(!migrate_folders(&db, &settings));
        assert_eq!(settings.get().agent_folders, vec!["~/Desktop".to_string()]);
        // Nothing stored before: the defaults stay.
        let fresh = SettingsStore::load(dir.join("fresh.json"));
        let empty = Db::open_in_memory().unwrap();
        assert!(!migrate_folders(&empty, &fresh));
        assert_eq!(fresh.get().agent_folders.len(), 3);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn recycle_record_and_sid() {
        let bytes = recycle_info(r"C:\Users\me\a.txt", 5, 0);
        assert_eq!(&bytes[..8], &2u64.to_le_bytes());
        assert_eq!(&bytes[8..16], &5u64.to_le_bytes());
        assert_eq!(&bytes[16..24], &116_444_736_000_000_000u64.to_le_bytes());
        let chars = r"C:\Users\me\a.txt".encode_utf16().count() as u32 + 1;
        assert_eq!(&bytes[24..28], &chars.to_le_bytes());
        assert_eq!(bytes.len(), 28 + 2 * chars as usize);
        assert_eq!(parse_sid("\"desktop-1\\me\",\"S-1-5-21-1-2-3-1001\"\r\n").as_deref(), Some("S-1-5-21-1-2-3-1001"));
        assert_eq!(parse_sid("nothing here"), None);
    }
}
