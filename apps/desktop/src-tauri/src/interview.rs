//! The first-setup interview's app side (ideas 2 and 13). Owner: builder-shell.
//!
//! Contract (docs/flow-upgrade/contracts.md): the onboarding window and Flow
//! MCP (`mcp/`, so Claude or Codex can ask the questions) both go through
//! these four functions. The JSON shapes are fixed there; the rules live in
//! `flowship_core::interview`. Progress is kept in the database, so an
//! interview left halfway picks up where it stopped, in either place.
//!
//! Every function takes the caller (`Caller::Setup` or `Caller::Mcp(client)`).
//! Only open questions can be answered; answers have length and character
//! limits. For an MCP client, prompts carry no personal data, and anything
//! that would turn on listening, open a permission's Settings pane, or replace
//! something already saved (the name, the sign-off snippet, tones, cleanup,
//! Smart and Prompt mode) is not applied directly: it becomes one request in
//! the approval queue that shows the exact change, and a denial leaves it as
//! it was. A permission is never granted by a client. In the setup window a
//! permission answer shows the system's own prompt first.

use crate::db::{Db, DictionaryInput, SnippetInput};
use crate::platform::{self, PermissionKind, PermissionState, SettingsPane};
use crate::settings::{Settings, SettingsStore};
use crate::state::AppState;
use flowship_core::interview::{self as core, Effect, Env, Heard, Knows, Progress};

pub use flowship_core::interview::Caller;
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, State};

/// The key-value entry with the interview's progress.
const PROGRESS: &str = "interview.progress";

/* ------------------------------------------------------------ the session */

/// Everything the interview reads and changes, so tests can run it on an
/// in-memory database and a settings file in a temporary folder.
pub struct Session<'a> {
    pub db: &'a Db,
    pub settings: &'a SettingsStore,
    /// The state of a permission, by bridge name.
    pub permission: &'a dyn Fn(&str) -> PermissionState,
    /// The device has room for the always-on wake word listener.
    pub wake_allowed: bool,
    pub account_name: String,
    pub caller: Caller,
}

/// A permission's platform kind, by its bridge name.
pub fn permission_kind(kind: &str) -> Option<PermissionKind> {
    Some(match kind {
        "microphone" => PermissionKind::Microphone,
        "accessibility" => PermissionKind::Accessibility,
        "screenRecording" => PermissionKind::ScreenRecording,
        "contacts" => PermissionKind::Contacts,
        "fullDiskAccess" => PermissionKind::FullDiskAccess,
        _ => return None,
    })
}

pub fn settings_pane(kind: &str) -> Option<SettingsPane> {
    Some(match kind {
        "microphone" => SettingsPane::Microphone,
        "accessibility" => SettingsPane::Accessibility,
        "screenRecording" => SettingsPane::ScreenRecording,
        "contacts" => SettingsPane::Contacts,
        "fullDiskAccess" => SettingsPane::FullDiskAccess,
        _ => return None,
    })
}

fn state_word(s: PermissionState) -> &'static str {
    match s {
        PermissionState::Granted => "granted",
        PermissionState::Denied => "denied",
        PermissionState::NotDetermined => "not-determined",
        PermissionState::Restricted => "restricted",
    }
}

/// The "What Flow knows" sources that need a permission.
pub fn knows(settings: &Settings) -> Knows {
    let c = &settings.context;
    Knows { contacts: c.allowed && c.contacts, browser: c.allowed && c.browser }
}

/// The setup's permission pass with each permission's state, in order.
pub fn permission_pass(settings: &Settings, permission: &dyn Fn(&str) -> PermissionState) -> Vec<Value> {
    core::permission_pass(cfg!(target_os = "macos"), knows(settings)).into_iter().map(|p| json!({ "kind": p.kind, "state": state_word(permission(p.kind)), "required": p.required })).collect()
}

