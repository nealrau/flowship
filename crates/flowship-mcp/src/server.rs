//! The MCP server on stdin and stdout. It is dual-era:
//!
//! * Legacy revisions 2025-06-18 and 2025-11-25: the client opens with
//!   `initialize`, which fixes the protocol version and the client's identity
//!   for this process.
//! * Modern revision 2026-07-28: no handshake. Every request carries
//!   `io.modelcontextprotocol/protocolVersion` and `clientCapabilities` (and
//!   usually `clientInfo`) in `params._meta`; results carry `resultType` and
//!   `serverInfo`; `server/discover` describes the server; an unsupported
//!   version gets error -32022.
//!
//! Each request is served in the era it announces, so both kinds of client
//! work with the same process. Every tools/call runs on its own thread, so
//! ping, cancellation, and other calls go on while one waits for the user's OK.

use crate::brand::{app_name, assistant_name, server_name};
use crate::jsonrpc::{self, INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, PARSE_ERROR, UNSUPPORTED_PROTOCOL_VERSION};
use crate::lines::{LineRead, read_line_capped, trim};
use crate::relay::{Relay, RelayConfig, Wake, lock};
use crate::render;
use crate::tools::{self, ToolDef};
use crate::wire::{self, CallParams, ClientInfo};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Revisions served statelessly, with per-request `_meta`.
pub const MODERN_VERSIONS: &[&str] = &["2026-07-28"];
/// Revisions served after an `initialize` handshake, newest first.
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18"];
/// Every revision, as `server/discover` and error -32022 list them.
pub const SUPPORTED_VERSIONS: &[&str] = &["2026-07-28", "2025-11-25", "2025-06-18"];
/// What `initialize` answers when the client asks for a revision it does not know.
pub const LATEST_LEGACY: &str = "2025-11-25";

const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";
const META_SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";

/// How long clients may cache server/discover and tools/list. The catalogue
/// never changes while the process runs.
pub const CACHE_TTL_MS: u64 = 3_600_000;

/// FlowShip's ship mark, shown by clients that render server icons.
static ICON_PNG: &[u8] = include_bytes!("../../../docs/images/logo-icon-96@4x.png");

#[derive(Clone, Debug)]
pub struct Config {
    /// FlowShip's socket; `None` when it cannot be located.
    pub socket: Option<PathBuf>,
    /// How long a call waits for FlowShip when nobody is being asked.
    pub call_timeout: Duration,
    /// How long a call waits once FlowShip reports it is waiting for the user's OK.
    pub approval_timeout: Duration,
    pub hello_timeout: Duration,
    /// How long `initialize`, `server/discover`, and `tools/list` wait to learn
    /// from FlowShip whether its first-time setup is finished.
    pub probe_timeout: Duration,
    /// Progress notifications repeat this often while the user is being asked.
    pub progress_interval: Duration,
    /// Longest MCP message accepted on stdin.
    pub max_message: usize,
    /// Longest line accepted from FlowShip.
    pub max_reply: usize,
}

impl Config {
    pub fn new(socket: Option<PathBuf>) -> Config {
        Config {
            socket,
            call_timeout: Duration::from_secs(30),
            approval_timeout: Duration::from_secs(120),
            hello_timeout: Duration::from_secs(5),
            probe_timeout: Duration::from_millis(1500),
            progress_interval: Duration::from_secs(5),
            max_message: 8 * 1024 * 1024,
            max_reply: 32 * 1024 * 1024,
        }
    }

    /// The socket from `FLOWSHIP_SOCKET` or FlowShip's data folder.
    pub fn from_env() -> Config {
        Config::new(wire::default_socket_path())
    }
}

/// Serves MCP until `input` ends, then cancels what is still running.
pub fn serve<R: BufRead, W: Write + Send + 'static>(mut input: R, output: W, config: Config) -> io::Result<()> {
    let server = Arc::new(Server::new(config, Box::new(output)));
    log_info!("serving MCP on stdio for {}; socket {}", app_name(), server.config.socket.as_ref().map_or_else(|| "unknown".to_string(), |p| p.display().to_string()));
    let max = server.config.max_message;
    let mut buf = Vec::new();
    let outcome = loop {
        match read_line_capped(&mut input, max, &mut buf) {
            Ok(LineRead::Line) => server.handle_line(&buf),
            Ok(LineRead::TooLong) => server.out.send(&jsonrpc::error(&Value::Null, INVALID_REQUEST, &format!("The message is longer than {max} bytes."))),
            Ok(LineRead::Eof) => break Ok(()),
            Err(e) => break Err(e),
        }
        if server.out.broken() {
            break Ok(());
        }
    };
    log_info!("input closed; shutting down");
    server.shutdown();
    outcome
}

