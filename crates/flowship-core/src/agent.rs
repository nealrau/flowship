//! Agent mode: the tool catalog Flow can plan with, the risk policy that decides
//! which steps need the user's approval, plan validation, and a small curated
//! knowledge base so recommendations come with a stated reason.
//!
//! The language model proposes; this module disposes. A step's risk is always
//! taken from the tool definition, never from the model's own claim.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    /// Looks something up or opens something the user can close. Runs without asking.
    Read,
    /// Changes the user's files or app state in a reversible way.
    Change,
    Install,
    Delete,
    Send,
    Spend,
    Settings,
}

impl Risk {
    /// Installs, deletes, sends, spends, and settings changes always wait for approval.
    pub fn needs_approval(self) -> bool {
        !matches!(self, Risk::Read)
    }

    pub fn id(self) -> &'static str {
        match self {
            Risk::Read => "read",
            Risk::Change => "change",
            Risk::Install => "install",
            Risk::Delete => "delete",
            Risk::Send => "send",
            Risk::Spend => "spend",
            Risk::Settings => "settings",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema for the arguments, given to the model for guided generation.
    pub parameters: &'static str,
    pub risk: Risk,
    pub macos: bool,
    pub windows: bool,
}

pub const TOOLS: &[Tool] = &[
    Tool { name: "system.default_browser", description: "Find the user's default web browser.", parameters: r#"{"type":"object","properties":{}}"#, risk: Risk::Read, macos: true, windows: true },
    Tool { name: "system.frontmost_app", description: "Find which app is in front.", parameters: r#"{"type":"object","properties":{}}"#, risk: Risk::Read, macos: true, windows: true },
    Tool {
        name: "knowledge.extensions",
        description: "Look up a well-regarded browser extension for a purpose (for example ad blocking) and the official store page for a given browser.",
        parameters: r#"{"type":"object","properties":{"purpose":{"type":"string"},"browser":{"type":"string"}},"required":["purpose"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "open.url",
        description: "Open a web address in the default browser.",
        parameters: r#"{"type":"object","properties":{"url":{"type":"string"}},"required":["url"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "open.app",
        description: "Open an installed app by name.",
        parameters: r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "open.settings",
        description: "Open a page of System Settings (macOS) or Settings (Windows), for example display, sound, wifi, bluetooth, keyboard, privacy.",
        parameters: r#"{"type":"object","properties":{"page":{"type":"string"}},"required":["page"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "shortcuts.run",
        description: "Run one of the user's Shortcuts by name (macOS).",
        parameters: r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "script.applescript",
        description: "Run an AppleScript the user can read first (macOS).",
        parameters: r#"{"type":"object","properties":{"source":{"type":"string"}},"required":["source"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "browser.open_tab",
        description: "Open a new tab with a web address in a specific browser.",
        parameters: r#"{"type":"object","properties":{"browser":{"type":"string"},"url":{"type":"string"}},"required":["url"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "files.list",
        description: "List files in a folder the user approved.",
        parameters: r#"{"type":"object","properties":{"folder":{"type":"string"}},"required":["folder"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "files.move",
        description: "Move or rename a file inside approved folders.",
        parameters: r#"{"type":"object","properties":{"from":{"type":"string"},"to":{"type":"string"}},"required":["from","to"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: true,
    },
    Tool {
        name: "files.make_folder",
        description: "Create a folder inside an approved folder.",
        parameters: r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: true,
    },
    Tool {
        name: "files.trash",
        description: "Move a file to the Trash or Recycle Bin (recoverable).",
        parameters: r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#,
        risk: Risk::Delete,
        macos: true,
        windows: true,
    },
    Tool {
        name: "shell.run",
        description: "Run an allowlisted, read-only shell command such as ls, pwd, df, date, uptime, sw_vers.",
        parameters: r#"{"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "screen.task",
        description: "Work on the user's screen step by step, like a person: read apps and web pages, find tabs, click, type, and check each result, until the task is done. Each action inside asks for approval where the permission mode says so.",
        parameters: r#"{"type":"object","properties":{"goal":{"type":"string"}},"required":["goal"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: false,
    },
    // Obvious mode's recipes (`obvious.rs`). No model is offered these: they run only from a request Obvious mode recognized.
    Tool {
        name: "lesson.start",
        description: "Teach a subject in the lesson window.",
        parameters: r#"{"type":"object","properties":{"topic":{"type":"string"}},"required":["topic"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: true,
    },
    Tool {
        name: "music.play",
        description: "Search Apple Music for a genre, an artist, a song or one of the user's playlists and play the best match (macOS).",
        parameters: r#"{"type":"object","properties":{"query":{"type":"string"},"kind":{"type":"string"},"artist":{"type":"string"},"label":{"type":"string"}},"required":["query"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "music.control",
        description: "Pause or resume Apple Music, or skip to the next or the previous song (macOS).",
        parameters: r#"{"type":"object","properties":{"action":{"type":"string"}},"required":["action"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "volume.set",
        description: "Set the sound volume to a level from 0 to 100, turn it up or down a step, or mute or unmute it (macOS).",
        parameters: r#"{"type":"object","properties":{"level":{"type":"string"},"change":{"type":"string"}}}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "text.write",
        description: "Write a short text with the on-device model and type it where the caret is, or copy it when nothing takes text. Never sends it (macOS).",
        parameters: r#"{"type":"object","properties":{"task":{"type":"string"},"request":{"type":"string"},"language":{"type":"string"}},"required":["task","request"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "answer.compute",
        description: "Work out a question with one certain answer: arithmetic, percentages, units, dates, the time in a city, a spelling (macOS).",
        parameters: r#"{"type":"object","properties":{"question":{"type":"string"}},"required":["question"]}"#,
        risk: Risk::Read,
        macos: true,
        windows: false,
    },
    Tool {
        name: "system.quick",
        description: "Turn dark mode on or off, save a screenshot, or lock the screen (macOS).",
        parameters: r#"{"type":"object","properties":{"action":{"type":"string"}},"required":["action"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "note.add",
        description: "Make a new note in Notes (macOS).",
        parameters: r#"{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "reminder.add",
        description: "Add a reminder to the default list in Reminders (macOS).",
        parameters: r#"{"type":"object","properties":{"what":{"type":"string"},"when":{"type":"string"}},"required":["what"]}"#,
        risk: Risk::Change,
        macos: true,
        windows: false,
    },
    Tool {
        name: "handoff.install",
        description: "Hand an installation to the user: FlowShip opens the official page and the user clicks Install themselves.",
        parameters: r#"{"type":"object","properties":{"what":{"type":"string"},"url":{"type":"string"}},"required":["what"]}"#,
        risk: Risk::Install,
        macos: true,
        windows: true,
    },
];

/// The tools a model may plan with. Obvious mode's recipes are left out:
/// they run only from a request Obvious mode recognized, so what a planner
/// is offered is what it was offered before.
pub fn planner_tools() -> impl Iterator<Item = &'static Tool> {
    // Lessons and Obvious mode's recipes are recognised from the words, never planned by a model.
    TOOLS.iter().filter(|t| !crate::obvious::TOOLS.contains(&t.name) && t.name != "lesson.start")
}

pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

/// Commands `shell.run` may execute: read-only, no arguments that write.
pub const SHELL_ALLOWLIST: &[&str] = &["ls", "pwd", "df", "date", "uptime", "sw_vers", "whoami", "du", "cal", "hostname", "dir", "ver"];

pub fn shell_allowed(command: &str) -> bool {
    let cmd = command.trim();
    if cmd.is_empty() || cmd.contains([';', '&', '|', '>', '<', '`', '$', '\n']) {
        return false;
    }
    let program = cmd.split_whitespace().next().unwrap_or_default();
    SHELL_ALLOWLIST.contains(&program)
}

/* ---------------------------------------------------------- knowledge base */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recommendation {
    pub name: &'static str,
    pub url: &'static str,
    pub reason: &'static str,
}

/// Curated, offline recommendations, so a small on-device model never has to
/// invent store links. Each entry states why it was chosen. Store links were
/// checked on 2026-12-02 (Chrome Web Store, Edge Add-ons, Mac App Store, AMO).
pub fn recommend_extension(purpose: &str, browser: &str) -> Option<Recommendation> {
    let p = purpose.to_ascii_lowercase();
    let b = browser.to_ascii_lowercase();
    let ad_block = p.contains("ad") && (p.contains("block") || p.contains("blocker")) || p.contains("ublock");
    if !ad_block {
        return None;
    }
    let rec = if b.contains("safari") {
        // Verified 2026-12-02: listed in the Mac App Store since August 2025 (macOS 15+, Safari 18.6+).
        Recommendation {
            name: "uBlock Origin Lite",
            url: "https://apps.apple.com/app/id6745342698",
            reason: "Free and open source, from the author of uBlock Origin, distributed through the Mac App Store, and it blocks with declarative rules, so it uses no CPU while you browse.",
        }
    } else if b.contains("firefox") {
        Recommendation {
            name: "uBlock Origin",
            url: "https://addons.mozilla.org/firefox/addon/ublock-origin/",
            reason: "Open source, lightweight, no paid allowlisting of 'acceptable ads', and a Mozilla Recommended extension.",
        }
    } else if b.contains("edge") {
        Recommendation {
            name: "uBlock Origin Lite",
            url: "https://microsoftedge.microsoft.com/addons/detail/ublock-origin-lite/cimighlppcgcoapaliogpjjdehbnofhn",
            reason: "Open source, from the uBlock Origin author, built for the current extension platform, filters stay on the device.",
        }
    } else {
        // Chrome, Brave, Arc, Vivaldi, Opera and other Chromium browsers use the Chrome Web Store.
        Recommendation {
            name: "uBlock Origin Lite",
            url: "https://chromewebstore.google.com/detail/ublock-origin-lite/ddkjiahejlhfcafbddmgiahcphecmpfh",
            reason: "Open source, from the uBlock Origin author, built for Chrome's current extension platform, filters run on the device and it needs few permissions.",
        }
    };
    Some(rec)
}

/* ----------------------------------------------------------------- plans */

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepDraft {
    pub title: String,
    pub tool: String,
    pub args: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidStep {
    pub title: String,
    pub tool: &'static str,
    pub args: Vec<(String, String)>,
    pub risk: Risk,
    pub needs_approval: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanError {
    UnknownTool(String),
    NotOnThisSystem(String),
    ShellNotAllowed(String),
    Empty,
}

/// Validates a model-proposed plan: every tool must exist and be available on
/// this system, shell commands must be allowlisted, and risk comes from the catalog.
pub fn validate(steps: &[StepDraft], windows: bool) -> Result<Vec<ValidStep>, PlanError> {
    if steps.is_empty() {
        return Err(PlanError::Empty);
    }
    steps
        .iter()
        .map(|s| {
            let t = tool(&s.tool).ok_or_else(|| PlanError::UnknownTool(s.tool.clone()))?;
            if (windows && !t.windows) || (!windows && !t.macos) {
                return Err(PlanError::NotOnThisSystem(s.tool.clone()));
            }
            if t.name == "shell.run" {
                let cmd = s.args.iter().find(|(k, _)| k == "command").map(|(_, v)| v.as_str()).unwrap_or("");
                if !shell_allowed(cmd) {
                    return Err(PlanError::ShellNotAllowed(cmd.to_string()));
                }
            }
            Ok(ValidStep { title: s.title.clone(), tool: t.name, args: s.args.clone(), risk: t.risk, needs_approval: t.risk.needs_approval() })
        })
        .collect()
}

/// A deterministic plan for requests the planner recognizes without a model.
/// Used when no on-device model is available and as a safety net for the
/// documented acceptance test ("install the best ad blocker").
pub fn fallback_plan(request: &str) -> Option<Vec<StepDraft>> {
    let r = request.to_ascii_lowercase();
    let step =
        |title: &str, tool: &str, args: &[(&str, &str)]| StepDraft { title: title.to_string(), tool: tool.to_string(), args: args.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() };
    if (r.contains("ad block") || r.contains("adblock") || r.contains("ad-block") || r.contains("ad blocker")) && (r.contains("install") || r.contains("extension") || r.contains("add")) {
        return Some(vec![
            step("Find your default browser", "system.default_browser", &[]),
            step("Choose a well-regarded ad blocker for it", "knowledge.extensions", &[("purpose", "ad blocker"), ("browser", "{default_browser}")]),
            step("Open the official store page", "open.url", &[("url", "{recommendation.url}")]),
            step("Install it (you click Install in the store)", "handoff.install", &[("what", "{recommendation.name}"), ("url", "{recommendation.url}")]),
        ]);
    }
    if let Some(rest) = r.strip_prefix("open ") {
        let target = rest.trim().trim_end_matches('.');
        if target.contains('.') && !target.contains(' ') {
            let url = if target.starts_with("http") { target.to_string() } else { format!("https://{target}") };
            return Some(vec![StepDraft { title: format!("Open {target}"), tool: "open.url".into(), args: vec![("url".into(), url)] }]);
        }
        return Some(vec![StepDraft { title: format!("Open {target}"), tool: "open.app".into(), args: vec![("name".into(), target.to_string())] }]);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ad_blocker_acceptance_plan() {
        let plan = fallback_plan("Use my settings and install an extension that is the best ad blocker").expect("plan");
        let valid = validate(&plan, false).expect("valid");
        assert_eq!(valid[0].tool, "system.default_browser");
        assert_eq!(valid[2].tool, "open.url");
        let install = valid.last().unwrap();
        assert_eq!(install.risk, Risk::Install);
        assert!(install.needs_approval);
        assert!(valid[..3].iter().all(|s| !s.needs_approval));
        let rec = recommend_extension("ad blocker", "Safari").unwrap();
        assert!(rec.url.starts_with("https://apps.apple.com/"));
        assert!(!rec.reason.is_empty());
        assert!(recommend_extension("ad blocker", "Google Chrome").unwrap().url.contains("chromewebstore.google.com"));
    }

    #[test]
    fn risk_comes_from_the_catalog() {
        let plan = vec![StepDraft { title: "tidy".into(), tool: "files.trash".into(), args: vec![("path".into(), "~/Downloads/a.zip".into())] }];
        let v = validate(&plan, false).unwrap();
        assert_eq!(v[0].risk, Risk::Delete);
        assert!(v[0].needs_approval);
        assert!(validate(&[StepDraft { title: "x".into(), tool: "rm.rf".into(), args: vec![] }], false).is_err());
        assert!(validate(&[StepDraft { title: "x".into(), tool: "shortcuts.run".into(), args: vec![] }], true).is_err());
    }

    #[test]
    fn shell_allowlist_blocks_writes_and_chains() {
        assert!(shell_allowed("df -h"));
        assert!(!shell_allowed("rm -rf ~"));
        assert!(!shell_allowed("ls; rm x"));
        assert!(!shell_allowed("ls > out.txt"));
        assert!(!shell_allowed("echo $(whoami)"));
    }

    #[test]
    fn simple_open_requests() {
        let p = fallback_plan("open github.com").unwrap();
        assert_eq!(p[0].tool, "open.url");
        let p = fallback_plan("open Notes").unwrap();
        assert_eq!(p[0].tool, "open.app");
    }
}