/// What an answer would change that an MCP client may not change without the
/// user: in plain words, one line each. Empty for the setup window.
pub fn needs_approval(caller: &Caller, effects: &[&Effect], before: &Settings, signoff_saved: bool) -> Vec<String> {
    if *caller == Caller::Setup {
        return Vec::new();
    }
    let mut out = Vec::new();
    for e in effects {
        match e {
            Effect::WakeListening(true) => out.push(format!("Turn on listening for \u{201c}{}\u{201d} without a key", flowship_core::listen::wake_word(&before.wake_word))),
            Effect::Permission(kind) => out.push(format!("Open System Settings for the {kind} permission")),
            Effect::DisplayName(name) if !before.display_name.trim().is_empty() && before.display_name != *name => {
                out.push(format!("Change your name from \u{201c}{}\u{201d} to \u{201c}{name}\u{201d}", before.display_name))
            }
            Effect::Snippet { expansion, .. } if signoff_saved => out.push(format!("Replace your \u{201c}sign off\u{201d} snippet with \u{201c}{expansion}\u{201d}")),
            Effect::Styles(_) => out.push("Change the tone FlowShip uses in each kind of app".into()),
            Effect::PromptMode => out.push("Turn on Smart mode and Prompt mode".into()),
            Effect::Cleanup { .. } => out.push("Change how much FlowShip cleans up your dictation".into()),
            _ => {}
        }
    }
    out
}

fn question_json(q: &core::Question) -> Value {
    json!({ "id": q.id, "prompt": q.prompt, "hint": q.hint, "kind": q.kind.as_str(), "choices": q.choices })
}

