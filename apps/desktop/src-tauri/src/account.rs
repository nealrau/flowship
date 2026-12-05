//! The FlowShip account and its plan, Free or Premium (idea 8). Owner: builder-paid.
//!
//! Contract (docs/flow-upgrade/contracts.md): the rest of the app asks only
//! `premium_access`. Free needs no account: the user brings a key.
//!
//! Sign-in goes through the system browser. The app listens on a loopback
//! port (127.0.0.1, a free port) and opens the service's sign-in page, which
//! signs in with Google and sends the browser back to that port with a
//! one-time code. The app trades the code for a session token with its own
//! PKCE verifier, so another program that sees the code cannot use it. The
//! token is kept in the vault under `account:session`; settings keep only
//! what the service last said (signed in, Free or Premium).

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flowship_core::plan::Tier;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::settings::plan::{PlanSettings, loopback_service, valid_username};
use crate::state::AppState;

/// The vault entry that holds the account's session token.
pub const SESSION_NAME: &str = "account:session";

/// How long the app waits for the browser to come back from sign-in.
const SIGN_IN_WAIT: Duration = Duration::from_secs(5 * 60);

/// What Flow needs to run a task on the Premium plan instead of the user's own key.
/// Not `Debug`, so the token cannot reach a log by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct PremiumAccess {
    /// The OpenAI-compatible base address of FlowShip's service, ending in `/v1`
    /// (append `/chat/completions`, as for any OpenAI-compatible key).
    pub base_url: String,
    /// The account's session token. Sent to `base_url` only.
    pub token: String,
}

/// Some when the user is signed in and Premium is active. A key the user
/// marked "In use" still wins (`code::choose`); this is the path without one.
/// When the service answers 429 with code `flow_pacing`, wait
/// `flowship_core::plan::pace_wait(retry-after)` and send the same request again.
#[allow(dead_code)]
pub fn premium_access(app: &AppHandle) -> Option<PremiumAccess> {
    let state = app.try_state::<AppState>()?;
    access_from(&state.settings.get().plan, &Vault)
}

/// `premium_access` without the app: the settings and where the token is kept.
pub fn access_from(plan: &PlanSettings, store: &dyn SessionStore) -> Option<PremiumAccess> {
    if !plan.signed_in || Tier::parse(&plan.tier) != Tier::Premium {
        return None;
    }
    let base = service_url(plan)?;
    let token = session_for(store, &base)?;
    Some(PremiumAccess { base_url: format!("{base}/v1"), token })
}

/* ------------------------------------------------------------ the token */

/// Where the session token is kept: the vault in the app, memory in tests.
pub trait SessionStore: Send + Sync {
    fn get(&self) -> Result<Option<String>, String>;
    fn set(&self, token: &str) -> Result<(), String>;
    fn remove(&self) -> Result<(), String>;
}

/// The vault (builder-shell's `crate::vault`), entry `account:session`.
pub struct Vault;

impl SessionStore for Vault {
    fn get(&self) -> Result<Option<String>, String> {
        crate::vault::get(SESSION_NAME)
    }
    fn set(&self, token: &str) -> Result<(), String> {
        crate::vault::set(SESSION_NAME, token)
    }
    fn remove(&self) -> Result<(), String> {
        crate::vault::remove(SESSION_NAME)
    }
}

/* ------------------------------------------------------------ the service */

/// The service address built into this build: FLOWSHIP_CLOUD_URL at build
/// time, or the local service (services/cloud, port 8787) in debug builds.
pub fn default_service_url() -> Option<&'static str> {
    match option_env!("FLOWSHIP_CLOUD_URL") {
        Some(url) => Some(url),
        None if cfg!(debug_assertions) => Some("http://127.0.0.1:8787"),
        None => None,
    }
}

/// The service address: in a debug build, a development override from the
/// settings when it is an exact loopback address; otherwise the address built
/// into the app, which must be https (or loopback in a debug build). The
/// settings can never point a release build anywhere else.
pub fn choose_service(override_url: &str, debug: bool, built_in: Option<&str>) -> Option<String> {
    if debug && let Some(url) = loopback_service(override_url) {
        return Some(url);
    }
    let url = built_in?.trim().trim_end_matches('/');
    let https = url.starts_with("https://") && reqwest::Url::parse(url).is_ok_and(|u| u.username().is_empty() && u.password().is_none() && u.query().is_none());
    if https {
        return Some(url.to_string());
    }
    if debug { loopback_service(url) } else { None }
}

/// The service to talk to, or None when this build has none yet.
pub fn service_url(plan: &PlanSettings) -> Option<String> {
    choose_service(&plan.service_url, cfg!(debug_assertions), default_service_url())
}

