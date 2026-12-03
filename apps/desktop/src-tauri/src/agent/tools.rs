//! What each Agent tool does. Side effects on the system (opening things,
//! running programs, asking the system for apps) go through `Host`, so tests
//! use a fake host; file tools act on real paths inside approved folders.
//!
//! Nothing here types keystrokes or passwords: scripts that send keystrokes
//! are refused, and no tool can type into another app.

use super::files::{self, FileEnv, UndoAction};
use super::types::{Args, Rect};
use crate::platform::AppInfo;
use flowship_core::agent::{recommend_extension, shell_allowed};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const SHELL_TIMEOUT: Duration = Duration::from_secs(10);
const SCRIPT_TIMEOUT: Duration = Duration::from_secs(30);
const SHORTCUT_TIMEOUT: Duration = Duration::from_secs(60);
const OPEN_TIMEOUT: Duration = Duration::from_secs(15);
const OUTPUT_LIMIT: usize = 4000;

/// Template values filled in as steps run, such as `default_browser`.
pub type Vars = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsTarget {
    /// A System Settings deep link or an `ms-settings:` URI.
    Uri(String),
    /// The settings app's main window, for pages without a known link.
    App,
}

#[derive(Clone, Debug, Default)]
pub struct RunOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub timed_out: bool,
}

impl RunOutput {
    fn ok(&self) -> bool {
        !self.timed_out && self.code == Some(0)
    }

    fn problem(&self) -> String {
        let text = if self.stderr.trim().is_empty() { self.stdout.trim() } else { self.stderr.trim() };
        clip(text, 400)
    }
}

pub trait Host: Send + Sync {
    fn default_browser(&self) -> Option<AppInfo>;
    fn frontmost_app(&self) -> Option<AppInfo>;
    /// Opens a web address, in `browser` when given, else in the default browser.
    /// `background` (Ninja) keeps it from coming forward where the system allows.
    fn open_url(&self, url: &str, browser: Option<&str>, background: bool) -> Result<(), String>;
    fn open_app(&self, name: &str, background: bool) -> Result<(), String>;
    fn open_settings(&self, target: &SettingsTarget, background: bool) -> Result<(), String>;
    /// Runs a program directly (no shell) with a time limit.
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String>;
    /// The frame of the frontmost window that is not FlowShip's, for Flow's cursor in Watch mode.
    fn front_window(&self) -> Option<Rect>;
}

pub struct ExecEnv {
    pub windows: bool,
    /// Ninja: open things without bringing them forward.
    pub background: bool,
    pub files: FileEnv,
}

/// Tools that bring an app or page up, so Watch mode can point at it.
pub const OPENS: &[&str] = &["open.url", "browser.open_tab", "open.app", "open.settings", "handoff.install"];

#[derive(Clone, Debug, PartialEq)]
pub struct StepOutcome {
    pub ok: bool,
    /// Shown on the step and recorded in the action log.
    pub result: String,
    pub vars: Vec<(String, String)>,
    pub undo: Option<UndoAction>,
}

impl StepOutcome {
    pub fn done(result: impl Into<String>) -> StepOutcome {
        StepOutcome { ok: true, result: result.into(), vars: Vec::new(), undo: None }
    }

    pub fn failed(result: impl Into<String>) -> StepOutcome {
        StepOutcome { ok: false, result: result.into(), vars: Vec::new(), undo: None }
    }

    fn with_vars(mut self, vars: &[(&str, &str)]) -> StepOutcome {
        self.vars = vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        self
    }
}

fn arg<'a>(args: &'a Args, name: &str) -> Option<&'a str> {
    args.iter().find(|(k, _)| k == name).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

pub fn clip(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push_str("...");
    out
}

/// The handoff step's result, word for word as the product promises it.
pub fn handoff_text() -> String {
    format!("Opened the store page. Click Install there yourself; {} never installs on its own.", crate::brand::app_name())
}

/// Only plain web addresses: http or https, a host, no spaces.
pub fn checked_url(raw: &str) -> Result<String, String> {
    let url = raw.trim();
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    let valid = rest.is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '['))
        && url.len() <= 2048
        && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if valid { Ok(url.to_string()) } else { Err(format!("{} only opens web addresses that start with https:// or http://.", crate::brand::app_name())) }
}