/* ------------------------------------------------------------------ state */

struct Server {
    config: Config,
    out: Out,
    legacy: Mutex<Option<Legacy>>,
    inflight: Mutex<HashMap<String, InFlight>>,
    relay: Relay,
    serial: AtomicU64,
    active: Mutex<usize>,
    idle: Condvar,
}

/// The handshake of a legacy client, which lasts for the process.
struct Legacy {
    version: &'static str,
    client: ClientInfo,
}

/// A request still in progress, by JSON-RPC id. `serial` tells a reused id apart.
struct InFlight {
    serial: u64,
    kind: Kind,
}

enum Kind {
    Call(Sender<Wake>),
    /// An open `subscriptions/listen`, answered when the server shuts down.
    Listen(Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Era {
    Legacy(&'static str),
    Modern,
}

impl Era {
    fn version(self) -> &'static str {
        match self {
            Era::Legacy(v) => v,
            Era::Modern => MODERN_VERSIONS[0],
        }
    }
}

/// What a request tells about itself: its era and who sent it.
struct Ctx {
    era: Era,
    client: ClientInfo,
    /// A legacy request after initialize, or any modern request.
    ready: bool,
}

enum Reject {
    Params(String),
    Version(String),
}

/// stdout: one JSON-RPC message per line, written whole under a lock.
struct Out {
    writer: Mutex<Box<dyn Write + Send>>,
    broken: AtomicBool,
}

impl Out {
    fn send(&self, msg: &Value) {
        let mut line = match serde_json::to_vec(msg) {
            Ok(line) => line,
            Err(e) => {
                log_error!("could not encode a message: {e}");
                return;
            }
        };
        line.push(b'\n');
        let mut w = lock(&self.writer);
        if let Err(e) = w.write_all(&line).and_then(|()| w.flush())
            && !self.broken.swap(true, Ordering::SeqCst)
        {
            log_warn!("stdout closed: {e}");
        }
    }

    fn broken(&self) -> bool {
        self.broken.load(Ordering::SeqCst)
    }
}

struct Call {
    id: Value,
    key: String,
    serial: u64,
    era: Era,
    client: ClientInfo,
    tool: &'static ToolDef,
    arguments: Value,
    token: Option<Value>,
    tx: Sender<Wake>,
    rx: Receiver<Wake>,
}

impl Server {
    fn new(config: Config, output: Box<dyn Write + Send>) -> Server {
        let relay = Relay::new(RelayConfig { socket: config.socket.clone(), hello_timeout: config.hello_timeout, max_line: config.max_reply });
        Server {
            config,
            out: Out { writer: Mutex::new(output), broken: AtomicBool::new(false) },
            legacy: Mutex::new(None),
            inflight: Mutex::new(HashMap::new()),
            relay,
            serial: AtomicU64::new(1),
            active: Mutex::new(0),
            idle: Condvar::new(),
        }
    }

    fn error(&self, id: &Value, code: i64, message: &str) {
        self.out.send(&jsonrpc::error(id, code, message));
    }

    fn respond(&self, id: &Value, era: Era, result: Value) {
        self.out.send(&jsonrpc::result(id, decorate(era, result)));
    }

    /* ------------------------------------------------------------ messages */

    fn handle_line(self: &Arc<Self>, bytes: &[u8]) {
        let text = trim(bytes);
        if text.is_empty() {
            return;
        }
        let msg: Value = match serde_json::from_slice(text) {
            Ok(v) => v,
            Err(e) => return self.error(&Value::Null, PARSE_ERROR, &format!("Parse error: {e}.")),
        };
        let Value::Object(obj) = msg else {
            let why = if msg.is_array() { "Batches are not supported: send one JSON-RPC message per line." } else { "A JSON-RPC message must be an object." };
            return self.error(&Value::Null, INVALID_REQUEST, why);
        };
        let id = obj.get("id");
        let echo = id.filter(|i| jsonrpc::is_valid_id(i)).cloned().unwrap_or(Value::Null);
        match (obj.get("method"), id) {
            (Some(Value::String(method)), None) => self.notification(method, obj.get("params")),
            (Some(Value::String(method)), Some(id)) => {
                if !jsonrpc::is_valid_id(id) {
                    return self.error(&Value::Null, INVALID_REQUEST, "The request id must be a string or an integer.");
                }
                if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
                    return self.error(id, INVALID_REQUEST, "jsonrpc must be \"2.0\".");
                }
                self.request(id.clone(), method, obj.get("params"));
            }
            (Some(_), _) => self.error(&echo, INVALID_REQUEST, "method must be a string."),
            (None, Some(_)) if obj.contains_key("result") || obj.contains_key("error") => {
                log_debug!("ignored a response; this server sends no requests");
            }
            _ => self.error(&echo, INVALID_REQUEST, "Not a JSON-RPC request or notification."),
        }
    }

    fn request(self: &Arc<Self>, id: Value, method: &str, params: Option<&Value>) {
        log_debug!("request {method}");
        let params = match params {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return self.error(&id, INVALID_PARAMS, "params must be an object."),
        };
        if method == "initialize" {
            return self.initialize(&id, &params);
        }
        let meta = match params.get("_meta") {
            None | Some(Value::Null) => None,
            Some(Value::Object(m)) => Some(m),
            Some(_) => return self.error(&id, INVALID_PARAMS, "params._meta must be an object."),
        };
        let ctx = match self.context(meta) {
            Ok(ctx) => ctx,
            Err(Reject::Params(message)) => return self.error(&id, INVALID_PARAMS, &message),
            Err(Reject::Version(requested)) => {
                return self.out.send(&jsonrpc::error_with_data(&id, UNSUPPORTED_PROTOCOL_VERSION, "Unsupported protocol version", json!({ "supported": SUPPORTED_VERSIONS, "requested": requested })));
            }
        };
        match method {
            // Removed in 2026-07-28, kept for every era: answering costs nothing.
            "ping" => self.respond(&id, ctx.era, json!({})),
            "server/discover" if ctx.era == Era::Modern => {
                let setup = self.interview_incomplete(&ctx.client, ctx.era.version(), false);
                self.respond(&id, ctx.era, discover_result(setup));
            }
            "server/discover" => self.error(&id, INVALID_PARAMS, &format!("server/discover needs params._meta with {META_VERSION} and {META_CAPABILITIES}.")),
            "tools/list" => {
                let setup = self.interview_incomplete(&ctx.client, ctx.era.version(), true);
                self.respond(&id, ctx.era, tools_list_result(ctx.era, setup));
            }
            "tools/call" => self.tools_call(id, ctx, &params),
            "subscriptions/listen" if ctx.era == Era::Modern => self.listen(id, &params),
            _ => self.error(&id, METHOD_NOT_FOUND, &format!("Method not found: {method}.")),
        }
    }

    fn context(&self, meta: Option<&Map<String, Value>>) -> Result<Ctx, Reject> {
        let Some(meta) = meta else {
            return Ok(self.legacy_ctx());
        };
        match meta.get(META_VERSION) {
            None => Ok(self.legacy_ctx()),
            Some(Value::String(v)) if MODERN_VERSIONS.contains(&v.as_str()) => {
                if !meta.get(META_CAPABILITIES).is_some_and(Value::is_object) {
                    return Err(Reject::Params(format!("params._meta needs {META_CAPABILITIES} (an object) on every request.")));
                }
                Ok(Ctx { era: Era::Modern, client: ClientInfo::from_implementation(meta.get(META_CLIENT)), ready: true })
            }
            Some(Value::String(v)) => {
                // A legacy revision named in _meta is fine inside a legacy session.
                let ctx = self.legacy_ctx();
                if ctx.ready && LEGACY_VERSIONS.contains(&v.as_str()) {
                    return Ok(ctx);
                }
                Err(Reject::Version(v.clone()))
            }
            Some(_) => Err(Reject::Params(format!("{META_VERSION} must be a string."))),
        }
    }

    fn legacy_ctx(&self) -> Ctx {
        match lock(&self.legacy).as_ref() {
            Some(l) => Ctx { era: Era::Legacy(l.version), client: l.client.clone(), ready: true },
            None => Ctx { era: Era::Legacy(LATEST_LEGACY), client: ClientInfo::unknown(), ready: false },
        }
    }

    fn initialize(&self, id: &Value, params: &Map<String, Value>) {
        let Some(requested) = params.get("protocolVersion").and_then(Value::as_str) else {
            return self.error(id, INVALID_PARAMS, "initialize needs protocolVersion (a string).");
        };
        let mut legacy = lock(&self.legacy);
        if legacy.is_some() {
            drop(legacy);
            return self.error(id, INVALID_REQUEST, "initialize was already called in this process.");
        }
        // Answer the requested revision when it is one we speak, else our newest legacy one.
        let version = LEGACY_VERSIONS.iter().copied().find(|v| *v == requested).unwrap_or(LATEST_LEGACY);
        let client = ClientInfo::from_implementation(params.get("clientInfo"));
        log_info!("initialize from {} {} (asked for {requested}, answering {version})", client.display_name, client.version);
        *legacy = Some(Legacy { version, client: client.clone() });
        drop(legacy);
        let setup = self.interview_incomplete(&client, version, false);
        let detail = version != "2025-06-18";
        self.out.send(&jsonrpc::result(
            id,
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": true } },
                "serverInfo": server_info(detail),
                "instructions": instructions(setup),
            }),
        ));
    }

    fn notification(&self, method: &str, params: Option<&Value>) {
        match method {
            "notifications/initialized" => log_debug!("client initialized"),
            "notifications/cancelled" => {
                let Some(request_id) = params.and_then(|p| p.get("requestId")) else {
                    return;
                };
                let reason = params.and_then(|p| p.get("reason")).and_then(Value::as_str).unwrap_or("The MCP client cancelled the request.").to_string();
                let entry = lock(&self.inflight).remove(&jsonrpc::id_key(request_id));
                match entry {
                    Some(InFlight { kind: Kind::Call(tx), .. }) => {
                        log_debug!("request {request_id} cancelled");
                        let _ = tx.send(Wake::Cancelled(reason));
                    }
                    Some(InFlight { kind: Kind::Listen(_), .. }) => log_debug!("subscription {request_id} closed by the client"),
                    None => log_debug!("cancel for unknown or finished request {request_id}"),
                }
            }
            other => log_debug!("ignored notification {other}"),
        }
    }

    /* --------------------------------------------------------------- calls */

    fn tools_call(self: &Arc<Self>, id: Value, ctx: Ctx, params: &Map<String, Value>) {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return self.error(&id, INVALID_PARAMS, "tools/call needs the tool name in params.name.");
        };
        let Some(tool) = tools::find(name) else {
            return self.error(&id, INVALID_PARAMS, &format!("Unknown tool: {name}."));
        };
        let arguments = match params.get("arguments") {
            None | Some(Value::Null) => json!({}),
            Some(v @ Value::Object(_)) => v.clone(),
            Some(_) => {
                return self.error(&id, INVALID_PARAMS, "params.arguments must be an object.");
            }
        };
        if !ctx.ready {
            return self.error(&id, INVALID_PARAMS, &format!("Send initialize first, or include {META_VERSION} and {META_CAPABILITIES} in params._meta (MCP 2026-07-28)."));
        }
        // Argument problems go back as a tool error the model can correct (MCP 2025-11-25).
        if let Err(problem) = tools::check_arguments(tool, &arguments) {
            log_debug!("{name}: arguments rejected");
            return self.respond(&id, ctx.era, render::tool_error(problem));
        }
        let token = params.get("_meta").and_then(|m| m.get("progressToken")).filter(|t| t.is_string() || t.is_i64() || t.is_u64()).cloned();
        let key = jsonrpc::id_key(&id);
        let serial = self.serial.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        {
            let mut inflight = lock(&self.inflight);
            if inflight.contains_key(&key) {
                drop(inflight);
                return self.error(&id, INVALID_REQUEST, "That request id is already used by a request still in progress.");
            }
            inflight.insert(key.clone(), InFlight { serial, kind: Kind::Call(tx.clone()) });
        }
        *lock(&self.active) += 1;
        let (fallback_id, fallback_key) = (id.clone(), key.clone());
        let call = Call { id, key, serial, era: ctx.era, client: ctx.client, tool, arguments, token, tx, rx };
        let server = Arc::clone(self);
        let spawned = thread::Builder::new().name(format!("flowship-mcp-call-{serial}")).spawn(move || {
            server.run_call(call);
            server.call_done();
        });
        if let Err(e) = spawned {
            self.forget(&fallback_key, serial);
            self.call_done();
            self.error(&fallback_id, INTERNAL_ERROR, &format!("Could not start the call: {e}."));
        }
    }

    fn run_call(&self, call: Call) {
        let Call { id, key, serial, era, client, tool, arguments, token, tx, rx } = call;
        // Forget the id before answering, so the client may reuse it at once.
        let finish = |result: Option<Value>| {
            self.forget(&key, serial);
            if let Some(result) = result {
                self.respond(&id, era, result);
            }
        };
        if let Ok(Wake::Cancelled(_)) = rx.try_recv() {
            return finish(None);
        }
        let params = CallParams { tool: tool.name.to_string(), arguments, client: client.clone(), mcp_protocol_version: era.version().to_string() };
        let ticket = match self.relay.call(&params, tx) {
            Ok(ticket) => ticket,
            Err(e) => {
                log_info!("{} not relayed: {e:?}", tool.name);
                return finish(Some(render::relay_error(&e, &client)));
            }
        };
        let mut progress = Progress::new(&self.out, token, self.config.progress_interval);
        let mut deadline = Instant::now() + self.config.call_timeout;
        let mut waiting = false;
        let result = loop {
            let now = Instant::now();
            if now >= deadline {
                let result = if waiting {
                    self.relay.cancel(&ticket, "Nobody answered in time.");
                    render::timeout_error(true, self.config.approval_timeout)
                } else {
                    self.relay.cancel(&ticket, "The bridge stopped waiting for an answer.");
                    render::timeout_error(false, self.config.call_timeout)
                };
                log_info!("{} timed out", tool.name);
                break Some(result);
            }
            let mut wait = deadline - now;
            if let Some(beat) = progress.next_beat(waiting) {
                wait = wait.min(beat.saturating_duration_since(now));
            }
            match rx.recv_timeout(wait) {
                Ok(Wake::Reply(reply)) => {
                    if tools::is_setup_tool(tool.name) {
                        self.note_setup(&reply);
                    }
                    break Some(render::tool_result(tool, reply, &client));
                }
                Ok(Wake::Event { name, data }) => match name.as_str() {
                    "waiting" => {
                        let reason = data.get("reason").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()).unwrap_or("It needs the user's OK.");
                        waiting = true;
                        deadline = Instant::now() + self.config.approval_timeout;
                        progress.report(&format!("Waiting for the user's OK in {}: {reason}", app_name()));
                    }
                    "progress" => {
                        // Work is happening, so any question has been answered.
                        waiting = false;
                        deadline = deadline.max(Instant::now() + self.config.call_timeout);
                        let message = data.get("message").and_then(Value::as_str).unwrap_or("Working.");
                        progress.report(message);
                    }
                    other => log_debug!("ignored event {other}"),
                },
                Ok(Wake::Lost(reason)) => break Some(render::lost_error(&reason)),
                Ok(Wake::Cancelled(reason)) => {
                    self.relay.cancel(&ticket, &reason);
                    break None;
                }
                Err(RecvTimeoutError::Timeout) => {
                    if waiting {
                        progress.heartbeat();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => {
                    break Some(render::tool_error("The call ended unexpectedly."));
                }
            }
        };
        self.relay.finish(&ticket);
        finish(result);
    }

    /// Whether FlowShip says its first-time setup is not finished, so the setup
    /// tools should be offered. False when FlowShip is not reachable, is an
    /// older version that does not say, or the setup is done. With `verify`, a
    /// known "not finished" is asked again, since the user may have finished it
    /// in the app since.
    fn interview_incomplete(&self, client: &ClientInfo, version: &str, verify: bool) -> bool {
        if self.relay.interview_complete(client, version, self.config.probe_timeout) != Some(false) {
            return false;
        }
        if verify && self.setup_state(client, version) == Some(true) {
            self.relay.set_interview(true);
            self.list_changed();
            return false;
        }
        true
    }

    /// Asks FlowShip for the setup state: `Some(true)` when finished.
    fn setup_state(&self, client: &ClientInfo, version: &str) -> Option<bool> {
        let (tx, rx) = mpsc::channel();
        let params = CallParams { tool: "setup_status".into(), arguments: json!({}), client: client.clone(), mcp_protocol_version: version.to_string() };
        let ticket = self.relay.call(&params, tx).ok()?;
        let got = rx.recv_timeout(self.config.probe_timeout);
        match got {
            Ok(Wake::Reply(reply)) => {
                self.relay.finish(&ticket);
                reply.outcome.ok()?.get("complete")?.as_bool()
            }
            _ => {
                self.relay.cancel(&ticket, "The bridge stopped waiting for an answer.");
                None
            }
        }
    }

    /// A setup tool's reply says whether the setup is finished; the tool list changes with it.
    fn note_setup(&self, reply: &wire::Reply) {
        if let Ok(result) = &reply.outcome
            && let Some(complete) = result.get("complete").and_then(Value::as_bool)
            && self.relay.set_interview(complete)
        {
            self.list_changed();
        }
    }

    /// Tells a client that did the 2025 handshake that the tool list changed.
    fn list_changed(&self) {
        if lock(&self.legacy).is_some() {
            self.out.send(&jsonrpc::notification("notifications/tools/list_changed", json!({})));
        }
    }

    fn forget(&self, key: &str, serial: u64) {
        let mut inflight = lock(&self.inflight);
        if inflight.get(key).is_some_and(|f| f.serial == serial) {
            inflight.remove(key);
        }
    }

    fn call_done(&self) {
        let mut active = lock(&self.active);
        *active = active.saturating_sub(1);
        if *active == 0 {
            self.idle.notify_all();
        }
    }

    /// `subscriptions/listen` (2026-07-28): acknowledged with no notification
    /// types, since the tool list never changes, and held open until the client
    /// cancels it or the server shuts down.
    fn listen(&self, id: Value, params: &Map<String, Value>) {
        if params.get("notifications").is_some_and(|n| !n.is_object() && !n.is_null()) {
            return self.error(&id, INVALID_PARAMS, "params.notifications must be an object.");
        }
        let key = jsonrpc::id_key(&id);
        let serial = self.serial.fetch_add(1, Ordering::SeqCst);
        {
            let mut inflight = lock(&self.inflight);
            if inflight.contains_key(&key) {
                drop(inflight);
                return self.error(&id, INVALID_REQUEST, "That request id is already used by a request still in progress.");
            }
            inflight.insert(key, InFlight { serial, kind: Kind::Listen(id.clone()) });
        }
        self.out.send(&jsonrpc::notification("notifications/subscriptions/acknowledged", json!({ "_meta": { META_SUBSCRIPTION: id }, "notifications": {} })));
    }

    /// Cancels running calls (FlowShip withdraws their approval cards), closes
    /// subscriptions, and closes the socket.
    fn shutdown(&self) {
        let entries: Vec<InFlight> = lock(&self.inflight).drain().map(|(_, f)| f).collect();
        for entry in entries {
            match entry.kind {
                Kind::Call(tx) => {
                    let _ = tx.send(Wake::Cancelled("The MCP client closed the connection.".into()));
                }
                Kind::Listen(id) => self.out.send(&jsonrpc::result(
                    &id,
                    json!({
                        "resultType": "complete",
                        "_meta": { META_SUBSCRIPTION: id, META_SERVER: server_info(false) }
                    }),
                )),
            }
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut active = lock(&self.active);
        while *active > 0 {
            let now = Instant::now();
            if now >= deadline {
                log_warn!("{} call(s) still running at exit", *active);
                break;
            }
            active = match self.idle.wait_timeout(active, deadline - now) {
                Ok((guard, _)) => guard,
                Err(poisoned) => poisoned.into_inner().0,
            };
        }
        drop(active);
        self.relay.close();
    }
}

/// Progress notifications for one call, sent only when the client gave a
/// token. `progress` is the seconds since the call began, always increasing.
struct Progress<'a> {
    out: &'a Out,
    token: Option<Value>,
    started: Instant,
    last_ms: u128,
    interval: Duration,
    next: Option<Instant>,
    message: String,
}