/// The session as kept in the vault: the token and the service that issued it.
#[derive(Serialize, Deserialize)]
struct StoredSession {
    service: String,
    token: String,
}

/// Keeps a token bound to the service that issued it.
pub fn save_session(store: &dyn SessionStore, service: &str, token: &str) -> Result<(), String> {
    let text = serde_json::to_string(&StoredSession { service: service.to_string(), token: token.to_string() }).map_err(|e| e.to_string())?;
    store.set(&text)
}

/// The token for `service`, only when that service issued it. A token saved
/// for another address (or in an older form) is never handed out.
pub fn session_for(store: &dyn SessionStore, service: &str) -> Option<String> {
    let raw = store.get().ok().flatten()?;
    let s: StoredSession = serde_json::from_str(&raw).ok()?;
    (s.service == service && !s.token.trim().is_empty()).then_some(s.token)
}

/// What the service says about the account. Counts and states only.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteAccount {
    pub signed_in: bool,
    pub plan: String,
    pub status: Option<String>,
    pub can_manage: bool,
    pub pace: Option<RemotePace>,
    /// The account number (`acct_` and 32 hex characters); the owner gives Premium by it.
    pub account: Option<String>,
    /// Premium given by FlowShip, not bought.
    pub grant: bool,
    /// The username the person chose (without "@").
    pub username: Option<String>,
    /// True when the account has a Google profile photo the service can fetch.
    pub has_photo: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct RemotePace {
    pub level: f64,
    pub pacing: bool,
}

/// What the Account screen and the plan badge show.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub signed_in: bool,
    /// "free" or "premium".
    pub plan: String,
    pub status: Option<String>,
    pub can_manage: bool,
    /// One plain sentence when Flow is pacing itself or on its fast model.
    pub pace: Option<String>,
    /// False when this build has no service address yet.
    pub available: bool,
    pub checked_at: u64,
    /// The account number, shown so its owner can give it when asked (for a grant). No name or email.
    pub account_id: Option<String>,
    /// Premium given by FlowShip, not bought: nothing to manage in Stripe.
    pub grant: bool,
    /// The @username without "@", when signed in.
    pub username: Option<String>,
    /// True when there is a profile photo to fetch (plan_photo).
    pub has_photo: bool,
}

/// The username as the service sends it, or None: nothing else is shown as one.
pub fn username_of(name: Option<&str>) -> Option<String> {
    name.filter(|n| valid_username(n)).map(str::to_string)
}

/// The account number as the service makes it (`acct_` and 32 lowercase hex
/// characters), or None: nothing else from the service is ever shown as one.
pub fn account_number(id: Option<&str>) -> Option<String> {
    let id = id?;
    let hex = id.strip_prefix("acct_")?;
    (hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| id.to_string())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The view from the settings alone (no network).
pub fn view_from(plan: &PlanSettings, pace: Option<String>) -> AccountView {
    AccountView {
        signed_in: plan.signed_in,
        plan: if plan.signed_in { Tier::parse(&plan.tier).as_str().to_string() } else { "free".into() },
        status: None,
        can_manage: plan.signed_in && Tier::parse(&plan.tier) == Tier::Premium && !plan.grant,
        pace,
        available: service_url(plan).is_some(),
        checked_at: plan.checked_at,
        account_id: None,
        grant: plan.signed_in && plan.grant,
        username: if plan.signed_in { username_of(Some(&plan.username)) } else { None },
        has_photo: false,
    }
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(format!("{}/{}", crate::brand::app_name(), env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|_| "Could not start a network connection.".to_string())
}

async fn json_or_error(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    let body: Value = res.json().await.unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(body);
    }
    let message = body.pointer("/error/message").and_then(Value::as_str).unwrap_or("The FlowShip service did not answer as expected.");
    Err(message.to_string())
}

/// Trades the one-time code and the PKCE verifier for a session token.
pub async fn exchange(http: &reqwest::Client, base: &str, code: &str, verifier: &str) -> Result<String, String> {
    let res = http.post(format!("{base}/auth/app/exchange")).json(&json!({ "code": code, "verifier": verifier })).send().await.map_err(|_| "Could not reach the FlowShip service.".to_string())?;
    let body = json_or_error(res).await?;
    body.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()).map(str::to_string).ok_or_else(|| "The FlowShip service did not send a session.".to_string())
}

/// Asks the service about the account behind `token`.
pub async fn fetch_account(http: &reqwest::Client, base: &str, token: &str) -> Result<RemoteAccount, String> {
    let res = http.get(format!("{base}/account")).bearer_auth(token).send().await.map_err(|_| "Could not reach the FlowShip service.".to_string())?;
    let body = json_or_error(res).await?;
    serde_json::from_value(body).map_err(|_| "The FlowShip service sent an answer FlowShip does not understand.".to_string())
}

