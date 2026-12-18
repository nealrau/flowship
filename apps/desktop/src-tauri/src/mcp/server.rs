//! The Unix socket the `flowship-mcp` bridge talks to (docs/mcp-protocol.md;
//! on Windows the per-user named pipe in `super::pipe`):
//! JSON lines, `hello` first, then concurrent `call`s matched by id, `cancel`
//! notifications, and `waiting`, `progress`, and `closing` events. It listens
//! only while "Let other agents use Flow" is on; the socket file is mode 0600
//! and a peer from another user is dropped.

use super::clients::{Clients, McpClient, Status};
use super::tools;
use crate::agent::{ActionLogEntry, Mode, Outcome};
use crate::uia::{AppRef, Native, Uia, UiaError};
use flowship_core::permissions::{CustomRules, PermissionMode};
use flowship_mcp::wire::{self, CallParams, ClientInfo, ErrorBody, HelloParams, HelloResult, Software, code};
use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::sync::{Notify, mpsc, oneshot};

/// How long a question to the user waits (the bridge waits as long).
pub const APPROVAL_WAIT: Duration = Duration::from_secs(120);
/// Requests are small; screenshots only travel the other way.
const MAX_REQUEST_LINE: usize = 1 << 20;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// An action waiting for the user's OK, shown as a one-step plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// "mcp-…", the plan id the Agent screen's approve and deny answer.
    pub plan_id: String,
    /// The client's display name.
    pub client: String,
    /// The client's own id from its handshake ("claude-code"), which keys its Allow All.
    pub client_id: String,
    /// What it wants done, as a step title: "Press \"Send\" in Mail".
    pub title: String,
    /// "ui.press" and friends.
    pub tool: String,
    pub reason: String,
    /// A question only the person may answer, about a field that holds text
    /// Flow did not write (decision L37): the detail for their card, which
    /// may show that text. It never goes to the client. Such a question
    /// offers Allow and Deny only.
    pub person_only: Option<String>,
}

/// What the socket server needs from the rest of FlowShip.
pub trait AppSide: Send + Sync + 'static {
    /// "Let other agents use Flow" is on.
    fn enabled(&self) -> bool;
    /// mcpPermission, and the custom rules for Custom.
    fn permission(&self) -> (PermissionMode, CustomRules);
    fn execution(&self) -> Mode;
    /// Flow speaks its replies.
    fn voice_on(&self) -> bool;
    fn version(&self) -> String;
    fn uia(&self) -> Arc<Uia<Native>>;
    fn look(&self, app: Option<String>, element: Option<String>, ocr: bool) -> BoxFuture<'static, Result<Value, UiaError>>;
    fn screen_recording(&self) -> BoxFuture<'static, bool>;
    fn load_clients(&self) -> Option<String>;
    fn save_clients(&self, json: &str);
    /// A client's entry changed; `asking` puts the question in the approval queue (no focus change).
    fn client_changed(&self, client: &McpClient, asking: bool);
    /// Shows an action that waits for the user's OK.
    fn ask(&self, ask: &Ask);
    /// The question is over: `Some(answer)`, or None when it timed out or was cancelled.
    fn settled(&self, ask: &Ask, answer: Option<bool>);
    fn log(&self, client: Option<&str>, tool: &str, description: &str, outcome: Outcome);
    fn log_entries(&self) -> Vec<ActionLogEntry>;
    /// Shows a message from a client and speaks it when the voice is on; true when spoken.
    fn say(&self, client: &str, text: &str) -> bool;
    /// Opens an app ("app"), an address ("url"), or a settings page ("settings").
    fn open(&self, kind: &str, target: &str, background: bool) -> Result<String, String>;
    fn front_app(&self) -> Option<AppRef>;
    /// The first-time interview (`crate::interview`), always as this MCP
    /// client, never as the setup window: `{"complete", "answered", "remaining", "permissions"}`.
    fn interview_status(&self, client: &ClientInfo) -> Value;
    /// The next question for this client, or None when the interview is complete.
    fn interview_next(&self, client: &ClientInfo) -> Option<Value>;
    /// Saves this client's answer: `{"saidBack", "complete", "next"}`. A change
    /// that needs the person (turning the always-on listener on, opening a
    /// permission's pane, replacing something saved) waits for their answer in
    /// the approval queue first, so this can block for as long as that wait:
    /// call it off the async workers.
    fn interview_answer(&self, client: &ClientInfo, id: &str, answer: &str) -> Result<Value, String>;
    fn interview_skip(&self, client: &ClientInfo, id: &str) -> Result<Value, String>;
}