/// App names go to `open -a` or `start` as one argument; keep them plain.
fn checked_app_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    let valid = !name.is_empty()
        && name.chars().count() <= 100
        && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '\'' | '+'));
    if valid { Ok(name.to_string()) } else { Err("That does not look like an app name.".into()) }
}

/// Maps a page name to System Settings (macOS 13+) or Windows Settings.
pub fn settings_target(page: &str, windows: bool) -> SettingsTarget {
    let p = page.trim().to_lowercase().replace(['-', '_'], " ");
    let has = |words: &[&str]| words.iter().any(|w| p.contains(w));
    // (keywords, macOS System Settings extension, Windows ms-settings page)
    const PAGES: &[(&[&str], &str, &str)] = &[
        (&["wifi", "wi fi", "wireless"], "com.apple.wifi-settings-extension", "network-wifi"),
        (&["bluetooth"], "com.apple.BluetoothSettings", "bluetooth"),
        (&["network", "internet", "ethernet", "vpn"], "com.apple.Network-Settings.extension", "network"),
        (&["display", "monitor", "screen resolution", "night shift", "night light"], "com.apple.Displays-Settings.extension", "display"),
        (&["sound", "audio", "volume", "speaker"], "com.apple.Sound-Settings.extension", "sound"),
        (&["notification"], "com.apple.Notifications-Settings.extension", "notifications"),
        (&["focus", "do not disturb"], "com.apple.Focus-Settings.extension", "quiethours"),
        (&["battery", "power", "energy"], "com.apple.Battery-Settings.extension", "powersleep"),
        (&["keyboard", "typing"], "com.apple.Keyboard-Settings.extension", "keyboard"),
        (&["mouse"], "com.apple.Mouse-Settings.extension", "mousetouchpad"),
        (&["trackpad", "touchpad"], "com.apple.Trackpad-Settings.extension", "devices-touchpad"),
        (&["privacy", "security", "permission"], "com.apple.settings.PrivacySecurity.extension", "privacy"),
        (&["accessibility"], "com.apple.Accessibility-Settings.extension", "easeofaccess"),
        (&["appearance", "dark mode", "light mode", "theme", "color"], "com.apple.Appearance-Settings.extension", "colors"),
        (&["wallpaper", "background"], "com.apple.Wallpaper-Settings.extension", "personalization-background"),
        (&["dock", "desktop", "taskbar"], "com.apple.Desktop-Settings.extension", "taskbar"),
        (&["software update", "update"], "com.apple.Software-Update-Settings.extension", "windowsupdate"),
        (&["date", "time", "clock"], "com.apple.Date-Time-Settings.extension", "dateandtime"),
        (&["language", "region"], "com.apple.Localization-Settings.extension", "regionlanguage"),
        (&["user", "account", "login", "sign in"], "com.apple.Users-Groups-Settings.extension", "yourinfo"),
        (&["printer", "scanner"], "com.apple.Print-Scan-Settings.extension", "printers"),
        (&["storage", "disk"], "com.apple.settings.Storage", "storagesense"),
        (&["about", "system info"], "com.apple.SystemProfiler.AboutExtension", "about"),
    ];
    for (words, mac, win) in PAGES {
        if has(words) {
            return SettingsTarget::Uri(if windows { format!("ms-settings:{win}") } else { format!("x-apple.systempreferences:{mac}") });
        }
    }
    SettingsTarget::App
}