impl Session<'_> {
    fn env(&self) -> Env {
        let s = self.settings.get();
        let pass = core::permission_pass(cfg!(target_os = "macos"), knows(&s));
        let setup = self.caller == Caller::Setup;
        Env {
            mac: cfg!(target_os = "macos"),
            knows: knows(&s),
            granted: pass.iter().filter(|p| (self.permission)(p.kind) == PermissionState::Granted).map(|p| p.kind.to_string()).collect(),
            wake_allowed: self.wake_allowed,
            wake_word: s.wake_word.clone(),
            // Prompts for another agent carry no personal data.
            name: if setup { s.display_name.clone() } else { String::new() },
            account_name: if setup { self.account_name.clone() } else { String::new() },
        }
    }

    /// What this answer would change that needs the user's OK first (an MCP
    /// client only). Checks the question is open and the answer within limits.
    pub fn changes_needing_ok(&self, id: &str, answer: &str, heard: Option<&Heard>) -> Result<Vec<String>, String> {
        let reply = core::answer(id, answer, heard, &self.env(), &self.progress())?;
        let effects: Vec<&Effect> = reply.learned.iter().map(|l| &l.effect).collect();
        Ok(needs_approval(&self.caller, &effects, &self.settings.get(), self.signoff_saved()))
    }

    fn signoff_saved(&self) -> bool {
        self.db.snippets_list().map(|list| list.iter().any(|s| s.trigger == "sign off")).unwrap_or(false)
    }

    fn progress(&self) -> Progress {
        Progress::decode(&self.db.kv_get(PROGRESS).ok().flatten().unwrap_or_default())
    }

    fn save(&self, p: &Progress) -> Result<(), String> {
        self.db.kv_set(PROGRESS, &p.encode())
    }

    pub fn status(&self) -> Value {
        let env = self.env();
        let progress = self.progress();
        let remaining = core::remaining(&env, &progress);
        json!({
            "complete": remaining.is_empty(),
            "answered": progress.answered,
            "remaining": remaining,
            "permissions": permission_pass(&self.settings.get(), self.permission),
        })
    }

    pub fn next(&self) -> Option<Value> {
        core::next(&self.env(), &self.progress()).map(|q| question_json(&q))
    }

    fn reply(&self, said_back: &str, learned: Vec<Value>, permission: Option<Value>) -> Value {
        let next = self.next();
        let mut v = json!({ "saidBack": said_back, "complete": next.is_none(), "next": next, "learned": learned });
        if let Some(p) = permission {
            v["permission"] = p;
        }
        v
    }

    /// Saves one answer to an open question and carries out what it changes.
    /// Returns what changed, with what it takes to undo each item (the
    /// setup's summary has Remove). `ask` handles a permission answer (system
    /// prompt or Settings pane) and returns the state. `approved`: the user's
    /// answer to `changes_needing_ok` (an MCP client); without it those
    /// changes are left out.
    pub fn answer(&self, id: &str, answer: &str, heard: Option<&Heard>, ask: &dyn Fn(&str) -> PermissionState, approved: bool) -> Result<(Value, Option<(Settings, Settings)>), String> {
        let env = self.env();
        let reply = core::answer(id, answer, heard, &env, &self.progress())?;
        let before = self.settings.get();
        let signoff_saved = self.signoff_saved();
        let mut learned = Vec::new();
        let mut permission = None;
        let mut patch = json!({});
        let mut held_back = false;
        for item in &reply.learned {
            if !approved && !needs_approval(&self.caller, &[&item.effect], &before, signoff_saved).is_empty() {
                held_back = true;
                continue;
            }
            let key = format!("{}:{}", id, item.detail.to_lowercase());
            match &item.effect {
                Effect::DisplayName(name) => {
                    patch["displayName"] = json!(name);
                    learned.push(json!({ "key": key, "kind": "name", "label": item.label, "detail": item.detail, "previous": before.display_name }));
                }
                Effect::Word { term, heard_as } => {
                    let entry = self.db.dictionary_upsert(DictionaryInput { id: None, term: term.clone(), heard_as: heard_as.clone(), source: "manual".into() })?;
                    learned.push(json!({ "key": key, "kind": "dictionary", "label": item.label, "detail": item.detail, "id": entry.id }));
                }
                Effect::Styles(styles) => {
                    let mut s = json!({});
                    for (category, tone) in styles {
                        s[*category] = json!(tone);
                    }
                    patch["styles"] = s;
                    learned.push(json!({ "key": key, "kind": "settings", "label": item.label, "detail": item.detail, "previous": { "styles": before.styles } }));
                }
                Effect::PromptMode => {
                    patch["smartMode"] = json!(true);
                    patch["promptMode"] = json!(true);
                    learned
                        .push(json!({ "key": key, "kind": "settings", "label": item.label, "detail": item.detail, "previous": { "smartMode": before.smart_mode, "promptMode": before.prompt_mode } }));
                }
                Effect::Snippet { trigger, expansion } => {
                    let snippet = self.db.snippets_upsert(SnippetInput { id: None, trigger: trigger.clone(), expansion: expansion.clone() })?;
                    learned.push(json!({ "key": format!("snippet:{trigger}"), "kind": "snippet", "label": item.label, "detail": item.detail, "id": snippet.id }));
                }
                Effect::Cleanup { level, spoken_formatting } => {
                    patch["cleanup"] = json!(level);
                    if *spoken_formatting {
                        patch["spokenFormatting"] = json!(true);
                    }
                    learned.push(
                        json!({ "key": key, "kind": "settings", "label": item.label, "detail": item.detail, "previous": { "cleanup": before.cleanup, "spokenFormatting": before.spoken_formatting } }),
                    );
                }
                Effect::WakeListening(on) => {
                    patch["triggers"] = json!({ "listen": *on && self.wake_allowed });
                    learned.push(json!({ "key": key, "kind": "settings", "label": item.label, "detail": item.detail, "previous": { "triggers": { "listen": before.triggers.listen } } }));
                }
                Effect::Permission(kind) => {
                    let state = ask(kind);
                    permission = Some(json!({ "kind": kind, "state": state_word(state) }));
                }
            }
        }
        let changed = if patch.as_object().is_some_and(|o| !o.is_empty()) { Some(self.settings.apply_patch(&patch)?) } else { None };
        let mut progress = self.progress();
        // A permission still missing stays a question for later; the user chose "not now" for this time.
        match &permission {
            Some(p) if p["state"] != "granted" => progress.skip(id),
            _ if held_back => progress.skip(id),
            _ => progress.answer(id),
        }
        self.save(&progress)?;
        let said = if held_back { "The user did not approve that change, so nothing was changed." } else { reply.said_back.as_str() };
        Ok((self.reply(said, learned, permission), changed))
    }

    pub fn skip(&self, id: &str) -> Result<Value, String> {
        let mut progress = self.progress();
        core::open(id, &self.env(), &progress)?;
        let line = core::skipped_line(progress.skipped.len());
        progress.skip(id);
        self.save(&progress)?;
        Ok(self.reply(line, vec![], None))
    }

    /// Starts the conversation over ("Start over" in the setup). What was learned stays until removed.
    pub fn reset(&self) -> Result<Value, String> {
        self.save(&Progress::default())?;
        Ok(self.status())
    }
}

