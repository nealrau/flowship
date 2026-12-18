//! The user's own yes on Windows (idea 9; not verified on hardware).
//!
//! macOS asks before an app reads Contacts, Safari history or the screen.
//! Windows asks nothing for a desktop app, so FlowShip asks itself, in plain
//! words, the first time for each: reading contact names, reading browser
//! history, and looking at the screen. The question goes through the approval
//! queue (`crate::approvals::ask`). What is kept (`answers`):
//!
//! - a yes, in `consent.json` in FlowShip's local data folder;
//! - the user's no for contacts or browser history, in the same file, until the
//!   user turns that source on again under What Flow knows (`turned_on`), so a
//!   rescan does not ask again;
//! - any other no, and no answer, for this run of FlowShip only.
//!
//! The contract's `ask` cannot tell the user's no from a withdrawn request or
//! the queue's stub, so until it can (`ask_user`), every no lasts this run
//! only. Until the queue is connected, `ask` answers no, and these three stay
//! off on Windows (fail closed).

use super::answers::{Answers, Known, lasting};
use flowship_core::approvals::{Choice, Outcome, Request, Source};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// What FlowShip asks about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Consent {
    Contacts,
    Browser,
    Screen,
}

impl Consent {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Consent::Contacts => "contacts",
            Consent::Browser => "browser",
            Consent::Screen => "screen",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Consent::Contacts => "Read the names in your Contacts folder?",
            Consent::Browser => "Read your browser history?",
            Consent::Screen => "Let Flow look at the screen?",
        }
    }

    pub(crate) fn detail(self) -> &'static str {
        match self {
            Consent::Contacts => "Flow keeps only first, last and nick names and companies, on this PC, so dictation spells them right. Never numbers, emails or addresses.",
            Consent::Browser => "Flow keeps only site names and addresses, on this PC, so it knows the sites you use. Page titles are read to find a site's name, then dropped.",
            Consent::Screen => "Flow captures only the window it is working in and reads its text on this PC. Windows does not ask for this, so FlowShip does.",
        }
    }

    /// The user can turn this source on again (People and Sites under What
    /// Flow knows), which is when a kept no is forgotten.
    fn has_switch(self) -> bool {
        matches!(self, Consent::Contacts | Consent::Browser)
    }

    /// What the user reads when the answer was no.
    pub(crate) fn not_allowed(self) -> &'static str {
        match self {
            Consent::Contacts => "Contact names were not read, because that is not allowed on this PC. To be asked again, turn People off and on under What Flow knows.",
            Consent::Browser => "Browser history was not read, because that is not allowed on this PC. To be asked again, turn Sites off and on under What Flow knows.",
            Consent::Screen => "Flow did not look at the screen, because that is not allowed. Flow asks again the next time FlowShip starts.",
        }
    }
}

/// The consent a knowledge scan needs, by source id.
pub(crate) fn for_scan(source: &str) -> Option<Consent> {
    match source {
        "contacts" => Some(Consent::Contacts),
        "browser" => Some(Consent::Browser),
        _ => None,
    }
}

/// Answers of this run that are not kept in the file.
static SESSION_NO: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// One change to the answers at a time.
static CHANGING: Mutex<()> = Mutex::new(());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn file() -> PathBuf {
    crate::paths::Paths::detect().data.join("consent.json")
}

/// The keys allowed and the keys the user said no to, from the file's text.
pub(crate) fn parse(text: &str) -> (Vec<String>, Vec<String>) {
    let value = serde_json::from_str::<serde_json::Value>(text).ok();
    let list = |name: &str| -> Vec<String> {
        value.as_ref().and_then(|v| v.get(name)).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|k| k.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    (list("allowed"), list("denied"))
}

/// The file's text for kept answers.
pub(crate) fn render(answers: &Answers) -> String {
    serde_json::json!({ "allowed": answers.allowed, "denied": answers.denied }).to_string()
}

fn load() -> Answers {
    let (allowed, denied) = std::fs::read_to_string(file()).map(|t| parse(&t)).unwrap_or_default();
    Answers { allowed, denied, session_no: lock(&SESSION_NO).clone() }
}

fn save(answers: &Answers) {
    lock(&SESSION_NO).clone_from(&answers.session_no);
    let path = file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, render(answers)) {
        log::warn!("consent: could not save the answer: {e}");
    }
}

pub(crate) fn granted(what: Consent) -> bool {
    load().known(what.key()) == Known::Yes
}

/// The queue's answer, and whether the user gave it. The contract's `ask`
/// returns the outcome only: a withdrawn request and the stub also answer
/// `Denied`, so no `Denied` counts as the user's here. builder-ghost's queue
/// reports it (`Answer.by_user`); this is the one place to use that once it
/// is part of the contract.
async fn ask_user(app: &tauri::AppHandle, request: Request, wait: Duration) -> (Outcome, bool) {
    let outcome = crate::approvals::ask(app, request, wait).await;
    (outcome, outcome == Outcome::Allowed)
}

/// True when the user has said yes before, or says yes now. A no that is
/// known asks nothing.
pub(crate) async fn ask_once(app: &tauri::AppHandle, what: Consent) -> bool {
    match load().known(what.key()) {
        Known::Yes => return true,
        Known::No => return false,
        Known::Ask => {}
    }
    let request = Request {
        id: format!("consent-{}-{}", what.key(), uuid::Uuid::new_v4()),
        source: Source::Agent,
        title: what.title().into(),
        detail: what.detail().into(),
        app: None,
        scope: flowship_core::approvals::Scope::person(format!("consent-{}", what.key())),
        choices: vec![Choice::Allow, Choice::Deny],
        click_only: false,
    };
    let (outcome, by_user) = ask_user(app, request, Duration::from_secs(120)).await;
    let yes = outcome == Outcome::Allowed;
    let _changing = lock(&CHANGING);
    let mut answers = load();
    answers.answer(what.key(), yes, lasting(yes, by_user, what.has_switch()));
    save(&answers);
    yes
}

/// A source was turned on again under What Flow knows: its no is forgotten,
/// so the next scan asks again.
pub(crate) fn turned_on(source: &str) {
    let Some(what) = for_scan(source) else { return };
    let _changing = lock(&CHANGING);
    let mut answers = load();
    let had_session_no = answers.session_no.iter().any(|k| k == what.key());
    if answers.forget_no(what.key()) || had_session_no {
        save(&answers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_file() {
        assert_eq!(parse(r#"{"allowed":["contacts","screen"]}"#), (vec!["contacts".to_string(), "screen".to_string()], Vec::new()));
        assert_eq!(parse(r#"{"allowed":[],"denied":["browser"]}"#), (Vec::new(), vec!["browser".to_string()]));
        assert_eq!(parse("not json"), (Vec::new(), Vec::new()));
        assert_eq!(parse("{}"), (Vec::new(), Vec::new()));
        let kept = Answers { allowed: vec!["screen".into()], denied: vec!["contacts".into()], session_no: vec!["browser".into()] };
        assert_eq!(parse(&render(&kept)), (vec!["screen".to_string()], vec!["contacts".to_string()]), "a no of this run is not written");
        assert_eq!(for_scan("browser"), Some(Consent::Browser));
        assert_eq!(for_scan("apps"), None);
        assert!(Consent::Contacts.has_switch() && Consent::Browser.has_switch() && !Consent::Screen.has_switch());
    }
}
