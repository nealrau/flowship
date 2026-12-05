//! One command that connects FlowShip to an MCP client (idea 13):
//! `flowship-mcp install --client claude-code|claude-desktop|codex`, and
//! `uninstall`. The app's one-click connect in Settings runs the same functions.
//!
//! It edits each client's own config file in place and changes nothing else in
//! it: Claude Code's `~/.claude.json` and Claude Desktop's
//! `claude_desktop_config.json` get a `flow` entry under `mcpServers`, Codex's
//! `~/.codex/config.toml` gets a `[mcp_servers.flow]` table. Running it twice
//! changes nothing the second time. No copy of the file is kept for that: an
//! uninstall removes exactly the entry FlowShip wrote and leaves every other byte
//! alone. While the file is still exactly as FlowShip left it, the note beside it
//! says what FlowShip's edit took out and where, so the uninstall gives back the
//! bytes from before; when there was no file, it takes the file away again, with
//! any folder the install made. A servers table that FlowShip made goes when
//! nothing else is in it. Tests and dry runs point it at a scratch folder with
//! `Env::scratch`, so the real home folder is never touched.
//!
//! Whose entry it is. A `flow` entry is FlowShip's own only if this command wrote it (a small note
//! beside the config, `<name>.flowship-record`, says what it wrote) or if it is exactly what the command
//! would write now. Any other `flow` entry was made by the person, by hand, and is theirs: `install`
//! changes nothing, says so, prints what it would write, and returns `Change::LeftAlone` (the command
//! line exits with 3). `install --replace` swaps it on purpose and keeps the old entry in a copy of the
//! file (`<name>.flowship-replaced`): the only copy FlowShip ever makes. `uninstall` removes only an entry
//! that is FlowShip's own, and after a replace it puts the person's entry back into the file as it is now,
//! keeps their later changes, and then deletes the copy and the note. A copy is deleted only when the file
//! holds the entry it was kept for; a copy FlowShip does not keep track of (an older build's
//! `<name>.flowship-backup`) is left as it is, and the message says so.
//!
//! The files are edited in place, not parsed and written back, so a user's key
//! order, comments, and indentation survive: the JSON files as text, the Codex
//! file with `toml_edit`. After every edit the new text is parsed again and
//! compared with the old: every other key must be unchanged, or nothing is
//! written and the lines to add by hand are printed. Claude Code's own
//! `claude mcp add` is used when it is installed (it rewrites `~/.claude.json`
//! often and knows its format); the file edit is the fallback, and the report
//! says which was used. A config that is a symlink is written through the link.
//!
//! The real `claude` program is found by `Env::real()` and nowhere else, so only a click in the app or a
//! command line call without `--home` can run it. It runs in the home folder, with a 20 second limit.

use crate::brand::server_name;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// The MCP clients this command can set up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    ClaudeCode,
    ClaudeDesktop,
    Codex,
}

impl Client {
    pub const ALL: [Client; 3] = [Client::ClaudeCode, Client::ClaudeDesktop, Client::Codex];

    pub fn parse(s: &str) -> Option<Client> {
        match s.trim().to_ascii_lowercase().as_str() {
            "claude-code" | "claude_code" | "claudecode" => Some(Client::ClaudeCode),
            "claude-desktop" | "claude_desktop" | "claude" => Some(Client::ClaudeDesktop),
            "codex" => Some(Client::Codex),
            _ => None,
        }
    }

    /// The name used on the command line and in the app.
    pub fn id(self) -> &'static str {
        match self {
            Client::ClaudeCode => "claude-code",
            Client::ClaudeDesktop => "claude-desktop",
            Client::Codex => "codex",
        }
    }

    /// The name shown to people.
    pub fn title(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Claude Code",
            Client::ClaudeDesktop => "Claude Desktop",
            Client::Codex => "Codex",
        }
    }

    /// What to do after the config changed.
    fn restart_note(self) -> &'static str {
        match self {
            Client::ClaudeCode => "Start a new Claude Code session to use it.",
            Client::ClaudeDesktop => "Quit and reopen Claude Desktop to use it.",
            Client::Codex => "Start a new Codex session to use it.",
        }
    }
}

/// Where the clients keep their files. `real()` reads the environment;
/// `scratch(dir)` uses a folder of your choice and ignores every variable, so
/// tests never reach the real home folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Env {
    pub home: PathBuf,
    /// `CLAUDE_CONFIG_DIR`: where Claude Code keeps its files when set.
    pub claude_config_dir: Option<PathBuf>,
    /// `CODEX_HOME`: where Codex keeps its files when set.
    pub codex_home: Option<PathBuf>,
    /// Claude Code's own `claude` command, used for the change when it is there. Private on purpose: only
    /// `Env::real()` finds the real one, and a test's stand-in must sit inside its scratch home.
    claude_cli: Option<PathBuf>,
    /// Windows' rules apply: the home folder, the command search, and the clients that can be set up there.
    /// `real()` sets it on Windows; a scratch home follows the Mac's rules unless `on_windows` asks.
    windows: bool,
}

impl Env {
    /// The person's real home folder and variables, and the real `claude` command when it is installed.
    /// Only a click in the app and a command line call without `--home` may use this: a test never does.
    /// The error says why there is no home folder to use.
    pub fn real() -> Result<Env, String> {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let windows = cfg!(windows);
        let home = home_from(windows, var("HOME"), var("USERPROFILE"))?;
        let claude_cli = find_command("claude", &home, windows);
        Ok(Env { home, claude_config_dir: var("CLAUDE_CONFIG_DIR"), codex_home: var("CODEX_HOME"), claude_cli, windows })
    }

    /// A folder of your choice as the home folder. No variables, and no `claude` command.
    pub fn scratch(home: impl Into<PathBuf>) -> Env {
        Env { home: home.into(), claude_config_dir: None, codex_home: None, claude_cli: None, windows: false }
    }

    /// Folders you name (to test what the variables do), still with no `claude` command.
    pub fn with_folders(home: impl Into<PathBuf>, claude_config_dir: Option<PathBuf>, codex_home: Option<PathBuf>) -> Env {
        Env { home: home.into(), claude_config_dir, codex_home, claude_cli: None, windows: false }
    }

    /// The same folders with Windows' rules (tests of the Windows behavior on any system).
    pub fn on_windows(mut self) -> Env {
        self.windows = true;
        self
    }

    /// Why this client cannot be set up from FlowShip here, when it cannot. Claude Desktop on Windows: the
    /// documentation in this repository gives its config folder for macOS only, so FlowShip does not guess
    /// where Windows keeps it and writes nothing (an owner step looks it up).
    pub fn cannot_set_up(&self, client: Client) -> Option<String> {
        (self.windows && client == Client::ClaudeDesktop).then(|| format!("{} cannot connect Claude Desktop on Windows yet.", crate::brand::app_name()))
    }

    /// For tests: a script that stands in for `claude`. It must sit inside this home folder, so a test can
    /// never point the installer at the real command.
    pub fn with_claude_stand_in(mut self, script: impl Into<PathBuf>) -> Result<Env, String> {
        let script = script.into();
        if !script.starts_with(&self.home) {
            return Err(format!("A stand-in for claude must be inside the scratch home folder, and {} is not.", script.display()));
        }
        self.claude_cli = Some(script);
        Ok(self)
    }

    /// Whether the installer would run Claude Code's own command.
    pub fn has_claude_command(&self) -> bool {
        self.claude_cli.is_some()
    }

    /// The file this client keeps its MCP servers in.
    pub fn config_path(&self, client: Client) -> PathBuf {
        match client {
            Client::ClaudeCode => self.claude_config_dir.clone().unwrap_or_else(|| self.home.clone()).join(".claude.json"),
            Client::ClaudeDesktop => {
                let base = if cfg!(target_os = "macos") { self.home.join("Library").join("Application Support").join("Claude") } else { self.home.join(".config").join("Claude") };
                base.join("claude_desktop_config.json")
            }
            Client::Codex => self.codex_home.clone().unwrap_or_else(|| self.home.join(".codex")).join("config.toml"),
        }
    }

    /// What a connect will do, in words to show before anyone clicks: which program it may run and which
    /// file it edits.
    pub fn will_do(&self, client: Client) -> String {
        if let Some(why) = self.cannot_set_up(client) {
            return format!("{why} Add Flow by hand in Claude Desktop: Settings, Developer, Edit Config.");
        }
        let app = crate::brand::app_name();
        let path = self.config_path(client);
        let file = path.display().to_string();
        // No copy is made for a connect: Disconnect takes out exactly the entry. A file that is not there is made, and taken away again.
        let made = if through_links(&path).exists() { "" } else { " There is no file yet, so it is made." };
        if client == Client::ClaudeCode && self.has_claude_command() {
            format!("{app} will run claude mcp add, Claude Code's own command. If that does not work, it edits {file} instead.{made}")
        } else {
            format!("{app} will edit {file}.{made}")
        }
    }
}

/// The person's home folder, where Claude Code and Codex keep `.claude.json` and `.codex` (their documentation
/// names `~/.claude.json` and `~/.codex/config.toml`). HOME on the Mac. Windows usually sets no HOME, and
/// USERPROFILE is the user's own folder there, so it is the fallback. When both are set and name different
/// folders, which one the clients read cannot be told from here, so nothing is guessed: the error says so,
/// and `--home` names the folder.
pub fn home_from(windows: bool, home: Option<PathBuf>, profile: Option<PathBuf>) -> Result<PathBuf, String> {
    if !windows {
        return home.ok_or_else(|| "The home folder is unknown: HOME is not set.".to_string());
    }
    // Windows paths compare without case, with either slash, and without a trailing one.
    let key = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    match (home, profile) {
        (None, Some(profile)) => Ok(profile),
        (Some(home), None) => Ok(home),
        (Some(home), Some(profile)) if key(&home) == key(&profile) => Ok(profile),
        (Some(home), Some(profile)) => Err(format!(
            "{} cannot tell which folder is your home folder: HOME is {} and USERPROFILE is {}. Nothing was changed. Run flowship-mcp install with --home and the folder Claude Code and Codex use.",
            crate::brand::app_name(),
            home.display(),
            profile.display()
        )),
        (None, None) => Err("The home folder is unknown: neither USERPROFILE nor HOME is set.".to_string()),
    }
}