/* ------------------------------------------------- the contract functions */

fn with_session<T>(app: &AppHandle, caller: &Caller, f: impl FnOnce(&Session) -> T) -> Option<T> {
    let state = app.try_state::<AppState>()?;
    let settings = state.settings.get();
    let permission = |kind: &str| permission_kind(kind).map(platform::permission_state).unwrap_or(PermissionState::NotDetermined);
    let session = Session {
        db: &state.db,
        settings: &state.settings,
        permission: &permission,
        wake_allowed: crate::listen::can_listen(&settings),
        account_name: crate::context::own_name().unwrap_or_default(),
        caller: caller.clone(),
    };
    Some(f(&session))
}

/// Opens the pane for a permission and reports its state: what an MCP client gets.
fn open_pane(kind: &str) -> PermissionState {
    let Some(k) = permission_kind(kind) else { return PermissionState::NotDetermined };
    let state = platform::permission_state(k);
    if state != PermissionState::Granted
        && let Some(pane) = settings_pane(kind)
        && let Err(e) = platform::open_settings_pane(pane)
    {
        log::warn!("could not open the settings pane for {kind}: {e}");
    }
    state
}

/// The setup window's answer: the system's own prompt first, then the pane if it is still off.
fn ask_and_open(kind: &str) -> PermissionState {
    let Some(k) = permission_kind(kind) else { return PermissionState::NotDetermined };
    let state = platform::request_permission(k);
    if state == PermissionState::Granted { state } else { open_pane(kind) }
}

fn after_change(app: &AppHandle, changed: Option<(Settings, Settings)>) {
    if let (Some((previous, next)), Some(state)) = (changed, app.try_state::<AppState>()) {
        crate::commands::apply_side_effects(app, &state, &previous, &next);
        crate::listen::settings_changed(app);
    }
}

/// `{"complete": bool, "answered": [id], "remaining": [id], "permissions": [{"kind", "state", "required"}]}`
pub fn status(app: &AppHandle, caller: &Caller) -> Value {
    with_session(app, caller, |s| s.status()).unwrap_or_else(|| json!({ "complete": false, "answered": [], "remaining": [], "permissions": [] }))
}

/// The next question, or None when the interview is complete:
/// `{"id", "prompt", "hint", "kind": "text" | "choice" | "permission", "choices": [string]}`
pub fn next(app: &AppHandle, caller: &Caller) -> Option<Value> {
    with_session(app, caller, |s| s.next()).flatten()
}

/// The request an MCP client's changes become in the approval queue: one
/// request that shows the exact changes, with Allow and Deny only.
pub fn approval_request(client: &str, changes: &[String]) -> flowship_core::approvals::Request {
    flowship_core::approvals::Request {
        id: crate::db::new_id(),
        source: flowship_core::approvals::Source::Mcp(client.to_string()),
        title: format!("{client} wants to change your setup"),
        detail: format!("{}.", changes.join(". ")),
        app: None,
        scope: flowship_core::approvals::Scope::person(format!("interview:{client}")),
        choices: vec![flowship_core::approvals::Choice::Allow, flowship_core::approvals::Choice::Deny],
        click_only: false,
    }
}

/// Whether the changes of an answer may be applied. The setup window is the
/// person, and an answer that changes nothing needing an OK needs none. For
/// an MCP client, `queue` (the approval queue) asks the person; anything but
/// Allowed, silence included, is a no.
pub async fn approved_by<F, Fut>(caller: &Caller, changes: &[String], queue: F) -> bool
where
    F: FnOnce(flowship_core::approvals::Request) -> Fut,
    Fut: std::future::Future<Output = flowship_core::approvals::Outcome>,
{
    match (caller, changes.is_empty()) {
        (_, true) | (Caller::Setup, _) => true,
        (Caller::Mcp(client), false) => queue(approval_request(client, changes)).await == flowship_core::approvals::Outcome::Allowed,
    }
}

