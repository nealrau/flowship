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
use std::process::Stdio;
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
    /// `background` (Ghost) keeps it from coming forward where the system allows.
    fn open_url(&self, url: &str, browser: Option<&str>, background: bool) -> Result<(), String>;
    fn open_app(&self, name: &str, background: bool) -> Result<(), String>;
    fn open_settings(&self, target: &SettingsTarget, background: bool) -> Result<(), String>;
    /// Runs a program directly (no shell) with a time limit.
    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String>;
    /// The frame of the frontmost window that is not FlowShip's, for Flow's cursor in Watch mode.
    fn front_window(&self) -> Option<Rect>;
    /// macOS lets FlowShip see the screen (a screenshot without it shows only the wallpaper).
    fn sees_screen(&self) -> bool {
        true
    }
}

pub struct ExecEnv {
    pub windows: bool,
    /// Ghost: open things without bringing them forward.
    pub background: bool,
    pub files: FileEnv,
}

/// What a step opens, for the Ghost mode rule below.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenKind {
    /// A web page in the browser.
    Page,
    /// A page of the system's settings.
    Settings,
    App,
}

/// Whether an open may go ahead (builder-windows, idea 9). In Ghost mode the person keeps using the computer, so
/// nothing may come over their work. macOS opens everything in the background (`open -g`). On Windows a web page or
/// Settings comes to the front and the person's next words would go into it (an address bar can send them to a search
/// engine), and an app may too: `start /MIN` is only a request, an app that already runs usually brings its window
/// forward, and Store apps ignore it. So each is refused with the way out until opening minimized has been tried on a
/// real PC (docs/flow-upgrade/owner-steps-windows.md; for an app, the owner step "minimized open on a PC"). Watch mode
/// opens everything as before.
pub fn ghost_open_refusal(windows: bool, ghost: bool, kind: OpenKind) -> Option<String> {
    if !windows || !ghost {
        return None;
    }
    let flow = crate::brand::assistant_name();
    Some(match kind {
        OpenKind::App => format!("In Ghost mode on Windows, {flow} cannot open an app without bringing it forward. Switch to Watch mode for this step."),
        OpenKind::Page => format!("In Ghost mode on Windows, {flow} cannot open a page without bringing the browser forward. Switch to Watch mode for this step."),
        OpenKind::Settings => format!("In Ghost mode on Windows, {flow} cannot open Settings without bringing them forward. Switch to Watch mode for this step."),
    })
}

/// Fails the step with the refusal, when there is one.
fn ghost_may_open(env: &ExecEnv, kind: OpenKind) -> Result<(), String> {
    ghost_open_refusal(env.windows, env.background, kind).map_or(Ok(()), Err)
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
    let valid = rest.is_some_and(|r| r.chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '[')) && url.len() <= 2048 && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    if valid { Ok(url.to_string()) } else { Err(format!("{} only opens web addresses that start with https:// or http://.", crate::brand::app_name())) }
}