/// The extensions Windows starts a program by, in the order PATHEXT gives them: only .com, .exe, .bat and
/// .cmd, which can be started directly (a .ps1 or .js on PATHEXT needs another program). Without PATHEXT,
/// Windows' own default order.
pub fn runnable_extensions(pathext: Option<&str>) -> Vec<String> {
    const RUNNABLE: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];
    let listed: Vec<String> = pathext.unwrap_or(".COM;.EXE;.BAT;.CMD").split(';').map(|e| e.trim().to_ascii_lowercase()).filter(|e| RUNNABLE.contains(&e.as_str())).collect();
    let mut out: Vec<String> = Vec::new();
    for ext in listed {
        if !out.contains(&ext) {
            out.push(ext);
        }
    }
    out
}

/// The first program called `name` in `dirs`, in order. On Windows a bare name is no program (npm puts a shell
/// script called `claude` beside `claude.cmd`): each folder is tried with `runnable_extensions`, as the
/// command prompt does, and only absolute folders count (a relative PATH entry would follow the current
/// folder).
pub fn find_in(name: &str, dirs: &[PathBuf], windows: bool, pathext: Option<&str>, is_file: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    if !windows {
        return dirs.iter().map(|d| d.join(name)).find(|p| is_file(p));
    }
    let extensions = runnable_extensions(pathext);
    dirs.iter().filter(|d| d.is_absolute() || is_absolute_on_windows(d)).flat_map(|d| extensions.iter().map(move |ext| d.join(format!("{name}{ext}")))).find(|p| is_file(p))
}

/// An absolute Windows path: a drive and a backslash (`C:\`), or a share (`\\server\share`). Judged from the
/// text, so the rule can be tested on any system.
pub fn is_absolute_on_windows(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let b = text.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    drive || text.starts_with(r"\\") || text.starts_with("//")
}

/// A command on the PATH or in the places a terminal-less app would not find it.
fn find_command(name: &str, home: &Path, windows: bool) -> Option<PathBuf> {
    let path: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let pathext = std::env::var("PATHEXT").ok();
    if windows {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "SystemRoot"].iter().filter_map(|k| var(k)).collect();
        let dirs = windows_search_dirs(&path, home, var("APPDATA").as_deref(), &roots);
        return find_in(name, &dirs, true, pathext.as_deref(), &|p| p.is_file());
    }
    let mut dirs = path;
    dirs.extend([home.join(".claude").join("local"), home.join(".local").join("bin"), PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
    find_in(name, &dirs, false, pathext.as_deref(), &|p| p.is_file())
}

/// Where FlowShip looks for `claude` on Windows, in order. First the places the person's own installs use, all
/// inside their profile: npm's global folder (`%APPDATA%\npm`, where `npm install -g` puts `claude.cmd`),
/// `%USERPROFILE%\.local\bin`, and `%USERPROFILE%\.claude\local` (the folders the Mac searches too). Then the
/// PATH, but only its folders inside the person's profile or a folder only administrators can change
/// (`program_roots`: %ProgramFiles%, %ProgramFiles(x86)%, %SystemRoot%). A PATH folder anywhere else could be
/// one any user can write to (`C:\tools`, `C:\Python39\Scripts`), where a planted `claude.cmd` would be run;
/// a relative folder, or one that climbs out with `..`, is skipped too.
pub fn windows_search_dirs(path: &[PathBuf], home: &Path, appdata: Option<&Path>, program_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = appdata.map(|a| a.join("npm")).into_iter().collect();
    dirs.extend([home.join(".local").join("bin"), home.join(".claude").join("local")]);
    let plain = |d: &Path| (d.is_absolute() || is_absolute_on_windows(d)) && !d.components().any(|c| c.as_os_str() == "..") && !d.to_string_lossy().split(['\\', '/']).any(|part| part == "..");
    let trusted = |d: &Path| std::iter::once(home).chain(program_roots.iter().map(PathBuf::as_path)).any(|root| inside(d, root));
    for dir in path {
        if plain(dir) && trusted(dir) && !dirs.contains(dir) {
            dirs.push(dir.clone());
        }
    }
    dirs
}

/// `dir` is `root` or a folder inside it, compared the way Windows compares paths (no case, either slash).
fn inside(dir: &Path, root: &Path) -> bool {
    let key = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let (dir, root) = (key(dir), key(root));
    !root.is_empty() && (dir == root || dir.strip_prefix(&root).is_some_and(|rest| rest.starts_with('\\')))
}

/// A batch file (.cmd or .bat), which Windows runs through cmd.exe.
pub fn is_batch(program: &Path) -> bool {
    program.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

/// Whether an argument reaches a batch file unchanged. Rust starts a .cmd or .bat through
/// `cmd.exe /e:ON /v:OFF /d /c` and escapes each argument for cmd.exe, refusing a line break; the batch file
/// (npm's `claude.cmd`) then hands `%*` to the next program, where cmd.exe reads the line again. FlowShip
/// passes only arguments that need no escaping at either step: no control characters, and none of
/// `" % ! ^ & | < > ( )`. Anything else is not passed, and the setup edits the file instead.
pub fn batch_safe(arg: &str) -> bool {
    const SPECIAL: [char; 11] = ['"', '%', '!', '^', '&', '|', '<', '>', '(', ')', '`'];
    !arg.is_empty() && arg.chars().all(|c| !c.is_control() && !SPECIAL.contains(&c))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// A new entry was written.
    Added,
    /// An entry of FlowShip's own pointed somewhere else and now points at this server.
    Updated,
    /// Already set up exactly like this; nothing was written.
    Unchanged,
    /// The entry was removed.
    Removed,
    /// There was no entry to remove.
    NotThere,
    /// The person's own `flow` entry was replaced on purpose (`--replace`); it is kept in a copy.
    Replaced,
    /// The person's own entry was put back where FlowShip's was.
    Restored,
    /// There is a `flow` entry that FlowShip did not write. Nothing was changed.
    LeftAlone,
}

/// How the change was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// The client's own command (`claude mcp add`).
    Command,
    /// An edit of the client's config file.
    File,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub client: Client,
    pub path: PathBuf,
    pub change: Change,
    pub method: Method,
    /// The copy this run made of the file: only `install --replace` makes one, to keep the person's entry.
    pub backup: Option<PathBuf>,
    /// For `LeftAlone` after an install: the lines that install would have written.
    pub would_write: Option<String>,
    /// After an uninstall: copies that still hold a `flow` entry the person set up and the file does not have.
    pub kept: Vec<PathBuf>,
    /// After an uninstall: copies beside the file that FlowShip does not keep track of (an older build's
    /// `.flowship-backup`), left as they are.
    pub older: Vec<PathBuf>,
    /// The file was taken away: FlowShip had made it, and nothing else was in it.
    pub deleted: bool,
}

impl Report {
    fn new(client: Client, path: PathBuf, change: Change, method: Method) -> Report {
        Report { client, path, change, method, backup: None, would_write: None, kept: Vec::new(), older: Vec::new(), deleted: false }
    }

    fn with_backup(mut self, backup: Option<PathBuf>) -> Report {
        self.backup = backup;
        self
    }

    fn with_copies(mut self, copies: Copies) -> Report {
        self.kept = copies.kept;
        self.older = copies.older;
        self
    }

    /// One plain sentence (or two) for the person running the command.
    pub fn message(&self) -> String {
        self.message_with("uninstall")
    }

    /// The same for the person clicking in the app, where the way back is called Disconnect.
    pub fn app_message(&self) -> String {
        self.message_with("Disconnect")
    }

    fn message_with(&self, undo: &str) -> String {
        let name = server_name();
        let title = self.client.title();
        let path = self.path.display();
        let by = match self.method {
            Method::Command => " with Claude Code's own command",
            Method::File => "",
        };
        let mut out = match self.change {
            Change::Added => format!("Added {name} to {title}{by} ({path}). {}", self.client.restart_note()),
            Change::Updated => format!("Updated {name} in {title}{by} ({path}). {}", self.client.restart_note()),
            Change::Unchanged => format!("{title} already has {name} set up ({path}). Nothing changed."),
            Change::Removed => format!("Removed {name} from {title}{by} ({path})."),
            Change::NotThere => format!("{title} has no {name} entry ({path}). Nothing changed."),
            Change::Replaced => format!("Replaced the {name} entry you set up yourself in {title}{by} ({path}) with FlowShip's. {}", self.client.restart_note()),
            Change::Restored => format!("Put the {name} entry you set up yourself back in {title} ({path})."),
            Change::LeftAlone if self.would_write.is_some() => format!("{title} already has a {name} entry that you set up yourself ({path}). It was left as it is."),
            Change::LeftAlone => format!("{title} has a {name} entry that FlowShip did not set up, or that was changed since ({path}). It was left as it is."),
        };
        if let Some(backup) = &self.backup {
            out.push_str(&format!(" Your entry is kept in a copy of the file at {}, and {undo} puts it back.", backup.display()));
        }
        let shown = |paths: &[PathBuf]| and_list(&paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>());
        match self.kept.as_slice() {
            [] => {}
            [one] => out.push_str(&format!(" The {name} entry you set up yourself is kept in a copy of the file at {}, because the file does not have it.", one.display())),
            many => out.push_str(&format!(" The {name} entries you set up yourself are kept in copies of the file at {}, because the file does not have them.", shown(many))),
        }
        match self.older.as_slice() {
            [] => {}
            [one] => out.push_str(&format!(" A copy from an earlier FlowShip, {}, was left as it is.", one.display())),
            many => out.push_str(&format!(" Copies from an earlier FlowShip, {}, were left as they are.", shown(many))),
        }
        if self.deleted {
            out.push_str(" FlowShip had made the file and nothing else was in it, so it was deleted.");
        }
        out
    }
}

/// Names for a sentence: "a", "a and b", or "a, b and c".
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The copies beside a file after an uninstall, and what is said about them.
#[derive(Default)]
struct Copies {
    kept: Vec<PathBuf>,
    older: Vec<PathBuf>,
}

/// What a client's file says about FlowShip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub client: Client,
    pub path: PathBuf,
    /// There is a `flow` entry, whoever made it.
    pub configured: bool,
    /// The program the entry starts.
    pub command: Option<String>,
    /// FlowShip's own entry: written by this command, or exactly what it would write now. A `flow` entry
    /// that is `configured` and not `own` was made by the person.
    pub own: bool,
}