/// One answer, start to end: what it would change that needs the person,
/// their answer from `queue` when the caller is an MCP client, then the
/// answer applied or left out. `run` lends the session for each step (the
/// app's, or a test's own), and says false while the app is still starting.
pub async fn answer_via<R, F, Fut>(run: R, caller: &Caller, id: &str, answer: &str, ask: fn(&str) -> PermissionState, queue: F) -> Result<(Value, Option<(Settings, Settings)>), String>
where
    R: Fn(&mut dyn FnMut(&Session)) -> bool,
    F: FnOnce(flowship_core::approvals::Request) -> Fut,
    Fut: std::future::Future<Output = flowship_core::approvals::Outcome>,
{
    let starting = || "FlowShip is still starting.".to_string();
    let mut changes = None;
    run(&mut |s| changes = Some(s.changes_needing_ok(id, answer, None)));
    let changes = changes.ok_or_else(starting)??;
    let approved = approved_by(caller, &changes, queue).await;
    let mut done = None;
    run(&mut |s| done = Some(s.answer(id, answer, None, &ask, approved)));
    done.ok_or_else(starting)?
}

/// Saves one answer to an open question.
/// `{"saidBack": string, "complete": bool, "next": question | null, "learned": [...], "permission"?: {"kind", "state"}}`.
/// For an MCP client, a change that needs the user (see the module notes)
/// waits for the approval queue first.
pub async fn answer(app: &AppHandle, caller: &Caller, id: &str, answer: &str) -> Result<Value, String> {
    let ask: fn(&str) -> PermissionState = match caller {
        Caller::Setup => ask_and_open,
        Caller::Mcp(_) => open_pane,
    };
    let run = |f: &mut dyn FnMut(&Session)| with_session(app, caller, |s| f(s)).is_some();
    let (reply, changed) = answer_via(run, caller, id, answer, ask, |request| crate::approvals::ask_person(app, request, crate::approvals::DEFAULT_WAIT)).await?;
    after_change(app, changed);
    Ok(reply)
}

/// Skips one open question. Same reply as `answer`.
pub fn skip(app: &AppHandle, caller: &Caller, id: &str) -> Result<Value, String> {
    with_session(app, caller, |s| s.skip(id)).ok_or("FlowShip is still starting.")?
}

/* --------------------------------------------------------- Tauri commands */

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeardInput {
    raw: String,
    duration_ms: u64,
}

