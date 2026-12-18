//! Personal data and the cloud, app side: asks before a task sends personal items to a cloud model (idea 14). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. The rules live in `flowship_core::disclosure`.
//!
//! Personal items reach a cloud request only through this module: what Flow
//! knows about the names a request mentions, the folder paths Agent may use
//! (to the remote planner), and what the user dictated just before the wake
//! word with the app and window it went into (to a screen task). On the
//! device they go along as before. For the cloud, the user is asked first
//! through the approval queue (`approvals::ask`, `Source::Disclosure`), with
//! the items in plain words; a denial, or no answer, sends the task without
//! them. An answer holds for the same items to the same model for ten
//! minutes, so a plan and the task it starts ask once; another provider asks
//! again.
//!
//! Also here: the data map, which says for each source what Flow reads,
//! where it keeps it, and whether it can leave the device (`docs/privacy.md`
//! matches it, checked by `scripts/check-privacy-doc.mjs`).

use crate::settings::privacy::CloudNames;
use crate::state::AppState;
use flowship_core::approvals::{Choice, Outcome, Request, Source};
use flowship_core::disclosure::{self as core, Decision, Item, ItemKind};
use flowship_core::known::Known;
use serde::Serialize;
use serde_json::Value;
use std::future::Future;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// How long one answer holds for the same items to the same model.
const REMEMBER: Duration = Duration::from_secs(10 * 60);

/// One personal item and what would be sent for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Personal {
    pub item: Item,
    pub line: String,
}

impl Personal {
    pub fn known(k: &Known) -> Personal {
        Personal { item: Item::known(k), line: crate::knowledge::describe(k) }
    }

    pub fn folder(path: &str) -> Personal {
        Personal { item: Item { kind: ItemKind::Folder, name: path.to_string() }, line: path.to_string() }
    }
}

/// Lines for a model on this device. They never leave it.
pub fn local_lines(items: &[Known]) -> Vec<String> {
    items.iter().map(crate::knowledge::describe).collect()
}

static DECIDED: Mutex<Vec<(String, Decision, Instant)>> = Mutex::new(Vec::new());

fn remembered(key: &str) -> Option<Decision> {
    let mut d = DECIDED.lock().unwrap_or_else(|e| e.into_inner());
    d.retain(|(_, _, at)| at.elapsed() < REMEMBER);
    d.iter().find(|(k, _, _)| k == key).map(|(_, decision, _)| *decision)
}

fn remember(key: String, decision: Decision) {
    let mut d = DECIDED.lock().unwrap_or_else(|e| e.into_inner());
    d.retain(|(k, _, at)| *k != key && at.elapsed() < REMEMBER);
    d.push((key, decision, Instant::now()));
}

/// Where a request goes and who answers there.
#[derive(Clone, Debug)]
pub struct Target<'a> {
    pub base_url: &'a str,
    /// In words, for the question: "claude-sonnet on Anthropic".
    pub model: &'a str,
    /// Groups the questions one "Allow All" answers (a plan, a task).
    pub scope: &'a str,
    /// Where the request came from. For one the always-on listener heard,
    /// only the person's own answer to this question counts: no standing
    /// "Always send", no remembered answer, no "Allow All", and the answer
    /// is not kept afterwards.
    pub origin: flowship_core::listen::Origin,
}