/// App names go to `open -a` or `start` as one argument; keep them plain.
fn checked_app_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    let valid = !name.is_empty() && name.chars().count() <= 100 && name.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_' | '\'' | '+'));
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
        "music.play" => match a("kind") {
            "playlist" => format!("Plays your playlist \"{}\" in Apple Music.", a("query")),
            _ => format!("Searches Apple Music for \"{}\" and plays the best match. The search words go to Apple.", [a("query"), a("artist")].join(" ").trim()),
        },
        "music.control" => match a("action") {
            "pause" => "Pauses Apple Music.".to_string(),
            "resume" => "Carries on with what Apple Music was playing.".to_string(),
            "next" => "Skips to the next song in Apple Music.".to_string(),
            _ => "Goes back to the previous song in Apple Music.".to_string(),
        },
        "volume.set" => match (arg(args, "level"), a("change")) {
            (Some(level), _) => format!("Sets the sound volume to {level} percent."),
            (None, "up") => "Turns the sound volume up one step.".to_string(),
            (None, "down") => "Turns the sound volume down one step.".to_string(),
            (None, "mute") => "Mutes the sound.".to_string(),
            _ => "Turns the sound back on.".to_string(),
        },
        "text.write" => match a("task") {
            "rewrite" => "Changes the selected text with the on-device model.".to_string(),
            "title" | "summary" => "Writes it from the selected text with the on-device model, and copies it.".to_string(),
            "translate" => format!("Translates into {} with the on-device model.", a("language")),
            _ => format!("Writes {} with the on-device model, where your cursor is. It is not sent.", a("request")),
        },
        "answer.compute" => "Works out the answer on this computer.".to_string(),
        "system.quick" => match a("action") {
            "dark-on" => "Turns on dark mode.".to_string(),
            "dark-off" => "Turns off dark mode.".to_string(),
            "screenshot" => "Saves a picture of the screen where macOS keeps screenshots.".to_string(),
            _ => "Locks the screen.".to_string(),
        },
        "note.add" => format!("Makes a new note in Notes: {}", a("text")),
        "reminder.add" => match arg(args, "when") {
            Some(when) => format!("Adds to Reminders: {}, {when}.", a("what")),
            None => format!("Adds to Reminders: {}.", a("what")),
        },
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
            Ok(StepOutcome::done(browser.name.clone()).with_vars(&[("default_browser", browser.name.as_str()), ("default_browser.id", browser.id.as_str())]))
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
            let rec = recommend_extension(purpose, &browser).ok_or_else(|| format!("{} has no vetted pick for \"{purpose}\" yet.", crate::brand::app_name()))?;
            Ok(StepOutcome::done(format!("{} for {browser}. {}", rec.name, rec.reason)).with_vars(&[
                ("recommendation.name", rec.name),
                ("recommendation.url", rec.url),
                ("recommendation.reason", rec.reason),
                ("recommendation.browser", browser.as_str()),
            ]))
        }
        "open.url" => {
            let url = checked_url(need("url")?)?;
            ghost_may_open(env, OpenKind::Page)?;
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
            ghost_may_open(env, OpenKind::Page)?;
            host.open_url(&url, browser.as_deref(), env.background)?;
            Ok(StepOutcome::done(match browser {
                Some(b) => format!("Opened {url} in {b}."),
                None => format!("Opened {url}."),
            }))
        }
        "open.app" => {
            let name = checked_app_name(need("name")?)?;
            // Ghost on Windows: refused, since the app may come forward (`ghost_open_refusal`).
            ghost_may_open(env, OpenKind::App)?;
            host.open_app(&name, env.background)?;
            Ok(StepOutcome::done(format!("Opened {name}.")))
        }
        "open.settings" => {
            let page = arg(args, "page").unwrap_or("");
            let target = settings_target(page, env.windows);
            ghost_may_open(env, OpenKind::Settings)?;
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
        // Obvious mode's recipes (music.rs): fixed, with no model in them.
        "music.play" => {
            macos_only("Playing in Apple Music")?;
            super::music::play(host, args)
        }
        "music.control" => {
            macos_only("Controlling Apple Music")?;
            super::music::control(host, args)
        }
        "volume.set" => {
            macos_only("Changing the volume this way")?;
            super::music::volume(host, args)
        }
        "answer.compute" => {
            macos_only("Working that out")?;
            super::quick::answer(host, args)
        }
        "system.quick" => {
            macos_only("This")?;
            super::quick::system(host, args)
        }
        "note.add" => {
            macos_only("Notes")?;
            super::quick::note(host, args)
        }
        "reminder.add" => {
            macos_only("Reminders")?;
            super::quick::reminder(host, args)
        }
        "handoff.install" => {
            let app = crate::brand::app_name();
            match arg(args, "url") {
                Some(url) => {
                    let url = checked_url(url)?;
                    ghost_may_open(env, OpenKind::Page)?;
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
            let out = run_with_timeout("open", &open_url_args(url, browser, background), None, OPEN_TIMEOUT)?;
            return if out.ok() { Ok(()) } else { Err(format!("The address did not open. {}", out.problem())) };
        }
        // Windows: the page comes to the front, so Ghost mode never gets here (`ghost_open_refusal`); Watch mode does.
        tauri_plugin_opener::open_url(url, browser).map_err(|e| format!("The address did not open: {e}."))
    }

    fn open_app(&self, name: &str, background: bool) -> Result<(), String> {
        // An app that already runs is brought up, never started again, and Flow never opens FlowShip:
        // a second copy of either helps no request.
        match crate::uia::opening(name) {
            crate::uia::Opening::Own => return Err(crate::uia::own_app_refusal()),
            crate::uia::Opening::Running(app) => {
                // Ghost mode leaves it where it is.
                if !background {
                    crate::uia::bring_up(&app);
                }
                log::info!("agent: the app to open already runs; brought up, not opened again");
                return Ok(());
            }
            crate::uia::Opening::No => {}
        }
        let out = if cfg!(target_os = "windows") {
            // Ghost mode never gets here on Windows (`ghost_open_refusal`) until a minimized start is confirmed on a PC;
            // the background open still asks for one (W18).
            let mut args: Vec<String> = vec!["/C".into(), "start".into(), String::new()];
            if background {
                args.push("/MIN".into());
            }
            args.push(name.to_string());
            run_with_timeout("cmd", &args, None, OPEN_TIMEOUT)?
        } else {
            run_with_timeout("open", &open_app_args(name, background), None, OPEN_TIMEOUT)?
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
        let out = run_with_timeout("open", &open_settings_args(target, background), None, OPEN_TIMEOUT)?;
        if out.ok() { Ok(()) } else { Err("System Settings did not open.".into()) }
    }

    fn run(&self, program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String> {
        run_with_timeout(program, args, cwd, timeout)
    }

    fn front_window(&self) -> Option<Rect> {
        super::screen::front_window_frame()
    }

    fn sees_screen(&self) -> bool {
        crate::platform::permission_state(crate::platform::PermissionKind::ScreenRecording) == crate::platform::PermissionState::Granted
    }
}

/// What `open` is given on macOS. `-g` comes first when `background` is set
/// (Ghost mode): it opens without bringing the app forward.
fn open_args(background: bool) -> Vec<String> {
    if background { vec!["-g".into()] } else { Vec::new() }
}

fn open_url_args(url: &str, browser: Option<&str>, background: bool) -> Vec<String> {
    let mut args = open_args(background);
    if let Some(b) = browser {
        args.extend(["-a".to_string(), b.to_string()]);
    }
    args.push(url.to_string());
    args
}

fn open_app_args(name: &str, background: bool) -> Vec<String> {
    let mut args = open_args(background);
    args.extend(["-a".to_string(), name.to_string()]);
    args
}

fn open_settings_args(target: &SettingsTarget, background: bool) -> Vec<String> {
    let mut args = open_args(background);
    match target {
        SettingsTarget::Uri(uri) => args.push(uri.clone()),
        SettingsTarget::App => args.extend(["-b".to_string(), "com.apple.systempreferences".to_string()]),
    }
    args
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
/// stream, and kills it when the time is up. On Windows it gets no console
/// window (`flowship_mcp::process`): cmd.exe for `open.app`, or a `shell.run`
/// program, would otherwise flash one in front of the person's work.
pub fn run_with_timeout(program: &str, args: &[String], cwd: Option<&Path>, timeout: Duration) -> Result<RunOutput, String> {
    let mut cmd = flowship_mcp::process::command(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{program} could not start: {e}."))?;
    let (tx, rx) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    let readers: Vec<(bool, Option<Box<dyn Read + Send>>)> =
        vec![(true, child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>)), (false, child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>))];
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
    fn ghost_on_windows_refuses_a_page_or_settings_and_the_mac_opens_in_the_background_as_before() {
        let page = "In Ghost mode on Windows, Flow cannot open a page without bringing the browser forward. Switch to Watch mode for this step.";
        let app = "In Ghost mode on Windows, Flow cannot open an app without bringing it forward. Switch to Watch mode for this step.";
        // The rule: system, mode, kind of open.
        for kind in [OpenKind::Page, OpenKind::Settings, OpenKind::App] {
            assert_eq!(ghost_open_refusal(false, true, kind), None, "macOS opens {kind:?} in the background");
            assert_eq!(ghost_open_refusal(false, false, kind), None);
            assert_eq!(ghost_open_refusal(true, false, kind), None, "Watch mode on Windows opens {kind:?} as before");
        }
        assert_eq!(ghost_open_refusal(true, true, OpenKind::Page).as_deref(), Some(page));
        assert!(ghost_open_refusal(true, true, OpenKind::Settings).unwrap().contains("cannot open Settings without bringing them forward. Switch to Watch mode"));
        // Fifth review: `start /MIN` is only a request (a running app comes forward, Store apps ignore it), so an app
        // is refused too until the owner step "minimized open on a PC" passes.
        assert_eq!(ghost_open_refusal(true, true, OpenKind::App).as_deref(), Some(app));

        // The tools: Ghost on Windows opens nothing that comes forward, and says the way out.
        let vars = Vars::new();
        let windows_ghost = ExecEnv { windows: true, background: true, ..env() };
        let host = FakeHost::default();
        for (tool, a) in [
            ("open.url", args(&[("url", "https://example.com")])),
            ("browser.open_tab", args(&[("url", "https://example.com"), ("browser", "Microsoft Edge")])),
            ("handoff.install", args(&[("url", "https://example.com/store"), ("what", "an extension")])),
        ] {
            let out = execute(tool, &a, &vars, &host, &windows_ghost);
            assert!(!out.ok && out.result == page, "{tool}: {out:?}");
        }
        let out = execute("open.settings", &args(&[("page", "sound")]), &vars, &host, &windows_ghost);
        assert!(!out.ok && out.result.contains("Switch to Watch mode"), "{out:?}");
        let out = execute("open.app", &args(&[("name", "Notepad")]), &vars, &host, &windows_ghost);
        assert!(!out.ok && out.result == app, "{out:?}");
        assert!(host.opened().is_empty(), "nothing was opened: {:?}", host.opened());

        // Watch mode on Windows, and Ghost on the Mac, open as before (the Mac with the background flag).
        let host = FakeHost::default();
        assert!(execute("open.url", &args(&[("url", "https://example.com")]), &vars, &host, &ExecEnv { windows: true, background: false, ..env() }).ok);
        assert!(execute("open.url", &args(&[("url", "https://example.com")]), &vars, &host, &ExecEnv { windows: false, background: true, ..env() }).ok);
        assert!(execute("open.settings", &args(&[("page", "sound")]), &vars, &host, &ExecEnv { windows: false, background: true, ..env() }).ok);
        assert!(execute("open.app", &args(&[("name", "Notepad")]), &vars, &host, &ExecEnv { windows: true, background: false, ..env() }).ok);
        assert!(execute("open.app", &args(&[("name", "Notes")]), &vars, &host, &ExecEnv { windows: false, background: true, ..env() }).ok);
        let opened = host.opened();
        assert_eq!(opened[0], "https://example.com");
        assert_eq!(opened[1], "https://example.com [background]");
        assert!(opened[2].ends_with("[background]"), "{opened:?}");
        assert_eq!(opened[3..], ["app Notepad", "app Notes [background]"]);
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
    fn ghost_run_opens_an_address_an_app_and_settings_without_bringing_them_forward() {
        // What the system's `open` is really given. In Ghost mode `-g` is the
        // first argument for an address, an app and a settings page, so
        // nothing comes forward; in Watch mode it is not there at all.
        let uri = SettingsTarget::Uri("x-apple.systempreferences:com.apple.preference.security".into());
        let ghost: [Vec<String>; 5] = [
            open_url_args("https://example.com/docs", None, true),
            open_url_args("https://example.com/docs", Some("Safari"), true),
            open_app_args("Notes", true),
            open_settings_args(&uri, true),
            open_settings_args(&SettingsTarget::App, true),
        ];
        assert_eq!(ghost[0], ["-g", "https://example.com/docs"]);
        assert_eq!(ghost[1], ["-g", "-a", "Safari", "https://example.com/docs"]);
        assert_eq!(ghost[2], ["-g", "-a", "Notes"]);
        assert_eq!(ghost[3], ["-g", "x-apple.systempreferences:com.apple.preference.security"]);
        assert_eq!(ghost[4], ["-g", "-b", "com.apple.systempreferences"]);
        let watch = [open_url_args("https://example.com/docs", Some("Safari"), false), open_app_args("Notes", false), open_settings_args(&uri, false), open_settings_args(&SettingsTarget::App, false)];
        for args in &watch {
            assert!(!args.iter().any(|a| a == "-g"), "{args:?}");
        }
        // The steps hand the run's mode on: Ghost opens in the background.
        let host = FakeHost::default();
        let vars = Vars::new();
        let ghost_env = ExecEnv { background: true, ..env() };
        for (tool, pairs) in [
            ("open.url", vec![("url", "https://example.com/docs")]),
            ("browser.open_tab", vec![("url", "https://example.com/docs"), ("browser", "Safari")]),
            ("open.app", vec![("name", "Notes")]),
            ("open.settings", vec![("page", "wifi")]),
        ] {
            assert!(execute(tool, &args(&pairs), &vars, &host, &ghost_env).ok, "{tool}");
            assert!(execute(tool, &args(&pairs), &vars, &host, &env()).ok, "{tool}");
        }
        let opened = host.opened();
        assert_eq!(opened.len(), 8);
        for pair in opened.chunks(2) {
            assert!(pair[0].ends_with(" [background]") && !pair[1].ends_with(" [background]"), "{pair:?}");
        }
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