/// Asks the service for a page to open (checkout or the customer portal).
async fn page(http: &reqwest::Client, base: &str, path: &str, token: &str) -> Result<String, String> {
    let res = http.post(format!("{base}{path}")).bearer_auth(token).send().await.map_err(|_| "Could not reach the FlowShip service.".to_string())?;
    let body = json_or_error(res).await?;
    let url = body.get("url").and_then(Value::as_str).unwrap_or_default();
    if url.starts_with("https://") { Ok(url.to_string()) } else { Err("The FlowShip service sent no page to open.".into()) }
}

/// The largest photo the app takes from the service (the service sends at most this much).
pub const PHOTO_MAX_BYTES: usize = 256 * 1024;

/// The account's Google profile photo, through the service (which fetches it
/// from Google and keeps no copy). Empty when there is none or the answer is
/// not an image of a sensible size. The page never talks to Google.
pub async fn fetch_photo(http: &reqwest::Client, base: &str, token: &str) -> Result<Vec<u8>, String> {
    let res = http.get(format!("{base}/account/photo")).bearer_auth(token).send().await.map_err(|_| "Could not reach the FlowShip service.".to_string())?;
    if res.status() != reqwest::StatusCode::OK {
        return Ok(Vec::new());
    }
    let image = res.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("image/"));
    if !image || res.content_length().is_some_and(|n| n as usize > PHOTO_MAX_BYTES) {
        return Ok(Vec::new());
    }
    let bytes = res.bytes().await.map_err(|_| "The photo did not arrive.".to_string())?;
    Ok(if bytes.len() > PHOTO_MAX_BYTES { Vec::new() } else { bytes.to_vec() })
}

/// Asks the service to change the username. The service checks it and says
/// why in one plain sentence when it refuses.
pub async fn change_username(http: &reqwest::Client, base: &str, token: &str, username: &str) -> Result<String, String> {
    let res = http.post(format!("{base}/account/username")).bearer_auth(token).json(&json!({ "username": username })).send().await.map_err(|_| "Could not reach the FlowShip service.".to_string())?;
    let body = json_or_error(res).await?;
    username_of(body.get("username").and_then(Value::as_str)).ok_or_else(|| "The FlowShip service did not answer as expected.".to_string())
}

/// After the browser came back: the session goes into the store, then the
/// account is read. The token is never returned to the webview.
pub async fn finish_sign_in(http: &reqwest::Client, base: &str, code: &str, verifier: &str, store: &dyn SessionStore) -> Result<RemoteAccount, String> {
    let token = exchange(http, base, code, verifier).await?;
    save_session(store, base, &token)?;
    fetch_account(http, base, &token).await
}

/// The settings patch for what the service said.
fn plan_patch(remote: &RemoteAccount) -> Value {
    let tier = if remote.signed_in { Tier::parse(&remote.plan) } else { Tier::Free };
    let username = if remote.signed_in { username_of(remote.username.as_deref()).unwrap_or_default() } else { String::new() };
    json!({ "plan": { "signedIn": remote.signed_in, "tier": tier.as_str(), "checkedAt": now_ms(), "grant": remote.signed_in && remote.grant, "username": username } })
}

/* ------------------------------------------------------------ PKCE and the loopback */

/// Base64url without padding (RFC 4648 section 5).
pub fn b64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(ABC[(n >> 18) as usize & 63] as char);
        out.push(ABC[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(ABC[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(ABC[n as usize & 63] as char);
        }
    }
    out
}

/// The S256 PKCE challenge of a verifier (RFC 7636).
pub fn challenge(verifier: &str) -> String {
    b64url(&Sha256::digest(verifier.as_bytes()))
}

/// A random string of 64 characters from the PKCE alphabet.
fn random_text() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => out.push((h * 16 + l) as u8),
                    _ => out.extend_from_slice(&bytes[i..i + 3]),
                }
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What came back to the loopback port.
#[derive(Debug, PartialEq, Eq)]
pub enum Callback {
    /// The one-time code, with the state checked.
    Code(String),
    /// The sign-in failed or was cancelled (the reason from the service).
    Failed(String),
    /// Something else (a favicon request, or a state that is not ours).
    Other,
}

/// Reads the first line of a request to the loopback port.
pub fn parse_callback(request_line: &str, expected_state: &str) -> Callback {
    let mut parts = request_line.split_whitespace();
    if parts.next() != Some("GET") {
        return Callback::Other;
    }
    let target = parts.next().unwrap_or("");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/callback" {
        return Callback::Other;
    }
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match k {
            "code" => code = Some(percent_decode(v)),
            "state" => state = Some(percent_decode(v)),
            "error" => error = Some(percent_decode(v)),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Callback::Other;
    }
    match (code, error) {
        (_, Some(e)) => Callback::Failed(e),
        (Some(c), None) if !c.is_empty() => Callback::Code(c),
        _ => Callback::Failed("no code".into()),
    }
}

