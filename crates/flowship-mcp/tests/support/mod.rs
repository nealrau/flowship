//! Test harness: an in-process MCP session over pipes, and a fake FlowShip app
//! that listens on a Unix socket and speaks the wire protocol.
#![allow(dead_code)]

use flowship_mcp::Config;
use flowship_mcp::wire::{self, ErrorBody, Verdict};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, PipeWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// How long a test waits for something that should happen.
pub const WAIT: Duration = Duration::from_secs(10);

/// A short, unique socket path (Unix socket paths are limited to about 100 bytes).
pub fn temp_socket(tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("fmcp-{}-{tag}-{n}.sock", std::process::id()))
}

/// Production behavior with quick timeouts.
pub fn config(socket: &Path) -> Config {
    let mut c = Config::new(Some(socket.to_path_buf()));
    c.call_timeout = Duration::from_secs(5);
    c.approval_timeout = Duration::from_secs(5);
    c.hello_timeout = Duration::from_secs(2);
    c.progress_interval = Duration::from_millis(100);
    c
}

pub fn modern_meta() -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "modern-client", "title": "Modern Client", "version": "2.0" }
    })
}

pub fn legacy_call(name: &str, args: Value) -> Value {
    json!({ "name": name, "arguments": args })
}

pub fn modern_call(name: &str, args: Value) -> Value {
    json!({ "name": name, "arguments": args, "_meta": modern_meta() })
}

