//! Agent permission modes: when Flow pauses for the user's OK.
//!
//! * Manual: every step waits for approval.
//! * Auto: a local classifier runs steps it can show are safe and pauses for
//!   anything that installs, deletes, sends, spends, changes settings, or that
//!   it cannot judge. When unsure, it pauses.
//! * Rogue: nothing pauses (like bypassing permissions).
//! * Custom: the user's own rules per kind of step, plus trusted folders and sites.
//!
//! Hard limits hold in every mode, Rogue included: Flow never types or reads
//! passwords and never asks for administrator rights. Those steps are blocked.

use crate::agent::{Risk, ValidStep};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionMode {
    Manual,
    Auto,
    Rogue,
    Custom,
}

impl PermissionMode {
    pub fn parse(s: &str) -> PermissionMode {
        match s {
            "manual" => PermissionMode::Manual,
            "rogue" => PermissionMode::Rogue,
            "custom" => PermissionMode::Custom,
            _ => PermissionMode::Auto,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            PermissionMode::Manual => "manual",
            PermissionMode::Auto => "auto",
            PermissionMode::Rogue => "rogue",
            PermissionMode::Custom => "custom",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Ask,
    Allow,
}

/// The user's own rules for Custom mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomRules {
    pub read: Rule,
    pub change: Rule,
    pub install: Rule,
    pub delete: Rule,
    pub send: Rule,
    pub spend: Rule,
    pub settings: Rule,
    /// File changes inside these folders run without asking.
    pub trusted_folders: Vec<String>,
    /// Pages on these sites open without asking.
    pub trusted_sites: Vec<String>,
    /// Tools that always ask, whatever the rules above say.
    pub always_ask_tools: Vec<String>,
}

impl Default for CustomRules {
    fn default() -> Self {
        CustomRules {
            read: Rule::Allow,
            change: Rule::Ask,
            install: Rule::Ask,
            delete: Rule::Ask,
            send: Rule::Ask,
            spend: Rule::Ask,
            settings: Rule::Ask,
            trusted_folders: Vec::new(),
            trusted_sites: Vec::new(),
            always_ask_tools: Vec::new(),
        }
    }
}

impl CustomRules {
    fn rule_for(&self, risk: Risk) -> Rule {
        match risk {
            Risk::Read => self.read,
            Risk::Change => self.change,
            Risk::Install => self.install,
            Risk::Delete => self.delete,
            Risk::Send => self.send,
            Risk::Spend => self.spend,
            Risk::Settings => self.settings,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Runs without asking. The reason is shown in the plan.
    Run(String),
    /// Waits for the user's OK. The reason is shown on the approval card.
    Pause(String),
    /// Never runs, in any mode.
    Block(String),
}

impl Verdict {
    pub fn reason(&self) -> &str {
        match self {
            Verdict::Run(r) | Verdict::Pause(r) | Verdict::Block(r) => r,
        }
    }
    pub fn pauses(&self) -> bool {
        matches!(self, Verdict::Pause(_))
    }
}

fn arg<'a>(step: &'a ValidStep, key: &str) -> &'a str {
    step.args
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

/// Tools that can type, script, or run commands. Only these can reach a password
/// or administrator rights; opening a page or an app that mentions passwords is fine.
const ACTING_TOOLS: &[&str] = &["script.applescript", "shell.run", "shortcuts.run"];

/// Steps no mode may run.
fn hard_limit(step: &ValidStep) -> Option<String> {
    if !ACTING_TOOLS.contains(&step.tool) {
        return None;
    }
    let text = step
        .args
        .iter()
        .map(|(_, v)| v.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    if text.contains("password") || text.contains("passcode") || text.contains("keychain") {
        return Some("Flow never types, reads, or changes passwords.".into());
    }
    if text.contains("administrator privileges")
        || text.contains("sudo ")
        || text.starts_with("sudo")
    {
        return Some("Flow never asks for administrator rights.".into());
    }
    if step.tool == "shell.run" && !crate::agent::shell_allowed(arg(step, "command")) {
        return Some("That command is not on the read-only list Flow may run.".into());
    }
    None
}

fn host_of(url: &str) -> Option<String> {
    let lower = url.trim().to_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?.split(':').next()?;
    Some(host.trim_start_matches("www.").to_string())
}

fn site_trusted(url: &str, sites: &[String]) -> bool {
    host_of(url).is_some_and(|h| {
        sites.iter().any(|s| {
            let s = s.trim().trim_start_matches("www.").to_lowercase();
            !s.is_empty() && (h == s || h.ends_with(&format!(".{s}")))
        })
    })
}

fn in_folder(path: &str, folders: &[String]) -> bool {
    let p = path.trim();
    folders.iter().any(|f| {
        let f = f.trim().trim_end_matches('/');
        !f.is_empty() && (p == f || p.starts_with(&format!("{f}/")))
    })
}

const RISKY_SCRIPT_WORDS: &[(&str, &str)] = &[
    ("delete", "deletes something"),
    ("remove", "removes something"),
    ("empty trash", "empties the Trash"),
    ("move to trash", "moves things to the Trash"),
    ("shut down", "shuts the Mac down"),
    ("restart", "restarts the Mac"),
    ("log out", "logs you out"),
    ("quit", "quits an app"),
    ("send", "sends something"),
    ("mail", "uses Mail"),
    ("message", "uses Messages"),
    ("purchase", "buys something"),
    ("buy", "buys something"),
    ("do shell script", "runs shell commands"),
    ("keystroke", "types keys for you"),
    ("key code", "types keys for you"),
    ("click", "clicks for you"),
    ("system settings", "changes System Settings"),
    ("system preferences", "changes System Settings"),
    ("set volume", "changes the volume"),
];

/// Auto mode's classifier: run what is clearly safe, pause for the rest.
pub fn classify_auto(step: &ValidStep) -> Verdict {
    match step.risk {
        Risk::Read => {
            if matches!(step.tool, "open.url" | "browser.open_tab")
                && host_of(arg(step, "url")).is_none()
            {
                return Verdict::Pause(
                    "That address is not a normal web page, so Flow checks with you first.".into(),
                );
            }
            Verdict::Run("Only looks something up or opens something you can close. Nothing on your Mac changes.".into())
        }
        Risk::Change => match step.tool {
            "files.move" | "files.make_folder" => Verdict::Run(
                "A small change inside a folder you approved, and Undo can reverse it.".into(),
            ),
            "script.applescript" => {
                let src = arg(step, "source").to_lowercase();
                if let Some((_, what)) = RISKY_SCRIPT_WORDS.iter().find(|(w, _)| src.contains(w)) {
                    return Verdict::Pause(format!(
                        "This script {what}, so Flow checks with you first."
                    ));
                }
                let only_safe = src
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .all(|l| {
                        l.starts_with("tell application")
                            || l.starts_with("end tell")
                            || l.starts_with("activate")
                            || l.starts_with("open location")
                            || l.starts_with("display notification")
                            || l.starts_with("reopen")
                    });
                if only_safe {
                    Verdict::Run("The script only opens or brings an app forward.".into())
                } else {
                    Verdict::Pause("Flow cannot tell everything this script does, so it checks with you first.".into())
                }
            }
            "shortcuts.run" => Verdict::Pause(
                "Shortcuts can do anything they are built to do, so Flow checks with you first."
                    .into(),
            ),
            _ => Verdict::Pause(
                "Flow is not sure this change is safe, so it checks with you first.".into(),
            ),
        },
        Risk::Install => Verdict::Pause("Installing software changes your Mac.".into()),
        Risk::Delete => {
            Verdict::Pause("Deleting is hard to take back, even from the Trash.".into())
        }
        Risk::Send => Verdict::Pause("Sending reaches other people and cannot be unsent.".into()),
        Risk::Spend => Verdict::Pause("Spending money always needs your OK.".into()),
        Risk::Settings => Verdict::Pause("Changing settings changes how your Mac works.".into()),
    }
}

fn risk_words(r: Risk) -> &'static str {
    match r {
        Risk::Read => "look-up",
        Risk::Change => "change",
        Risk::Install => "install",
        Risk::Delete => "delete",
        Risk::Send => "send",
        Risk::Spend => "spend",
        Risk::Settings => "settings",
    }
}

/// Decides whether a validated step runs, pauses, or is blocked under a mode.
pub fn decide(step: &ValidStep, mode: PermissionMode, rules: &CustomRules) -> Verdict {
    if let Some(reason) = hard_limit(step) {
        return Verdict::Block(reason);
    }
    match mode {
        PermissionMode::Manual => Verdict::Pause("Manual mode asks before every step.".into()),
        PermissionMode::Rogue => Verdict::Run("Rogue mode runs every step without pausing.".into()),
        PermissionMode::Auto => classify_auto(step),
        PermissionMode::Custom => {
            if rules.always_ask_tools.iter().any(|t| t == step.tool) {
                return Verdict::Pause(
                    "Your custom rules always ask before this kind of step.".into(),
                );
            }
            if step.tool.starts_with("files.") {
                let paths = [
                    arg(step, "path"),
                    arg(step, "from"),
                    arg(step, "to"),
                    arg(step, "folder"),
                ];
                let used: Vec<&str> = paths.into_iter().filter(|p| !p.is_empty()).collect();
                if !used.is_empty() && used.iter().all(|p| in_folder(p, &rules.trusted_folders)) {
                    return Verdict::Run("Inside a folder your custom rules trust.".into());
                }
            }
            if matches!(
                step.tool,
                "open.url" | "browser.open_tab" | "handoff.install"
            ) && site_trusted(arg(step, "url"), &rules.trusted_sites)
                && step.risk == Risk::Read
            {
                return Verdict::Run("A site your custom rules trust.".into());
            }
            match rules.rule_for(step.risk) {
                Rule::Allow => Verdict::Run(format!(
                    "Your custom rules allow {} steps without asking.",
                    risk_words(step.risk)
                )),
                Rule::Ask => Verdict::Pause(format!(
                    "Your custom rules ask before {} steps.",
                    risk_words(step.risk)
                )),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(tool: &'static str, risk: Risk, args: &[(&str, &str)]) -> ValidStep {
        ValidStep {
            title: tool.to_string(),
            tool,
            args: args
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            risk,
            needs_approval: risk.needs_approval(),
        }
    }

    #[test]
    fn manual_pauses_everything_and_rogue_runs_everything() {
        let read = step("system.default_browser", Risk::Read, &[]);
        let install = step(
            "handoff.install",
            Risk::Install,
            &[("url", "https://example.com")],
        );
        let r = CustomRules::default();
        assert!(decide(&read, PermissionMode::Manual, &r).pauses());
        assert!(decide(&install, PermissionMode::Manual, &r).pauses());
        assert!(matches!(
            decide(&read, PermissionMode::Rogue, &r),
            Verdict::Run(_)
        ));
        assert!(matches!(
            decide(&install, PermissionMode::Rogue, &r),
            Verdict::Run(_)
        ));
    }

    #[test]
    fn auto_runs_safe_steps_and_pauses_risky_ones() {
        let r = CustomRules::default();
        let open = step(
            "open.url",
            Risk::Read,
            &[("url", "https://chromewebstore.google.com/detail/x")],
        );
        let weird = step("open.url", Risk::Read, &[("url", "file:///etc/hosts")]);
        let mv = step(
            "files.move",
            Risk::Change,
            &[
                ("from", "/Users/a/Downloads/x.png"),
                ("to", "/Users/a/Downloads/Shots/x.png"),
            ],
        );
        let trash = step(
            "files.trash",
            Risk::Delete,
            &[("path", "/Users/a/Downloads/x.png")],
        );
        let install = step("handoff.install", Risk::Install, &[]);
        let script_ok = step(
            "script.applescript",
            Risk::Change,
            &[("source", "tell application \"Safari\"\nactivate\nend tell")],
        );
        let script_risky = step(
            "script.applescript",
            Risk::Change,
            &[("source", "tell application \"Finder\" to delete file \"x\"")],
        );
        assert!(matches!(
            decide(&open, PermissionMode::Auto, &r),
            Verdict::Run(_)
        ));
        assert!(decide(&weird, PermissionMode::Auto, &r).pauses());
        assert!(matches!(
            decide(&mv, PermissionMode::Auto, &r),
            Verdict::Run(_)
        ));
        assert!(decide(&trash, PermissionMode::Auto, &r).pauses());
        assert!(decide(&install, PermissionMode::Auto, &r).pauses());
        assert!(matches!(
            decide(&script_ok, PermissionMode::Auto, &r),
            Verdict::Run(_)
        ));
        let v = decide(&script_risky, PermissionMode::Auto, &r);
        assert!(v.pauses());
        assert!(v.reason().contains("deletes"));
    }

    #[test]
    fn custom_rules_trust_folders_and_sites() {
        let rules = CustomRules {
            trusted_folders: vec!["/Users/a/Downloads".into()],
            trusted_sites: vec!["github.com".into()],
            delete: Rule::Allow,
            ..CustomRules::default()
        };
        let mv_in = step(
            "files.move",
            Risk::Change,
            &[
                ("from", "/Users/a/Downloads/x"),
                ("to", "/Users/a/Downloads/y"),
            ],
        );
        let mv_out = step(
            "files.move",
            Risk::Change,
            &[
                ("from", "/Users/a/Downloads/x"),
                ("to", "/Users/a/Documents/y"),
            ],
        );
        let site = step(
            "open.url",
            Risk::Read,
            &[("url", "https://docs.github.com/en")],
        );
        let trash = step(
            "files.trash",
            Risk::Delete,
            &[("path", "/Users/a/Desktop/x")],
        );
        assert!(matches!(
            decide(&mv_in, PermissionMode::Custom, &rules),
            Verdict::Run(_)
        ));
        assert!(decide(&mv_out, PermissionMode::Custom, &rules).pauses());
        assert!(matches!(
            decide(&site, PermissionMode::Custom, &rules),
            Verdict::Run(_)
        ));
        assert!(matches!(
            decide(&trash, PermissionMode::Custom, &rules),
            Verdict::Run(_)
        ));
        let ask_shortcuts = CustomRules {
            always_ask_tools: vec!["open.url".into()],
            ..rules
        };
        assert!(decide(&site, PermissionMode::Custom, &ask_shortcuts).pauses());
    }

    #[test]
    fn hard_limits_hold_in_every_mode() {
        let pw = step(
            "script.applescript",
            Risk::Change,
            &[(
                "source",
                "tell application \"System Events\" to keystroke \"my password\"",
            )],
        );
        let admin = step(
            "script.applescript",
            Risk::Change,
            &[(
                "source",
                "do shell script \"rm x\" with administrator privileges",
            )],
        );
        for mode in [
            PermissionMode::Manual,
            PermissionMode::Auto,
            PermissionMode::Rogue,
            PermissionMode::Custom,
        ] {
            assert!(matches!(
                decide(&pw, mode, &CustomRules::default()),
                Verdict::Block(_)
            ));
            assert!(matches!(
                decide(&admin, mode, &CustomRules::default()),
                Verdict::Block(_)
            ));
        }
        let page = step(
            "open.url",
            Risk::Read,
            &[(
                "url",
                "https://support.apple.com/guide/passwords/welcome/mac",
            )],
        );
        assert!(matches!(
            decide(&page, PermissionMode::Auto, &CustomRules::default()),
            Verdict::Run(_)
        ));
        assert_eq!(PermissionMode::parse("rogue"), PermissionMode::Rogue);
        assert_eq!(PermissionMode::parse("anything"), PermissionMode::Auto);
    }
}