const PAGE_DONE: &str = "<!doctype html><meta charset=utf-8><title>FlowShip</title><body style=\"font:16px system-ui;padding:48px\"><p>You are signed in to FlowShip. You can close this tab.</p>";
const PAGE_FAILED: &str =
    "<!doctype html><meta charset=utf-8><title>FlowShip</title><body style=\"font:16px system-ui;padding:48px\"><p>Sign-in did not finish. Go back to FlowShip and try again.</p>";

fn answer(mut stream: TcpStream, status: &str, body: &str) {
    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n{body}", body.len());
    let _ = stream.flush();
}

/// Waits on `listener` (127.0.0.1) until the browser comes back with our
/// state, or until `wait` passes. Blocking: run it off the async runtime.
pub fn wait_for_callback(listener: &TcpListener, expected_state: &str, wait: Duration) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if !peer.ip().is_loopback() {
                    continue;
                }
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 8192];
                let n = stream.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]);
                let first = text.lines().next().unwrap_or("");
                match parse_callback(first, expected_state) {
                    Callback::Code(code) => {
                        answer(stream, "200 OK", PAGE_DONE);
                        return Ok(code);
                    }
                    Callback::Failed(reason) => {
                        answer(stream, "200 OK", PAGE_FAILED);
                        return Err(if reason == "cancelled" { "Sign-in was cancelled.".into() } else { "Sign-in did not finish. Try again.".into() });
                    }
                    Callback::Other => answer(stream, "404 Not Found", ""),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Sign-in took too long. Try again.".into())
}

/* ------------------------------------------------------------ commands */

fn emit(app: &AppHandle, view: &AccountView) {
    let _ = app.emit("plan", view);
}

fn save(state: &AppState, remote: &RemoteAccount) -> Result<PlanSettings, String> {
    Ok(state.settings.apply_patch(&plan_patch(remote))?.1.plan)
}

fn pace_of(remote: &RemoteAccount) -> Option<String> {
    let fast = crate::brand::premium_name(crate::brand::premium_ids().1);
    remote.pace.as_ref().and_then(|p| flowship_core::plan::pace_line(p.level, p.pacing, fast))
}

fn remote_view(plan: &PlanSettings, remote: &RemoteAccount) -> AccountView {
    AccountView {
        status: remote.status.clone(),
        can_manage: remote.can_manage,
        account_id: if remote.signed_in { account_number(remote.account.as_deref()) } else { None },
        grant: remote.signed_in && remote.grant,
        username: if remote.signed_in { username_of(remote.username.as_deref()) } else { None },
        has_photo: remote.signed_in && remote.has_photo,
        ..view_from(plan, pace_of(remote))
    }
}

/// The token the vault holds for `service`, off the async runtime. None when
/// the saved session belongs to another address.
async fn stored_token(service: &str) -> Result<Option<String>, String> {
    let service = service.to_string();
    tauri::async_runtime::spawn_blocking(move || Vault.get().map(|_| session_for(&Vault, &service))).await.map_err(|_| "The vault did not answer.".to_string())?
}

#[tauri::command]
pub async fn plan_status(state: State<'_, AppState>) -> Result<AccountView, String> {
    Ok(view_from(&state.settings.get().plan, None))
}

/// Asks the service again. A session the service no longer knows is removed.
#[tauri::command]
pub async fn plan_refresh(app: AppHandle, state: State<'_, AppState>) -> Result<AccountView, String> {
    let plan = state.settings.get().plan;
    let Some(base) = service_url(&plan) else {
        return Ok(view_from(&plan, None));
    };
    let Some(token) = stored_token(&base).await.ok().flatten() else {
        let saved = if plan.signed_in { save(&state, &RemoteAccount::default())? } else { plan };
        let view = view_from(&saved, None);
        emit(&app, &view);
        return Ok(view);
    };
    let remote = match fetch_account(&http()?, &base, &token).await {
        Ok(r) => r,
        // Offline: keep what the service said last.
        Err(_) => return Ok(view_from(&plan, None)),
    };
    if !remote.signed_in {
        let _ = tauri::async_runtime::spawn_blocking(|| Vault.remove()).await;
    }
    let saved = save(&state, &remote)?;
    let view = remote_view(&saved, &remote);
    emit(&app, &view);
    Ok(view)
}