/// Ends a call early: Esc, Stop, mcp stop, the bridge's cancel, the setting turned off.
#[derive(Default)]
pub struct Cancel {
    fired: AtomicBool,
    why: Mutex<Option<ErrorBody>>,
    notify: Notify,
}

impl Cancel {
    pub fn fire(&self, code: &str, message: &str) {
        if !self.fired.swap(true, Ordering::SeqCst) {
            *lock(&self.why) = Some(ErrorBody { code: code.into(), message: message.into(), data: None });
        }
        self.notify.notify_waiters();
    }

    pub fn fired(&self) -> Option<ErrorBody> {
        if self.fired.load(Ordering::SeqCst) { lock(&self.why).clone() } else { None }
    }

    /// Resolves once the call is cancelled, with the reason to send back.
    pub async fn wait(&self) -> ErrorBody {
        loop {
            let notified = self.notify.notified();
            if let Some(why) = self.fired() {
                return why;
            }
            notified.await;
        }
    }
}

/// Sends `waiting` and `progress` for one call.
pub struct Events {
    tx: mpsc::UnboundedSender<String>,
    id: u64,
    /// The connection the call came in on: one session of one client.
    conn: u64,
}

/// What the see-and-act layer keeps for every caller on one connection
/// starts with this (`session_key`), so it can be forgotten when it closes.
pub(super) fn session_prefix(conn: u64) -> String {
    format!("mcp:{conn}:")
}

/// The run key of one MCP client's session: the connection and the client's
/// handshake id. Ghost mode keeps each caller's own elements and its "Use it
/// now" under it, so one client's keys never go to a field another client,
/// or another session of the same client, typed into (decision L25).
pub(super) fn session_key(conn: u64, client: &str) -> String {
    format!("{}{client}", session_prefix(conn))
}

impl Events {
    /// The run key of the client's session this call belongs to.
    pub fn session(&self, client: &ClientInfo) -> String {
        session_key(self.conn, &client.name)
    }

    pub fn waiting(&self, reason: &str) {
        let _ = self.tx.send(wire::event("waiting", Some(self.id), json!({ "reason": reason })).to_string());
    }

    pub fn progress(&self, message: &str) {
        let _ = self.tx.send(wire::event("progress", Some(self.id), json!({ "message": message })).to_string());
    }
}

struct Call {
    conn: u64,
    client: String,
    cancel: Arc<Cancel>,
}

struct Conn {
    tx: mpsc::UnboundedSender<String>,
    shutdown: Arc<Notify>,
}

struct Listening {
    /// The socket file (removed on close); on Windows the pipe's name.
    #[cfg_attr(windows, allow(dead_code))]
    path: PathBuf,
    stop: Arc<Notify>,
}

pub struct Server {
    side: Arc<dyn AppSide>,
    clients: Mutex<Clients>,
    client_waiters: Mutex<HashMap<String, Vec<oneshot::Sender<bool>>>>,
    asks: Mutex<HashMap<String, (Ask, oneshot::Sender<bool>)>>,
    calls: Mutex<HashMap<(u64, u64), Call>>,
    conns: Mutex<HashMap<u64, Conn>>,
    listening: Mutex<Option<Listening>>,
    next_conn: AtomicU64,
    next_ask: AtomicU64,
    /// One action at a time, whichever client asks.
    pub(super) acting: tokio::sync::Mutex<()>,
    pub(super) approval_wait: Duration,
}

fn now() -> String {
    crate::db::now_iso()
}

impl Server {
    pub fn new(side: Arc<dyn AppSide>, approval_wait: Duration) -> Arc<Server> {
        let clients = Clients::load(side.load_clients().as_deref());
        Arc::new(Server {
            side,
            clients: Mutex::new(clients),
            client_waiters: Mutex::default(),
            asks: Mutex::default(),
            calls: Mutex::default(),
            conns: Mutex::default(),
            listening: Mutex::default(),
            next_conn: AtomicU64::new(1),
            next_ask: AtomicU64::new(1),
            acting: tokio::sync::Mutex::new(()),
            approval_wait,
        })
    }