/* ------------------------------------------------------------ the note */

/// A length and a hash of a file's text, to tell whether it is still the file FlowShip left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    len: u64,
    hash: u64,
}

impl Stamp {
    /// Matches no file: the file is not known to be as FlowShip left it.
    const NONE: Stamp = Stamp { len: u64::MAX, hash: 0 };

    fn of(text: &str) -> Stamp {
        // FNV-1a: small, stable across Rust versions, and enough to notice a changed file.
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        Stamp { len: text.len() as u64, hash }
    }
}

/// What FlowShip wrote, kept beside the config as `<name>.flowship-record` (private to the user).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Record {
    /// The `flow` entry as FlowShip last wrote it, as JSON. An entry that equals this is FlowShip's own.
    wrote: Value,
    /// The file as FlowShip last left it, when the only change to it was the entry; else `Stamp::NONE`.
    after: Stamp,
    /// After a replace: the file name (in the same folder) of the copy that holds the person's own entry.
    replaced: Option<String>,
    /// What was there before FlowShip's first change. A note from an older FlowShip has none: `Unknown`.
    #[serde(default)]
    before: Before,
    /// What FlowShip's edits took out of the file that was there, and where, so that while the file is still
    /// exactly as FlowShip left it (`after`), an uninstall gives back the bytes from before without a copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    undo: Option<Undo>,
    /// FlowShip made the servers table (there was none before its first change): an uninstall takes it away
    /// again when nothing else is in it.
    #[serde(default)]
    made_table: bool,
    /// Copies from earlier replaces that may still hold an entry of the person's (file names beside the config).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    earlier: Vec<String>,
}

/// One edit as a span of text: at byte `at`, the edit took out `old` and put in `put` bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Undo {
    at: usize,
    old: String,
    put: usize,
}

impl Undo {
    /// The one span where `after` differs from `before`.
    fn between(before: &str, after: &str) -> Undo {
        let (a, b) = (before.as_bytes(), after.as_bytes());
        let mut at = a.iter().zip(b).take_while(|(x, y)| x == y).count();
        while !before.is_char_boundary(at) || !after.is_char_boundary(at) {
            at -= 1;
        }
        let room = a.len().min(b.len()) - at;
        let mut tail = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
        while !before.is_char_boundary(a.len() - tail) || !after.is_char_boundary(b.len() - tail) {
            tail -= 1;
        }
        Undo { at, old: before[at..a.len() - tail].to_string(), put: b.len() - tail - at }
    }

    /// `now` with the edit taken back; `None` when it does not fit.
    fn apply(&self, now: &str) -> Option<String> {
        let end = self.at.checked_add(self.put)?;
        (end <= now.len() && now.is_char_boundary(self.at) && now.is_char_boundary(end)).then(|| format!("{}{}{}", &now[..self.at], self.old, &now[end..]))
    }
}

/// What was there before FlowShip first changed the file, so an uninstall can leave things as they were.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Before {
    /// There was no file. The folders the install made for it, deepest first.
    Absent { made: Vec<PathBuf> },
    /// There was a file; nothing of it is copied (the note's `undo` gives it back while nothing else changed).
    Present,
    /// A note from the build before this one, which kept a copy of the file at its first change. That copy is
    /// not kept track of any more: an uninstall leaves it as it is and says so.
    Copied { copy: String, stamp: Stamp },
    /// Not known: the entry was already there when FlowShip first noted it, or the note is from an older FlowShip.
    #[default]
    Unknown,
}

/// A file name from the note as a path beside the config; `None` for anything that is not a plain name.
fn named_copy(target: &Path, name: &str) -> Option<PathBuf> {
    (!name.is_empty() && Path::new(name).file_name().is_some_and(|n| n == name)).then(|| target.with_file_name(name))
}

/// The folders above the config that are not there yet (the ones an install will make), deepest first.
fn missing_folders(target: &Path) -> Vec<PathBuf> {
    let mut made = Vec::new();
    let mut dir = target.parent();
    while let Some(d) = dir {
        if d.as_os_str().is_empty() || d.symlink_metadata().is_ok() {
            break;
        }
        made.push(d.to_path_buf());
        dir = d.parent();
    }
    made
}

/// Takes away the folders an install made, deepest first, each only if it is empty now (anything else in it
/// keeps it, and the folders above it).
fn remove_made_folders(target: &Path, made: &[PathBuf]) {
    for dir in made.iter().filter(|d| target.starts_with(d)) {
        if fs::remove_dir(dir).is_err() {
            break;
        }
    }
}

fn record_path(target: &Path) -> PathBuf {
    suffixed(target, ".flowship-record")
}

fn read_record(target: &Path) -> Option<Record> {
    serde_json::from_slice(&fs::read(record_path(target)).ok()?).ok()
}

fn write_record(target: &Path, record: &Record) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).map_err(|e| e.to_string())?;
    write_config(&record_path(target), &format!("{text}\n"), true).map_err(|e| format!("Could not keep FlowShip's note beside the config: {e}"))
}

fn forget_record(target: &Path) {
    let _ = fs::remove_file(record_path(target));
}

/// Entries compared as the client would read them: the defaults filled in.
fn normal(client: Client, entry: &Value) -> Value {
    let mut v = entry.clone();
    if client != Client::Codex
        && let Some(map) = v.as_object_mut()
    {
        map.entry("args").or_insert_with(|| json!([]));
        map.entry("env").or_insert_with(|| json!({}));
        if client == Client::ClaudeCode {
            map.entry("type").or_insert_with(|| json!("stdio"));
        }
    }
    v
}

fn same_entry(client: Client, a: &Value, b: &Value) -> bool {
    normal(client, a) == normal(client, b)
}

/// What the installer writes for this client and server.
fn fresh_entry(client: Client, command: &str) -> Value {
    match client {
        Client::ClaudeCode => claude_code_entry(command),
        Client::ClaudeDesktop => claude_desktop_entry(command),
        Client::Codex => json!({ "command": command, "startup_timeout_sec": STARTUP_TIMEOUT, "tool_timeout_sec": TOOL_TIMEOUT }),
    }
}

/// Whether an entry is FlowShip's own: it is what FlowShip wrote, or exactly what it would write now.
fn owns(client: Client, entry: &Value, record: Option<&Record>, fresh: &Value) -> bool {
    same_entry(client, entry, fresh) || record.is_some_and(|r| same_entry(client, entry, &r.wrote))
}

/// The `flow` entry of a config as JSON, whatever the format; an error says why the file cannot be read.
fn entry_of(client: Client, text: &str) -> Result<Option<Value>, String> {
    match client {
        Client::Codex => {
            let doc = toml_parse(text)?;
            Ok(toml_item_json(doc.as_item()).get(TOML_SERVERS).and_then(|s| s.get(server_name())).cloned())
        }
        _ => {
            if text.trim().is_empty() {
                return Ok(None);
            }
            check_object(text)?;
            Ok(json_entry(text))
        }
    }
}

/* ----------------------------------------------------------------- public */