/// Signs in with Google in the system browser.
#[tauri::command]
pub async fn plan_sign_in(app: AppHandle, state: State<'_, AppState>) -> Result<AccountView, String> {
    let plan = state.settings.get().plan;
    let base = service_url(&plan).ok_or("Accounts are not open yet in this version of FlowShip.")?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Could not get ready for sign-in.".to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let app_state = random_text();
    let verifier = random_text();
    let url = format!("{base}/auth/google/start?client=app&port={port}&state={app_state}&challenge={}", challenge(&verifier));
    tauri_plugin_opener::open_url(&url, None::<&str>).map_err(|_| "Could not open the browser for sign-in.".to_string())?;
    let expected = app_state.clone();
    let code = tauri::async_runtime::spawn_blocking(move || wait_for_callback(&listener, &expected, SIGN_IN_WAIT)).await.map_err(|_| "Sign-in stopped. Try again.".to_string())??;
    let remote = finish_sign_in(&http()?, &base, &code, &verifier, &Vault).await?;
    let saved = save(&state, &remote)?;
    let view = remote_view(&saved, &remote);
    emit(&app, &view);
    Ok(view)
}

#[tauri::command]
pub async fn plan_sign_out(app: AppHandle, state: State<'_, AppState>) -> Result<AccountView, String> {
    let plan = state.settings.get().plan;
    let base = service_url(&plan);
    let token = match &base {
        Some(b) => stored_token(b).await.ok().flatten(),
        None => None,
    };
    if let (Some(base), Some(token)) = (base, token) {
        // Best effort: the session ends on the service too.
        if let Ok(http) = http() {
            let _ = http.post(format!("{base}/auth/logout")).bearer_auth(token).send().await;
        }
    }
    tauri::async_runtime::spawn_blocking(|| Vault.remove()).await.map_err(|_| "The vault did not answer.".to_string())??;
    let saved = save(&state, &RemoteAccount::default())?;
    let view = view_from(&saved, None);
    emit(&app, &view);
    Ok(view)
}

/// The account's profile photo as raw bytes (an ArrayBuffer in the page);
/// empty when signed out, offline, or when there is no photo. Kept nowhere.
#[tauri::command]
pub async fn plan_photo(state: State<'_, AppState>) -> Result<tauri::ipc::Response, String> {
    let plan = state.settings.get().plan;
    let mut bytes = Vec::new();
    if let Some(base) = service_url(&plan).filter(|_| plan.signed_in)
        && let Some(token) = stored_token(&base).await.ok().flatten()
    {
        bytes = fetch_photo(&http()?, &base, &token).await.unwrap_or_default();
    }
    Ok(tauri::ipc::Response::new(bytes))
}

/// Changes the @username, then reads the account again.
#[tauri::command]
pub async fn plan_set_username(app: AppHandle, state: State<'_, AppState>, username: String) -> Result<AccountView, String> {
    let plan = state.settings.get().plan;
    let base = service_url(&plan).ok_or("Accounts are not open yet in this version of FlowShip.")?;
    let token = stored_token(&base).await?.ok_or("Sign in with Google first.")?;
    let http = http()?;
    change_username(&http, &base, &token, &username).await?;
    let remote = fetch_account(&http, &base, &token).await?;
    let saved = save(&state, &remote)?;
    let view = remote_view(&saved, &remote);
    emit(&app, &view);
    Ok(view)
}

async fn open_page(state: &AppState, path: &str) -> Result<(), String> {
    let plan = state.settings.get().plan;
    let base = service_url(&plan).ok_or("Premium is not open yet in this version of FlowShip.")?;
    let token = stored_token(&base).await?.ok_or("Sign in with Google first.")?;
    let url = page(&http()?, &base, path, &token).await?;
    tauri_plugin_opener::open_url(&url, None::<&str>).map_err(|_| "Could not open the browser.".to_string())
}

/// Opens Stripe Checkout for Premium in the browser (needs an account).
#[tauri::command]
pub async fn plan_checkout(state: State<'_, AppState>) -> Result<(), String> {
    open_page(&state, "/billing/checkout").await
}