impl<'a> Progress<'a> {
    fn new(out: &'a Out, token: Option<Value>, interval: Duration) -> Progress<'a> {
        Progress { out, token, started: Instant::now(), last_ms: 0, interval, next: None, message: String::new() }
    }

    fn report(&mut self, message: &str) {
        message.clone_into(&mut self.message);
        self.emit();
    }

    fn heartbeat(&mut self) {
        if self.next.is_some_and(|n| Instant::now() >= n) {
            self.emit();
        }
    }

    fn next_beat(&self, waiting: bool) -> Option<Instant> {
        if waiting && self.token.is_some() { self.next } else { None }
    }

    fn emit(&mut self) {
        let Some(token) = &self.token else {
            return;
        };
        let ms = self.started.elapsed().as_millis().max(self.last_ms + 1);
        self.last_ms = ms;
        self.next = Some(Instant::now() + self.interval);
        self.out.send(&jsonrpc::notification(
            "notifications/progress",
            json!({
                "progressToken": token,
                "progress": ms as f64 / 1000.0,
                "message": self.message,
            }),
        ));
    }
}

/* ---------------------------------------------------------------- results */

/// Adds what 2026-07-28 results carry: `resultType` and `serverInfo` in `_meta`.
fn decorate(era: Era, mut result: Value) -> Value {
    if era == Era::Modern
        && let Value::Object(m) = &mut result
    {
        m.insert("resultType".into(), json!("complete"));
        let meta = m.entry("_meta").or_insert_with(|| json!({}));
        if let Value::Object(meta) = meta {
            meta.entry(META_SERVER).or_insert_with(|| server_info(false));
        }
    }
    result
}

/// The server instructions; while FlowShip's setup is not finished they also say how to finish it.
fn instructions(setup: bool) -> String {
    if setup { format!("{} {}", tools::instructions(), tools::setup_instructions()) } else { tools::instructions() }
}

fn discover_result(setup: bool) -> Value {
    json!({
        "supportedVersions": SUPPORTED_VERSIONS,
        "capabilities": { "tools": {} },
        "instructions": instructions(setup),
        // The list changes when the setup finishes, so it is not cached until then.
        "ttlMs": if setup { 0 } else { CACHE_TTL_MS },
        "cacheScope": if setup { "private" } else { "public" },
        "_meta": { META_SERVER: server_info(true) },
    })
}

fn tools_list_result(era: Era, setup: bool) -> Value {
    let mut result = json!({ "tools": tools::list_json_with(setup) });
    if era == Era::Modern {
        result["ttlMs"] = json!(if setup { 0 } else { CACHE_TTL_MS });
        result["cacheScope"] = json!(if setup { "private" } else { "public" });
    }
    result
}

/// The server's `Implementation`. `detail` adds the fields 2025-11-25 and later define.
fn server_info(detail: bool) -> Value {
    let mut info = json!({
        "name": server_name(),
        "title": format!("{} ({})", assistant_name(), app_name()),
        "version": crate::VERSION,
    });
    if detail {
        info["description"] = json!(env!("CARGO_PKG_DESCRIPTION"));
        info["websiteUrl"] = json!(env!("CARGO_PKG_REPOSITORY"));
        info["icons"] = json!([icon()]);
    }
    info
}

fn icon() -> &'static Value {
    static ICON: OnceLock<Value> = OnceLock::new();
    ICON.get_or_init(|| {
        let mut icon = json!({
            "src": format!("data:image/png;base64,{}", base64(ICON_PNG)),
            "mimeType": "image/png",
        });
        if let Some((w, h)) = png_size(ICON_PNG) {
            icon["sizes"] = json!([format!("{w}x{h}")]);
        }
        icon
    })
}

fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((w, h))
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let at = |shift: u32| ALPHABET[((n >> shift) & 63) as usize] as char;
        out.push(at(18));
        out.push(at(12));
        out.push(if chunk.len() > 1 { at(6) } else { '=' });
        out.push(if chunk.len() > 2 { at(0) } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_and_icon() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
        let (w, h) = png_size(ICON_PNG).expect("the icon is a PNG");
        assert!(w >= 64 && h >= 64);
        assert!(icon()["src"].as_str().unwrap().starts_with("data:image/png;base64,iVBOR"));
    }

    #[test]
    fn modern_results_carry_result_type_and_server_info() {
        let r = decorate(Era::Modern, json!({ "tools": [] }));
        assert_eq!(r["resultType"], "complete");
        assert_eq!(r["_meta"][META_SERVER]["name"], server_name());
        let r = decorate(Era::Legacy("2025-11-25"), json!({ "tools": [] }));
        assert!(r.get("resultType").is_none() && r.get("_meta").is_none());
        let d = decorate(Era::Modern, discover_result(false));
        assert!(d["_meta"][META_SERVER]["icons"].is_array(), "discover keeps the detailed serverInfo");
    }
}
