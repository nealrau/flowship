//! Flow MCP, FlowShip's end (D72): other agents (Claude Code, Codex, any MCP
//! client) use Flow through the `flowship-mcp` bridge, which relays each tool
//! call over a Unix socket to this module (docs/mcp-protocol.md).
//!
//! | Module | What it does |
//! |---|---|
//! | `server` | the socket, connections, hello, calls, cancel, approvals |
//! | `tools` | each tool on the `uia` layer, with the permission rules |
//! | `clients` | the agents that asked, and the user's answers |
//!
//! The socket exists only while Settings `mcpEnabled` is on. Each new client
//! waits for the user's OK on its first call (the approval queue, or Settings, Other agents); actions
//! that pause wait for the user's OK in the approval queue and as a one-step plan on the Agent screen,
//! answered with the Agent's own approve and deny. Esc and `mcp_stop` end
//! calls in flight, and every action lands in the action log with the
//! client's name.

mod address;
pub mod browser;
/// Windows: the Chrome extension's pipe, the host's registry key, and the check of the program (idea 12).
#[cfg(windows)]
mod chrome_pipe;
mod clients;
pub mod connect;
/// Windows: the per-user named pipe (idea 9).
#[cfg(windows)]
mod pipe;
mod server;
mod setup;
/// The private Unix sockets (macOS).
#[cfg(unix)]
mod socket;
mod tools;

#[cfg(test)]
mod tests;

pub use clients::McpClient;
use server::{APPROVAL_WAIT, AppSide, Ask, Server};

use crate::agent::{ActionLogEntry, AgentState, Mode, Outcome};
use crate::state::AppState;
use crate::uia::{AppRef, Native, Uia, UiaError, UiaState};
use flowship_core::permissions::{CustomRules, PermissionMode};
use flowship_mcp::wire::ClientInfo;
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};

const CLIENTS_KEY: &str = "mcp.clients";

/// FlowShip, as the socket server sees it.
struct TauriSide {
    app: AppHandle,
}

impl TauriSide {
    fn settings(&self) -> Option<crate::settings::Settings> {
        self.app.try_state::<AppState>().map(|s| s.settings.get())
    }
}

impl AppSide for TauriSide {
    fn enabled(&self) -> bool {
        self.settings().is_some_and(|s| s.mcp_enabled)
    }

    fn permission(&self) -> (PermissionMode, CustomRules) {
        let s = self.settings().unwrap_or_default();
        (s.mcp_permission.core(), s.agent_custom_rules.core())
    }

    fn execution(&self) -> Mode {
        self.settings().map(|s| s.agent_execution).unwrap_or_default()
    }

    fn voice_on(&self) -> bool {
        self.settings().is_some_and(|s| s.speak_replies)
    }

    fn version(&self) -> String {
        self.app.package_info().version.to_string()
    }

    fn uia(&self) -> Arc<Uia<Native>> {
        self.app.state::<UiaState>().uia()
    }