/// The gate itself, with the question passed in so tests can answer it.
/// Returns the items to send and the decision, if one was needed.
pub async fn gate<F, Fut>(items: &[Personal], target: &Target<'_>, choice: CloudNames, ask: F) -> (Vec<Personal>, Option<Decision>)
where
    F: FnOnce(Request) -> Fut,
    Fut: Future<Output = Outcome>,
{
    let destination = core::destination(target.base_url);
    if !core::must_ask(destination, items.len()) {
        return (core::to_send(destination, items, None), None);
    }
    let listed: Vec<Item> = items.iter().map(|p| p.item.clone()).collect();
    let key = core::memory_key(&listed, target.base_url, target.model);
    // An earlier answer stands in for the person only for their own request.
    let standing = target.origin.may_use_standing_answers();
    let decision = match choice {
        CloudNames::Never => Decision::Denied,
        CloudNames::Always if standing => Decision::Allowed,
        CloudNames::Ask | CloudNames::Always => match remembered(&key).filter(|_| standing) {
            Some(d) => d,
            None => {
                let (title, detail) = core::question(&listed, target.model);
                let mut choices = vec![Choice::Allow, Choice::Deny];
                // The person's own request may keep its answer for this provider ("Always for Anthropic").
                if standing {
                    choices.push(Choice::AllowAlways);
                }
                let request = Request {
                    id: crate::db::new_id(),
                    source: Source::Disclosure,
                    title,
                    detail,
                    app: None,
                    scope: flowship_core::approvals::Scope::of(target.origin, target.scope),
                    choices,
                    click_only: false,
                };
                // A timeout counts as a no: the task goes without the items.
                let d = if ask(request).await == Outcome::Allowed { Decision::Allowed } else { Decision::Denied };
                if standing {
                    remember(key, d);
                }
                d
            }
        },
    };
    (core::to_send(destination, items, Some(decision)), Some(decision))
}

/// The host a request goes to, as "api.anthropic.com": what an "Always" answer is kept for.
pub fn provider_host(base_url: &str) -> String {
    base_url.split("://").nth(1).unwrap_or(base_url).split(['/', '?', '#']).next().unwrap_or_default().split('@').next_back().unwrap_or_default().to_ascii_lowercase()
}

/// The kind of an item as an "Always" answer keeps it: "person", "site", "app", "place", "dictated", "window", "folder".
pub fn kind_word(kind: ItemKind) -> String {
    match kind {
        ItemKind::Known(k) => k.id().to_string(),
        ItemKind::Dictated => "dictated".into(),
        ItemKind::Window => "window".into(),
        ItemKind::Folder => "folder".into(),
    }
}

/// Every item is of a kind the person said "Always" to for this provider. Never for a heard request.
pub fn always_covers(always: &[crate::settings::privacy::AlwaysSend], items: &[Personal], target: &Target<'_>) -> bool {
    let host = provider_host(target.base_url);
    target.origin.may_use_standing_answers() && !items.is_empty() && items.iter().all(|p| always.iter().any(|a| a.provider == host && a.kind == kind_word(p.item.kind)))
}

/// The settings after an "Always for <provider>" answer about these items.
pub fn with_always(mut privacy: crate::settings::privacy::PrivacySettings, items: &[Personal], base_url: &str) -> crate::settings::privacy::PrivacySettings {
    let provider = provider_host(base_url);
    for p in items {
        let kind = kind_word(p.item.kind);
        if !privacy.always_send.iter().any(|a| a.provider == provider && a.kind == kind) {
            privacy.always_send.push(crate::settings::privacy::AlwaysSend { provider: provider.clone(), kind });
        }
    }
    privacy
}

/// The gate with the user's setting and the approval queue.
async fn gate_app(app: &AppHandle, items: &[Personal], target: &Target<'_>) -> Vec<Personal> {
    if items.is_empty() {
        return Vec::new();
    }
    let privacy = app.try_state::<AppState>().map(|s| s.settings.get().privacy).unwrap_or_default();
    // A standing "Always for <provider>" answer covers these items: sent without asking (Never still wins).
    let choice = match privacy.cloud_names {
        CloudNames::Ask if always_covers(&privacy.always_send, items, target) => CloudNames::Always,
        other => other,
    };
    let ask_app = app.clone();
    let (save_items, base_url) = (items.to_vec(), target.base_url.to_string());
    let (sent, decision) = gate(items, target, choice, |request| async move {
        let id = request.id.clone();
        let outcome = crate::approvals::ask(&ask_app, request, crate::approvals::DEFAULT_WAIT).await;
        // "Always for <provider>": kept in Settings, Privacy, where it can be removed.
        if outcome == Outcome::Allowed
            && crate::approvals::chose_always(&id)
            && let Some(state) = ask_app.try_state::<AppState>()
        {
            let privacy = with_always(state.settings.get().privacy, &save_items, &base_url);
            match serde_json::to_value(&privacy) {
                Ok(value) => {
                    if let Err(e) = state.settings.apply_patch(&serde_json::json!({ "privacy": value })) {
                        log::warn!("disclosure: could not keep the Always answer: {e}");
                    }
                }
                Err(e) => log::warn!("disclosure: could not keep the Always answer: {e}"),
            }
        }
        outcome
    })
    .await;
    match decision {
        Some(Decision::Allowed) => log::info!("disclosure: the user allowed {} item(s)", sent.len()),
        Some(Decision::Denied) => log::info!("disclosure: {} item(s) stay on this device", items.len()),
        None => {}
    }
    sent
}

/// The lines about known names a request may carry to the model at
/// `target`, after asking the user when that model is in the cloud.
pub async fn lines_for(app: &AppHandle, items: &[Known], target: &Target<'_>) -> Vec<String> {
    let personal: Vec<Personal> = items.iter().map(Personal::known).collect();
    gate_app(app, &personal, target).await.into_iter().map(|p| p.line).collect()
}

/// The remote planner's parameters after the gate: the known names and the
/// approved folder paths go along only when allowed.
pub fn apply_to_params(params: &Value, sent: &[Personal]) -> Value {
    let mut out = params.clone();
    let known: Vec<&str> = sent.iter().filter(|p| matches!(p.item.kind, ItemKind::Known(_))).map(|p| p.line.as_str()).collect();
    let folders: Vec<&str> = sent.iter().filter(|p| p.item.kind == ItemKind::Folder).map(|p| p.line.as_str()).collect();
    if let Some(ctx) = out.get_mut("context").and_then(Value::as_object_mut) {
        if known.is_empty() {
            ctx.remove("known");
        } else {
            ctx.insert("known".into(), serde_json::json!(known));
        }
        if ctx.contains_key("approvedFolders") {
            ctx.insert("approvedFolders".into(), serde_json::json!(folders));
        }
    }
    out
}

/// The personal items of planner parameters: the known names and the approved folders.
pub fn params_items(items: &[Known], folders: &[String]) -> Vec<Personal> {
    items.iter().map(Personal::known).chain(folders.iter().map(|f| Personal::folder(f))).collect()
}

/// The remote planner's parameters: what Flow knows about the request and
/// the approved folder paths go along only if the user allowed it (the
/// on-device planner keeps all of it).
pub async fn for_remote(app: &AppHandle, params: &Value, items: &[Known], folders: &[String], target: &Target<'_>) -> Value {
    let sent = gate_app(app, &params_items(items, folders), target).await;
    apply_to_params(params, &sent)
}

/// What a wake word request carries about the dictation before it (the text,
/// the app and window): to a cloud screen task only after the user says yes.
/// Returns the context to keep, or None.
pub async fn context_for(app: &AppHandle, context: &str, target: &Target<'_>) -> Option<String> {
    let items = context_items(context);
    let sent = gate_app(app, &items, target).await;
    (!sent.is_empty()).then(|| context.to_string())
}

/// The items in a wake word context (`wake::context_for`): the dictated text and where it went.
pub fn context_items(context: &str) -> Vec<Personal> {
    let text = context.split("\"\"\"\n").nth(1).and_then(|r| r.split("\n\"\"\"").next()).unwrap_or_default();
    let place = context.split("dictated this text into ").nth(1).and_then(|r| r.split(", where it is now").next()).unwrap_or_default();
    vec![
        Personal { item: Item { kind: ItemKind::Dictated, name: core::excerpt(text) }, line: context.to_string() },
        Personal { item: Item { kind: ItemKind::Window, name: place.to_string() }, line: String::new() },
    ]
}

/* --------------------------------------------------------------- data map */

/// Whether a source's data can leave the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Leaves {
    /// Never: it is used on this device only.
    Never,
    /// Only after the user says yes, for a task on a cloud model.
    AsksFirst,
    /// With the task the user asked for, to the provider of their key.
    WithYourTask,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSource {
    pub id: &'static str,
    pub name: &'static str,
    /// What Flow reads, in plain words.
    pub reads: &'static str,
    /// Where it is kept, with the path.
    pub kept: String,
    pub leaves: Leaves,
    /// One sentence on when it leaves, if it can.
    pub note: String,
}

/// Every source of personal data, what is read, where it is kept, and whether it can leave the device.
pub fn data_map(database: &str, audio: &str) -> Vec<DataSource> {
    let db = |what: &str| format!("{what}, in FlowShip's database on this device ({database})");
    vec![
        DataSource {
            id: "contacts",
            name: "Contacts",
            reads: "First, last, nick and company names. Never numbers, emails, addresses, or notes.",
            kept: db("Names only"),
            leaves: Leaves::AsksFirst,
            note: "A name your request mentions goes to a cloud model only after you say yes.".into(),
        },
        DataSource {
            id: "apps",
            name: "Apps",
            reads: "The names of the apps installed on this computer.",
            kept: db("App names"),
            leaves: Leaves::AsksFirst,
            note: "Only after you say yes, and only the apps a request mentions.".into(),
        },
        DataSource {
            id: "folders",
            name: "Folders",
            reads: "Folder names, and the names in file names, in the folders you approve and the folders Agent may use, looked at again every 20 minutes. Never what is inside your files.",
            kept: db("Folder names and paths, and names from file names with the folder they are in"),
            leaves: Leaves::AsksFirst,
            note: "Only after you say yes: the folders a request mentions, and the paths of the folders Agent may use.".into(),
        },
        DataSource {
            id: "browser",
            name: "Browser history",
            reads: "The names and addresses of sites you visit often. Never the pages you read.",
            kept: db("Site names and addresses"),
            leaves: Leaves::AsksFirst,
            note: "Only after you say yes, and only the sites a request mentions.".into(),
        },
        DataSource {
            id: "dictation",
            name: "Dictation",
            reads: "The app and site you dictate in, names on screen that you say, spellings you fix just after you dictate, and the text before a wake word.",
            kept: db("Names, apps and sites"),
            leaves: Leaves::AsksFirst,
            note: "Only after you say yes: the names a request mentions, and for a wake word request, the text you just dictated and the window it went into.".into(),
        },
        DataSource {
            id: "schedules",
            name: "Scheduled sessions",
            reads: "The requests you schedule, and the result of each one's last run.",
            kept: db("Both until you remove them"),
            leaves: Leaves::WithYourTask,
            note: "A session on this device is like any request to Flow. One you put in the cloud sends its request to Anthropic on your own key, where it stays until you remove it.".into(),
        },
        DataSource {
            id: "tasks",
            name: "Requests to Flow",
            reads: "The names your requests mention, so Flow knows them next time.",
            kept: db("Names"),
            leaves: Leaves::AsksFirst,
            note: "Only after you say yes, and only the names a request mentions.".into(),
        },
        DataSource {
            id: "interview",
            name: "Getting to know you",
            reads: "Your answers in the setup: your name, the people you write to, your work words, your sign-off, how you talk.",
            kept: db("Your name in settings, words in the dictionary, the sign-off as a snippet"),
            leaves: Leaves::Never,
            note: "Used for dictation on this device.".into(),
        },
        DataSource {
            id: "history",
            name: "Dictation history",
            reads: "What you dictated and where it went.",
            kept: db("Text, for the days you choose in Settings"),
            leaves: Leaves::Never,
            note: "Never sent anywhere.".into(),
        },
        DataSource {
            id: "recordings",
            name: "Recordings",
            reads: "Your voice while you dictate.",
            kept: format!("Audio files on this device ({audio}), deleted after 14 days at most"),
            leaves: Leaves::Never,
            note: "Turned into text on this device.".into(),
        },
        DataSource {
            id: "wake",
            name: "Wake word listening",
            reads: "Your voice while listening is on, checked for the wake word on this device.",
            kept: format!("Not kept: each piece of audio is deleted from {audio} the moment it is checked, and words without the wake word are dropped"),
            leaves: Leaves::WithYourTask,
            note: "Only what you say after the wake word goes to Flow, as your request.".into(),
        },
        DataSource {
            id: "front",
            name: "Front app and browser",
            reads: "The name of the app in front and of your default browser, when you ask Flow for something.",
            kept: "Not kept: read for each request".into(),
            leaves: Leaves::WithYourTask,
            note: format!("A plan on a cloud model gets these two names with your request: to your key's provider, or on Premium {}.", crate::brand::premium_route_words()),
        },
        DataSource {
            id: "screen",
            name: "Screen",
            reads: "The window a task works in, when the task needs to see it: its text, and what its text fields hold, except password and other secret fields.",
            kept: "Not kept: held in memory while the task runs".into(),
            leaves: Leaves::WithYourTask,
            note: format!("A task on a cloud model sends what it sees, the text in the window's fields included, to your key's provider, or on Premium {}.", crate::brand::premium_route_words()),
        },
        DataSource {
            id: "page-clicks",
            name: "Pages Flow clicks in",
            reads: "Only when a drawing in a Safari page ignores Flow's clicks, and only if you turned on Allow JavaScript from Apple Events in Safari: Safari runs a short script in that page that clicks or drags there and answers whether the page changed. macOS asks you first before FlowShip may control Safari.",
            kept: "Not kept: only whether the page changed comes back".into(),
            leaves: Leaves::Never,
            note: "The page's text and pictures stay in Safari: the script compares them before and after and answers yes or no. Flow never changes Safari's setting itself.".into(),
        },
        DataSource {
            id: "web",
            name: "Web searches",
            reads: "The words Flow searches for, taken from your request (never from your screen), and the pages it reads to answer. No account, no cookies, no key.",
            kept: "Not kept: the results and pages are held in memory while the task runs".into(),
            leaves: Leaves::WithYourTask,
            note: "A search goes to DuckDuckGo (html.duckduckgo.com, or lite.duckduckgo.com when that cannot be reached), or with your Anthropic key to Anthropic's own web search; a page Flow reads is fetched from its own site. Turn it off in Settings, Agent.".into(),
        },
        DataSource {
            id: "mac-sound",
            name: "Mac sound",
            reads: "What your Mac plays (its sound output, not the microphone), for a few seconds when a task needs to hear something, such as a note or a video's speech. Never FlowShip's own sounds.",
            kept: "Not kept: held in memory while Flow listens, turned into a short text on this device, then dropped".into(),
            leaves: Leaves::WithYourTask,
            note: format!(
                "Never the sound itself. A task on a cloud model sends the short text of what Flow heard (notes, words, sounds) to your key's provider, or on Premium {}.",
                crate::brand::premium_route_words()
            ),
        },
        DataSource {
            id: "prompt_mode",
            name: "Prompt Mode refinement",
            reads: "What you dictate into an AI chat app while Prompt Mode is on, after it is turned into text on this device. Never your screen, the text in the field, or anything else.",
            kept: "Not kept: sent for that one dictation".into(),
            leaves: Leaves::WithYourTask,
            note: format!(
                "Only when Prompt Mode refinement is Cloud (the default once you add a key or Premium): the words of that dictation go to your key's provider, or on Premium {}, to be shaped into a prompt. Choose On device in Settings to keep them on this device.",
                crate::brand::premium_route_words()
            ),
        },
        DataSource {
            id: "continuation",
            name: "Kill Switch continuation",
            reads: "Only when you press the Kill Switch during a task: your request, the task's goal, how far Flow got, the last few lines of the task's feed, the model and provider, and the time. No screenshots, no audio, no keys or passwords.",
            kept: format!(
                "One file, {} in FlowShip's folder on this device ({}), deleted when you continue or discard it, and at the next launch once it is older than 24 hours",
                crate::kill::FILE,
                std::path::Path::new(database).parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
            ),
            leaves: Leaves::WithYourTask,
            note: "Only if you press Continue: the new task gets your request and these lines as context, sent like any task to your key's provider or to Premium.".into(),
        },
        DataSource {
            id: "keys",
            name: "API keys",
            reads: "The keys you paste in Code.",
            kept: "One item in the system keychain".into(),
            leaves: Leaves::WithYourTask,
            note: "A key goes only to its own provider, to run your task.".into(),
        },
    ]
}

#[tauri::command]
pub async fn privacy_data_map(state: tauri::State<'_, AppState>) -> Result<Vec<DataSource>, String> {
    Ok(data_map(&state.paths.database().to_string_lossy(), &state.paths.audio().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flowship_core::known::KnownKind;
    use flowship_core::listen::Origin;
    use std::io::{Read, Write};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn items(tag: &str) -> Vec<Personal> {
        vec![
            Personal::known(&Known::new(KnownKind::Person, "Ashlee Smith")),
            Personal::known(&Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com")),
            Personal::known(&Known::new(KnownKind::Word, tag)),
        ]
    }

    fn cloud(scope: &'static str) -> Target<'static> {
        Target { base_url: "https://api.anthropic.com", model: "Claude", scope, origin: Origin::Person }
    }

    fn block<T>(f: impl Future<Output = T>) -> T {
        tauri::async_runtime::block_on(f)
    }

    /// L13 for the disclosure question: for a request the listener heard,
    /// only the person's own answer to this question counts, and it is not
    /// kept afterwards.
    #[test]
    fn heard_disclosure_takes_no_standing_answer_and_keeps_none() {
        let heard = |scope: &'static str| Target { origin: Origin::Heard, ..cloud(scope) };
        let asked = Arc::new(Mutex::new(Vec::<Request>::new()));
        // The person said yes to these items for their own request a moment ago.
        let (_, d) = block(gate(&items("HeardGate"), &cloud("own-1"), CloudNames::Ask, |_| async { Outcome::Allowed }));
        assert_eq!(d, Some(Decision::Allowed));
        // The same items for a heard request: asked again, without "Allow All".
        let log = asked.clone();
        let (sent, d) = block(gate(&items("HeardGate"), &heard("heard-1"), CloudNames::Ask, |r| {
            log.lock().unwrap().push(r);
            async { Outcome::Denied }
        }));
        assert_eq!((sent.len(), d), (0, Some(Decision::Denied)), "the remembered yes does not stand in");
        assert_eq!(asked.lock().unwrap()[0].choices, vec![Choice::Allow, Choice::Deny], "no Allow All for a heard request");
        // "Always send" is the person's standing choice for their own requests only.
        let log = asked.clone();
        let (sent, _) = block(gate(&items("HeardGateAlways"), &heard("heard-2"), CloudNames::Always, |r| {
            log.lock().unwrap().push(r);
            async { Outcome::TimedOut }
        }));
        assert!(sent.is_empty() && asked.lock().unwrap().len() == 2, "asked, and no answer sends nothing");
        // "Never send" still holds.
        let (sent, _) = block(gate(&items("HeardGateNever"), &heard("heard-3"), CloudNames::Never, |_| async { panic!("never asked") }));
        assert!(sent.is_empty());
        // A yes given during a heard request does not outlive it: the next heard request asks again,
        let (sent, _) = block(gate(&items("HeardGateYes"), &heard("heard-4"), CloudNames::Ask, |_| async { Outcome::Allowed }));
        assert_eq!(sent.len(), 3, "the person's own yes sends the items for this request");
        let again = Arc::new(AtomicUsize::new(0));
        let n = again.clone();
        block(gate(&items("HeardGateYes"), &heard("heard-5"), CloudNames::Ask, |_| {
            n.fetch_add(1, Ordering::SeqCst);
            async { Outcome::Denied }
        }));
        assert_eq!(again.load(Ordering::SeqCst), 1);
        // and so does the person's own next request.
        let n = again.clone();
        block(gate(&items("HeardGateYes"), &cloud("own-2"), CloudNames::Ask, |_| {
            n.fetch_add(1, Ordering::SeqCst);
            async { Outcome::Denied }
        }));
        assert_eq!(again.load(Ordering::SeqCst), 2, "nothing was remembered from the heard request");
        // On this device nothing is asked, heard or not.
        let local = Target { base_url: "http://localhost:11434/v1", origin: Origin::Heard, ..cloud("heard-6") };
        let (sent, d) = block(gate(&items("HeardGateLocal"), &local, CloudNames::Ask, |_| async { panic!("never asked") }));
        assert_eq!((sent.len(), d), (3, None));
    }

    #[test]
    fn disclosure_always_for_a_provider_is_kept_per_kind_and_never_for_a_heard_request() {
        use crate::settings::privacy::{AlwaysSend, PrivacySettings};
        assert_eq!(provider_host("https://api.anthropic.com/v1"), "api.anthropic.com");
        assert_eq!(provider_host("https://user@Example.org:8443/x?y"), "example.org:8443");
        let names = items("x");
        let kept = with_always(PrivacySettings::default(), &names, "https://api.anthropic.com");
        assert!(!kept.always_send.is_empty());
        assert_eq!(with_always(kept.clone(), &names, "https://api.anthropic.com"), kept, "kept once");
        let own = Target { base_url: "https://api.anthropic.com", model: "m", scope: "t", origin: flowship_core::listen::Origin::Person };
        let heard = Target { origin: flowship_core::listen::Origin::Heard, ..own.clone() };
        let other = Target { base_url: "https://api.openai.com/v1", ..own.clone() };
        assert!(always_covers(&kept.always_send, &names, &own));
        assert!(!always_covers(&kept.always_send, &names, &heard), "a heard request is always asked");
        assert!(!always_covers(&kept.always_send, &names, &other), "another provider asks again");
        assert!(!always_covers(&[AlwaysSend { provider: "api.anthropic.com".into(), kind: "nothing".into() }], &names, &own), "another kind asks again");
        assert!(!always_covers(&kept.always_send, &[], &own));
        // The person's own question offers it; a heard one does not.
        let asked: std::sync::Mutex<Vec<Request>> = Default::default();
        block(gate(&names, &own, CloudNames::Ask, |r| {
            asked.lock().unwrap().push(r);
            async { Outcome::Denied }
        }));
        assert_eq!(asked.lock().unwrap()[0].choices, vec![Choice::Allow, Choice::Deny, Choice::AllowAlways]);
    }

    #[test]
    fn disclosure_gate_asks_first_for_the_cloud_listing_the_items() {
        let asked = Arc::new(Mutex::new(Vec::<Request>::new()));
        let log = asked.clone();
        let (sent, decision) = block(gate(&items("GateAllowTest"), &cloud("plan-1"), CloudNames::Ask, |r| {
            log.lock().unwrap().push(r);
            async { Outcome::Allowed }
        }));
        let asked = asked.lock().unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].source, Source::Disclosure);
        assert!(asked[0].detail.contains("Ashlee Smith") && asked[0].detail.contains("DeltaMath"), "{}", asked[0].detail);
        assert_eq!(decision, Some(Decision::Allowed));
        assert_eq!(sent.len(), 3);
        assert!(sent[0].line.contains("Ashlee Smith is a person the user knows"));
    }

    #[test]
    fn disclosure_gate_denial_sends_the_task_without_them() {
        let set = items("GateDenyTest");
        let (sent, decision) = block(gate(&set, &cloud("plan-2"), CloudNames::Ask, |_| async { Outcome::Denied }));
        assert!(sent.is_empty());
        assert_eq!(decision, Some(Decision::Denied));
        let (sent, _) = block(gate(&items("GateTimeoutTest"), &cloud("plan-3"), CloudNames::Ask, |_| async { Outcome::TimedOut }));
        assert!(sent.is_empty(), "no answer in time is a no");
        // The same items to the same model within ten minutes: the answer holds.
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let (sent, _) = block(gate(&set, &cloud("plan-2b"), CloudNames::Ask, move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            async { Outcome::Allowed }
        }));
        assert!(sent.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        // Another provider asks again.
        let c = calls.clone();
        let other = Target { base_url: "https://api.openai.com/v1", model: "GPT", scope: "plan-2c", origin: Origin::Person };
        block(gate(&set, &other, CloudNames::Ask, move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            async { Outcome::Denied }
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 1, "a remembered answer is per destination");
    }

    #[test]
    fn disclosure_gate_never_asks_on_the_device() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let local = Target { base_url: "http://localhost:11434/v1", model: "Ollama", scope: "plan-4", origin: Origin::Person };
        let (sent, decision) = block(gate(&items("GateLocal"), &local, CloudNames::Ask, move |_| {
            c.fetch_add(1, Ordering::SeqCst);
            async { Outcome::Denied }
        }));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(decision, None);
        assert_eq!(sent.len(), 3, "on the device the lines go along as before");
        let tricky = Target { base_url: "https://127.0.0.1:443@evil.com/v1", model: "Evil", scope: "plan-4b", origin: Origin::Person };
        let (sent, decision) = block(gate(&items("GateTricky"), &tricky, CloudNames::Ask, |_| async { Outcome::Denied }));
        assert!(sent.is_empty() && decision == Some(Decision::Denied), "user info before @ is not a loopback host");
        let (never, _) = block(gate(&items("GateNever"), &cloud("plan-5"), CloudNames::Never, |_| async { panic!("never asks") }));
        assert!(never.is_empty());
    }

    #[test]
    fn disclosure_gate_covers_folders_and_dictated_text() {
        let params = serde_json::json!({ "request": "tidy my downloads", "context": { "approvedFolders": ["/Users/sam/Documents/Taxes 2026"], "known": ["x"] } });
        let all = params_items(&[Known::new(KnownKind::Person, "Ashlee Smith")], &["/Users/sam/Documents/Taxes 2026".to_string()]);
        let kept = apply_to_params(&params, &all);
        assert_eq!(kept["context"]["approvedFolders"][0], "/Users/sam/Documents/Taxes 2026");
        let denied = apply_to_params(&params, &[]);
        assert!(denied["context"].get("known").is_none());
        assert_eq!(denied["context"]["approvedFolders"], serde_json::json!([]));
        let ctx = crate::wake::context_for(&crate::wake::Dictated { app: "Mail".into(), title: "New Message".into(), text: "Hi Priya, the numbers are in.".into() }).unwrap();
        let parts = context_items(&ctx);
        assert_eq!(parts[0].item, Item { kind: ItemKind::Dictated, name: "\"Hi Priya, the numbers are in.\"".into() });
        assert_eq!(parts[1].item.name, "Mail (the window \"New Message\")");
    }

    /// How long the stand-in waits for the client to connect before it gives up.
    const STAND_IN_WAIT: Duration = Duration::from_secs(10);

    /// Accepts one connection, or None when nobody connects within `wait`. Never blocks longer.
    fn accept_within(listener: &std::net::TcpListener, wait: Duration) -> Option<std::net::TcpStream> {
        listener.set_nonblocking(true).ok()?;
        let deadline = Instant::now() + wait;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false).ok()?;
                    return Some(stream);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => return None,
            }
        }
    }

    /// A stand-in provider on this computer: answers one request and hands back
    /// its body (empty when the client never connected in time).
    fn stand_in(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/v1", listener.local_addr().unwrap().port());
        let handle = std::thread::spawn(move || {
            let Some(mut stream) = accept_within(&listener, STAND_IN_WAIT) else { return String::new() };
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = stream.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text[..end].lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if buf.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len());
            let _ = stream.write_all(reply.as_bytes());
            String::from_utf8_lossy(&buf).into_owned()
        });
        (url, handle)
    }

    #[test]
    fn disclosure_stand_in_gives_up_when_nobody_connects() {
        // The stand-in can never hold a build slot: with no client it returns after its wait.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let started = Instant::now();
        assert!(accept_within(&listener, Duration::from_millis(150)).is_none());
        assert!(started.elapsed() < Duration::from_secs(5));
        // And it still takes a client that does connect.
        let addr = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || std::net::TcpStream::connect(addr).is_ok());
        assert!(accept_within(&listener, Duration::from_secs(5)).is_some());
        assert!(client.join().unwrap());
    }

    const NAMES: [&str; 3] = ["Ashlee Smith", "DeltaMath", "Taxes 2026"];

    #[test]
    fn no_personal_egress_to_the_remote_planner_after_a_denial() {
        let known = vec![Known::new(KnownKind::Person, "Ashlee Smith"), Known::new(KnownKind::Site, "DeltaMath")];
        let folders = vec!["/Users/sam/Documents/Taxes 2026".to_string()];
        // The planner's parameters as agent/plan.rs builds them.
        let params = serde_json::json!({
            "request": "Send Ashlee the DeltaMath scores",
            "tools": [],
            "context": { "frontmostApp": "Mail", "approvedFolders": folders, "known": local_lines(&known), "extra": "The computer runs macOS." },
            "maxSteps": 8,
        });
        // The cloud model said no: the gate's answer, as a provider at a cloud address would get it.
        let target = Target { base_url: "https://api.example.com/v1", model: "Stand-in", scope: "egress-1", origin: Origin::Person };
        let (sent, _) = block(gate(&params_items(&known, &folders), &target, CloudNames::Ask, |_| async { Outcome::Denied }));
        let gated = apply_to_params(&params, &sent);
        let (url, server) = stand_in(r#"{"choices":[{"message":{"role":"assistant","content":"{}"},"finish_reason":"stop"}]}"#);
        let choice = crate::code::Choice { provider: "openai".into(), name: "Stand-in".into(), base_url: url, model: "m".into(), effort: None, fast: None, fast_effort: None };
        let http = crate::code::CodeState::default().http().unwrap();
        let _ = block(async { tokio::time::timeout(Duration::from_secs(10), crate::code::remote_plan::request(&http, &choice, "test-key", &gated)).await });
        let body = server.join().unwrap();
        assert!(body.contains("Send Ashlee the DeltaMath scores"), "the request itself goes");
        let after_request = body.split("Send Ashlee the DeltaMath scores").skip(1).collect::<Vec<_>>().join("");
        for name in NAMES {
            assert!(!after_request.contains(&format!("{name} is")) && !body.contains("Taxes 2026"), "{name} left the computer:\n{body}");
        }
        assert!(!body.contains("a person the user knows"));
    }

    #[test]
    fn no_personal_egress_to_a_screen_task_after_a_denial() {
        use crate::code::session::Conversation;
        let known = [Known::new(KnownKind::Person, "Ashlee Smith"), Known::new(KnownKind::Site, "DeltaMath")];
        let target = Target { base_url: "https://api.example.com/v1", model: "Stand-in", scope: "egress-2", origin: Origin::Person };
        let personal: Vec<Personal> = known.iter().map(Personal::known).collect();
        let (sent, _) = block(gate(&personal, &target, CloudNames::Ask, |_| async { Outcome::Denied }));
        // The task prompt as agent/task.rs builds it: the goal, then one line per item the gate let through.
        let mut prompt = "Task: Send Ashlee the scores\n\nContext:\n- Mode: Watch".to_string();
        for p in &sent {
            prompt.push_str(&format!("\n- {}", p.line));
        }
        let (url, server) = stand_in(r#"{"choices":[{"message":{"role":"assistant","content":"Done."},"finish_reason":"stop"}]}"#);
        let http = crate::code::CodeState::default().http().unwrap();
        let mut conv = crate::code::openai::OpenAiConversation::new(http, "test-key".into(), &url, "m", "Stand-in", "openai", "system".into(), &[], &prompt);
        let sink = |_: &str| {};
        let _ = block(async { tokio::time::timeout(Duration::from_secs(10), conv.next(&sink)).await });
        let body = server.join().unwrap();
        assert!(body.contains("Send Ashlee the scores"));
        assert!(!body.contains("a person the user knows") && !body.contains("deltamath.com"), "no known lines after a denial:\n{body}");
    }

    #[test]
    fn data_map_lists_every_source_where_it_is_kept_and_whether_it_leaves() {
        let map = data_map("/db/flowship.sqlite", "/cache/audio");
        let ids: Vec<&str> = map.iter().map(|s| s.id).collect();
        for source in crate::knowledge::Source::SCANS.iter().chain([crate::knowledge::Source::Dictation, crate::knowledge::Source::Tasks].iter()) {
            assert!(ids.contains(&source.id()), "the data map lists {}", source.id());
        }
        for id in ["interview", "history", "recordings", "wake", "screen", "mac-sound", "keys", "front", "prompt_mode"] {
            assert!(ids.contains(&id), "{id}");
        }
        for s in &map {
            assert!(!s.reads.is_empty() && !s.kept.is_empty() && !s.note.is_empty(), "{}", s.id);
        }
        assert!(map.iter().find(|s| s.id == "contacts").unwrap().kept.contains("/db/flowship.sqlite"));
        assert!(map.iter().find(|s| s.id == "wake").unwrap().kept.contains("/cache/audio"));
        assert_eq!(map.iter().find(|s| s.id == "history").unwrap().leaves, Leaves::Never);
        let json = serde_json::to_value(&map[0]).unwrap();
        assert_eq!(json["leaves"], "asks-first");
        // L51: what a task sends on Premium names every company on every route (brand.json).
        for id in ["screen", "front", "mac-sound"] {
            let note = &map.iter().find(|s| s.id == id).unwrap().note;
            assert!(note.contains("on Premium through FlowShip's service to Anthropic (directly or through OpenRouter) or to OpenAI"), "{id}: {note}");
        }
    }

    #[test]
    fn the_macs_sound_is_never_kept_and_only_its_text_leaves() {
        let map = data_map("/db/flowship.sqlite", "/cache/audio");
        let sound = map.iter().find(|s| s.id == "mac-sound").expect("the Mac's sound is on the data map");
        assert!(sound.reads.contains("not the microphone"));
        assert!(sound.kept.starts_with("Not kept") && !sound.kept.contains("/cache/audio"), "never written to disk: {}", sound.kept);
        assert_eq!(sound.leaves, Leaves::WithYourTask);
        assert!(sound.note.starts_with("Never the sound itself"), "{}", sound.note);
    }

    #[test]
    fn data_map_ids_match_the_privacy_doc_check() {
        // scripts/check-privacy-doc.mjs reads the names from this file; keep them on one line each.
        let src = include_str!("disclosure.rs");
        for s in data_map("", "") {
            assert!(src.contains(&format!("name: \"{}\"", s.name)), "{}", s.name);
        }
    }

    #[test]
    fn no_personal_egress_outside_the_disclosure_gate() {
        // Every file that puts what Flow knows into a request does it through this module.
        let sources: [(&str, &str); 4] =
            [("agent.rs", include_str!("agent.rs")), ("agent/task.rs", include_str!("agent/task.rs")), ("code/mod.rs", include_str!("code/mod.rs")), ("wake.rs", include_str!("wake.rs"))];
        for (name, src) in sources {
            assert!(!src.contains("knowledge::describe"), "{name} describes known names itself; use crate::disclosure");
        }
        let agent = include_str!("agent.rs");
        let remote = agent.find("plan_remotely(").expect("agent.rs plans remotely");
        let gated = agent.find("disclosure::for_remote(").expect("agent.rs gates the remote planner");
        assert!(gated < remote, "the remote planner's parameters pass the gate first");
        assert!(agent.contains("disclosure::context_for("), "a wake word's dictated text passes the gate before a screen task");
        let task = include_str!("agent/task.rs");
        assert!(task.contains("disclosure::lines_for("), "screen tasks gate what they add to the prompt");
    }
}