    pub fn side(&self) -> &Arc<dyn AppSide> {
        &self.side
    }

    /// Windows: listens on the per-user named pipe at `path` (`super::pipe`, idea 9).
    #[cfg(windows)]
    pub fn listen(self: &Arc<Self>, path: &Path) -> Result<(), String> {
        let mut listening = lock(&self.listening);
        if listening.is_some() {
            return Ok(());
        }
        let stop = Arc::new(Notify::new());
        super::pipe::listen(self.clone(), path, stop.clone())?;
        *listening = Some(Listening { path: path.to_path_buf(), stop });
        log::info!("mcp: listening for other agents");
        Ok(())
    }

    /// Opens the socket at `path` (mode 0600), replacing a file a crash left behind.
    #[cfg(unix)]
    pub fn listen(self: &Arc<Self>, path: &Path) -> Result<(), String> {
        let mut listening = lock(&self.listening);
        if listening.is_some() {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
        }
        let listener = super::socket::bind_private(path).map_err(|e| format!("could not listen at {}: {e}", path.display()))?;
        let owner = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(path).ok().map(|m| m.uid())
        };
        let stop = Arc::new(Notify::new());
        *listening = Some(Listening { path: path.to_path_buf(), stop: stop.clone() });
        drop(listening);
        log::info!("mcp: listening for other agents");
        let server = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::select! {
                    accepted = listener.accept() => match accepted {
                        Ok((stream, _)) => {
                            tauri::async_runtime::spawn(server.clone().serve(stream, owner));
                        }
                        Err(e) => {
                            log::warn!("mcp: accept failed: {e}");
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    },
                    () = stop.notified() => break,
                }
            }
        });
        Ok(())
    }

    /// Closes the socket and every connection; calls in flight end with `reason`.
    pub fn close(&self, code: &str, reason: &str) {
        let Some(listening) = lock(&self.listening).take() else { return };
        listening.stop.notify_one();
        for call in lock(&self.calls).values() {
            call.cancel.fire(code, reason);
        }
        for conn in lock(&self.conns).values() {
            let _ = conn.tx.send(wire::event("closing", None, json!({ "reason": reason })).to_string());
            conn.shutdown.notify_one();
        }
        #[cfg(unix)]
        let _ = std::fs::remove_file(&listening.path);
        log::info!("mcp: stopped listening ({reason})");
    }

    #[cfg(unix)]
    async fn serve(self: Arc<Self>, stream: UnixStream, owner: Option<u32>) {
        if let (Some(uid), Ok(peer)) = (owner, stream.peer_cred())
            && peer.uid() != uid
        {
            log::warn!("mcp: refused a connection from another user");
            return;
        }
        let (read, write) = stream.into_split();
        self.serve_halves(read, write).await;
    }

    /// One connection, after its peer was checked: the socket on macOS, the named pipe on Windows.
    pub(super) async fn serve_halves<R, W>(self: Arc<Self>, read: R, mut write: W)
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
        W: tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let conn = self.next_conn.fetch_add(1, Ordering::SeqCst);
        let (tx, mut rx) = mpsc::unbounded_channel::<String>();
        let shutdown = Arc::new(Notify::new());
        lock(&self.conns).insert(conn, Conn { tx: tx.clone(), shutdown: shutdown.clone() });
        let writer = tauri::async_runtime::spawn(async move {
            while let Some(line) = rx.recv().await {
                if write.write_all(line.as_bytes()).await.is_err() || write.write_all(b"\n").await.is_err() {
                    break;
                }
            }
            let _ = write.shutdown().await;
        });
        let mut reader = BufReader::new(read);
        let mut said_hello = false;
        loop {
            let mut buf = Vec::new();
            let read = tokio::select! {
                r = read_line_capped(&mut reader, &mut buf, MAX_REQUEST_LINE) => r,
                () = shutdown.notified() => break,
            };
            match read {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&buf);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let Ok(message) = serde_json::from_str::<Value>(text) else {
                let _ = tx.send(error_line(None, code::INVALID_REQUEST, "The line was not JSON."));
                continue;
            };
            let id = message.get("id").and_then(Value::as_u64);
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            match (message.get("method").and_then(Value::as_str), id) {
                (Some("hello"), Some(id)) => match self.hello(params) {
                    Ok(result) => {
                        said_hello = true;
                        let _ = tx.send(wire::reply_ok(id, json!(result), None).to_string());
                    }
                    Err(e) => {
                        let _ = tx.send(wire::reply_error(id, &e, None).to_string());
                        break;
                    }
                },
                (Some("call"), Some(id)) if !said_hello => {
                    let _ = tx.send(error_line(Some(id), code::INVALID_REQUEST, "Send hello first."));
                }
                (Some("call"), Some(id)) => {
                    tauri::async_runtime::spawn(self.clone().call(conn, id, params, tx.clone()));
                }
                (Some("cancel"), None) => {
                    if let Some(target) = params.get("id").and_then(Value::as_u64) {
                        let reason = params.get("reason").and_then(Value::as_str).unwrap_or("The request was cancelled.");
                        if let Some(call) = lock(&self.calls).get(&(conn, target)) {
                            call.cancel.fire(code::CANCELLED, reason);
                        }
                    }
                }
                (Some(other), Some(id)) => {
                    let _ = tx.send(error_line(Some(id), code::UNKNOWN_METHOD, &format!("Unknown method \"{other}\".")));
                }
                (None, Some(id)) => {
                    let _ = tx.send(error_line(Some(id), code::INVALID_REQUEST, "The request has no method."));
                }
                _ => {}
            }
        }
        for call in lock(&self.calls).values().filter(|c| c.conn == conn) {
            call.cancel.fire(code::CANCELLED, "The connection closed.");
        }
        // The client is gone: Ghost mode forgets the elements its session made
        // its own and its "Use it now" (decision L25).
        self.side.uia().forget_runs(&session_prefix(conn));
        lock(&self.conns).remove(&conn);
        drop(tx);
        let _ = writer.await;
    }

    fn hello(&self, params: Value) -> Result<HelloResult, ErrorBody> {
        let hello: HelloParams = serde_json::from_value(params).map_err(|e| ErrorBody { code: code::INVALID_PARAMS.into(), message: format!("hello: {e}"), data: None })?;
        if hello.protocol_version != wire::PROTOCOL_VERSION {
            return Err(ErrorBody {
                code: code::UNSUPPORTED_PROTOCOL.into(),
                message: format!("FlowShip speaks protocol version {}.", wire::PROTOCOL_VERSION),
                data: Some(json!({ "supported": [wire::PROTOCOL_VERSION] })),
            });
        }
        if !self.side.enabled() {
            return Err(disabled());
        }
        let approval = match lock(&self.clients).get(&hello.client.name).map(|c| c.status) {
            Some(Status::Allowed) => "approved",
            Some(Status::Denied) => return Err(client_denied(&hello.client)),
            _ => "ask",
        };
        log::info!("mcp: {} connected (MCP {})", hello.client.display_name, hello.mcp_protocol_version);
        let interview_complete = self.side.interview_status(&hello.client).get("complete").and_then(Value::as_bool);
        Ok(HelloResult {
            protocol_version: wire::PROTOCOL_VERSION,
            app: Software { name: crate::brand::app_name().to_string(), version: self.side.version() },
            client_approval: approval.into(),
            interview_complete,
        })
    }

    async fn call(self: Arc<Self>, conn: u64, id: u64, params: Value, tx: mpsc::UnboundedSender<String>) {
        let call: CallParams = match serde_json::from_value(params) {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send(error_line(Some(id), code::INVALID_PARAMS, &format!("call: {e}")));
                return;
            }
        };
        // An app holds this Mac in a controlled session: no other agent works through Flow either.
        if let Some(line) = crate::restricted::refusal() {
            let _ = tx.send(error_line(Some(id), code::BLOCKED, &line));
            return;
        }
        let cancel = Arc::new(Cancel::default());
        lock(&self.calls).insert((conn, id), Call { conn, client: call.client.name.clone(), cancel: cancel.clone() });
        let events = Events { tx: tx.clone(), id, conn };
        let outcome = tools::run(&self, &call, &cancel, &events).await;
        lock(&self.calls).remove(&(conn, id));
        let line = match outcome {
            Ok((result, verdict)) => wire::reply_ok(id, result, verdict.as_ref()),
            Err((error, verdict)) => wire::reply_error(id, &error, verdict.as_ref()),
        };
        let _ = tx.send(line.to_string());
    }

    /* ---------------------------------------------------------- clients */

    pub fn clients(&self) -> Vec<McpClient> {
        lock(&self.clients).list()
    }

    pub fn client_status(&self, id: &str) -> Option<Status> {
        lock(&self.clients).get(id).map(|c| c.status)
    }

    fn save(&self) {
        let json = lock(&self.clients).to_json();
        self.side.save_clients(&json);
    }

    /// The user's answer to a client's request (or a change of mind later).
    pub fn set_client(&self, id: &str, allow: bool) -> Result<McpClient, String> {
        let entry = lock(&self.clients).answer(id, allow, &now()).ok_or("That agent is not in the list anymore.")?;
        self.save();
        for waiter in lock(&self.client_waiters).remove(id).unwrap_or_default() {
            let _ = waiter.send(allow);
        }
        if !allow {
            // A client that is turned away stops whatever it was doing.
            self.stop(Some(id));
        }
        self.side.client_changed(&entry, false);
        Ok(entry)
    }

    pub fn forget(&self, id: &str) {
        if lock(&self.clients).forget(id) {
            self.save();
        }
        self.stop(Some(id));
    }

    /// The client is allowed, or the user allows it now (it waits up to `approval_wait`).
    pub async fn client_ok(&self, client: &ClientInfo, cancel: &Cancel, events: &Events) -> Result<(), ErrorBody> {
        let rx = {
            let mut clients = lock(&self.clients);
            match clients.get(&client.name).map(|c| c.status) {
                Some(Status::Allowed) => return Ok(()),
                Some(Status::Denied) => return Err(client_denied(client)),
                _ => {}
            }
            let entry = clients.ask(&client.name, &client.display_name, &client.version, &now());
            drop(clients);
            self.side.client_changed(&entry, true);
            let (tx, rx) = oneshot::channel();
            lock(&self.client_waiters).entry(client.name.clone()).or_default().push(tx);
            rx
        };
        events.waiting(&format!("{} wants to use Flow. The user can allow it in FlowShip.", client.display_name));
        tokio::select! {
            answer = rx => match answer {
                Ok(true) => {
                    events.progress("The user allowed this client.");
                    Ok(())
                }
                _ => Err(client_denied(client)),
            },
            () = tokio::time::sleep(self.approval_wait) => Err(ErrorBody {
                code: code::APPROVAL_TIMEOUT.into(),
                message: format!("Nobody answered in FlowShip whether {} may use Flow.", client.display_name),
                data: None,
            }),
            why = cancel.wait() => Err(why),
        }
    }

    /// Another agent is in the middle of something right now: a call of its
    /// is in flight (it reads, waits for an answer, or acts), or an action
    /// has the turn. In Watch mode nothing else shows this: no run is going
    /// and no element is held. The updater's probe reads it (`agent::Work`).
    pub fn working(&self) -> bool {
        self.acting.try_lock().is_err() || !lock(&self.calls).is_empty()
    }

    /// Counts a finished action for the client's entry.
    pub fn used(&self, client: &ClientInfo, acted: bool) {
        let entry = lock(&self.clients).used(&client.name, acted, &now());
        if let Some(entry) = entry {
            if acted {
                self.save();
            }
            self.side.client_changed(&entry, false);
        }
    }

    /* ------------------------------------------------------- approvals */

    /// Asks the user about one action. Ok(true) approved, Ok(false) declined.
    pub async fn ask_user(&self, client: &str, title: &str, tool: &str, reason: &str, cancel: &Cancel, events: &Events) -> Result<bool, ErrorBody> {
        self.ask_with(client, title, tool, reason, None, cancel, events).await
    }

    /// `ask_user` for a question only the person may answer (decision L37):
    /// `reason` goes to the client and holds nothing of the field's text;
    /// `detail` is for the person's card alone.
    #[allow(clippy::too_many_arguments)]
    pub async fn ask_person_only(&self, client: &str, title: &str, tool: &str, reason: &str, detail: &str, cancel: &Cancel, events: &Events) -> Result<bool, ErrorBody> {
        self.ask_with(client, title, tool, reason, Some(detail.to_string()), cancel, events).await
    }

    #[allow(clippy::too_many_arguments)]
    async fn ask_with(&self, client: &str, title: &str, tool: &str, reason: &str, person_only: Option<String>, cancel: &Cancel, events: &Events) -> Result<bool, ErrorBody> {
        let plan_id = format!("mcp-{}", self.next_ask.fetch_add(1, Ordering::SeqCst));
        // The client's own id, from the call this question belongs to; its display name is only for showing.
        let client_id = lock(&self.calls).values().find(|c| std::ptr::eq(Arc::as_ptr(&c.cancel), cancel)).map(|c| c.client.clone()).unwrap_or_else(|| client.to_string());
        let ask = Ask { plan_id: plan_id.clone(), client: client.into(), client_id, title: title.into(), tool: tool.into(), reason: reason.into(), person_only };
        let (tx, rx) = oneshot::channel();
        lock(&self.asks).insert(plan_id.clone(), (ask.clone(), tx));
        self.side.ask(&ask);
        events.waiting(reason);
        let result = tokio::select! {
            answer = rx => Ok(answer.unwrap_or(false)),
            () = tokio::time::sleep(self.approval_wait) => Err(ErrorBody {
                code: code::APPROVAL_TIMEOUT.into(),
                message: format!("Nobody answered in FlowShip, so Flow did not {}.", lower_first(title)),
                data: None,
            }),
            why = cancel.wait() => Err(why),
        };
        lock(&self.asks).remove(&plan_id);
        self.side.settled(&ask, result.as_ref().ok().copied());
        if result == Ok(true) {
            events.progress("The user approved it.");
        }
        result
    }

    /// The user's answer from the Agent screen. Returns the step title and tool.
    pub fn answer(&self, plan_id: &str, allow: bool) -> Result<(String, String), String> {
        let (ask, tx) = lock(&self.asks).remove(plan_id).ok_or("That request is no longer waiting.")?;
        let _ = tx.send(allow);
        Ok((ask.title, ask.tool))
    }

    /// Esc, Stop, or mcp stop: calls in flight (for one client, or all) end
    /// with `stopped`, and any action running stops.
    pub fn stop(&self, client: Option<&str>) {
        let mut any = false;
        for call in lock(&self.calls).values().filter(|c| client.is_none_or(|id| c.client == id)) {
            call.cancel.fire(code::STOPPED, "The user stopped Flow.");
            any = true;
        }
        if any || client.is_none() {
            self.side.uia().stop();
        }
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn disabled() -> ErrorBody {
    ErrorBody { code: code::DISABLED.into(), message: "\"Let other agents use Flow\" is off in FlowShip.".into(), data: None }
}

fn client_denied(client: &ClientInfo) -> ErrorBody {
    ErrorBody {
        code: code::CLIENT_DENIED.into(),
        message: format!("The user has not allowed {} to use Flow. They can change that in FlowShip's settings, Other agents.", client.display_name),
        data: None,
    }
}

fn error_line(id: Option<u64>, code: &str, message: &str) -> String {
    let error = ErrorBody { code: code.into(), message: message.into(), data: None };
    match id {
        Some(id) => wire::reply_error(id, &error, None).to_string(),
        None => json!({ "id": null, "error": error }).to_string(),
    }
}

/// One line up to `cap` bytes; a longer one is an error that closes the connection.
async fn read_line_capped<R: AsyncBufRead + Unpin>(reader: &mut R, buf: &mut Vec<u8>, cap: usize) -> std::io::Result<usize> {
    let n = (&mut *reader).take(cap as u64 + 1).read_until(b'\n', buf).await?;
    if n > cap && !buf.ends_with(b"\n") {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "line too long"));
    }
    Ok(n)
}