    fn look(&self, app: Option<String>, element: Option<String>, ocr: bool) -> BoxFuture<'static, Result<Value, UiaError>> {
        let handle = self.app.clone();
        Box::pin(async move {
            let uia = handle.try_state::<UiaState>().ok_or_else(|| UiaError::Failed("FlowShip is still starting.".into()))?;
            uia.look(app, element, ocr).await
        })
    }

    fn screen_recording(&self) -> BoxFuture<'static, bool> {
        let handle = self.app.clone();
        Box::pin(async move {
            match handle.try_state::<UiaState>() {
                Some(uia) => uia.permissions().await.1,
                None => false,
            }
        })
    }

    fn load_clients(&self) -> Option<String> {
        self.app.try_state::<AppState>().and_then(|s| s.db.kv_get(CLIENTS_KEY).ok().flatten())
    }

    fn save_clients(&self, json: &str) {
        if let Some(state) = self.app.try_state::<AppState>()
            && let Err(e) = state.db.kv_set(CLIENTS_KEY, json)
        {
            log::warn!("mcp: could not save the client list: {e}");
        }
    }

    fn client_changed(&self, client: &McpClient, asking: bool) {
        let _ = self.app.emit("mcp-client", client);
        if asking {
            // The question waits in the approval queue, which never takes focus (idea 4).
            // Settings, Other agents can still answer it.
            // A second call from the same client joins the card that waits, and
            // only the user's own answer is saved (approvals::mcp_client).
            let (id, name, app) = (client.id.clone(), client.name.clone(), self.app.clone());
            tauri::async_runtime::spawn(async move {
                let Some(allow) = crate::approvals::mcp_client(crate::approvals::queue(&app), &id, &name).await else { return };
                let still_waiting = app.try_state::<McpState>().and_then(|m| m.server.client_status(&id)) == Some(clients::Status::Waiting);
                if still_waiting
                    && let Some(mcp) = app.try_state::<McpState>()
                    && let Err(e) = mcp.server.set_client(&id, allow)
                {
                    log::warn!("mcp: {e}");
                }
            });
        } else if client.status != clients::Status::Waiting {
            crate::approvals::withdraw(&self.app, &crate::approvals::mcp_client_id(&client.id));
        }
    }

    fn ask(&self, ask: &Ask) {
        let plan = approval_plan(ask, "waiting-approval", None);
        let _ = self.app.emit("agent-plan", &plan);
        // The question waits in the approval queue, which never takes focus (idea 4).
        // The Agent screen shows it too and can answer it.
        let request = queue_request(ask);
        let (app, plan_id) = (self.app.clone(), ask.plan_id.clone());
        tauri::async_runtime::spawn(async move {
            // Only the user's own answer goes back; answered elsewhere first is "no longer waiting", which is fine.
            if let Some(allow) = crate::approvals::mcp_action(crate::approvals::queue(&app), request).await {
                let _ = answer(&app, &plan_id, allow);
            }
        });
        let spoken = format!("{} wants me to {}. {} Is that OK?", ask.client, lower_first(&ask.title), ask.reason);
        crate::voice::say_reply(&self.app, &ask.plan_id, &spoken);
    }

    fn settled(&self, ask: &Ask, answer: Option<bool>) {
        crate::approvals::withdraw(&self.app, &ask.plan_id);
        let (status, result) = match answer {
            Some(true) => ("done", "You said yes."),
            Some(false) => ("skipped", "You said no."),
            None => ("skipped", "This is no longer waiting."),
        };
        let _ = self.app.emit("agent-plan", &approval_plan(ask, status, Some(result)));
    }

    fn log(&self, client: Option<&str>, tool: &str, description: &str, outcome: Outcome) {
        if let Some(agent) = self.app.try_state::<AgentState>() {
            agent.action_log().record_ui(client, tool, description, outcome);
        }
    }

    fn log_entries(&self) -> Vec<ActionLogEntry> {
        self.app.try_state::<AgentState>().map(|a| a.log_entries()).unwrap_or_default()
    }

    fn say(&self, client: &str, text: &str) -> bool {
        self.uia().caption(Some(client), text);
        let on = self.voice_on();
        if on {
            crate::voice::say_reply(&self.app, "mcp-say", text);
        }
        on
    }

    fn open(&self, kind: &str, target: &str, background: bool) -> Result<String, String> {
        let what = match kind {
            "app" => crate::agent::OpenTarget::App(target),
            "url" => crate::agent::OpenTarget::Url(target),
            _ => crate::agent::OpenTarget::Settings(target),
        };
        crate::agent::open_for_mcp(what, background)
    }

    fn front_app(&self) -> Option<AppRef> {
        use crate::uia::Platform;
        self.uia().platform().front_app().ok()
    }

    fn interview_status(&self, client: &ClientInfo) -> Value {
        crate::interview::status(&self.app, &interview_caller(client))
    }

    fn interview_next(&self, client: &ClientInfo) -> Option<Value> {
        crate::interview::next(&self.app, &interview_caller(client))
    }

    fn interview_answer(&self, client: &ClientInfo, id: &str, answer: &str) -> Result<Value, String> {
        // Called off the async workers (`setup::step`): the approval queue may make it wait for the person.
        tauri::async_runtime::block_on(crate::interview::answer(&self.app, &interview_caller(client), id, answer))
    }

    fn interview_skip(&self, client: &ClientInfo, id: &str) -> Result<Value, String> {
        crate::interview::skip(&self.app, &interview_caller(client), id)
    }
}