/// Sets the server up in this client. `binary` is the absolute path of `flowship-mcp`. A `flow` entry the
/// person made is left as it is (`Change::LeftAlone`) unless `replace` is true, which keeps it in a copy.
pub fn install(client: Client, env: &Env, binary: &Path, replace: bool) -> Result<Report, String> {
    if !binary.is_absolute() {
        return Err(format!("The server path must be absolute, and {} is not.", binary.display()));
    }
    if !binary.is_file() {
        return Err(format!("There is no server at {}. Open FlowShip once, or give the path with --path.", binary.display()));
    }
    let command = binary.to_str().ok_or("The server path is not plain text.")?;
    if let Some(why) = env.cannot_set_up(client) {
        return Err(format!("{why} Nothing was changed. In Claude Desktop, open Settings, Developer, Edit Config, and add these lines:\n{}", manual_lines(client, command)));
    }
    let path = env.config_path(client);
    // A config that is a symlink is read and written through the link; the link stays.
    let target = through_links(&path);
    let old = read_config(&target)?;
    let refuse = |why: String| format!("{why} Nothing was changed. Add these lines to {} yourself:\n{}", path.display(), manual_lines(client, command));
    let existing = match old.as_deref() {
        Some(text) => entry_of(client, text).map_err(&refuse)?,
        None => None,
    };
    let fresh = fresh_entry(client, command);
    let record = read_record(&target);
    let ours = existing.as_ref().is_some_and(|e| owns(client, e, record.as_ref(), &fresh));
    let report = |change: Change, method: Method| Report::new(client, path.clone(), change, method);
    if existing.is_some() && !ours && !replace {
        let mut left = report(Change::LeftAlone, Method::File);
        left.would_write = Some(manual_lines(client, command));
        return Ok(left);
    }
    if let (Some(entry), Some(text)) = (&existing, old.as_deref())
        && same_entry(client, entry, &fresh)
    {
        // Already set up. Make sure the note says it is FlowShip's, so a later move of the app is followed.
        if record.as_ref().is_none_or(|r| !same_entry(client, &r.wrote, entry)) {
            let after = record.as_ref().map_or_else(|| Stamp::of(text), |r| r.after);
            let mut note = record.clone().unwrap_or(Record { wrote: Value::Null, after, replaced: None, before: Before::Unknown, undo: None, made_table: false, earlier: Vec::new() });
            note.wrote = entry.clone();
            let _ = write_record(&target, &note);
        }
        return Ok(report(Change::Unchanged, Method::File));
    }
    let replacing = existing.is_some() && !ours;
    let change = if replacing {
        Change::Replaced
    } else if existing.is_some() {
        Change::Updated
    } else {
        Change::Added
    };
    // What the file edit would write. A file it cannot edit safely stops everything, before anything is touched.
    let edit = |text: Option<&str>| match client {
        Client::ClaudeCode => json_install(text, &claude_code_entry(command)),
        Client::ClaudeDesktop => json_install(text, &claude_desktop_entry(command)),
        Client::Codex => toml_install(text, command),
    };
    let planned = edit(old.as_deref()).map_err(&refuse)?;
    // What was there before FlowShip's first change. An entry of FlowShip's own was put there by an earlier
    // run, whose note already says it. Otherwise this is the first change: no file (with the folders this run
    // makes for it), or a file, of which nothing is copied.
    let (before, made_table) = if ours {
        record.as_ref().map(|r| (r.before.clone(), r.made_table)).unwrap_or_default()
    } else {
        match old.as_deref() {
            None => (Before::Absent { made: missing_folders(&target) }, true),
            Some(text) => (Before::Present, !has_servers_table(client, text)),
        }
    };
    // The only copy FlowShip makes: of a file whose hand-made entry this replace overwrites, so an uninstall
    // can give that entry back. Copies from earlier replaces stay named in the note.
    let mut backup = None;
    let previous: Vec<String> = record.iter().flat_map(|r| r.earlier.iter().cloned().chain(r.replaced.clone())).collect();
    let (replaced, earlier) = if replacing {
        let copy = new_copy(&target, ".flowship-replaced")?;
        let name = copy.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        backup = Some(copy);
        (Some(name), previous)
    } else if ours {
        record.as_ref().map(|r| (r.replaced.clone(), r.earlier.clone())).unwrap_or_default()
    } else {
        (None, previous)
    };
    // The file from before FlowShip's change, while it can be told: the file as it is now when this is the first
    // change, else the last change taken back, when the file is still as FlowShip left it. Not after a replace:
    // the copy gives that file back.
    let original = if replacing {
        None
    } else if !ours {
        old.clone()
    } else {
        record.as_ref().filter(|r| old.as_deref().is_some_and(|o| r.after == Stamp::of(o))).and_then(|r| r.undo.as_ref()).zip(old.as_deref()).and_then(|(u, o)| u.apply(o))
    };
    let note = |wrote: Value, after: Stamp, undo: Option<Undo>| Record { wrote, after, replaced: replaced.clone(), before: before.clone(), undo, made_table, earlier: earlier.clone() };
    // Claude Code's own command first, when it is there.
    if client == Client::ClaudeCode
        && let Some(cli) = &env.claude_cli
    {
        if existing.is_some() {
            run_command(cli, env, &["mcp", "remove", server_name(), "--scope", "user"]);
        }
        if run_command(cli, env, &["mcp", "add", "--transport", "stdio", "--scope", "user", server_name(), "--", command]) {
            let wrote = read_config(&target)?.and_then(|t| entry_of(client, &t).ok().flatten());
            if let Some(wrote) = wrote
                && wrote.get("command").and_then(Value::as_str) == Some(command)
            {
                // The command may have rewritten more than the entry, so the file is not known to be as it was.
                write_record(&target, &note(wrote, Stamp::NONE, None)).map_err(|e| format!("{} was set up, but {e} FlowShip will treat the entry as yours.", client.title()))?;
                return Ok(report(change, Method::Command).with_backup(backup));
            }
        }
        // The command did not do it: the file edit below takes over, from the file as it is now.
    }
    let now = read_config(&target)?;
    let new = if now == old { planned } else { edit(now.as_deref()).map_err(&refuse)? };
    // The note is kept before the file changes, so a file that FlowShip changed is never one it cannot recognise.
    // The file is "as FlowShip left it" (for a later exact way back) only if the entry is all that has changed
    // since the state before: this is the first change, or the file is still as the last one left it.
    let only_the_entry = !ours || record.as_ref().is_some_and(|r| old.as_deref().is_some_and(|o| r.after == Stamp::of(o)));
    let exact = only_the_entry && now == old;
    let after = if exact { Stamp::of(&new) } else { Stamp::NONE };
    let undo = original.filter(|_| exact).map(|o| Undo::between(&o, &new));
    write_record(&target, &note(fresh, after, undo))?;
    write_config(&target, &new, client == Client::ClaudeCode)?;
    Ok(report(change, Method::File).with_backup(backup))
}

/// Whether a config already has a servers table (empty or not).
fn has_servers_table(client: Client, text: &str) -> bool {
    match client {
        Client::Codex => toml_json(text).is_some_and(|v| v.get(TOML_SERVERS).is_some()),
        _ => serde_json::from_str::<Value>(text).is_ok_and(|v| v.get(SERVERS).is_some()),
    }
}

/// Removes the server from this client, but only FlowShip's own entry; a `flow` entry the person made is
/// left as it is. Every other byte of the file stays: while the file is exactly as FlowShip left it, the
/// bytes from before come back; otherwise just the entry goes, in place, with a servers table FlowShip made
/// and left empty. After a replace, the person's entry is put back and its copy deleted. `binary` is the
/// server this run would install: an entry that is exactly what it would write is FlowShip's own.
pub fn uninstall(client: Client, env: &Env, binary: &Path) -> Result<Report, String> {
    if let Some(why) = env.cannot_set_up(client) {
        return Err(format!("{why} Nothing was changed."));
    }
    let path = env.config_path(client);
    let target = through_links(&path);
    let report = |change: Change, method: Method| Report::new(client, path.clone(), change, method);
    let record = read_record(&target);
    let fresh = fresh_entry(client, &binary.to_string_lossy());
    let own = |entry: &Value| owns(client, entry, record.as_ref(), &fresh);
    let Some(old) = read_config(&target)? else {
        // The file went some other way. FlowShip's note goes too; a copy that holds the person's entry stays.
        forget_record(&target);
        let copies = sort_copies(client, &target, None, record.as_ref(), &own);
        if let Some(Before::Absent { made }) = record.as_ref().map(|r| &r.before) {
            remove_made_folders(&target, made);
        }
        return Ok(report(Change::NotThere, Method::File).with_copies(copies));
    };
    let by_hand = |why: String| format!("{why} Nothing was changed. Remove the {} entry from {} yourself.", server_name(), path.display());
    let Some(entry) = entry_of(client, &old).map_err(by_hand)? else {
        forget_record(&target);
        let copies = sort_copies(client, &target, Some(&old), record.as_ref(), &own);
        return Ok(report(Change::NotThere, Method::File).with_copies(copies));
    };
    if !own(&entry) {
        return Ok(report(Change::LeftAlone, Method::File));
    }
    if let Some(record) = record.as_ref().filter(|r| r.replaced.is_some()) {
        return restore(client, &path, &target, &old, record, &own);
    }
    // The file is exactly as FlowShip left it: what was there before comes back, byte for byte.
    if let Some(record) = record.as_ref().filter(|r| r.after == Stamp::of(&old)) {
        if let Before::Absent { made } = &record.before {
            fs::remove_file(&target).map_err(|e| format!("Could not remove {}: {e}.", path.display()))?;
            forget_record(&target);
            let copies = sort_copies(client, &target, None, Some(record), &own);
            remove_made_folders(&target, made);
            let mut gone = report(Change::Removed, Method::File).with_copies(copies);
            gone.deleted = true;
            return Ok(gone);
        }
        if let Some(original) = record.undo.as_ref().and_then(|u| u.apply(&old)).filter(|o| gives_back(client, &old, o)) {
            write_config(&target, &original, client == Client::ClaudeCode)?;
            forget_record(&target);
            let copies = sort_copies(client, &target, Some(&original), Some(record), &own);
            return Ok(report(Change::Removed, Method::File).with_copies(copies));
        }
    }
    // Otherwise only the entry goes, in place, and everything else in the file stays as it is now.
    let mut method = Method::File;
    if client == Client::ClaudeCode
        && let Some(cli) = &env.claude_cli
        && run_command(cli, env, &["mcp", "remove", server_name(), "--scope", "user"])
        && read_config(&target)?.as_deref().and_then(|t| entry_of(client, t).ok().flatten()).is_none()
    {
        method = Method::Command;
    }
    if method == Method::File {
        let new = match client {
            Client::ClaudeCode | Client::ClaudeDesktop => json_uninstall(&old),
            Client::Codex => toml_uninstall(&old),
        }
        .map_err(by_hand)?;
        match new {
            Some(new) if new != old => write_config(&target, &new, client == Client::ClaudeCode)?,
            _ => return Ok(report(Change::NotThere, method)),
        }
    }
    let mut now = read_config(&target)?;
    // The servers table FlowShip made goes too, when nothing else is in it.
    if record.as_ref().is_some_and(|r| r.made_table)
        && let Some(text) = now.as_deref()
        && let Some(new) = drop_empty_table(client, text)
    {
        write_config(&target, &new, client == Client::ClaudeCode)?;
        now = Some(new);
    }
    forget_record(&target);
    // A file the install made, with nothing in it now but what FlowShip put there, goes with the entry.
    let made = match record.as_ref().map(|r| &r.before) {
        Some(Before::Absent { made }) => Some(made),
        _ => None,
    };
    let mut deleted = false;
    if made.is_some() && now.as_deref().is_none_or(|text| holds_nothing(client, text)) {
        if now.is_some() {
            fs::remove_file(&target).map_err(|e| format!("Removed the {} entry, but could not remove {}: {e}.", server_name(), path.display()))?;
            now = None;
        }
        deleted = true;
    }
    let copies = sort_copies(client, &target, now.as_deref(), record.as_ref(), &own);
    if deleted && let Some(made) = made {
        remove_made_folders(&target, made);
    }
    let mut gone = report(Change::Removed, method).with_copies(copies);
    gone.deleted = deleted;
    Ok(gone)
}

