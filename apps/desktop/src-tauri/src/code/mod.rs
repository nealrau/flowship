//! Code mode (experimental): FlowShip's own provider-neutral tool loop (D32),
//! run with the user's own API key from the Keychain (D33).
//!
//! | Module | What it does |
//! |---|---|
//! | `session` | the loop, permission answers, stop, the system prompt |
//! | `tools` | read_file, list_dir, glob, grep, write_file, edit_file, run_command |
//! | `anthropic` | Anthropic's Messages API (streamed) |
//! | `openai` | OpenAI-compatible Chat Completions |
//! | `net` | HTTP, retries, plain error messages |
//! | `premium` | FlowShip Premium for Flow tasks: pacing waits, plain errors |
//! | `sse` | the stream reader |
//! | `events` | the 'code-event' shapes |
//!
//! The key never leaves Rust: it is read from the Keychain when a session
//! starts and sent only to the chosen provider. Nothing is logged except
//! which provider and model a session used.

pub(crate) mod anthropic;
pub(crate) mod catalog;
pub(crate) mod declines;
pub(crate) mod events;
pub(crate) mod net;
pub(crate) mod openai;
pub(crate) mod picks;
pub(crate) mod premium;
pub(crate) mod remote_plan;
pub(crate) mod rules;
pub(crate) mod session;
mod sse;
pub(crate) mod timing;
pub(crate) mod tokens;
pub(crate) mod tools;

use crate::db::{ProviderKeyStatus, new_id};
use crate::state::AppState;
use events::CodeEvent;
use flowship_core::task::{self, StructuredTask};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use session::{Broker, Conversation, Session};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// Managed state for Code mode: running sessions and one HTTP client.
pub struct CodeState {
    sessions: Mutex<HashMap<String, Arc<Broker>>>,
    http: Result<reqwest::Client, String>,
}

impl Default for CodeState {
    fn default() -> CodeState {
        CodeState { sessions: Mutex::default(), http: provider_client() }
    }
}