/// Who an MCP client is to the interview: the client, by the name FlowShip
/// shows for it. Never the setup window, so a client's answer that would
/// turn the always-on listener on, open a permission's pane, or replace
/// something saved goes to the approval queue (`interview::answer_via`).
pub(crate) fn interview_caller(client: &ClientInfo) -> crate::interview::Caller {
    let name = if client.display_name.trim().is_empty() { client.name.trim() } else { client.display_name.trim() };
    crate::interview::Caller::Mcp(if name.is_empty() { "Another agent".to_string() } else { name.to_string() })
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// An action waiting for the user's OK as a one-step plan (`AgentPlan` in
/// bridge/types.ts). Its id starts with "mcp-", which the Agent's approve and
/// deny route back here.
/// The question as the approval queue gets it.
fn queue_request(ask: &Ask) -> flowship_core::approvals::Request {
    match &ask.person_only {
        // A field that holds text Flow did not write: the person's card shows it; Allow and Deny only (L37).
        Some(detail) => crate::approvals::mcp_field_request(&ask.plan_id, &ask.client_id, &ask.client, &ask.title, detail),
        None => crate::approvals::mcp_action_request(&ask.plan_id, &ask.client_id, &ask.client, &ask.title, &ask.reason),
    }
}

fn approval_plan(ask: &Ask, status: &str, result: Option<&str>) -> Value {
    let mut step = json!({
        "id": "s1",
        "title": ask.title,
        "tool": ask.tool,
        "risk": "change",
        "needsApproval": true,
        "status": status,
        "verdict": "pause",
        "reason": ask.reason,
    });
    if let Some(result) = result {
        step["result"] = json!(result);
    }
    json!({
        "id": ask.plan_id,
        "request": format!("{} asked Flow to {}.", ask.client, lower_first(&ask.title)),
        "summary": format!("{} wants Flow to {}.", ask.client, lower_first(&ask.title)),
        "reply": format!("{} wants me to {}. {}", ask.client, lower_first(&ask.title), ask.reason),
        "steps": [step],
        "model": ask.client,
        "createdAt": crate::db::now_iso(),
    })
}

/// Managed state: the socket server.
pub struct McpState {
    server: Arc<Server>,
    /// The Chrome extension's link (idea 12); it listens only after Connect Chrome.
    chrome: Arc<browser::Link>,
}

impl McpState {
    pub fn new(app: AppHandle) -> McpState {
        // Only FlowShip's own host, started by Chrome, may speak for the extension.
        let check: browser::PeerCheck = Arc::new(|pid| browser::stable_server_path(server_path()).is_ok_and(|server| browser::is_chrome_host(pid, &server)));
        let chrome = browser::Link::with_peer_check(app.package_info().version.to_string(), browser::allowed_origins(false), Some(check));
        browser::set_global(chrome.clone());
        McpState { server: Server::new(Arc::new(TauriSide { app }), APPROVAL_WAIT), chrome }
    }

    /// Listens for the Chrome extension while Connect Chrome is on (at startup and when it changes).
    /// A call of another agent is in flight or one of its actions is running (`Server::working`).
    pub fn working(&self) -> bool {
        self.server.working()
    }

    pub fn sync_chrome(&self, on: bool, allow_unpacked: bool) {
        let _runtime = tauri::async_runtime::handle().inner().enter();
        if on {
            // The connection file may be out of date (an update added the store id, the app moved).
            if let Ok(base) = browser::manifest_base() {
                browser::keep_current(&self.chrome, &base, true, allow_unpacked);
            }
            match flowship_mcp::wire::chrome_socket_path() {
                Some(path) => {
                    if let Err(e) = self.chrome.listen(&path) {
                        log::warn!("chrome: {e}");
                    }
                }
                None => log::warn!("chrome: there is no folder for the socket"),
            }
        } else {
            self.chrome.close();
        }
    }

    /// Listens when the setting is on (at startup and when it is turned on).
    pub fn sync(&self, on: bool) {
        // Startup calls this on the main thread, outside the async runtime the
        // socket and its accept loop need; entering it here keeps a launch with
        // the setting on from aborting (it did in the first test build).
        let _runtime = tauri::async_runtime::handle().inner().enter();
        if on {
            match socket_path() {
                Some(path) => {
                    if let Err(e) = self.server.listen(&path) {
                        log::warn!("mcp: {e}");
                    }
                }
                None => log::warn!("mcp: there is no folder for the socket"),
            }
        } else {
            self.server.close("disabled", "\"Let other agents use Flow\" was turned off in FlowShip.");
        }
    }

    /// Esc, Stop, or mcp_stop: one client's calls, or every call.
    pub fn stop(&self, client: Option<&str>) {
        self.server.stop(client);
    }

    pub fn shutdown(&self) {
        self.chrome.close();
        self.server.close("disabled", "FlowShip is quitting.");
    }
}

/// `FLOWSHIP_SOCKET`, or flow.sock in FlowShip's data folder.
pub fn socket_path() -> Option<PathBuf> {
    flowship_mcp::wire::default_socket_path()
}

/// Settings turned "Let other agents use Flow" on or off.
pub fn enabled_changed(app: &AppHandle, on: bool) {
    if let Some(mcp) = app.try_state::<McpState>() {
        mcp.sync(on);
    }
}

/// True for the plan ids of actions waiting for the user's OK.
pub fn is_approval(plan_id: &str) -> bool {
    plan_id.starts_with("mcp-")
}

/// The user's answer to an action, from the Agent screen. Returns its title and tool.
pub fn answer(app: &AppHandle, plan_id: &str, allow: bool) -> Result<(String, String), String> {
    let mcp = app.try_state::<McpState>().ok_or("FlowShip is still starting.")?;
    mcp.server.answer(plan_id, allow)
}

/// The bridge inside the app: Contents/MacOS/flowship-mcp, where Tauri puts
/// `externalBin` sidecars, or the dev build's copy.
pub fn server_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
        candidates.push(dir.join(format!("flowship-mcp{}", std::env::consts::EXE_SUFFIX)));
    }
    if cfg!(debug_assertions) {
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries").join(format!(concat!("flowship-mcp-", env!("FLOWSHIP_TARGET_TRIPLE"), "{}"), std::env::consts::EXE_SUFFIX)));
    }
    candidates.into_iter().find(|p| p.is_file())
}