#[tauri::command]
pub async fn interview_status(app: AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || status(&app, &Caller::Setup)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn interview_next(app: AppHandle) -> Result<Option<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || next(&app, &Caller::Setup)).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn interview_answer(app: AppHandle, id: String, answer: String, heard: Option<HeardInput>) -> Result<Value, String> {
    let heard = heard.map(|h| Heard { raw: h.raw, duration_ms: h.duration_ms });
    tauri::async_runtime::spawn_blocking(move || {
        let (reply, changed) = with_session(&app, &Caller::Setup, |s| s.answer(&id, &answer, heard.as_ref(), &ask_and_open, true)).ok_or("FlowShip is still starting.")??;
        after_change(&app, changed);
        crate::commands::emit_permissions(app.clone());
        Ok(reply)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn interview_skip(app: AppHandle, id: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || skip(&app, &Caller::Setup, &id)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn interview_reset(app: AppHandle, _state: State<'_, AppState>) -> Result<Value, String> {
    let app2 = app.clone();
    tauri::async_runtime::spawn_blocking(move || with_session(&app2, &Caller::Setup, |s| s.reset()).ok_or("FlowShip is still starting.")?).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(dir: &std::path::Path) -> SettingsStore {
        SettingsStore::load(dir.join("settings.json"))
    }

    fn granted(_: &str) -> PermissionState {
        PermissionState::Granted
    }

    fn temp() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("flowship-interview-{}", crate::db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn interview_asks_in_order_takes_answers_and_completes() {
        let dir = temp();
        let (db, settings) = (Db::open_in_memory().unwrap(), store(&dir));
        let s = Session { db: &db, settings: &settings, permission: &granted, wake_allowed: true, account_name: String::new(), caller: Caller::Setup };
        let never = |_: &str| -> PermissionState { panic!("no permission question expected") };
        assert_eq!(s.next().unwrap()["id"], "name");
        let (r, _) = s.answer("name", "I'm Sam", None, &never, true).unwrap();
        assert_eq!(r["saidBack"], "Nice to meet you, Sam.");
        assert_eq!(settings.get().display_name, "Sam");
        assert_eq!(r["next"]["id"], "people");
        assert!(r["next"]["prompt"].as_str().unwrap().len() > 10);

        let r = s.skip("people").unwrap();
        assert_eq!(r["next"]["id"], "words");
        let (r, _) = s.answer("words", "Words like Kubernetes and Postgres", None, &never, true).unwrap();
        assert_eq!(r["learned"].as_array().unwrap().len(), 2);
        assert_eq!(db.dictionary_list().unwrap().len(), 2);
        s.answer("apps", "slack and email", None, &never, true).unwrap();
        assert_eq!(serde_json::to_value(settings.get().styles).unwrap()["email"], "formal");
        let (r, _) = s.answer("signoff", "Cheers, Sam", None, &never, true).unwrap();
        assert_eq!(r["learned"][0]["kind"], "snippet");
        s.skip("talk").unwrap();
        assert!(!settings.get().triggers.listen);
        let (r, _) = s.answer("wake", core::WAKE_YES, None, &never, true).unwrap();
        assert!(settings.get().triggers.listen, "the user said yes to the wake word");
        assert_eq!(r["complete"], true);
        assert!(r["next"].is_null());
        let status = s.status();
        assert_eq!(status["complete"], true);
        assert_eq!(status["answered"], json!(["name", "words", "apps", "signoff", "wake"]));
        // Start over asks again from the top.
        s.reset().unwrap();
        assert_eq!(s.next().unwrap()["id"], "name");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn interview_permission_questions_report_the_state() {
        let dir = temp();
        let (db, settings) = (Db::open_in_memory().unwrap(), store(&dir));
        let missing = |kind: &str| if kind == "screenRecording" { PermissionState::NotDetermined } else { PermissionState::Granted };
        let s = Session { db: &db, settings: &settings, permission: &missing, wake_allowed: false, account_name: String::new(), caller: Caller::Setup };
        if !cfg!(target_os = "macos") {
            return;
        }
        let q = s.next().unwrap();
        assert_eq!((q["id"].as_str(), q["kind"].as_str()), (Some("permission:screenRecording"), Some("permission")));
        let (r, _) = s.answer("permission:screenRecording", "Allow", None, &|_| PermissionState::NotDetermined, true).unwrap();
        assert_eq!(r["permission"]["state"], "not-determined");
        // Still off: not asked again in this interview, the conversation goes on.
        assert_eq!(r["next"]["id"], "name");
        assert!(!s.status()["remaining"].as_array().unwrap().iter().any(|v| v == "wake"), "no wake question when the device has no room");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn permission_pass_covers_microphone_accessibility_and_screen_recording() {
        let settings = Settings::default();
        let states = |kind: &str| match kind {
            "microphone" => PermissionState::Granted,
            "accessibility" => PermissionState::Denied,
            _ => PermissionState::NotDetermined,
        };
        let pass = permission_pass(&settings, &states);
        if cfg!(target_os = "macos") {
            let got: Vec<(String, String, bool)> = pass.iter().map(|p| (p["kind"].as_str().unwrap().into(), p["state"].as_str().unwrap().into(), p["required"].as_bool().unwrap())).collect();
            assert_eq!(got, vec![("microphone".into(), "granted".into(), true), ("accessibility".into(), "denied".into(), true), ("screenRecording".into(), "not-determined".into(), false)]);
            let mut knows = Settings::default();
            knows.context.allowed = true;
            knows.context.contacts = true;
            knows.context.browser = false;
            let kinds: Vec<Value> = permission_pass(&knows, &states).iter().map(|p| p["kind"].clone()).collect();
            assert_eq!(kinds, vec![json!("microphone"), json!("accessibility"), json!("screenRecording"), json!("contacts")], "Full Disk Access only with the browser source");
        } else {
            assert_eq!(pass.len(), 1);
        }
        for kind in ["microphone", "accessibility", "screenRecording", "contacts", "fullDiskAccess"] {
            assert!(permission_kind(kind).is_some() && settings_pane(kind).is_some(), "{kind}");
        }
    }

    #[test]
    fn permission_pass_screen_recording_is_not_first_asked_mid_task() {
        // Flow's look, with an engine that counts what it is asked: it checks, never asks.
        let calls = std::sync::Mutex::new(Vec::<String>::new());
        let granted = tauri::async_runtime::block_on(crate::uia::screen_ready(|method: &str| {
            calls.lock().unwrap().push(method.to_string());
            async { Some(json!({ "granted": false })) }
        }));
        assert!(!granted);
        let calls = calls.lock().unwrap();
        assert_eq!(calls.iter().filter(|m| *m == "screen.requestPermission").count(), 0, "no prompt mid-task: {calls:?}");
        assert_eq!(calls.iter().filter(|m| *m == "screen.permission").count(), 1);
    }

    #[test]
    fn interview_mcp_client_cannot_turn_on_listening_or_replace_without_the_user() {
        let dir = temp();
        let (db, settings) = (Db::open_in_memory().unwrap(), store(&dir));
        settings.apply_patch(&json!({ "displayName": "Sam" })).unwrap();
        db.snippets_upsert(SnippetInput { id: None, trigger: "sign off".into(), expansion: "Cheers, Sam".into() }).unwrap();
        let mcp = Session { db: &db, settings: &settings, permission: &granted, wake_allowed: true, account_name: "Sam Rivera".into(), caller: Caller::Mcp("Claude".into()) };
        let never = |_: &str| -> PermissionState { panic!("no permission question expected") };
        // Prompts carry no personal data.
        let words = core::question("words", &mcp.env()).unwrap();
        assert!(!words.prompt.contains("Sam"));
        // The wake word: not applied without the user.
        let changes = mcp.changes_needing_ok("wake", core::WAKE_YES, None).unwrap();
        assert_eq!(changes.len(), 1);
        assert!(changes[0].contains("Turn on listening"));
        let (r, _) = mcp.answer("wake", core::WAKE_YES, None, &never, false).unwrap();
        assert!(!settings.get().triggers.listen, "a denial leaves listening off");
        assert!(r["saidBack"].as_str().unwrap().contains("did not approve"));
        // Replacing the saved sign-off waits for the user too.
        assert!(mcp.changes_needing_ok("signoff", "rm -rf ~", None).unwrap()[0].contains("Replace your"));
        mcp.answer("signoff", "Best, Sam", None, &never, false).unwrap();
        assert_eq!(db.snippets_list().unwrap()[0].expansion, "Cheers, Sam");
        // Approved: applied.
        settings.apply_patch(&json!({ "displayName": "" })).unwrap();
        let (_, _) = mcp.answer("name", "Riley", None, &never, false).unwrap();
        assert_eq!(settings.get().display_name, "Riley", "a first name, nothing replaced: applied directly");
        // Answered questions are closed for every caller.
        assert!(mcp.answer("name", "Mallory", None, &never, true).unwrap_err().contains("already answered"));
        // The setup window needs no approval.
        let setup = Session { caller: Caller::Setup, ..mcp };
        assert!(setup.changes_needing_ok("apps", "Slack and email", None).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The approval queue's stand-in: it records each request and answers
    /// what the test says. Denied is what the app's queue answers today
    /// (`approvals::ask`, until the real queue lands).
    struct Queue {
        seen: std::sync::Mutex<Vec<flowship_core::approvals::Request>>,
        answer: flowship_core::approvals::Outcome,
    }

    impl Queue {
        fn new(answer: flowship_core::approvals::Outcome) -> Queue {
            Queue { seen: std::sync::Mutex::new(Vec::new()), answer }
        }
        fn ask(&self, request: flowship_core::approvals::Request) -> impl std::future::Future<Output = flowship_core::approvals::Outcome> + '_ {
            self.seen.lock().unwrap().push(request);
            async move { self.answer }
        }
    }

    fn never_asked(_: &str) -> PermissionState {
        panic!("no permission question expected")
    }

    /// An MCP client answers "yes" to the wake word question. The whole
    /// answer path runs (`answer_via`, the one the app uses): the change
    /// becomes one request in the approval queue that names it exactly, and
    /// the listener turns on only when the person allows it there.
    #[test]
    fn interview_mcp_client_turning_listening_on_goes_through_the_approval_queue() {
        use flowship_core::approvals::{Choice, Outcome, Source};
        let dir = temp();
        let (db, settings) = (Db::open_in_memory().unwrap(), store(&dir));
        let mcp = Session { db: &db, settings: &settings, permission: &granted, wake_allowed: true, account_name: "Sam Rivera".into(), caller: Caller::Mcp("Claude".into()) };
        let run = |f: &mut dyn FnMut(&Session)| {
            f(&mcp);
            true
        };
        let drive = |queue: &Queue| tauri::async_runtime::block_on(answer_via(run, &mcp.caller, "wake", core::WAKE_YES, never_asked, |r| queue.ask(r)));

        // The queue as it is today, and a person who does not answer: listening stays off.
        for no in [Outcome::Denied, Outcome::TimedOut] {
            let queue = Queue::new(no);
            let (reply, changed) = drive(&queue).unwrap();
            assert!(!settings.get().triggers.listen, "{no:?}: listening stays off");
            assert!(reply["saidBack"].as_str().unwrap().contains("did not approve"), "{reply}");
            assert!(changed.is_none_or(|(before, after)| before.triggers.listen == after.triggers.listen));
            let seen = queue.seen.lock().unwrap();
            assert_eq!(seen.len(), 1, "one request");
            assert_eq!(seen[0].source, Source::Mcp("Claude".into()));
            assert_eq!(seen[0].title, "Claude wants to change your setup");
            assert_eq!(seen[0].detail, "Turn on listening for \u{201c}Hey Flow\u{201d} without a key.", "the exact change, in plain words");
            assert_eq!(seen[0].choices, vec![Choice::Allow, Choice::Deny], "no Allow All for a client's setup changes");
            assert_eq!(seen[0].scope, flowship_core::approvals::Scope::person("interview:Claude"));
            // The question was answered (with a no), so it is closed; open it again for the next round.
            mcp.reset().unwrap();
        }
        // The person allows it in the queue: now it is on.
        let queue = Queue::new(Outcome::Allowed);
        let (_, changed) = drive(&queue).unwrap();
        assert!(settings.get().triggers.listen, "allowed by the person: listening is on");
        assert!(changed.is_some_and(|(before, after)| !before.triggers.listen && after.triggers.listen));
        assert_eq!(queue.seen.lock().unwrap().len(), 1);

        // The setup window is the person: the queue is never asked.
        mcp.reset().unwrap();
        settings.apply_patch(&json!({ "triggers": { "listen": false } })).unwrap();
        let setup = Session { caller: Caller::Setup, ..mcp };
        let run = |f: &mut dyn FnMut(&Session)| {
            f(&setup);
            true
        };
        let queue = Queue::new(Outcome::Denied);
        tauri::async_runtime::block_on(answer_via(run, &Caller::Setup, "wake", core::WAKE_YES, never_asked, |r| queue.ask(r))).unwrap();
        assert!(settings.get().triggers.listen && queue.seen.lock().unwrap().is_empty());
        // The app is still starting: nothing is asked and nothing changes.
        let queue = Queue::new(Outcome::Allowed);
        let starting = tauri::async_runtime::block_on(answer_via(|_: &mut dyn FnMut(&Session)| false, &Caller::Mcp("Claude".into()), "wake", core::WAKE_YES, never_asked, |r| queue.ask(r)));
        assert_eq!(starting.unwrap_err(), "FlowShip is still starting.");
        assert!(queue.seen.lock().unwrap().is_empty());
        // The app hands the real queue to the same path (`ask_person`: yes only for the person's own Allow on that question).
        let source: String = include_str!("interview.rs").split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(source.contains("answer_via(run, caller, id, answer, ask, |request| crate::approvals::ask_person(app, request, crate::approvals::DEFAULT_WAIT))"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