/// Whether `original` is `now` without FlowShip's entry and nothing else changed: it has no `flow` entry, and
/// every other setting is the same (an empty servers table aside).
fn gives_back(client: Client, now: &str, original: &str) -> bool {
    if entry_of(client, original).ok() != Some(None) {
        return false;
    }
    let strip = |v: Value| if client == Client::Codex { without_flow_toml(v) } else { without_flow(v) };
    match (config_data(client, now), config_data(client, original)) {
        (Some(a), Some(b)) => strip(a) == strip(b),
        _ => false,
    }
}

/// The JSON file without its servers table, when that table is there and empty; `None` otherwise. (A Codex
/// file loses an empty servers table that has no header of its own with the entry, in `toml_uninstall`.)
fn drop_empty_table(client: Client, text: &str) -> Option<String> {
    if client == Client::Codex {
        return None;
    }
    let before: Value = serde_json::from_str(text).ok()?;
    if !before.get(SERVERS)?.as_object()?.is_empty() {
        return None;
    }
    let new = remove_member(text, &[SERVERS]).ok()??;
    let mut expected = before;
    expected.as_object_mut()?.remove(SERVERS);
    (serde_json::from_str::<Value>(&new).ok()? == expected).then_some(new)
}

/// Whether a config holds nothing at all: no settings, no servers but an empty table, and for TOML not even a comment.
fn holds_nothing(client: Client, text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    match client {
        Client::Codex => false,
        _ => serde_json::from_str::<Value>(text).is_ok_and(|v| without_flow(v) == json!({})),
    }
}

/// Puts the person's own entry back where FlowShip's was, into the file as it is now (the copy's bytes when
/// nothing else has changed since), then deletes the copy, which has done its job, and the note.
fn restore(client: Client, path: &Path, target: &Path, old: &str, record: &Record, own: &dyn Fn(&Value) -> bool) -> Result<Report, String> {
    let copy =
        named_copy(target, record.replaced.as_deref().unwrap_or_default()).ok_or("The note FlowShip keeps names a copy it cannot use, so your own entry was not put back. Nothing was changed.")?;
    let copy_text = read_config(&copy)
        .ok()
        .flatten()
        .ok_or_else(|| format!("Your own {} entry is kept in {}, but that copy cannot be read, so it was not put back. Nothing was changed.", server_name(), copy.display()))?;
    let new = if record.after == Stamp::of(old) {
        copy_text.clone()
    } else {
        match client {
            Client::Codex => toml_restore(old, &copy_text),
            _ => json_restore(old, &copy_text),
        }
        .map_err(|why| format!("{why} Nothing was changed. Your own entry is in {}; put it back yourself.", copy.display()))?
    };
    if new != old {
        write_config(target, &new, client == Client::ClaudeCode)?;
    }
    forget_record(target);
    let copies = sort_copies(client, target, Some(&new), Some(record), own);
    Ok(Report::new(client, path.to_path_buf(), Change::Restored, Method::File).with_copies(copies))
}

/// The copies beside the file, after an uninstall. A copy the note names was kept for a hand-made entry: it is
/// deleted once the file holds that entry again, and kept (and named) while the file does not. A copy the note
/// does not name (an older build's `.flowship-backup`, or a copy whose note is gone) is never deleted: it is
/// named as kept when it holds a hand-made entry the file does not have, else as left as it is.
fn sort_copies(client: Client, target: &Path, now: Option<&str>, record: Option<&Record>, own: &dyn Fn(&Value) -> bool) -> Copies {
    // Oldest first: the copies of earlier replaces, then the last one.
    let named: Vec<PathBuf> = record.iter().flat_map(|r| r.earlier.iter().chain(&r.replaced)).filter_map(|name| named_copy(target, name)).collect();
    let mut all = named.clone();
    all.extend(copies_beside(target).into_iter().filter(|p| !named.contains(p)));
    let in_file = now.and_then(|text| entry_of(client, text).ok().flatten());
    let mut copies = Copies::default();
    let mut seen = Vec::new();
    for copy in all {
        if seen.contains(&copy) || !copy.symlink_metadata().is_ok_and(|m| m.is_file()) {
            continue;
        }
        seen.push(copy.clone());
        let entry = read_config(&copy).ok().flatten().map(|text| entry_of(client, &text).ok().flatten());
        // `None`: the copy cannot be read for its entry, so nothing says it holds nothing.
        let yours = entry.as_ref().map(|e| e.as_ref().is_some_and(|e| !own(e) && in_file.as_ref().is_none_or(|f| !same_entry(client, f, e))));
        match (named.contains(&copy), yours) {
            (true, Some(false)) => {
                let _ = fs::remove_file(&copy);
            }
            (true, _) | (false, Some(true)) => copies.kept.push(copy),
            (false, _) => copies.older.push(copy),
        }
    }
    copies
}

/// Copies of FlowShip's beside the file, by their names: `<name>.flowship-replaced` and `<name>.flowship-backup`,
/// with or without a number.
fn copies_beside(target: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else { return Vec::new() };
    let name = name.to_string_lossy();
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| {
                    [".flowship-replaced", ".flowship-backup"]
                        .iter()
                        .any(|kind| n.strip_prefix(name.as_ref()).and_then(|rest| rest.strip_prefix(kind)).is_some_and(|rest| rest.is_empty() || rest.starts_with('-')))
                })
                .map(|n| dir.join(n))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found
}

/// A config's settings as JSON, whatever the format. An empty file has none.
fn config_data(client: Client, text: &str) -> Option<Value> {
    if text.trim().is_empty() {
        return Some(json!({}));
    }
    match client {
        Client::Codex => toml_json(text),
        _ => serde_json::from_str(text).ok(),
    }
}

/// Reads a client's file and says whether it has the entry, and whose it is. `binary` is the server this
/// run would install (an entry that is exactly what it would write is FlowShip's own).
pub fn status(client: Client, env: &Env, binary: &Path) -> Result<Installed, String> {
    let path = env.config_path(client);
    if env.cannot_set_up(client).is_some() {
        // Nothing is read in a place that is not known to be the client's.
        return Ok(Installed { client, path, configured: false, command: None, own: false });
    }
    let target = through_links(&path);
    let text = read_config(&target)?;
    let entry = text.as_deref().and_then(|t| entry_of(client, t).ok().flatten());
    let command = entry.as_ref().and_then(|e| e.get("command")).and_then(Value::as_str).map(str::to_string);
    let own = entry.as_ref().is_some_and(|e| owns(client, e, read_record(&target).as_ref(), &fresh_entry(client, &binary.to_string_lossy())));
    Ok(Installed { client, path, configured: entry.is_some(), command, own })
}

/// The lines to add by hand when the installer will not edit a file.
fn manual_lines(client: Client, command: &str) -> String {
    match client {
        Client::Codex => toml_section(command),
        Client::ClaudeCode => format!("\"{SERVERS}\": {{ \"{}\": {} }}", server_name(), claude_code_entry(command)),
        Client::ClaudeDesktop => format!("\"{SERVERS}\": {{ \"{}\": {} }}", server_name(), claude_desktop_entry(command)),
    }
}

/// Runs a client's own command with the home folder this run uses, from that folder (never from wherever
/// the caller happens to be), and waits up to 20 seconds. No console window on Windows (`process`). On
/// Windows `claude` is often npm's `claude.cmd`: it is started by its full path (the search found it), and
/// only with arguments that reach it unchanged (`batch_safe`); otherwise it is not run and the file edit
/// takes over. A Windows program reads the home folder from USERPROFILE, so that is set too.
fn run_command(cli: &Path, env: &Env, args: &[&str]) -> bool {
    if is_batch(cli) && !args.iter().all(|a| batch_safe(a)) {
        log_info!("{} was not run: an argument cannot be passed to a batch file unchanged; the file is edited instead", cli.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
        return false;
    }
    let mut cmd = crate::process::command(cli);
    cmd.args(args).env("HOME", &env.home).current_dir(&env.home).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if env.windows {
        cmd.env("USERPROFILE", &env.home);
    }
    match &env.claude_config_dir {
        Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    let Ok(mut child) = cmd.spawn() else { return false };
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// Follows a symlinked config to the file it points at, so a write goes there and the link stays.
fn through_links(path: &Path) -> PathBuf {
    if !path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        return path.to_path_buf();
    }
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    // A link to a file that is not there yet: resolve one hop by hand.
    match fs::read_link(path) {
        Ok(link) if link.is_absolute() => link,
        Ok(link) => path.parent().map_or(link.clone(), |dir| dir.join(link)),
        Err(_) => path.to_path_buf(),
    }
}

/* ------------------------------------------------------------------ files */

fn read_config(path: &Path) -> Result<Option<String>, String> {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| format!("{} is not UTF-8 text, so it was left alone.", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Could not read {}: {e}.", path.display())),
    }
}

/// The file's path with a suffix added to its name.
fn suffixed(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// Copies the file as it is now next to itself, under the first name no earlier copy has: `<name><suffix>`,
/// then `<name><suffix>-2`, and so on. No copy is ever overwritten. The copy keeps the file's permissions.
fn new_copy(path: &Path, suffix: &str) -> Result<PathBuf, String> {
    for n in 1..100 {
        let copy = if n == 1 { suffixed(path, suffix) } else { suffixed(path, &format!("{suffix}-{n}")) };
        if copy.symlink_metadata().is_err() {
            fs::copy(path, &copy).map_err(|e| format!("Could not keep a copy of {}: {e}.", path.display()))?;
            return Ok(copy);
        }
    }
    Err(format!("There are too many copies of {} already. Remove the old {suffix} files beside it and try again.", path.display()))
}

/// Writes through a temporary file in the same folder, so a crash cannot leave half a config. The
/// temporary file is created with the file's final permissions (the existing file's, else private for
/// `~/.claude.json`), so it is never readable by others, not even for a moment.
fn write_config(path: &Path, text: &str, private: bool) -> Result<(), String> {
    let dir = path.parent().ok_or("The config file has no folder.")?;
    fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}.", dir.display()))?;
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".flowship-{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let failed = |e: io::Error| format!("Could not write {}: {e}.", path.display());
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mode = match fs::metadata(path) {
            Ok(meta) => meta.permissions().mode() & 0o777,
            Err(_) if private => 0o600,
            Err(_) => 0o644,
        };
        options.mode(mode);
    }
    // Elsewhere the new file takes the folder's permissions.
    #[cfg(not(unix))]
    let _ = private;
    let _ = fs::remove_file(&temp);
    {
        use std::io::Write as _;
        let mut file = options.open(&temp).map_err(failed)?;
        file.write_all(text.as_bytes()).and_then(|()| file.sync_all()).map_err(failed).inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })?;
    }
    fs::rename(&temp, path).map_err(|e| {
        let _ = fs::remove_file(&temp);
        failed(e)
    })
}