/// Fills `{name}` placeholders from earlier steps. Unknown braces are left
/// alone (AppleScript uses braces), but a known placeholder with no value yet
/// is an error: the step that sets it has not run.
pub fn fill(value: &str, vars: &Vars) -> Result<String, String> {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find('}');
        let name = close.map(|c| &after[..c]).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.'));
        match (name, close) {
            (Some(name), Some(close)) => {
                if let Some(v) = vars.get(name) {
                    out.push_str(v);
                } else if is_template(name) {
                    return Err(name.to_string());
                } else {
                    out.push('{');
                    out.push_str(name);
                    out.push('}');
                }
                rest = &after[close + 1..];
            }
            _ => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

fn is_template(name: &str) -> bool {
    matches!(name, "default_browser" | "default_browser.id" | "frontmost_app" | "frontmost_app.id") || name.starts_with("recommendation.")
}

/// Every argument with its placeholders filled; the missing name on failure.
pub fn fill_args(args: &Args, vars: &Vars) -> Result<Args, String> {
    args.iter().map(|(k, v)| fill(v, vars).map(|v| (k.clone(), v))).collect()
}

/// Arguments for judging a step before it can run: known values filled in,
/// and values an earlier step has not produced yet replaced by stand-ins of
/// the same kind (the recommended store page is always an https address from
/// FlowShip's curated list). The final decision uses the real values.
pub fn preview_args(args: &Args, vars: &Vars) -> Args {
    let mut known = vars.clone();
    let stand_ins = [
        ("recommendation.url", "https://store.example/recommended-extension"),
        ("recommendation.name", "the recommended extension"),
        ("recommendation.reason", ""),
        ("recommendation.browser", "your browser"),
        ("default_browser", "your default browser"),
        ("default_browser.id", ""),
        ("frontmost_app", "the app in front"),
        ("frontmost_app.id", ""),
    ];
    for (name, value) in stand_ins {
        known.entry(name.to_string()).or_insert_with(|| value.to_string());
    }
    args.iter().map(|(k, v)| (k.clone(), fill(v, &known).unwrap_or_else(|_| v.clone()))).collect()
}

/// What the user should see before a step runs: the exact address, script,
/// command, or paths. None for steps that only look something up.
pub fn describe(tool: &str, args: &Args, windows: bool) -> Option<String> {
    let a = |name: &str| arg(args, name).unwrap_or("");
    let text = match tool {
        "open.url" => format!("Opens {} in your default browser.", a("url")),
        "browser.open_tab" => match arg(args, "browser") {
            Some(browser) => format!("Opens {} in {browser}.", a("url")),
            None => format!("Opens {} in your default browser.", a("url")),
        },
        "open.app" => format!("Opens {}.", a("name")),
        "open.settings" => format!("Opens the {} settings.", a("page")),
        "shortcuts.run" => format!("Runs your Shortcut \"{}\".", a("name")),
        "script.applescript" => format!("Runs this AppleScript:\n{}", a("source")),
        "shell.run" => format!("Runs: {}", a("command")),
        "files.list" => format!("Lists {}.", a("folder")),
        "files.move" => format!("Moves {} to {}.", a("from"), a("to")),
        "files.make_folder" => format!("Makes the folder {}.", a("path")),
        "files.trash" => format!("Moves {} to the {}.", a("path"), if windows { "Recycle Bin" } else { "Trash" }),
        "handoff.install" => {
            let app = crate::brand::app_name();
            match arg(args, "url") {
                Some(url) => format!("Opens the official page for {} ({url}). You click Install there; {app} never installs on its own.", a("what")),
                None => format!("You install {} yourself; {app} never installs on its own.", a("what")),
            }
        }
        _ => return None,
    };
    // A step whose values are still placeholders is described once they are filled.
    if text.contains('{') && args.iter().any(|(_, v)| fill(v, &Vars::new()).is_err()) {
        return None;
    }
    Some(text)
}

/// Runs one step. Blocking: call it from a blocking task.
pub fn execute(tool: &str, args: &Args, vars: &Vars, host: &dyn Host, env: &ExecEnv) -> StepOutcome {
    match run_tool(tool, args, vars, host, env) {
        Ok(outcome) => outcome,
        Err(message) => StepOutcome::failed(message),
    }
}

fn run_tool(tool: &str, args: &Args, vars: &Vars, host: &dyn Host, env: &ExecEnv) -> Result<StepOutcome, String> {
    let need = |name: &str| arg(args, name).ok_or_else(|| format!("The step is missing its {name}."));
    let macos_only = |what: &str| {
        if env.windows { Err(format!("{what} is only available on macOS.")) } else { Ok(()) }
    };
    match tool {
        "system.default_browser" => {
            let browser = host.default_browser().filter(|b| !b.name.trim().is_empty()).ok_or("Your default browser could not be found.")?;
            Ok(StepOutcome::done(browser.name.clone())
                .with_vars(&[("default_browser", browser.name.as_str()), ("default_browser.id", browser.id.as_str())]))
        }
        "system.frontmost_app" => {
            let app = host.frontmost_app().filter(|a| !a.name.trim().is_empty()).ok_or("The app in front could not be found.")?;
            Ok(StepOutcome::done(app.name.clone()).with_vars(&[("frontmost_app", app.name.as_str()), ("frontmost_app.id", app.id.as_str())]))
        }
        "knowledge.extensions" => {
            let purpose = need("purpose")?;
            let browser = match arg(args, "browser") {
                Some(b) => b.to_string(),
                None => match vars.get("default_browser") {
                    Some(b) => b.clone(),
                    None => host.default_browser().map(|b| b.name).ok_or("Your default browser could not be found.")?,
                },
            };
            let rec = recommend_extension(purpose, &browser)
                .ok_or_else(|| format!("{} has no vetted pick for \"{purpose}\" yet.", crate::brand::app_name()))?;
            Ok(StepOutcome::done(format!("{} for {browser}. {}", rec.name, rec.reason)).with_vars(&[
                ("recommendation.name", rec.name),
                ("recommendation.url", rec.url),
                ("recommendation.reason", rec.reason),
                ("recommendation.browser", browser.as_str()),
            ]))
        }
        "open.url" => {
            let url = checked_url(need("url")?)?;
            host.open_url(&url, None, env.background)?;
            let store = vars.get("recommendation.url").is_some_and(|u| u == &url);
            Ok(StepOutcome::done(match (store, vars.get("recommendation.name")) {
                (true, Some(name)) => format!("Opened the store page for {name}."),
                _ => format!("Opened {url}."),
            }))
        }
        "browser.open_tab" => {
            let url = checked_url(need("url")?)?;
            let browser = arg(args, "browser").map(checked_app_name).transpose()?;
            host.open_url(&url, browser.as_deref(), env.background)?;
            Ok(StepOutcome::done(match browser {
                Some(b) => format!("Opened {url} in {b}."),
                None => format!("Opened {url}."),
            }))
        }
        "open.app" => {
            let name = checked_app_name(need("name")?)?;
            host.open_app(&name, env.background)?;
            Ok(StepOutcome::done(format!("Opened {name}.")))
        }
        "open.settings" => {
            let page = arg(args, "page").unwrap_or("");
            let target = settings_target(page, env.windows);
            host.open_settings(&target, env.background)?;
            Ok(StepOutcome::done(match target {
                SettingsTarget::Uri(_) => format!("Opened the {page} settings."),
                SettingsTarget::App => "Opened Settings.".to_string(),
            }))
        }
        "shortcuts.run" => {
            macos_only("Shortcuts")?;
            let name = need("name")?;
            if name.chars().count() > 200 || name.chars().any(char::is_control) {
                return Err("That does not look like a Shortcut name.".into());
            }
            let out = host.run("shortcuts", &["run".to_string(), name.to_string()], None, SHORTCUT_TIMEOUT)?;
            if out.timed_out {
                return Err(format!("The Shortcut \"{name}\" took longer than a minute and was stopped."));
            }
            if !out.ok() {
                return Err(format!("The Shortcut \"{name}\" did not run. {}", out.problem()));
            }
            Ok(StepOutcome::done(format!("Ran your Shortcut \"{name}\".")))
        }
        "script.applescript" => {
            macos_only("AppleScript")?;
            let source = need("source")?;
            let lower = source.to_lowercase();
            if ["keystroke", "key code", "key down", "key up"].iter().any(|w| lower.contains(w)) {
                return Err(format!("{} does not send keystrokes, so it did not run this script.", crate::brand::app_name()));
            }
            if lower.contains("administrator privileges") {
                return Err(format!("{} does not run scripts that ask for an administrator password.", crate::brand::app_name()));
            }
            let out = host.run("osascript", &["-e".to_string(), source.to_string()], None, SCRIPT_TIMEOUT)?;
            if out.timed_out {
                return Err("The script took longer than 30 seconds and was stopped.".into());
            }
            if !out.ok() {
                return Err(format!("The script did not finish. {}", out.problem()));
            }
            let said = out.stdout.trim();
            Ok(StepOutcome::done(if said.is_empty() { "The script ran.".to_string() } else { clip(said, OUTPUT_LIMIT) }))
        }
        "shell.run" => {
            let command = need("command")?;
            if !shell_allowed(command) {
                return Err(format!("{} only runs a short list of read-only commands, and this is not one of them.", crate::brand::app_name()));
            }
            let home = files::home_dir();
            let out = if env.windows {
                host.run("cmd", &["/C".to_string(), command.to_string()], home.as_deref(), SHELL_TIMEOUT)?
            } else {
                let mut words = command.split_whitespace().map(str::to_string);
                let program = words.next().unwrap_or_default();
                host.run(&program, &words.collect::<Vec<_>>(), home.as_deref(), SHELL_TIMEOUT)?
            };
            if out.timed_out {
                return Err(format!("\"{command}\" took longer than 10 seconds and was stopped."));
            }
            if !out.ok() {
                return Err(format!("\"{command}\" did not finish. {}", out.problem()));
            }
            let text = out.stdout.trim_end();
            Ok(StepOutcome::done(if text.is_empty() { "The command printed nothing.".to_string() } else { clip(text, OUTPUT_LIMIT) }))
        }
        "files.list" => Ok(StepOutcome::done(clip(&files::list(&env.files, need("folder")?)?, OUTPUT_LIMIT))),
        "files.move" => {
            let (message, undo) = files::move_entry(&env.files, need("from")?, need("to")?)?;
            Ok(StepOutcome { undo: Some(undo), ..StepOutcome::done(message) })
        }
        "files.make_folder" => {
            let (message, undo) = files::make_folder(&env.files, need("path")?)?;
            Ok(StepOutcome { undo: Some(undo), ..StepOutcome::done(message) })
        }
        "files.trash" => {
            let (message, undo) = files::trash(&env.files, need("path")?)?;
            Ok(StepOutcome { undo: Some(undo), ..StepOutcome::done(message) })
        }
        "handoff.install" => {
            let app = crate::brand::app_name();
            match arg(args, "url") {
                Some(url) => {
                    let url = checked_url(url)?;
                    host.open_url(&url, None, env.background)?;
                    Ok(StepOutcome::done(handoff_text()))
                }
                None => Ok(StepOutcome::done(format!("Install {} yourself when you are ready; {app} never installs on its own.", need("what")?))),
            }
        }
        other => Err(format!("{} does not know the tool \"{other}\".", crate::brand::app_name())),
    }
}

/* ------------------------------------------------------------ the real host */

/// The running system: the platform layer, the opener plugin, and processes.
pub struct SystemHost;

impl Host for SystemHost {
    fn default_browser(&self) -> Option<AppInfo> {
        crate::platform::default_browser()
    }

    fn frontmost_app(&self) -> Option<AppInfo> {
        Some(crate::platform::frontmost_app())
    }

    fn open_url(&self, url: &str, browser: Option<&str>, background: bool) -> Result<(), String> {
        if cfg!(target_os = "macos") {
            // `open -g` opens without bringing the app forward (Ninja).
            let mut args: Vec<String> = Vec::new();
            if background {
                args.push("-g".into());
            }
            if let Some(b) = browser {
                args.extend(["-a".to_string(), b.to_string()]);
            }
            args.push(url.to_string());
            let out = run_with_timeout("open", &args, None, OPEN_TIMEOUT)?;
            return if out.ok() { Ok(()) } else { Err(format!("The address did not open. {}", out.problem())) };
        }
        // Windows has no reliable way to open a page without bringing it forward.
        tauri_plugin_opener::open_url(url, browser).map_err(|e| format!("The address did not open: {e}."))
    }

    fn open_app(&self, name: &str, background: bool) -> Result<(), String> {
        let out = if cfg!(target_os = "windows") {
            run_with_timeout("cmd", &["/C".into(), "start".into(), String::new(), name.to_string()], None, OPEN_TIMEOUT)?
        } else {
            let mut args: Vec<String> = if background { vec!["-g".into()] } else { Vec::new() };
            args.extend(["-a".to_string(), name.to_string()]);
            run_with_timeout("open", &args, None, OPEN_TIMEOUT)?
        };
        if out.ok() { Ok(()) } else { Err(format!("{name} did not open. Check that the app is installed and the name is right.")) }
    }

    fn open_settings(&self, target: &SettingsTarget, background: bool) -> Result<(), String> {
        if cfg!(target_os = "windows") {
            let uri = match target {
                SettingsTarget::Uri(uri) => uri.as_str(),
                SettingsTarget::App => "ms-settings:",
            };
            return tauri_plugin_opener::open_url(uri, None::<&str>).map_err(|e| format!("Settings did not open: {e}."));
        }
        let mut args: Vec<String> = if background { vec!["-g".into()] } else { Vec::new() };
        match target {
            SettingsTarget::Uri(uri) => args.push(uri.clone()),
            SettingsTarget::App => args.extend(["-b".to_string(), "com.apple.systempreferences".to_string()]),
        }
        let out = run_with_timeout("open", &args, None, OPEN_TIMEOUT)?;
        if out.ok() { Ok(()) } else { Err("System Settings did not open.".into()) }
    }

    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String> {
        run_with_timeout(program, args, cwd, timeout)
    }

    fn front_window(&self) -> Option<Rect> {
        super::screen::front_window_frame()
    }
}

/// Reads a stream to its end, keeping the first `limit` bytes. Reading on
/// past the limit keeps a chatty program from blocking on a full pipe.
fn read_capped(mut stream: impl Read, limit: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let room = limit.saturating_sub(kept.len());
        kept.extend_from_slice(&chunk[..n.min(room)]);
    }
    kept
}

/// Runs a program without a shell, collecting at most 64 KB of each output
/// stream, and kills it when the time is up.
pub fn run_with_timeout(program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{program} could not start: {e}."))?;
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    let readers: Vec<(bool, Option<Box<dyn Read + Send>>)> = vec![
        (true, child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>)),
        (false, child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)),
    ];
    for (is_stdout, stream) in readers {
        let Some(stream) = stream else { continue };
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((is_stdout, read_capped(stream, 64 * 1024)));
        });
    }
    drop(tx);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("{program} could not be watched: {e}.")),
        }
    };
    let mut out = RunOutput { code: status.and_then(|s| s.code()), timed_out: status.is_none(), ..RunOutput::default() };
    // A child process that keeps the pipes open must not hold the step forever.
    while let Ok((is_stdout, bytes)) = rx.recv_timeout(Duration::from_millis(500)) {
        let text = String::from_utf8_lossy(&bytes).into_owned();
        if is_stdout { out.stdout = text } else { out.stderr = text }
    }
    Ok(out)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Records what would have happened instead of doing it.
    #[derive(Default)]
    pub struct FakeHost {
        pub browser: Option<AppInfo>,
        pub opened: Mutex<Vec<String>>,
        pub ran: Mutex<Vec<String>>,
        /// The front window's frame to report after something opens.
        pub frame: Option<Rect>,
        /// When set, the next `open_url` waits here until the test lets it go.
        pub gate: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    impl FakeHost {
        pub fn with_browser(name: &str, id: &str) -> FakeHost {
            FakeHost { browser: Some(AppInfo { id: id.into(), name: name.into() }), ..FakeHost::default() }
        }

        pub fn opened(&self) -> Vec<String> {
            self.opened.lock().unwrap().clone()
        }

        fn note(&self, what: String, background: bool) {
            self.opened.lock().unwrap().push(if background { format!("{what} [background]") } else { what });
        }
    }

    impl Host for FakeHost {
        fn default_browser(&self) -> Option<AppInfo> {
            self.browser.clone()
        }
        fn frontmost_app(&self) -> Option<AppInfo> {
            Some(AppInfo { id: "com.apple.Notes".into(), name: "Notes".into() })
        }
        fn open_url(&self, url: &str, browser: Option<&str>, background: bool) -> Result<(), String> {
            let gate = self.gate.lock().unwrap().take();
            if let Some(gate) = gate {
                let _ = gate.recv_timeout(Duration::from_secs(5));
            }
            self.note(
                match browser {
                    Some(b) => format!("{url} in {b}"),
                    None => url.to_string(),
                },
                background,
            );
            Ok(())
        }
        fn open_app(&self, name: &str, background: bool) -> Result<(), String> {
            self.note(format!("app {name}"), background);
            Ok(())
        }
        fn open_settings(&self, target: &SettingsTarget, background: bool) -> Result<(), String> {
            self.note(format!("{target:?}"), background);
            Ok(())
        }
        fn run(&self, program: &str, args: &[String], _cwd: Option<&Path>, _timeout: Duration) -> Result<RunOutput, String> {
            self.ran.lock().unwrap().push(format!("{program} {}", args.join(" ")));
            Ok(RunOutput { code: Some(0), stdout: "ok".into(), ..RunOutput::default() })
        }
        fn front_window(&self) -> Option<Rect> {
            self.frame
        }
    }

    fn args(pairs: &[(&str, &str)]) -> Args {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    fn env() -> ExecEnv {
        ExecEnv { windows: false, background: false, files: FileEnv { roots: Vec::new(), home: None, trash: files::Trash::Unavailable } }
    }

    #[test]
    fn fills_templates_and_reports_missing_ones() {
        let mut vars = Vars::new();
        vars.insert("default_browser".into(), "Safari".into());
        assert_eq!(fill("{default_browser}", &vars).unwrap(), "Safari");
        assert_eq!(fill("set x to {1, 2} -- {name}", &vars).unwrap(), "set x to {1, 2} -- {name}");
        assert_eq!(fill("{recommendation.url}", &vars).unwrap_err(), "recommendation.url");
        assert_eq!(fill("a { b", &vars).unwrap(), "a { b");
        assert_eq!(fill("{}", &vars).unwrap(), "{}");
    }

    #[test]
    fn urls_must_be_web_addresses() {
        assert!(checked_url("https://example.com/x?y=1").is_ok());
        assert!(checked_url(" http://localhost:3000 ").is_ok());
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "https://", "https:// example.com", "ftp://x", "x-apple.systempreferences:x"] {
            assert!(checked_url(bad).is_err(), "{bad}");
        }
        assert!(checked_app_name("Visual Studio Code").is_ok());
        assert!(checked_app_name("calc & del C:\\").is_err());
        assert!(checked_app_name("../../bin/sh").is_err());
    }

    #[test]
    fn maps_settings_pages() {
        assert_eq!(settings_target("Wi-Fi", false), SettingsTarget::Uri("x-apple.systempreferences:com.apple.wifi-settings-extension".into()));
        assert_eq!(settings_target("display", true), SettingsTarget::Uri("ms-settings:display".into()));
        assert_eq!(settings_target("keyboard", true), SettingsTarget::Uri("ms-settings:keyboard".into()));
        assert_eq!(settings_target("something unusual", false), SettingsTarget::App);
    }

    #[test]
    fn refuses_keystrokes_and_unlisted_commands() {
        let host = FakeHost::default();
        let vars = Vars::new();
        let script = execute("script.applescript", &args(&[("source", "tell application \"System Events\" to keystroke \"hunter2\"")]), &vars, &host, &env());
        assert!(!script.ok && script.result.contains("keystrokes"), "{}", script.result);
        let shell = execute("shell.run", &args(&[("command", "rm -rf ~")]), &vars, &host, &env());
        assert!(!shell.ok);
        let ok = execute("shell.run", &args(&[("command", "df -h")]), &vars, &host, &env());
        assert!(ok.ok, "{}", ok.result);
        assert_eq!(host.ran.lock().unwrap().clone(), vec!["df -h".to_string()]);
        let url = execute("open.url", &args(&[("url", "file:///etc/hosts")]), &vars, &host, &env());
        assert!(!url.ok);
        assert!(host.opened().is_empty());
    }

    #[test]
    fn runs_a_real_process_with_a_time_limit() {
        if cfg!(target_os = "windows") {
            return;
        }
        let out = run_with_timeout("sh", &["-c".into(), "echo hi; echo err 1>&2".into()], None, Duration::from_secs(5)).unwrap();
        assert_eq!(out.code, Some(0));
        assert_eq!(out.stdout.trim(), "hi");
        assert_eq!(out.stderr.trim(), "err");
        let slow = run_with_timeout("sleep", &["5".into()], None, Duration::from_millis(200)).unwrap();
        assert!(slow.timed_out);
    }

    #[test]
    fn describes_what_a_step_will_do() {
        let a = args(&[("url", "{recommendation.url}")]);
        assert_eq!(describe("open.url", &a, false), None);
        let a = args(&[("url", "https://example.com")]);
        assert_eq!(describe("open.url", &a, false).unwrap(), "Opens https://example.com in your default browser.");
        let a = args(&[("source", "display dialog \"hi\"")]);
        assert!(describe("script.applescript", &a, false).unwrap().ends_with("display dialog \"hi\""));
        assert_eq!(describe("system.default_browser", &Args::new(), false), None);
    }
}