/// Opens the Stripe customer portal to change or cancel the plan.
#[tauri::command]
pub async fn plan_manage(state: State<'_, AppState>) -> Result<(), String> {
    open_page(&state, "/billing/portal").await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The vault, in memory, for these tests.
    #[derive(Default)]
    struct MemoryStore(Mutex<Option<String>>);

    impl SessionStore for MemoryStore {
        fn get(&self) -> Result<Option<String>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn set(&self, token: &str) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(token.to_string());
            Ok(())
        }
        fn remove(&self) -> Result<(), String> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }

    fn plan(signed_in: bool, tier: &str) -> PlanSettings {
        PlanSettings { service_url: "http://127.0.0.1:8787".into(), signed_in, tier: tier.into(), checked_at: 1, grant: false, username: String::new() }.normalized()
    }

    /// A tiny stand-in for the FlowShip service: answers each request once, in order, with JSON.
    fn fake_service(answers: Vec<(&'static str, String)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        fake_service_typed(answers.into_iter().map(|(s, b)| (s, "application/json", b.into_bytes())).collect())
    }

    /// The same stand-in with a content type and raw bytes for each answer.
    fn fake_service_typed(answers: Vec<(&'static str, &'static str, Vec<u8>)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        // Never waits for ever: each accept gives up after ten seconds, and the port closes when the thread ends.
        listener.set_nonblocking(true).unwrap();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, kind, body) in answers {
                let deadline = Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((s, _)) => break s,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                        Err(_) => return seen,
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut buf = vec![0u8; 16384];
                let n = stream.read(&mut buf).unwrap();
                seen.push(String::from_utf8_lossy(&buf[..n]).into_owned());
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&body);
            }
            seen
        });
        (base, handle)
    }

    #[test]
    fn account_premium_access_needs_sign_in_premium_and_a_token() {
        let store = MemoryStore::default();
        assert!(access_from(&plan(true, "premium"), &store).is_none(), "no token, no access");
        save_session(&store, "http://127.0.0.1:8787", "tok").unwrap();
        let access = access_from(&plan(true, "premium"), &store).expect("Premium with a token");
        assert_eq!(access.base_url, "http://127.0.0.1:8787/v1");
        assert_eq!(access.token, "tok");
        assert!(access_from(&plan(true, "free"), &store).is_none(), "Free has no Premium access");
        assert!(access_from(&plan(false, "premium"), &store).is_none(), "signed out has none");
        store.set("tok").unwrap();
        assert!(access_from(&plan(true, "premium"), &store).is_none(), "a bare token with no issuing service is never used");
    }

    #[test]
    fn account_release_builds_use_only_the_built_in_https_service() {
        // Release: the settings cannot move the service, and only https counts.
        assert_eq!(choose_service("http://127.0.0.1:9999", false, Some("https://cloud.example/")), Some("https://cloud.example".into()));
        assert_eq!(choose_service("", false, Some("http://cloud.example")), None);
        assert_eq!(choose_service("", false, Some("http://127.0.0.1:8787")), None);
        assert_eq!(choose_service("", false, None), None);
        // Debug: an exact loopback override wins; look-alikes do not.
        assert_eq!(choose_service("http://127.0.0.1:9999", true, Some("https://cloud.example")), Some("http://127.0.0.1:9999".into()));
        assert_eq!(choose_service("http://localhost.evil.example:80", true, Some("https://cloud.example")), Some("https://cloud.example".into()));
        assert_eq!(choose_service("", true, Some("http://127.0.0.1:8787")), Some("http://127.0.0.1:8787".into()));
    }

    #[test]
    fn account_own_key_in_use_wins_over_premium() {
        use flowship_core::plan::{Route, Work, route};
        let store = MemoryStore::default();
        save_session(&store, "http://127.0.0.1:8787", "tok").unwrap();
        let p = plan(true, "premium");
        let premium = access_from(&p, &store).is_some();
        assert_eq!(route(true, p.signed_in, Tier::parse(&p.tier), Work::Agent), Route::OwnKey);
        assert_eq!(route(false, p.signed_in, Tier::parse(&p.tier), Work::Agent), Route::Premium);
        assert!(premium);
        assert_eq!(route(false, p.signed_in, Tier::parse(&p.tier), Work::Code), Route::None, "Code stays on the user's key");
    }

    #[test]
    fn account_views_tell_free_from_premium() {
        let free = view_from(&plan(true, "free"), None);
        assert_eq!((free.signed_in, free.plan.as_str(), free.can_manage), (true, "free", false));
        let premium = view_from(&plan(true, "premium"), None);
        assert_eq!((premium.plan.as_str(), premium.can_manage), ("premium", true));
        let out = view_from(&plan(false, "premium"), None);
        assert_eq!((out.signed_in, out.plan.as_str()), (false, "free"));
        let json = serde_json::to_value(&premium).unwrap();
        assert!(json.get("token").is_none(), "the view never carries the token");
        assert_eq!(json["plan"], "premium");
    }

    #[test]
    fn account_number_and_grant_reach_the_view() {
        let id = format!("acct_{}", "0a".repeat(16));
        let remote: RemoteAccount = serde_json::from_value(json!({ "signedIn": true, "plan": "premium", "status": null, "canManage": false, "pace": null, "account": id, "grant": true })).unwrap();
        let mut p = plan(true, "premium");
        p.grant = plan_patch(&remote)["plan"]["grant"].as_bool().unwrap();
        let view = remote_view(&p, &remote);
        assert_eq!((view.account_id.as_deref(), view.grant, view.can_manage), (Some(id.as_str()), true, false));
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!((json["accountId"].as_str(), json["grant"].as_bool()), (Some(id.as_str()), Some(true)));
        // Before the service answers, a granted account is still not offered "Manage plan".
        assert_eq!((view_from(&p, None).grant, view_from(&p, None).can_manage), (true, false));
        // Only the service's own shape is ever shown as an account number.
        for bad in ["acct_123", "acct_ZZ", "someone@example.com", "", &format!("acct_{}", "0A".repeat(16))] {
            assert_eq!(account_number(Some(bad)), None, "{bad}");
        }
        let signed_out = RemoteAccount { signed_in: false, account: Some(id.clone()), grant: true, ..RemoteAccount::default() };
        assert_eq!((remote_view(&plan(false, "free"), &signed_out).account_id, remote_view(&plan(false, "free"), &signed_out).grant), (None, false));
    }

    #[test]
    fn account_pkce_challenge_matches_rfc_7636() {
        assert_eq!(challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(b64url(b"f"), "Zg");
        assert_eq!(b64url(b"fo"), "Zm8");
        assert_eq!(b64url(b"foo"), "Zm9v");
        let v = random_text();
        assert_eq!(v.len(), 64);
        assert!(v.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn account_loopback_callback_checks_the_state() {
        assert_eq!(parse_callback("GET /callback?code=abc%2D1&state=s1 HTTP/1.1", "s1"), Callback::Code("abc-1".into()));
        assert_eq!(parse_callback("GET /callback?code=abc&state=other HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(parse_callback("GET /callback?error=cancelled&state=s1 HTTP/1.1", "s1"), Callback::Failed("cancelled".into()));
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1", "s1"), Callback::Other);
        assert_eq!(parse_callback("POST /callback?code=abc&state=s1 HTTP/1.1", "s1"), Callback::Other);
    }

    #[test]
    fn account_loopback_waits_for_the_browser() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let browser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            // A stray request first (a favicon), then the real one.
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.write_all(b"GET /favicon.ico HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.write_all(b"GET /callback?code=one-time&state=st-123 HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut page = String::new();
            let _ = s.read_to_string(&mut page);
            page
        });
        let code = wait_for_callback(&listener, "st-123", Duration::from_secs(10)).unwrap();
        assert_eq!(code, "one-time");
        assert!(browser.join().unwrap().contains("You are signed in"));
        let quiet = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        assert!(wait_for_callback(&quiet, "x", Duration::from_millis(300)).unwrap_err().contains("too long"));
    }

    #[test]
    fn account_sign_in_keeps_the_session_in_the_vault_and_reads_the_plan() {
        let (base, server) = fake_service(vec![
            ("200 OK", json!({ "token": "session-token-1", "expiresAt": 1 }).to_string()),
            ("200 OK", json!({ "signedIn": true, "plan": "premium", "status": "active", "canManage": true, "pace": { "level": 0.2, "pacing": false } }).to_string()),
        ]);
        let store = MemoryStore::default();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let remote = rt.block_on(finish_sign_in(&reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap(), &base, "one-time", "the-verifier", &store)).unwrap();
        let seen = server.join().unwrap();
        assert_eq!(session_for(&store, &base).as_deref(), Some("session-token-1"), "the token is in the vault entry, bound to its service");
        assert!(seen[0].starts_with("POST /auth/app/exchange"));
        assert!(seen[0].contains("\"verifier\":\"the-verifier\""), "the PKCE verifier goes with the code");
        assert!(seen[1].starts_with("GET /account"));
        assert!(seen[1].to_ascii_lowercase().contains("authorization: bearer session-token-1"));
        assert_eq!(remote.plan, "premium");
        assert_eq!(plan_patch(&remote)["plan"]["tier"], "premium");
        assert_eq!(pace_of(&remote).as_deref(), Some("Flow is using Clipper, its fast model, until the allowance refills."));
        let mut p = plan(true, "free");
        p.service_url = base.clone();
        p.tier = plan_patch(&remote)["plan"]["tier"].as_str().unwrap().to_string();
        assert!(access_from(&p.normalized(), &store).is_some(), "Premium is now available to Agent and Flow");
    }

    #[test]
    fn account_token_is_only_sent_to_the_service_that_issued_it() {
        let (base, server) = fake_service(vec![
            ("200 OK", json!({ "token": "bound-token", "expiresAt": 1 }).to_string()),
            ("200 OK", json!({ "signedIn": true, "plan": "premium", "status": "active", "canManage": true, "pace": null }).to_string()),
        ]);
        let store = MemoryStore::default();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        rt.block_on(finish_sign_in(&http, &base, "one-time", "v", &store)).unwrap();
        server.join().unwrap();
        let at = |url: &str| PlanSettings { service_url: url.into(), signed_in: true, tier: "premium".into(), checked_at: 1, grant: false, username: String::new() }.normalized();
        let same = access_from(&at(&base), &store).expect("the issuing service gets the token");
        assert_eq!(same.base_url, format!("{base}/v1"));
        // Another address (a changed setting, or another build's service) never sees it.
        let other = if base.ends_with(":1") { "http://127.0.0.1:2" } else { "http://127.0.0.1:1" };
        assert!(access_from(&at(other), &store).is_none(), "a token is never sent to a service that did not issue it");
        assert!(access_from(&at("https://evil.example"), &store).is_none());
    }

    #[test]
    fn account_free_and_refused_answers() {
        let (base, server) = fake_service(vec![
            ("200 OK", json!({ "signedIn": true, "plan": "free", "status": null, "canManage": false, "pace": null }).to_string()),
            ("400 Bad Request", json!({ "error": { "message": "The sign-in code is not valid. Sign in again." } }).to_string()),
        ]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        let free = rt.block_on(fetch_account(&http, &base, "t")).unwrap();
        assert_eq!(plan_patch(&free)["plan"]["tier"], "free");
        let store = MemoryStore::default();
        let err = rt.block_on(finish_sign_in(&http, &base, "used", "v", &store)).unwrap_err();
        assert!(err.contains("Sign in again"));
        assert!(store.get().unwrap().is_none(), "a refused code stores nothing");
        server.join().unwrap();
        assert_eq!(plan_patch(&RemoteAccount::default())["plan"]["signedIn"], false);
    }

    #[test]
    fn account_username_and_photo_reach_the_view_and_the_settings() {
        let remote = RemoteAccount { signed_in: true, plan: "free".into(), username: Some("sam_writes".into()), has_photo: true, ..Default::default() };
        assert_eq!(plan_patch(&remote)["plan"]["username"], "sam_writes");
        let mut p = plan(true, "free");
        p.username = "sam_writes".into();
        let p = p.normalized();
        let view = remote_view(&p, &remote);
        assert_eq!(view.username.as_deref(), Some("sam_writes"));
        assert!(view.has_photo);
        assert_eq!(view_from(&p, None).username.as_deref(), Some("sam_writes"), "shown offline from the settings");
        // Anything that is not a username is never shown as one.
        let odd = RemoteAccount { signed_in: true, username: Some("<b>Sam</b>".into()), ..Default::default() };
        assert_eq!(remote_view(&p, &odd).username, None);
        assert_eq!(plan_patch(&odd)["plan"]["username"], "");
        let out = RemoteAccount { username: Some("sam_writes".into()), has_photo: true, ..Default::default() };
        assert_eq!(plan_patch(&out)["plan"]["username"], "", "signed out keeps no username");
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["username"], "sam_writes");
        assert_eq!(json["hasPhoto"], true);
    }

    #[test]
    fn account_photo_comes_through_the_service_and_only_as_an_image() {
        let png = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
        let (base, server) = fake_service_typed(vec![
            ("200 OK", "image/png", png.clone()),
            ("204 No Content", "text/plain", Vec::new()),
            ("200 OK", "text/html", b"<html>".to_vec()),
            ("200 OK", "image/png", vec![0u8; PHOTO_MAX_BYTES + 1]),
        ]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        assert_eq!(rt.block_on(fetch_photo(&http, &base, "t")).unwrap(), png);
        for _ in 0..3 {
            assert!(rt.block_on(fetch_photo(&http, &base, "t")).unwrap().is_empty());
        }
        let seen = server.join().unwrap();
        assert!(seen.iter().all(|r| r.starts_with("GET /account/photo")));
        assert!(seen[0].to_ascii_lowercase().contains("authorization: bearer t"));
    }

    #[test]
    fn account_username_change_says_why_it_was_refused() {
        let (base, server) =
            fake_service(vec![("200 OK", json!({ "username": "kit_writes" }).to_string()), ("409 Conflict", json!({ "error": { "message": "That name is taken. Try another." } }).to_string())]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().unwrap();
        assert_eq!(rt.block_on(change_username(&http, &base, "t", "@Kit_Writes")).unwrap(), "kit_writes");
        assert_eq!(rt.block_on(change_username(&http, &base, "t", "taken")).unwrap_err(), "That name is taken. Try another.");
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("POST /account/username"));
        assert!(seen[0].contains("\"username\":\"@Kit_Writes\""));
    }
}