/* ------------------------------------------------------------------- JSON */

fn claude_code_entry(command: &str) -> Value {
    json!({ "type": "stdio", "command": command, "args": [], "env": {} })
}

fn claude_desktop_entry(command: &str) -> Value {
    json!({ "command": command })
}

const SERVERS: &str = "mcpServers";

fn json_install(old: Option<&str>, entry: &Value) -> Result<String, String> {
    let name = server_name();
    let text = match old {
        Some(t) if !t.trim().is_empty() => t,
        _ => return Ok(format!("{{\n  \"{SERVERS}\": {{\n    \"{name}\": {}\n  }}\n}}\n", indent_after_first(&pretty(entry), "    "))),
    };
    check_object(text)?;
    if json_entry(text).as_ref() == Some(entry) {
        return Ok(text.to_string());
    }
    let new = set_member(text, &[SERVERS, name], entry)?;
    verify_json(text, &new, Some(entry))?;
    Ok(new)
}

fn json_uninstall(text: &str) -> Result<Option<String>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    check_object(text)?;
    if json_entry(text).is_none() {
        return Ok(None);
    }
    let new = remove_member(text, &[SERVERS, server_name()])?;
    if let Some(new) = &new {
        verify_json(text, new, None)?;
    }
    Ok(new)
}

/// The edited file must still parse, hold our entry (or not, for a removal), and be the old file in every
/// other key. Anything else is a bug in the edit, and nothing is written.
fn verify_json(old: &str, new: &str, entry: Option<&Value>) -> Result<(), String> {
    let (Ok(before), Ok(after)) = (serde_json::from_str::<Value>(old), serde_json::from_str::<Value>(new)) else {
        return Err("The edit would not leave valid JSON.".into());
    };
    let flow = after.get(SERVERS).and_then(|s| s.get(server_name()));
    if flow != entry {
        return Err("The edit did not leave the entry as intended.".into());
    }
    if without_flow(before) != without_flow(after) {
        return Err("The edit would change something other than the entry.".into());
    }
    Ok(())
}

/// A config as JSON without our entry, and without the servers key if that leaves it empty.
fn without_flow(mut v: Value) -> Value {
    let servers_empty = v.get_mut(SERVERS).and_then(Value::as_object_mut).map(|m| {
        m.remove(server_name());
        m.is_empty()
    });
    if servers_empty == Some(true)
        && let Some(map) = v.as_object_mut()
    {
        map.remove(SERVERS);
    }
    v
}

fn json_entry(text: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(text).ok()?;
    v.get(SERVERS)?.get(server_name()).cloned()
}

/// Puts the entry from the copy back into the file as it is now, as the copy's own text, where our entry
/// is. Everything else in the file stays as it is.
fn json_restore(now: &str, copy: &str) -> Result<String, String> {
    check_object(now)?;
    check_object(copy)?;
    let path = [SERVERS, server_name()];
    let (from, to) = member_span(now, root_open(now), &path)?.ok_or("The file has no flow entry to put the old one in place of.")?;
    let (copy_from, copy_to) = member_span(copy, root_open(copy), &path)?.ok_or("The copy has no flow entry.")?;
    let new = format!("{}{}{}", &now[..from], &copy[copy_from..copy_to], &now[to..]);
    let (before, after, original) = (serde_json::from_str::<Value>(now), serde_json::from_str::<Value>(&new), json_entry(copy));
    let (Ok(before), Ok(after)) = (before, after) else { return Err("The edit would not leave valid JSON.".into()) };
    if after.get(SERVERS).and_then(|s| s.get(server_name())) != original.as_ref() {
        return Err("The edit did not leave the old entry as it was.".into());
    }
    if without_flow(before) != without_flow(after) {
        return Err("The edit would change something other than the entry.".into());
    }
    Ok(new)
}

fn check_object(text: &str) -> Result<(), String> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(_)) => Ok(()),
        Ok(_) => Err("The config file is JSON, but not an object, so it was left alone.".into()),
        Err(e) => Err(format!("The config file is not valid JSON ({e}), so it was left alone. Fix it, or move it away, and run this again.")),
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| "null".into())
}

/// Indents every line after the first, so a pretty value sits inside its parent.
fn indent_after_first(text: &str, indent: &str) -> String {
    text.lines().enumerate().map(|(i, l)| if i == 0 { l.to_string() } else { format!("{indent}{l}") }).collect::<Vec<_>>().join("\n")
}

/// One member of a JSON object, by byte offsets in the text.
struct Member {
    key: String,
    key_start: usize,
    val_start: usize,
    val_end: usize,
}

struct Object {
    open: usize,
    close: usize,
    members: Vec<Member>,
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// The end (exclusive) of the string that starts at `i` (a quote).
fn string_end(b: &[u8], i: usize) -> Result<usize, String> {
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b'"' => return Ok(j + 1),
            _ => j += 1,
        }
    }
    Err("The config file ends inside a string.".into())
}

/// The end (exclusive) of the JSON value that starts at `i`.
fn value_end(b: &[u8], i: usize) -> Result<usize, String> {
    match b.get(i) {
        Some(b'"') => string_end(b, i),
        Some(b'{' | b'[') => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => {
                        j = string_end(b, j)?;
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            Err("The config file ends inside a value.".into())
        }
        Some(_) => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            Ok(j)
        }
        None => Err("The config file ends too early.".into()),
    }
}

/// Reads the object whose `{` is at `open`. The text was already checked to be valid JSON.
fn scan_object(text: &str, open: usize) -> Result<Object, String> {
    let b = text.as_bytes();
    let mut members = Vec::new();
    let mut i = skip_ws(b, open + 1);
    loop {
        match b.get(i) {
            Some(b'}') => return Ok(Object { open, close: i, members }),
            Some(b'"') => {
                let key_end = string_end(b, i)?;
                let key: String = serde_json::from_str(&text[i..key_end]).map_err(|e| e.to_string())?;
                let colon = skip_ws(b, key_end);
                let val_start = skip_ws(b, colon + 1);
                let val_end = value_end(b, val_start)?;
                members.push(Member { key, key_start: i, val_start, val_end });
                i = skip_ws(b, val_end);
                if b.get(i) == Some(&b',') {
                    i = skip_ws(b, i + 1);
                }
            }
            _ => return Err("The config file has a shape this command does not understand.".into()),
        }
    }
}