/// The text blocks of a tool result, joined.
pub fn text_of(result: &Value) -> String {
    result["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/* ------------------------------------------------------------ MCP session */

/// `flowship_mcp::serve` on a thread, with pipes for stdin and stdout.
pub struct Mcp {
    input: Option<PipeWriter>,
    rx: Receiver<Value>,
    /// Messages received while waiting for something else.
    pub seen: Vec<Value>,
    raw: Arc<Mutex<Vec<String>>>,
    server: Option<JoinHandle<std::io::Result<()>>>,
}

impl Mcp {
    pub fn start(config: Config) -> Mcp {
        // Bridge logs go straight to stderr, past the test harness; keep them quiet.
        flowship_mcp::set_log_level(flowship_mcp::Level::Error);
        let (in_r, in_w) = std::io::pipe().expect("pipe");
        let (out_r, out_w) = std::io::pipe().expect("pipe");
        let server =
            thread::spawn(move || flowship_mcp::serve(BufReader::new(in_r), out_w, config));
        let (tx, rx) = mpsc::channel();
        let raw = Arc::new(Mutex::new(Vec::new()));
        let raw_lines = Arc::clone(&raw);
        thread::spawn(move || {
            for line in BufReader::new(out_r).lines() {
                let Ok(line) = line else { break };
                raw_lines.lock().unwrap().push(line.clone());
                let msg =
                    serde_json::from_str(&line).unwrap_or_else(|_| json!({ "unparsable": line }));
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        Mcp {
            input: Some(in_w),
            rx,
            seen: Vec::new(),
            raw,
            server: Some(server),
        }
    }

    pub fn send(&mut self, msg: Value) {
        self.send_bytes(msg.to_string().as_bytes());
    }

    pub fn send_raw(&mut self, line: &str) {
        self.send_bytes(line.as_bytes());
    }

    pub fn send_bytes(&mut self, line: &[u8]) {
        let w = self.input.as_mut().expect("stdin is open");
        w.write_all(line).unwrap();
        w.write_all(b"\n").unwrap();
        w.flush().unwrap();
    }

    fn is_response_to(msg: &Value, id: &Value) -> bool {
        msg.get("id") == Some(id) && (msg.get("result").is_some() || msg.get("error").is_some())
    }

    /// Waits for the response to `id`; other messages go to `seen`.
    pub fn response(&mut self, id: &Value) -> Value {
        if let Some(i) = self.seen.iter().position(|m| Self::is_response_to(m, id)) {
            return self.seen.remove(i);
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let msg = self
                .rx
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no response to {id}; saw {:?}", self.seen));
            if Self::is_response_to(&msg, id) {
                return msg;
            }
            self.seen.push(msg);
        }
    }

    pub fn request(&mut self, id: impl Into<Value>, method: &str, params: Value) -> Value {
        let id = id.into();
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        self.response(&id)
    }

    /// Waits for a notification with this method; earlier messages go to `seen`.
    pub fn notification(&mut self, method: &str) -> Value {
        if let Some(i) = self.seen.iter().position(|m| m["method"] == method) {
            return self.seen.remove(i);
        }
        let deadline = Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let msg = self
                .rx
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no {method}; saw {:?}", self.seen));
            if msg["method"] == method {
                return msg;
            }
            self.seen.push(msg);
        }
    }

    /// Everything that arrives within `d`, also kept in `seen`.
    pub fn drain(&mut self, d: Duration) -> Vec<Value> {
        let deadline = Instant::now() + d;
        let mut got = Vec::new();
        while let Ok(msg) = self
            .rx
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            got.push(msg);
        }
        self.seen.extend(got.iter().cloned());
        got
    }

    pub fn notifications(&self, method: &str) -> Vec<Value> {
        self.seen
            .iter()
            .filter(|m| m["method"] == method)
            .cloned()
            .collect()
    }

    pub fn raw_lines(&self) -> Vec<String> {
        self.raw.lock().unwrap().clone()
    }

    /// Closes stdin and waits for `serve` to return.
    pub fn close(&mut self) -> std::io::Result<()> {
        self.input.take();
        let handle = self.server.take().expect("the server is running");
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(handle.join());
        });
        rx.recv_timeout(WAIT)
            .expect("serve returns after stdin closes")
            .expect("serve did not panic")
    }

    /// The 2025 handshake as a client named test-client ("Test Client").
    pub fn init_legacy(&mut self, version: &str) -> Value {
        let r = self.request(
            0,
            "initialize",
            json!({
                "protocolVersion": version,
                "capabilities": {},
                "clientInfo": { "name": "test-client", "title": "Test Client", "version": "9.9" }
            }),
        );
        self.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        r
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        self.input.take();
    }
}

/* -------------------------------------------------------------- fake app */

pub enum Hello {
    Approve,
    /// The client is new; its first call will ask the user.
    Ask,
    /// Refuse the connection with this error code and message.
    Refuse(&'static str, &'static str),
}

/// One call the fake app received, with ways to answer it.
pub struct Responder {
    pub id: u64,
    pub params: Value,
    stream: Arc<Mutex<std::os::unix::net::UnixStream>>,
}

impl Responder {
    pub fn tool(&self) -> &str {
        self.params["tool"].as_str().unwrap_or("")
    }

    pub fn args(&self) -> &Value {
        &self.params["arguments"]
    }

    fn write(&self, v: &Value) {
        let mut s = self.stream.lock().unwrap();
        let _ = writeln!(s, "{v}");
    }

    pub fn reply(&self, result: Value) {
        self.write(&wire::reply_ok(self.id, result, None));
    }

    pub fn reply_with(&self, result: Value, verdict: Verdict) {
        self.write(&wire::reply_ok(self.id, result, Some(&verdict)));
    }

    pub fn error(&self, code: &str, message: &str, verdict: Option<Verdict>) {
        let body = ErrorBody {
            code: code.into(),
            message: message.into(),
            data: None,
        };
        self.write(&wire::reply_error(self.id, &body, verdict.as_ref()));
    }

    pub fn event(&self, name: &str, data: Value) {
        self.write(&wire::event(name, Some(self.id), data));
    }

    pub fn global_event(&self, name: &str, data: Value) {
        self.write(&wire::event(name, None, data));
    }

    pub fn hang_up(&self) {
        let _ = self
            .stream
            .lock()
            .unwrap()
            .shutdown(std::net::Shutdown::Both);
    }
}

pub fn verdict(decision: &str, reason: &str, answer: Option<&str>) -> Verdict {
    Verdict {
        decision: decision.into(),
        reason: reason.into(),
        answer: answer.map(Into::into),
    }
}

type Handler = dyn Fn(Responder) + Send + Sync;
type Log = Arc<(Mutex<Vec<Value>>, Condvar)>;

/// A FlowShip stand-in: answers `hello`, hands each `call` to the handler on
/// its own thread, and records every message it receives.
pub struct FakeApp {
    pub path: PathBuf,
    log: Log,
    stop: Arc<AtomicBool>,
}

impl FakeApp {
    pub fn start(handler: impl Fn(Responder) + Send + Sync + 'static) -> FakeApp {
        FakeApp::start_with(Hello::Approve, handler)
    }

    pub fn start_with(
        hello: Hello,
        handler: impl Fn(Responder) + Send + Sync + 'static,
    ) -> FakeApp {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixListener;

        let path = temp_socket("app");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).expect("bind the fake app's socket");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let log: Log = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let hello = Arc::new(hello);
        let (accept_log, accept_stop) = (Arc::clone(&log), Arc::clone(&stop));
        thread::spawn(move || {
            for conn in listener.incoming() {
                if accept_stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(conn) = conn else { continue };
                let (log, handler, hello) = (
                    Arc::clone(&accept_log),
                    Arc::clone(&handler),
                    Arc::clone(&hello),
                );
                thread::spawn(move || serve_connection(conn, &hello, &handler, &log));
            }
        });
        FakeApp { path, log, stop }
    }

    pub fn messages(&self) -> Vec<Value> {
        self.log.0.lock().unwrap().clone()
    }

    pub fn count(&self, method: &str) -> usize {
        self.messages()
            .iter()
            .filter(|m| m["method"] == method)
            .count()
    }

    /// Waits until the app has received a message matching `pred`.
    pub fn wait_for(&self, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
        let (lock, cv) = &*self.log;
        let deadline = Instant::now() + WAIT;
        let mut log = lock.lock().unwrap();
        loop {
            if let Some(m) = log.iter().find(|m| pred(m)) {
                return m.clone();
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(
                !left.is_zero(),
                "the fake app never received {what}; it got {:?}",
                *log
            );
            log = cv.wait_timeout(log, left).unwrap().0;
        }
    }
}

impl Drop for FakeApp {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::os::unix::net::UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn serve_connection(
    stream: std::os::unix::net::UnixStream,
    hello: &Hello,
    handler: &Arc<Handler>,
    log: &Log,
) {
    let writer = Arc::new(Mutex::new(stream.try_clone().expect("clone the stream")));
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        {
            let (lock, cv) = &**log;
            lock.lock().unwrap().push(msg.clone());
            cv.notify_all();
        }
        match (msg["method"].as_str(), msg["id"].as_u64()) {
            (Some("hello"), Some(id)) => {
                let reply = match hello {
                    Hello::Approve | Hello::Ask => wire::reply_ok(
                        id,
                        json!({
                            "protocolVersion": 1,
                            "app": { "name": "FlowShip", "version": "0.0.0-test" },
                            "clientApproval": if matches!(hello, Hello::Ask) { "ask" } else { "approved" }
                        }),
                        None,
                    ),
                    Hello::Refuse(code, message) => wire::reply_error(
                        id,
                        &ErrorBody {
                            code: (*code).into(),
                            message: (*message).into(),
                            data: None,
                        },
                        None,
                    ),
                };
                let mut w = writer.lock().unwrap();
                let _ = writeln!(w, "{reply}");
                if matches!(hello, Hello::Refuse(..)) {
                    let _ = w.shutdown(std::net::Shutdown::Both);
                    break;
                }
            }
            (Some("call"), Some(id)) => {
                let responder = Responder {
                    id,
                    params: msg["params"].clone(),
                    stream: Arc::clone(&writer),
                };
                let handler = Arc::clone(handler);
                thread::spawn(move || handler(responder));
            }
            _ => {}
        }
    }
}

/* -------------------------------------------------------------- examples */

/// A 1x1 PNG.
pub const TINY_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

/// Valid arguments for every tool.
pub fn sample_args(tool: &str) -> Value {
    match tool {
        "screen" => json!({ "max_elements": 50 }),
        "find" => json!({ "text": "Save", "role": "button" }),
        "press" => json!({ "element": "e2" }),
        "type" => json!({ "text": "Hello" }),
        "set_value" => json!({ "element": "e3", "value": "Hello" }),
        "key" => json!({ "keys": "cmd+s" }),
        "scroll" => json!({ "direction": "down" }),
        "menu" => json!({ "path": ["File", "Export..."] }),
        "open" => json!({ "app": "Safari" }),
        "tabs" => json!({ "app": "Safari", "show": "Practice" }),
        "point" => json!({ "element": "e2", "caption": "Save is here." }),
        "say" => json!({ "text": "Saving now." }),
        _ => json!({}),
    }
}

/// A result FlowShip could send for every tool, following docs/mcp-protocol.md.
pub fn sample_result(tool: &str) -> Value {
    let element = |id: &str, role: &str, label: &str, depth: u64| {
        json!({
            "id": id, "role": role, "label": label, "frame": [10, 20, 80, 24],
            "enabled": true, "actions": ["press"], "depth": depth
        })
    };
    match tool {
        "status" => json!({
            "version": "0.1.0",
            "enabled": true,
            "client": { "name": "Test Client", "approval": "approved" },
            "permissions": { "accessibility": true, "screen_recording": false },
            "permission_mode": "auto",
            "execution_mode": "watch",
            "voice": true,
            "front_app": { "name": "Safari", "bundle_id": "com.apple.Safari", "pid": 501 }
        }),
        "screen" => json!({
            "app": { "name": "TextEdit", "bundle_id": "com.apple.TextEdit" },
            "window": { "title": "Notes.txt", "frame": [0, 25, 800, 600] },
            "focused": "e3",
            "elements": [
                element("e1", "window", "Notes.txt", 0),
                element("e2", "button", "Save", 1),
                {
                    "id": "e3", "role": "text area", "value": "Hello", "frame": [10, 60, 780, 500],
                    "enabled": true, "focused": true, "actions": ["set_value", "type", "scroll"], "depth": 1
                }
            ],
            "total": 3,
            "truncated": false
        }),
        "find" => json!({
            "app": { "name": "TextEdit" },
            "matches": [element("e2", "button", "Save", 1)],
            "truncated": false
        }),
        "look" => json!({
            "app": { "name": "TextEdit" },
            "window": { "title": "Notes.txt" },
            "frame": [0, 25, 800, 600],
            "image": { "mime_type": "image/png", "width": 400, "height": 300, "data": TINY_PNG_BASE64 },
            "ocr": [{ "text": "Hello", "frame": [12, 40, 60, 18], "confidence": 0.98 }]
        }),
        "log" => json!({
            "entries": [{
                "time": "2026-12-02T14:03:02Z", "client": "Test Client", "tool": "press",
                "summary": "Pressed \"Save\" in TextEdit.", "decision": "run", "outcome": "done"
            }]
        }),
        "type" => json!({ "message": "Typed 5 characters.", "method": "paste" }),
        "open" => json!({
            "message": "Opened Safari.",
            "app": { "name": "Safari", "bundle_id": "com.apple.Safari" },
            "screen_changed": true
        }),
        "point" | "say" => json!({ "message": "Pointed at \"Save\".", "spoken": true }),
        "tabs" => json!({
            "app": { "name": "Safari", "bundle_id": "com.apple.Safari", "pid": 412 },
            "message": "Showing the tab \"Practice set\" in Safari.",
            "text": "Safari window \"Practice set\"\npage \"Practice set\"\n# Problem 1\nSolve for x: 3x + 5 = 20\n[e2-7] text area \"Answer\" (empty)"
        }),
        _ => json!({ "message": format!("Did {tool}."), "screen_changed": false, "changes": "What changed on screen:\n+ status: Correct!" }),
    }
}