/// The client for the AI providers. Connections are kept open between tasks (`crate::ready` opens one at launch
/// and refreshes it), so a task never waits for DNS, TCP and TLS. One whose other end has gone (a network that
/// changed, a Mac that slept) is found out in about half a minute, not minutes.
pub(crate) fn provider_client() -> Result<reqwest::Client, String> {
    crate::net::builder()
        .connect_timeout(Duration::from_secs(10))
        .pool_idle_timeout(Duration::from_secs(15 * 60))
        .tcp_keepalive(Duration::from_secs(10))
        .tcp_keepalive_interval(Duration::from_secs(5))
        .tcp_keepalive_retries(4u32)
        .user_agent(format!("{}/{}", crate::brand::app_name(), env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("The network client could not start: {e}"))
}

impl CodeState {
    /// The shared network client (Agent's screen tasks use it too).
    pub fn http(&self) -> Result<reqwest::Client, String> {
        self.http.clone()
    }

    /// Stops every session (`crate::emergency`).
    pub fn stop_all(&self) {
        for (_, broker) in self.sessions().drain() {
            broker.stop();
        }
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<String, Arc<Broker>>> {
        self.sessions.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `StructuredTask` in bridge/types.ts.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TaskView {
    pub goal: String,
    pub context: String,
    pub constraints: Vec<String>,
    pub done_when: Vec<String>,
}

impl From<StructuredTask> for TaskView {
    fn from(t: StructuredTask) -> TaskView {
        TaskView { goal: t.goal, context: t.context, constraints: t.constraints, done_when: t.done_when }
    }
}

impl From<TaskView> for StructuredTask {
    fn from(t: TaskView) -> StructuredTask {
        StructuredTask { goal: t.goal, context: t.context, constraints: t.constraints, done_when: t.done_when }
    }
}

/// The engine's `llm.shapeTask` answer, if it is usable.
fn read_shaped(v: &Value) -> Option<TaskView> {
    let list = |key: &str| -> Vec<String> {
        v.get(key).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()).unwrap_or_default()
    };
    let goal = v.get("goal").and_then(Value::as_str).map(str::trim).filter(|g| !g.is_empty())?.to_string();
    let context = v.get("context").and_then(Value::as_str).unwrap_or("").trim().to_string();
    Some(TaskView { goal, context, constraints: list("constraints"), done_when: list("doneWhen") })
}

/// The prompt for the model: a structured task or plain text.
fn task_prompt(task: &Value) -> Result<String, String> {
    match task {
        Value::String(text) if !text.trim().is_empty() => Ok(text.trim().to_string()),
        Value::Object(_) => {
            let view: TaskView = serde_json::from_value(task.clone()).map_err(|_| "That task could not be read.".to_string())?;
            if view.goal.trim().is_empty() {
                return Err("Say what you want done first.".into());
            }
            Ok(task::to_prompt(&view.into()))
        }
        _ => Err("Say what you want done first.".into()),
    }
}

/// The project folder, resolved. Not the whole disk or the home folder itself.
fn project_root(dir: &str) -> Result<PathBuf, String> {
    let dir = dir.trim();
    if dir.is_empty() {
        return Err("Choose a project folder first.".into());
    }
    let root = std::fs::canonicalize(dir).map_err(|_| "That project folder does not exist.".to_string())?;
    if !root.is_dir() {
        return Err("Choose a folder, not a file.".into());
    }
    let home = std::env::var_os(if cfg!(target_os = "windows") { "USERPROFILE" } else { "HOME" }).and_then(|h| std::fs::canonicalize(h).ok());
    if root.parent().is_none() || home.as_deref() == Some(root.as_path()) {
        return Err("Choose a project folder, not the whole disk or your home folder.".into());
    }
    Ok(root)
}

/// Which service a session uses, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub provider: String,
    pub name: String,
    pub base_url: String,
    pub model: String,
    /// Reasoning effort for OpenAI-compatible providers, set only where the
    /// provider's list said the model takes one (`picks::credentials`).
    pub effort: Option<&'static str>,
    /// The fast model for quick steps (Agent speed), when Flow chose a pair
    /// from the provider's list; None runs every step on `model`.
    pub fast: Option<String>,
    /// Its reasoning effort, where the list says it takes one.
    pub fast_effort: Option<&'static str>,
}

pub(crate) fn provider_name(provider: &str, base_url: &str) -> String {
    match provider {
        "anthropic" => "Anthropic".into(),
        "openai" => "OpenAI".into(),
        "openrouter" => "OpenRouter".into(),
        "groq" => "Groq".into(),
        "xai" => "xAI".into(),
        "google" => "Google Gemini".into(),
        "mistral" => "Mistral".into(),
        "deepseek" => "DeepSeek".into(),
        "cerebras" => "Cerebras".into(),
        "huggingface" => "Hugging Face".into(),
        "nvidia" => "NVIDIA".into(),
        "together" => "Together AI".into(),
        _ => base_url.split("://").nth(1).and_then(|rest| rest.split('/').next()).filter(|host| !host.is_empty()).map(str::to_string).unwrap_or_else(|| "your provider".into()),
    }
}

/// The provider id of FlowShip's Premium service (contracts.md, Account and Premium).
pub const PREMIUM: &str = "premium";

/// Where keys are kept, as the user knows it (builder-windows, idea 9): the Keychain on macOS; on Windows the
/// vault's one file, protected for the user's Windows account (W24, `crate::vault`).
pub const KEY_STORE: &str = if cfg!(target_os = "windows") { "protected key file on this PC" } else { "Keychain" };
/// This computer, as the user calls it.
pub const COMPUTER: &str = if cfg!(target_os = "windows") { "PC" } else { "Mac" };

/// What runs Agent and Flow tasks: the key marked "In use" first, and the
/// Premium service when there is no key (contracts.md). Code mode stays on
/// the user's own key (`choose`). A Premium choice's model is chosen from the
/// service's own list when the task starts (`picks::credentials`).
pub fn choose_for_flow(keys: &[ProviderKeyStatus], premium: Option<&crate::account::PremiumAccess>) -> Result<Choice, String> {
    match (keys.is_empty(), premium) {
        (true, Some(p)) => {
            net::check_base_url(&p.base_url)?;
            Ok(Choice { provider: PREMIUM.into(), name: format!("{} Premium", crate::brand::app_name()), base_url: p.base_url.clone(), ..Choice::default() })
        }
        _ => choose(keys),
    }
}

/// The key saved or picked most recently ("Use this key"): any provider, so a
/// free key works as well as a paid one (D95). Flow chose its model when it
/// was saved (idea 6); a key with none says how to get one.
pub fn choose(keys: &[ProviderKeyStatus]) -> Result<Choice, String> {
    let key = keys.first().ok_or("Add an API key for a model provider in Code settings first.")?;
    let base_url = key
        .base_url
        .clone()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| (key.provider == "anthropic").then(|| "https://api.anthropic.com".to_string()))
        .ok_or("This key has no service address. Add the key again with its base URL.")?;
    net::check_base_url(&base_url)?;
    let name = provider_name(&key.provider, &base_url);
    // Flow chose the model from the provider's list when the key was saved.
    // Only Anthropic's default comes from its own reference; other names are never guessed.
    let model = match key.model.clone().filter(|m| !m.trim().is_empty()) {
        Some(model) => model,
        None if key.provider == "anthropic" => anthropic::DEFAULT_MODEL.to_string(),
        None => return Err(format!("{} could not choose a model for {name}: its model list could not be read. Open Code, Key and folder and use Change.", crate::brand::assistant_name())),
    };
    Ok(Choice { provider: key.provider.clone(), name, base_url, model, ..Choice::default() })
}

/// Agent planning with the remote model (Settings, "Use a remote model for
/// Agent"): the provider of the user's Code key, Anthropic first. `None` when
/// there is no key; an error when the provider could not plan, so the caller
/// falls back to the on-device model. Returns the plan JSON and a label for it.
pub async fn plan_remotely(app: &AppHandle, keys: &[ProviderKeyStatus], params: &Value) -> Result<Option<(Value, String)>, String> {
    let premium = crate::account::premium_access(app);
    if keys.is_empty() && premium.is_none() {
        return Ok(None);
    }
    let choice = choose_for_flow(keys, premium.as_ref())?;
    let http = app.state::<CodeState>().http()?;
    let (choice, key) = picks::credentials(app, choice).await?;
    log::info!("agent: planning with {} on {} (remote model)", choice.model, choice.name);
    let plan = remote_plan::request(&http, &choice, &key, params).await?;
    Ok(Some((plan, format!("{} on {} (remote)", choice.model, choice.name))))
}

#[tauri::command]
pub async fn code_shape_task(state: State<'_, AppState>, spoken: String) -> Result<TaskView, String> {
    let spoken = spoken.trim().to_string();
    if spoken.is_empty() {
        return Err("Say what you want built or fixed first.".into());
    }
    let params = json!({ "spoken": spoken, "timeoutMs": 5500 });
    let shaped = if crate::llm::ready(&state.paths.models()) {
        crate::llm::request(&state.paths.models(), "llm.shapeTask", params, Duration::from_secs(20)).await
    } else {
        Err("Flow's on-device model is not downloaded".to_string())
    };
    match shaped {
        Ok(v) => {
            if let Some(shaped) = read_shaped(&v) {
                return Ok(shaped);
            }
            log::info!("code: the on-device model's task was empty; using the built-in shaper");
        }
        Err(e) => log::info!("code: the on-device model did not shape the task ({e})"),
    }
    Ok(task::shape(&spoken).into())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_start(app: AppHandle, state: State<'_, AppState>, code: State<'_, CodeState>, task: Value, project_dir: String) -> Result<Value, String> {
    crate::restricted::check()?;
    let prompt = task_prompt(&task)?;
    let root = project_root(&project_dir)?;
    let choice = choose(&state.db.keys_list()?)?;
    let http = code.http.clone()?;
    let provider = choice.provider.clone();
    let key = tauri::async_runtime::spawn_blocking(move || crate::keys::load_secret(&provider))
        .await
        .map_err(|_| "The keychain did not answer.".to_string())??
        .ok_or_else(|| format!("The {} key is missing from the {KEY_STORE}. Add it again in Code settings.", choice.name))?;

    let windows = cfg!(target_os = "windows");
    let project = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "project".into());
    let system = session::system_prompt(&project, windows);
    let mut conversation: Box<dyn Conversation> = if choice.provider == "anthropic" {
        Box::new(anthropic::AnthropicConversation::new(http, key, &choice.base_url, &choice.model, system, tools::specs(), &prompt))
    } else {
        Box::new(openai::OpenAiConversation::new(http, key, &choice.base_url, &choice.model, &choice.name, &choice.provider, system, &tools::specs(), &prompt))
    };

    let session_id = new_id();
    let broker = Arc::new(Broker::default());
    code.sessions().insert(session_id.clone(), broker.clone());
    let emit_app = app.clone();
    let emit_id = session_id.clone();
    let emit: Arc<dyn Fn(CodeEvent) + Send + Sync> = Arc::new(move |event: CodeEvent| {
        if let Err(e) = emit_app.emit("code-event", json!({ "sessionId": emit_id, "event": event })) {
            log::warn!("code: could not send an event to the window: {e}");
        }
    });
    let session =
        Session { root, windows, broker, emit, max_tool_calls: session::MAX_TOOL_CALLS, command_timeout: session::COMMAND_TIMEOUT, provider: choice.name.clone(), model: choice.model.clone() };
    log::info!("code: session started with {} ({})", choice.name, choice.model);
    let done_id = session_id.clone();
    tauri::async_runtime::spawn(async move {
        let end = session::run(conversation.as_mut(), &session).await;
        match &end {
            session::End::Done(usage) => log::info!("code: session done ({} tokens in, {} from the cache, {} out)", usage.input_tokens, usage.cache_read_tokens, usage.output_tokens),
            session::End::Failed(_) => log::info!("code: session ended with an error"),
            session::End::Stopped => log::info!("code: session stopped"),
        }
        if let Some(state) = app.try_state::<CodeState>() {
            state.sessions().remove(&done_id);
        }
    });
    Ok(json!({ "sessionId": session_id }))
}

/// The user's answer to one request. `always`: they chose "Allow all edits
/// this session" or "Always allow this command", so the window answers later
/// requests of that kind itself, and the model is told so.
#[tauri::command(rename_all = "camelCase")]
pub async fn code_respond(code: State<'_, CodeState>, session_id: String, request_id: String, allow: bool, always: Option<bool>) -> Result<(), String> {
    let broker = code.sessions().get(&session_id).cloned().ok_or("That session has ended.")?;
    broker.answer(&request_id, session::Answer { allow, always: allow && always.unwrap_or(false) })
}

#[tauri::command(rename_all = "camelCase")]
pub async fn code_stop(code: State<'_, CodeState>, session_id: String) -> Result<(), String> {
    // A session that already ended needs nothing more.
    if let Some(broker) = code.sessions().remove(&session_id) {
        broker.stop();
    }
    Ok(())
}

#[tauri::command]
pub async fn code_pick_project(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    // The blocking picker must not run on the main thread.
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().set_title("Choose a project folder").blocking_pick_folder())
        .await
        .map_err(|_| "The folder picker closed unexpectedly.".to_string())?;
    match picked {
        None => Ok(None),
        Some(path) => path.into_path().map(|p| Some(p.to_string_lossy().into_owned())).map_err(|_| "That folder cannot be used.".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(provider: &str, base_url: Option<&str>, model: Option<&str>) -> ProviderKeyStatus {
        ProviderKeyStatus { provider: provider.into(), hint: "x...1234".into(), base_url: base_url.map(str::to_string), model: model.map(str::to_string), verified: false }
    }

    #[test]
    fn the_newest_key_is_used_and_other_providers_need_a_model() {
        // Keys arrive newest first (saved or picked with "Use this key"), whatever the provider.
        let keys = vec![key("anthropic", Some("https://api.anthropic.com"), None), key("google", Some("https://generativelanguage.googleapis.com/v1beta/openai"), Some("gemini-2.5-flash"))];
        let c = choose(&keys).unwrap();
        assert_eq!((c.provider.as_str(), c.model.as_str(), c.name.as_str()), ("anthropic", "claude-opus-5-5", "Anthropic"));
        let free = choose(&keys[1..]).unwrap();
        assert_eq!((free.provider.as_str(), free.model.as_str(), free.name.as_str()), ("google", "gemini-2.5-flash", "Google Gemini"));
        // No guessed model names for anyone but Anthropic.
        assert!(choose(&[key("openai", Some("https://api.openai.com/v1"), None)]).unwrap_err().starts_with("Flow could not choose a model for OpenAI"));
        assert!(choose(&[key("groq", Some("https://api.groq.com/openai/v1"), Some(" "))]).unwrap_err().contains("Groq: its model list could not be read"));
        let own = choose(&[key("openai", Some("https://api.openai.com/v1"), Some("gpt-6.2-sol"))]).unwrap();
        assert_eq!(own.model, "gpt-6.2-sol");
        let local = choose(&[key("custom", Some("http://localhost:11434/v1"), Some("qwen3-coder"))]).unwrap();
        assert_eq!(local.name, "localhost:11434");
        assert!(choose(&[key("custom", Some("http://localhost:11434/v1"), None)]).unwrap_err().contains("localhost:11434"));
        assert!(choose(&[key("custom", Some("http://llm.example.com/v1"), Some("m"))]).unwrap_err().contains("https"));
        assert!(choose(&[]).unwrap_err().contains("Add an API key"));
    }

    /// The Premium contract: a key the user saved ("In use") first, Premium when there is none.
    #[test]
    fn save_key_picks_model_flow_uses_the_key_in_use_then_premium() {
        let premium = crate::account::PremiumAccess { base_url: "https://cloud.example.com/v1".into(), token: "t".into() };
        let keys = vec![key("groq", Some("https://api.groq.com/openai/v1"), Some("qwen/qwen3.8-27b"))];
        assert_eq!(choose_for_flow(&keys, Some(&premium)).unwrap().provider, "groq");
        let p = choose_for_flow(&[], Some(&premium)).unwrap();
        assert_eq!((p.provider.as_str(), p.base_url.as_str(), p.model.as_str()), (PREMIUM, "https://cloud.example.com/v1", ""));
        assert!(choose_for_flow(&[], None).unwrap_err().contains("Add an API key"));
    }

    #[test]
    fn tasks_become_prompts() {
        let structured = json!({"goal": "Add a retry to fetchProfile.", "context": "The profile page is flaky.", "constraints": ["Don't touch auth."], "doneWhen": ["Profile tests pass."]});
        let prompt = task_prompt(&structured).unwrap();
        assert!(prompt.starts_with("Goal: Add a retry"));
        assert!(prompt.contains("Constraints:\n- Don't touch auth.") && prompt.contains("Done when:\n- Profile tests pass."));
        assert_eq!(task_prompt(&json!("  fix the build  ")).unwrap(), "fix the build");
        assert!(task_prompt(&json!({"goal": " "})).is_err());
        assert!(task_prompt(&json!(42)).is_err());
        let shaped = read_shaped(&json!({"goal": "Fix it.", "context": "", "constraints": ["Keep it small.", " "], "doneWhen": [], "latencyMs": 300})).unwrap();
        assert_eq!(shaped, TaskView { goal: "Fix it.".into(), context: String::new(), constraints: vec!["Keep it small.".into()], done_when: vec![] });
        assert!(read_shaped(&json!({"goal": ""})).is_none());
        assert_eq!(serde_json::to_value(&shaped).unwrap()["doneWhen"], json!([]));
    }

    #[test]
    fn projects_are_folders_but_not_the_disk_or_home() {
        assert!(project_root("/").is_err());
        assert!(project_root("").is_err());
        if let Some(home) = std::env::var_os("HOME") {
            assert!(project_root(&home.to_string_lossy()).is_err());
        }
        let dir = std::env::temp_dir().join(format!("flowship-code-project-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(project_root(&dir.to_string_lossy()).is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