fn line_indent(text: &str, pos: usize) -> String {
    let start = text[..pos].rfind('\n').map_or(0, |n| n + 1);
    text[start..].chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

fn root_open(text: &str) -> usize {
    skip_ws(text.as_bytes(), 0)
}

/// Sets the member at `path`, creating objects on the way. Nothing else changes.
fn set_member(text: &str, path: &[&str], value: &Value) -> Result<String, String> {
    set_in(text, root_open(text), path, value)
}

fn set_in(text: &str, open: usize, path: &[&str], value: &Value) -> Result<String, String> {
    let object = scan_object(text, open)?;
    let (key, rest) = path.split_first().ok_or("An empty path.")?;
    let found = object.members.iter().find(|m| m.key == *key);
    let multiline = text[object.open..object.close].contains('\n');
    let base = line_indent(text, object.open);
    let child_indent = match object.members.first() {
        Some(first) if multiline => line_indent(text, first.key_start),
        _ => format!("{base}  "),
    };
    if let Some(member) = found {
        if rest.is_empty() {
            let rendered = if multiline { indent_after_first(&pretty(value), &line_indent(text, member.key_start)) } else { value.to_string() };
            return Ok(format!("{}{}{}", &text[..member.val_start], rendered, &text[member.val_end..]));
        }
        if text.as_bytes()[member.val_start] == b'{' {
            return set_in(text, member.val_start, rest, value);
        }
        // Something other than an object is in the way: replace it with the path.
        let nested = nest(rest, value);
        let rendered = if multiline { indent_after_first(&pretty(&nested), &line_indent(text, member.key_start)) } else { nested.to_string() };
        return Ok(format!("{}{}{}", &text[..member.val_start], rendered, &text[member.val_end..]));
    }
    let nested = nest(rest, value);
    let key_json = Value::String((*key).to_string()).to_string();
    if !multiline {
        let sep = if object.members.is_empty() { "" } else { ", " };
        let insert_at = object.members.last().map_or(object.open + 1, |m| m.val_end);
        let tail = if object.members.is_empty() { &text[object.close..] } else { &text[insert_at..] };
        return Ok(format!("{}{}{}: {}{}", &text[..insert_at], sep, key_json, nested, tail));
    }
    let rendered = indent_after_first(&pretty(&nested), &child_indent);
    match object.members.last() {
        Some(last) => Ok(format!("{},\n{}{}: {}{}", &text[..last.val_end], child_indent, key_json, rendered, &text[last.val_end..])),
        None => Ok(format!("{}\n{}{}: {}\n{}{}", &text[..object.open + 1], child_indent, key_json, rendered, base, &text[object.close..])),
    }
}

/// `{a: {b: value}}` for the path [a, b]; just `value` for an empty path.
fn nest(path: &[&str], value: &Value) -> Value {
    path.iter().rev().fold(value.clone(), |inner, key| json!({ *key: inner }))
}

/// The byte range of the value of the member at `path`, `None` when it is not there.
fn member_span(text: &str, open: usize, path: &[&str]) -> Result<Option<(usize, usize)>, String> {
    let object = scan_object(text, open)?;
    let (key, rest) = path.split_first().ok_or("An empty path.")?;
    let Some(member) = object.members.iter().find(|m| m.key == *key) else { return Ok(None) };
    if rest.is_empty() {
        return Ok(Some((member.val_start, member.val_end)));
    }
    if text.as_bytes()[member.val_start] == b'{' { member_span(text, member.val_start, rest) } else { Ok(None) }
}

/// Removes the member at `path`. `None` when it was not there.
fn remove_member(text: &str, path: &[&str]) -> Result<Option<String>, String> {
    remove_in(text, root_open(text), path)
}

fn remove_in(text: &str, open: usize, path: &[&str]) -> Result<Option<String>, String> {
    let object = scan_object(text, open)?;
    let (key, rest) = path.split_first().ok_or("An empty path.")?;
    let Some(at) = object.members.iter().position(|m| m.key == *key) else {
        return Ok(None);
    };
    let member = &object.members[at];
    if !rest.is_empty() {
        return if text.as_bytes()[member.val_start] == b'{' { remove_in(text, member.val_start, rest) } else { Ok(None) };
    }
    let (from, to) = if object.members.len() == 1 {
        // The only member: leave an empty object, keeping its braces where they were.
        (object.open + 1, object.close)
    } else if let Some(next) = object.members.get(at + 1) {
        (member.key_start, next.key_start)
    } else {
        let prev = &object.members[at - 1];
        // Drop the comma after the previous member along with this one.
        (prev.val_end, member.val_end)
    };
    Ok(Some(format!("{}{}", &text[..from], &text[to..])))
}

/* ------------------------------------------------------------------- TOML */

use toml_edit::{DocumentMut, Item, Table, Value as TomlValue};

const TOML_SERVERS: &str = "mcp_servers";
/// How long Codex waits for the server to start, and for one tool call, in seconds.
const STARTUP_TIMEOUT: i64 = 20;
const TOOL_TIMEOUT: i64 = 180;
/// The three keys FlowShip writes in its `[mcp_servers.flow]` table.
const TOML_KEYS: [&str; 3] = ["command", "startup_timeout_sec", "tool_timeout_sec"];

fn toml_section(command: &str) -> String {
    let mut table = Table::new();
    table.insert("command", toml_edit::value(command));
    table.insert("startup_timeout_sec", toml_edit::value(STARTUP_TIMEOUT));
    table.insert("tool_timeout_sec", toml_edit::value(TOOL_TIMEOUT));
    let mut parent = Table::new();
    parent.set_implicit(true);
    let mut servers = Table::new();
    servers.set_implicit(true);
    servers.insert(server_name(), Item::Table(table));
    parent.insert(TOML_SERVERS, Item::Table(servers));
    let mut doc = DocumentMut::new();
    *doc.as_table_mut() = parent;
    doc.to_string()
}

fn toml_parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| format!("The Codex config is not valid TOML ({}), so it was left alone.", e.message()))
}

fn toml_value_json(v: &TomlValue) -> Value {
    match v {
        TomlValue::String(s) => json!(s.value()),
        TomlValue::Integer(i) => json!(i.value()),
        TomlValue::Float(f) => json!(f.value()),
        TomlValue::Boolean(b) => json!(b.value()),
        TomlValue::Datetime(d) => json!(d.value().to_string()),
        TomlValue::Array(a) => Value::Array(a.iter().map(toml_value_json).collect()),
        TomlValue::InlineTable(t) => Value::Object(t.iter().map(|(k, v)| (k.to_string(), toml_value_json(v))).collect()),
    }
}

/// A TOML item as JSON, so two files can be compared for meaning whatever their layout.
fn toml_item_json(item: &Item) -> Value {
    match item {
        Item::None => Value::Null,
        Item::Value(v) => toml_value_json(v),
        Item::Table(t) => Value::Object(t.iter().map(|(k, v)| (k.to_string(), toml_item_json(v))).collect()),
        Item::ArrayOfTables(a) => Value::Array(a.iter().map(|t| Value::Object(t.iter().map(|(k, v)| (k.to_string(), toml_item_json(v))).collect())).collect()),
    }
}

fn toml_json(text: &str) -> Option<Value> {
    text.parse::<DocumentMut>().ok().map(|d| toml_item_json(d.as_item()))
}

/// Our entry removed from a Codex config as JSON; an empty servers table goes too.
fn without_flow_toml(mut v: Value) -> Value {
    let empty = v.get_mut(TOML_SERVERS).and_then(Value::as_object_mut).map(|m| {
        m.remove(server_name());
        m.is_empty()
    });
    if empty == Some(true)
        && let Some(map) = v.as_object_mut()
    {
        map.remove(TOML_SERVERS);
    }
    v
}

/// Whether the config's flow entry is exactly what FlowShip writes for this server.
fn is_wanted(config: &Value, command: &str) -> bool {
    config.get(TOML_SERVERS).and_then(|s| s.get(server_name())) == Some(&fresh_entry(Client::Codex, command))
}

/// Sets a value, keeping the key's own spacing and any comment on its line.
fn put(table: &mut dyn toml_edit::TableLike, key: &str, new: TomlValue) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(existing) => {
            let decor = existing.decor().clone();
            *existing = new;
            *existing.decor_mut() = decor;
        }
        None => {
            table.insert(key, Item::Value(new));
        }
    }
}

/// Makes the `flow` entry exactly FlowShip's: the three keys, in place when the entry is there (the key's
/// spacing and comments stay), and nothing else in the entry. A caller changes an entry only when it is
/// FlowShip's own or the person asked for a replace, so there is nothing of theirs to keep in it.
fn toml_install(old: Option<&str>, command: &str) -> Result<String, String> {
    let text = old.unwrap_or("");
    let mut doc = toml_parse(text)?;
    let before = toml_item_json(doc.as_item());
    if is_wanted(&before, command) {
        return Ok(text.to_string());
    }
    let root = doc.as_table_mut();
    if !root.contains_key(TOML_SERVERS) {
        let mut servers = Table::new();
        servers.set_implicit(true);
        root.insert(TOML_SERVERS, Item::Table(servers));
    }
    let inline_parent = root.get(TOML_SERVERS).is_some_and(Item::is_inline_table);
    let servers = root.get_mut(TOML_SERVERS).and_then(Item::as_table_like_mut).ok_or("mcp_servers in the Codex config is not a table.")?;
    let wanted = |flow: &mut dyn toml_edit::TableLike| {
        put(flow, "command", TomlValue::from(command));
        put(flow, "startup_timeout_sec", TomlValue::from(STARTUP_TIMEOUT));
        put(flow, "tool_timeout_sec", TomlValue::from(TOOL_TIMEOUT));
        let extra: Vec<String> = flow.iter().map(|(k, _)| k.to_string()).filter(|k| !TOML_KEYS.contains(&k.as_str())).collect();
        for key in extra {
            flow.remove(&key);
        }
    };
    match servers.get_mut(server_name()) {
        Some(item) if item.is_table_like() => {
            if let Some(flow) = item.as_table_like_mut() {
                wanted(flow);
            }
        }
        // Something that is not a table where the entry belongs (a replace): it goes, and the entry takes its place.
        Some(item) => {
            let mut flow = Table::new();
            wanted(&mut flow);
            *item = if inline_parent { Item::Value(TomlValue::InlineTable(flow.into_inline_table())) } else { Item::Table(flow) };
        }
        None if inline_parent => {
            let mut flow = toml_edit::InlineTable::new();
            wanted(&mut flow);
            // The space the person left before the closing brace goes after the new entry, not before the comma.
            let tail = servers.iter().last().and_then(|(_, v)| v.as_value()).and_then(|v| v.decor().suffix().cloned());
            if let Some(last) = servers.iter_mut().last().and_then(|(_, v)| v.as_value_mut()) {
                last.decor_mut().set_suffix("");
            }
            let mut value = TomlValue::InlineTable(flow);
            if let Some(tail) = tail {
                value.decor_mut().set_suffix(tail);
            }
            servers.insert(server_name(), Item::Value(value));
        }
        None => {
            let mut flow = Table::new();
            wanted(&mut flow);
            servers.insert(server_name(), Item::Table(flow));
        }
    }
    let mut new = doc.to_string();
    if old.is_some_and(|o| !o.is_empty() && !o.ends_with('\n')) && !new.ends_with('\n') {
        new.push('\n');
    }
    // The result must parse, hold the entry, and be the old file in everything else.
    let reread = toml_parse(&new).map_err(|_| "The edit would not leave valid TOML.".to_string())?;
    let after = toml_item_json(reread.as_item());
    if !is_wanted(&after, command) {
        return Err("The edit did not leave the entry as intended.".into());
    }
    if without_flow_toml(before) != without_flow_toml(after) {
        return Err("The edit would change something other than the entry.".into());
    }
    Ok(new)
}