#[tauri::command]
pub async fn mcp_clients(mcp: State<'_, McpState>) -> Result<Vec<McpClient>, String> {
    Ok(mcp.server.clients())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn mcp_set_client(mcp: State<'_, McpState>, id: String, allow: bool) -> Result<McpClient, String> {
    mcp.server.set_client(&id, allow)
}

#[tauri::command]
pub async fn mcp_forget(mcp: State<'_, McpState>, id: String) -> Result<(), String> {
    mcp.server.forget(&id);
    Ok(())
}

#[tauri::command]
pub async fn mcp_stop(app: AppHandle, mcp: State<'_, McpState>, id: Option<String>) -> Result<(), String> {
    mcp.server.stop(id.as_deref());
    // Stop also ends the Allow All of the client (or of every client).
    let queue = crate::approvals::queue(&app);
    match id.as_deref() {
        Some(id) => queue.forget_scope(&crate::approvals::mcp_scope(id)),
        None => queue.forget_scopes(|s| s.starts_with("mcp:")),
    }
    Ok(())
}

#[tauri::command]
pub async fn mcp_server_path() -> Result<String, String> {
    // The path goes into other apps' config files: not one that disappears (a disk image, a quarantined copy).
    browser::stable_server_path(server_path()).map(|p| p.to_string_lossy().into_owned())
}