/// Puts the entry from the copy back into the file as it is now, where our entry is. Everything else stays.
fn toml_restore(now: &str, copy: &str) -> Result<String, String> {
    let mut doc = toml_parse(now)?;
    let original = toml_parse(copy)?;
    let item = original.as_table().get(TOML_SERVERS).and_then(Item::as_table_like).and_then(|t| t.get(server_name())).cloned().ok_or("The copy has no flow entry.")?;
    let before = toml_item_json(doc.as_item());
    let inline_parent = doc.as_table().get(TOML_SERVERS).is_some_and(Item::is_inline_table);
    let servers = doc.as_table_mut().get_mut(TOML_SERVERS).and_then(Item::as_table_like_mut).ok_or("mcp_servers in the Codex config is not a table.")?;
    let slot = servers.get_mut(server_name()).ok_or("The file has no flow entry to put the old one in place of.")?;
    *slot = if inline_parent { item.clone().into_value().map(Item::Value).map_err(|_| "The old entry cannot go into an inline table.")? } else { item.clone() };
    let new = doc.to_string();
    let reread = toml_parse(&new).map_err(|_| "The edit would not leave valid TOML.".to_string())?;
    let after = toml_item_json(reread.as_item());
    if after.get(TOML_SERVERS).and_then(|s| s.get(server_name())) != Some(&toml_item_json(&item)) {
        return Err("The edit did not leave the old entry as it was.".into());
    }
    if without_flow_toml(before) != without_flow_toml(after) {
        return Err("The edit would change something other than the entry.".into());
    }
    Ok(new)
}

fn toml_uninstall(text: &str) -> Result<Option<String>, String> {
    let mut doc = toml_parse(text)?;
    let before = toml_item_json(doc.as_item());
    if before.get(TOML_SERVERS).and_then(|s| s.get(server_name())).is_none() {
        return Ok(None);
    }
    let root = doc.as_table_mut();
    let emptied = {
        let servers = root.get_mut(TOML_SERVERS).and_then(Item::as_table_like_mut).ok_or("mcp_servers in the Codex config is not a table.")?;
        // In an inline table, the space the person left before the closing brace follows the last entry.
        let was_last = servers.iter().last().is_some_and(|(k, _)| k == server_name());
        let tail = servers.get(server_name()).and_then(Item::as_value).and_then(|v| v.decor().suffix().cloned());
        servers.remove(server_name());
        if was_last
            && let Some(tail) = tail
            && let Some(last) = servers.iter_mut().last().and_then(|(_, v)| v.as_value_mut())
        {
            last.decor_mut().set_suffix(tail);
        }
        servers.is_empty()
    };
    // A servers table that only held ours, and has no header of its own, goes too.
    if emptied && root.get(TOML_SERVERS).and_then(Item::as_table).is_some_and(Table::is_implicit) {
        root.remove(TOML_SERVERS);
    }
    let new = doc.to_string();
    let reread = toml_parse(&new).map_err(|_| "The edit would not leave valid TOML.".to_string())?;
    let after = toml_item_json(reread.as_item());
    if after.get(TOML_SERVERS).and_then(|s| s.get(server_name())).is_some() || without_flow_toml(before) != without_flow_toml(after) {
        return Err("The edit would change something other than the entry.".into());
    }
    Ok(Some(new))
}

#[cfg(test)]
fn toml_command(text: &str) -> Option<String> {
    toml_json(text)?.get(TOML_SERVERS)?.get(server_name())?.get("command")?.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_set_keeps_the_rest_of_the_file_as_it_was() {
        let old = "{\n  \"zeta\": 1,\n  \"mcpServers\": {\n    \"other\": { \"command\": \"x\" }\n  },\n  \"alpha\": [1, 2]\n}\n";
        let new = set_member(old, &["mcpServers", "flow"], &json!({ "command": "/a b/flowship-mcp" })).unwrap();
        let v: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(v["mcpServers"]["flow"]["command"], "/a b/flowship-mcp");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert!(new.find("zeta").unwrap() < new.find("mcpServers").unwrap() && new.find("mcpServers").unwrap() < new.find("alpha").unwrap(), "key order kept: {new}");
        let back = remove_member(&new, &["mcpServers", "flow"]).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&back).unwrap(), serde_json::from_str::<Value>(old).unwrap());
    }

    #[test]
    fn json_edits_handle_compact_and_empty_objects() {
        let new = set_member("{}", &["mcpServers", "flow"], &json!({ "command": "c" })).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&new).unwrap(), json!({ "mcpServers": { "flow": { "command": "c" } } }));
        let new = set_member("{\"a\":1,\"mcpServers\":{}}", &["mcpServers", "flow"], &json!({ "command": "c" })).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&new).unwrap(), json!({ "a": 1, "mcpServers": { "flow": { "command": "c" } } }));
        let gone = remove_member(&new, &["mcpServers", "flow"]).unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&gone).unwrap(), json!({ "a": 1, "mcpServers": {} }));
        // A value that is not an object where the servers belong is replaced, not corrupted.
        let new = set_member("{\"mcpServers\": null}", &["mcpServers", "flow"], &json!({ "command": "c" })).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&new).unwrap()["mcpServers"]["flow"]["command"], "c");
    }

    #[test]
    fn json_strings_with_braces_and_escapes_do_not_confuse_the_scanner() {
        let old = r#"{"note": "a } and \" and {", "mcpServers": {"flow": {"command": "old"}, "z": {"args": ["}"]}}}"#;
        let new = set_member(old, &["mcpServers", "flow"], &json!({ "command": "new" })).unwrap();
        let v: Value = serde_json::from_str(&new).unwrap();
        assert_eq!(v["mcpServers"]["flow"]["command"], "new");
        assert_eq!(v["mcpServers"]["z"]["args"][0], "}");
        assert_eq!(v["note"], "a } and \" and {");
        let gone = remove_member(&new, &["mcpServers", "z"]).unwrap().unwrap();
        assert!(serde_json::from_str::<Value>(&gone).unwrap()["mcpServers"].get("z").is_none());
    }

    fn same(a: &str, b: &str) -> bool {
        toml_json(a) == toml_json(b)
    }

    #[test]
    fn toml_table_is_added_replaced_and_removed_with_comments_kept() {
        let old = "# my config\nmodel = \"x\"\n\n[mcp_servers.other]\ncommand = \"o\" # keep me\n";
        let added = toml_install(Some(old), "/p/flowship-mcp").unwrap();
        assert!(added.starts_with(old), "{added}");
        assert_eq!(toml_command(&added).as_deref(), Some("/p/flowship-mcp"));
        let moved = toml_install(Some(&added), "/q/flowship-mcp").unwrap();
        assert_eq!(toml_command(&moved).as_deref(), Some("/q/flowship-mcp"));
        assert_eq!(moved.matches("flow]").count(), 1);
        assert!(moved.contains("command = \"o\" # keep me"));
        let gone = toml_uninstall(&moved).unwrap().unwrap();
        assert!(same(&gone, old) && gone.contains("# keep me") && gone.contains("# my config"), "{gone}");
    }

    #[test]
    fn toml_a_comment_above_the_next_table_survives_an_update_and_a_removal() {
        let old = "[mcp_servers.flow]\ncommand = \"/old\"\n\n# needs GITHUB_TOKEN\n[mcp_servers.github]\ncommand = \"gh\"\n";
        let new = toml_install(Some(old), "/new").unwrap();
        assert!(new.contains("# needs GITHUB_TOKEN\n[mcp_servers.github]\ncommand = \"gh\""), "{new}");
        let gone = toml_uninstall(&new).unwrap().unwrap();
        assert!(gone.contains("# needs GITHUB_TOKEN\n[mcp_servers.github]"), "{gone}");
        assert!(!gone.contains("flow"));
    }

    #[test]
    fn toml_an_inline_servers_table_stays_valid() {
        let old = "mcp_servers = { github = { command = \"gh\", args = [\"x\"] } }\nmodel = \"m\"\n";
        let new = toml_install(Some(old), "/p/flowship-mcp").unwrap();
        assert!(toml_json(&new).is_some(), "the file still parses: {new}");
        assert_eq!(toml_command(&new).as_deref(), Some("/p/flowship-mcp"));
        assert!(new.contains("github") && new.contains("model = \"m\""), "{new}");
        let gone = toml_uninstall(&new).unwrap().unwrap();
        assert!(same(&gone, old), "{gone}");
    }

    #[test]
    fn toml_root_dotted_keys_are_found_and_edited_in_place() {
        let old = "mcp_servers.github.command = \"gh\"\nmcp_servers.flow.command = \"/old\"\nmcp_servers.flow.env = { A = \"1\" }\n";
        let new = toml_install(Some(old), "/new").unwrap();
        assert_eq!(toml_command(&new).as_deref(), Some("/new"));
        // The entry is made exactly FlowShip's: a caller does this only to an entry of FlowShip's own, or on a replace.
        let json = toml_json(&new).unwrap();
        assert_eq!(json["mcp_servers"]["flow"], json!({ "command": "/new", "startup_timeout_sec": 20, "tool_timeout_sec": 180 }));
        assert_eq!(json["mcp_servers"]["github"]["command"], "gh");
        let gone = toml_uninstall(&new).unwrap().unwrap();
        assert!(toml_json(&gone).unwrap()["mcp_servers"].get("flow").is_none());
        assert_eq!(toml_json(&gone).unwrap()["mcp_servers"]["github"]["command"], "gh");
    }

    #[test]
    fn toml_an_invalid_file_is_refused() {
        assert!(toml_install(Some("mcp_servers = [\n"), "/p").unwrap_err().contains("not valid TOML"));
        assert!(toml_install(Some("mcp_servers = 5\n"), "/p").is_err());
        assert!(toml_uninstall("= nope").is_err());
    }

    #[test]
    fn toml_paths_with_quotes_and_backslashes_round_trip() {
        let command = "/Users/a \"b\"/c\\d/flowship-mcp";
        let text = toml_install(None, command).unwrap();
        assert_eq!(toml_command(&text).as_deref(), Some(command));
        assert!(toml_section(command).starts_with("[mcp_servers.flow]\ncommand = "));
    }

    #[test]
    fn toml_running_twice_changes_nothing() {
        let first = toml_install(Some("[other]\na = 1\n"), "/p").unwrap();
        assert_eq!(toml_install(Some(&first), "/p").unwrap(), first);
    }
}
