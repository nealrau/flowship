//! The socket server over a real Unix socket with a test app side: hello,
//! client approval, timeouts, cancel, stop, closing, argument checks, and the
//! approval of an action. The end-to-end test at the bottom (ignored) drives
//! the real `flowship-mcp` binary like an MCP client against real apps.

use super::server::{AppSide, Ask, Server};
use super::*;
use crate::uia::{Hooks, Native, Uia};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Mutex, OnceLock, Weak};
use std::time::Duration;

#[derive(Default)]
struct Seen {
    asks: Vec<Ask>,
    settled: Vec<Option<bool>>,
    clients: Vec<(String, bool)>,
    opened: Vec<String>,
    logged: Vec<(Option<String>, String, String, Outcome)>,
}

struct TestSide {
    enabled: std::sync::atomic::AtomicBool,
    mode: Mutex<PermissionMode>,
    uia: Arc<Uia<Native>>,
    seen: Mutex<Seen>,
    /// Answers every question the moment it is asked, like a user clicking.
    auto: Mutex<Option<bool>>,
    server: OnceLock<Weak<Server>>,
}

impl TestSide {
    fn new(mode: PermissionMode) -> Arc<TestSide> {
        Arc::new(TestSide {
            enabled: true.into(),
            mode: Mutex::new(mode),
            uia: Arc::new(Uia::new(Native::default(), Hooks::quiet(Mode::Ninja))),
            seen: Mutex::default(),
            auto: Mutex::default(),
            server: OnceLock::new(),
        })
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.seen.lock().unwrap()
    }
}

impl AppSide for TestSide {
    fn enabled(&self) -> bool {
        self.enabled.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn permission(&self) -> (PermissionMode, CustomRules) {
        (*self.mode.lock().unwrap(), CustomRules::default())
    }
    fn execution(&self) -> Mode {
        Mode::Ninja
    }
    fn voice_on(&self) -> bool {
        false
    }
    fn version(&self) -> String {
        "0.0.0-test".into()
    }
    fn uia(&self) -> Arc<Uia<Native>> {
        self.uia.clone()
    }
    fn look(&self, _app: Option<String>, _element: Option<String>, _ocr: bool) -> BoxFuture<'static, Result<Value, UiaError>> {
        Box::pin(async { Err(UiaError::NoScreenRecording) })
    }
    fn screen_recording(&self) -> BoxFuture<'static, bool> {
        Box::pin(async { false })
    }
    fn load_clients(&self) -> Option<String> {
        None
    }
    fn save_clients(&self, _json: &str) {}
    fn client_changed(&self, client: &McpClient, asking: bool) {
        self.seen().clients.push((client.id.clone(), asking));
        if asking && let Some(answer) = *self.auto.lock().unwrap() {
            let (server, id) = (self.server.get().and_then(Weak::upgrade), client.id.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                if let Some(server) = server {
                    let _ = server.set_client(&id, answer);
                }
            });
        }
    }
    fn ask(&self, ask: &Ask) {
        self.seen().asks.push(ask.clone());
        if let Some(answer) = *self.auto.lock().unwrap() {
            let (server, id) = (self.server.get().and_then(Weak::upgrade), ask.plan_id.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                if let Some(server) = server {
                    let _ = server.answer(&id, answer);
                }
            });
        }
    }
    fn settled(&self, _ask: &Ask, answer: Option<bool>) {
        self.seen().settled.push(answer);
    }
    fn log(&self, client: Option<&str>, tool: &str, description: &str, outcome: Outcome) {
        self.seen().logged.push((client.map(str::to_string), tool.into(), description.into(), outcome));
    }
    fn log_entries(&self) -> Vec<ActionLogEntry> {
        Vec::new()
    }
    fn say(&self, _client: &str, _text: &str) -> bool {
        false
    }
    fn open(&self, kind: &str, target: &str, _background: bool) -> Result<String, String> {
        self.seen().opened.push(format!("{kind} {target}"));
        Ok(format!("Opened {target}."))
    }
    fn front_app(&self) -> Option<AppRef> {
        None
    }
}

fn socket(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::env::temp_dir().join(format!("fs-mcp-{}-{tag}-{n}.sock", std::process::id()))
}

fn start(mode: PermissionMode, wait: Duration, tag: &str) -> (Arc<TestSide>, Arc<Server>, PathBuf) {
    let side = TestSide::new(mode);
    let server = Server::new(side.clone(), wait);
    let _ = side.server.set(Arc::downgrade(&server));
    let path = socket(tag);
    tauri::async_runtime::block_on(async { server.listen(&path) }).unwrap();
    (side, server, path)
}

/// A bridge stand-in: writes requests, reads replies and events.
struct Peer {
    write: UnixStream,
    read: BufReader<UnixStream>,
}

impl Peer {
    fn connect(path: &std::path::Path) -> Peer {
        let mut tries = 0;
        let stream = loop {
            match UnixStream::connect(path) {
                Ok(s) => break s,
                Err(_) if tries < 50 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("connect: {e}"),
            }
        };
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        Peer { write: stream.try_clone().unwrap(), read: BufReader::new(stream) }
    }

    fn send(&mut self, v: Value) {
        writeln!(self.write, "{v}").unwrap();
    }

    fn next(&mut self) -> Value {
        let mut line = String::new();
        self.read.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line:?}"))
    }

    /// Reads until the reply to `id`, collecting events on the way.
    fn reply(&mut self, id: u64) -> (Value, Vec<Value>) {
        let mut events = Vec::new();
        loop {
            let v = self.next();
            if v.get("event").is_some() {
                events.push(v);
            } else if v["id"] == id {
                return (v, events);
            }
        }
    }

    fn hello(&mut self, client: &str) -> Value {
        self.send(json!({ "id": 1, "method": "hello", "params": {
            "protocolVersion": 1, "bridge": { "name": "flowship-mcp", "version": "t" },
            "client": { "name": client, "version": "1.0", "displayName": format!("{client} app") },
            "mcpProtocolVersion": "2025-11-25", "pid": 1 } }));
        self.reply(1).0
    }

    fn call(&mut self, id: u64, client: &str, tool: &str, arguments: Value) {
        self.send(json!({ "id": id, "method": "call", "params": {
            "tool": tool, "arguments": arguments,
            "client": { "name": client, "version": "1.0", "displayName": format!("{client} app") },
            "mcpProtocolVersion": "2025-11-25" } }));
    }
}

#[test]
fn hello_answers_by_version_setting_and_client() {
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "hello");
    let mut peer = Peer::connect(&path);
    let ok = peer.hello("new-agent");
    assert_eq!(ok["result"]["clientApproval"], "ask");
    assert_eq!(ok["result"]["protocolVersion"], 1);
    assert_eq!(ok["result"]["app"]["version"], "0.0.0-test");

    let mut old = Peer::connect(&path);
    old.send(json!({ "id": 1, "method": "hello", "params": { "protocolVersion": 2, "bridge": {"name": "b", "version": "1"}, "client": {"name": "x"}, "mcpProtocolVersion": "x", "pid": 1 } }));
    let refused = old.reply(1).0;
    assert_eq!(refused["error"]["code"], "unsupported_protocol");
    assert_eq!(refused["error"]["data"]["supported"], json!([1]));

    let mut early = Peer::connect(&path);
    early.call(5, "x", "status", json!({}));
    assert_eq!(early.reply(5).0["error"]["code"], "invalid_request");

    side.enabled.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut off = Peer::connect(&path);
    assert_eq!(off.hello("new-agent")["error"]["code"], "disabled");
    side.enabled.store(true, std::sync::atomic::Ordering::SeqCst);
    server.close("disabled", "test over");
    assert!(!path.exists(), "the socket file goes when the setting is off");
}

#[test]
fn status_never_waits_and_the_first_real_call_asks_for_the_client() {
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "approve");
    let mut peer = Peer::connect(&path);
    peer.hello("claude-code");
    peer.call(2, "claude-code", "status", json!({}));
    let (status, events) = peer.reply(2);
    assert!(events.is_empty());
    assert_eq!(status["result"]["client"]["approval"], "ask");
    assert_eq!(status["result"]["enabled"], true);
    assert_eq!(status["result"]["permission_mode"], "auto");
    assert_eq!(status["result"]["execution_mode"], "ninja");
    assert!(status["result"]["permissions"]["accessibility"].is_boolean());

    // The user allows it while the call waits.
    *side.auto.lock().unwrap() = Some(true);
    peer.call(3, "claude-code", "log", json!({}));
    let (logged, events) = peer.reply(3);
    assert_eq!(logged["result"]["entries"], json!([]));
    assert_eq!(events[0]["event"], "waiting");
    assert_eq!(events[0]["data"]["id"], 3);
    assert!(events[0]["data"]["reason"].as_str().unwrap().contains("claude-code app wants to use Flow"));
    assert_eq!(events.last().unwrap()["event"], "progress");
    assert_eq!(server.client_status("claude-code"), Some(super::clients::Status::Allowed));
    assert_eq!(side.seen().clients.first().cloned(), Some(("claude-code".to_string(), true)));

    // Allowed now: a new connection says so at hello, and calls do not wait.
    let mut again = Peer::connect(&path);
    assert_eq!(again.hello("claude-code")["result"]["clientApproval"], "approved");
    again.call(4, "claude-code", "log", json!({}));
    assert!(again.reply(4).1.is_empty());

    // Turned away: hello refuses, and so does every call.
    server.set_client("claude-code", false).unwrap();
    let mut refused = Peer::connect(&path);
    assert_eq!(refused.hello("claude-code")["error"]["code"], "client_denied");
    again.call(5, "claude-code", "log", json!({}));
    assert_eq!(again.reply(5).0["error"]["code"], "client_denied");
    server.close("disabled", "test over");
}

#[test]
fn unanswered_requests_time_out_and_cancel_and_stop_end_them() {
    let (_side, server, path) = start(PermissionMode::Auto, Duration::from_millis(300), "waits");
    let mut peer = Peer::connect(&path);
    peer.hello("codex");
    peer.call(2, "codex", "log", json!({}));
    assert_eq!(peer.reply(2).0["error"]["code"], "approval_timeout");

    peer.call(3, "codex", "log", json!({}));
    assert_eq!(peer.next()["event"], "waiting");
    peer.send(json!({ "method": "cancel", "params": { "id": 3, "reason": "The MCP client cancelled the request." } }));
    let cancelled = peer.reply(3).0;
    assert_eq!(cancelled["error"]["code"], "cancelled");
    assert_eq!(cancelled["error"]["message"], "The MCP client cancelled the request.");

    let (_side, server2, path2) = start(PermissionMode::Auto, Duration::from_secs(5), "stop");
    let mut peer2 = Peer::connect(&path2);
    peer2.hello("codex");
    peer2.call(2, "codex", "log", json!({}));
    assert_eq!(peer2.next()["event"], "waiting");
    server2.stop(Some("codex"));
    assert_eq!(peer2.reply(2).0["error"]["code"], "stopped");

    // Turning the setting off tells the bridge and ends what is waiting.
    peer2.call(3, "codex", "log", json!({}));
    assert_eq!(peer2.next()["event"], "waiting");
    server2.close("disabled", "\"Let other agents use Flow\" was turned off in FlowShip.");
    // The reply and the closing event can arrive in either order.
    let mut saw_closing = false;
    let mut code = Value::Null;
    for _ in 0..4 {
        let v = peer2.next();
        if v["event"] == "closing" {
            saw_closing = true;
        } else if v["id"] == 3 {
            code = v["error"]["code"].clone();
        }
        if saw_closing && !code.is_null() {
            break;
        }
    }
    assert!(saw_closing);
    assert_eq!(code, "disabled");
    server.close("disabled", "test over");
}

#[test]
fn arguments_are_checked_again_and_actions_wait_for_an_answer() {
    let (side, server, path) = start(PermissionMode::Manual, Duration::from_secs(5), "actions");
    let mut peer = Peer::connect(&path);
    peer.hello("agent");
    server.side().log(None, "t", "t", Outcome::Done);
    // Allow the client first.
    *side.auto.lock().unwrap() = Some(true);
    peer.call(2, "agent", "open", json!({ "app": "Notes", "url": "https://example.com" }));
    let (bad, _) = peer.reply(2);
    assert_eq!(bad["error"]["code"], "invalid_params");
    peer.call(3, "agent", "find", json!({}));
    assert_eq!(peer.reply(3).0["error"]["code"], "invalid_params");
    peer.call(4, "agent", "key", json!({ "keys": "cmd+s", "repeat": 99 }));
    assert_eq!(peer.reply(4).0["error"]["code"], "invalid_params");
    peer.call(5, "agent", "menu", json!({ "path": ["File", " "] }));
    assert_eq!(peer.reply(5).0["error"]["code"], "invalid_params");

    // Manual mode pauses an open; the user says no, then yes.
    *side.auto.lock().unwrap() = Some(false);
    peer.call(6, "agent", "open", json!({ "app": "Notes" }));
    let (declined, events) = peer.reply(6);
    assert_eq!(declined["error"]["code"], "denied");
    assert_eq!(declined["verdict"]["decision"], "pause");
    assert_eq!(declined["verdict"]["answer"], "denied");
    assert_eq!(declined["verdict"]["reason"], "Manual mode asks before every step.");
    assert!(events.iter().any(|e| e["event"] == "waiting" && e["data"]["reason"] == "Manual mode asks before every step."));
    assert!(side.seen().opened.is_empty());

    *side.auto.lock().unwrap() = Some(true);
    peer.call(7, "agent", "open", json!({ "app": "Notes" }));
    let (opened, _) = peer.reply(7);
    assert_eq!(opened["result"]["message"], "Opened Notes.");
    assert_eq!(opened["verdict"]["answer"], "approved");
    assert_eq!(side.seen().opened, vec!["app Notes"]);
    let asks = side.seen().asks.clone();
    assert_eq!(asks.len(), 2);
    assert!(asks.iter().all(|a| is_approval(&a.plan_id) && a.title == "Open Notes" && a.tool == "open.app" && a.client == "agent app"));
    assert_eq!(side.seen().settled, vec![Some(false), Some(true)]);
    assert!(server.answer(&asks[0].plan_id, true).is_err(), "an answered question is gone");
    server.close("disabled", "test over");
}

#[test]
fn approval_plans_have_the_agent_plan_shape() {
    let ask = Ask { plan_id: "mcp-7".into(), client: "Claude Code".into(), title: "Press \"Send\" in Mail".into(), tool: "ui.press".into(), reason: "It sends.".into() };
    let plan = approval_plan(&ask, "waiting-approval", None);
    assert_eq!(plan["id"], "mcp-7");
    assert_eq!(plan["steps"][0]["status"], "waiting-approval");
    assert_eq!(plan["steps"][0]["needsApproval"], true);
    assert_eq!(plan["reply"], "Claude Code wants me to press \"Send\" in Mail. It sends.");
    assert!(plan["steps"][0].get("result").is_none());
    assert_eq!(approval_plan(&ask, "done", Some("You said yes."))["steps"][0]["result"], "You said yes.");
    assert!(is_approval("mcp-7") && !is_approval("p-7"));
}

/* ------------------------------------------------------------ end to end */

/// The whole path for real: the built `flowship-mcp` binary, driven over
/// stdio like an MCP client (initialize, tools/list, status, screen on Finder,
/// point, then a new TextEdit document with a press in it), against this
/// server with the setting on and the client and actions approved by the
/// test. TextEdit comes forward for a few seconds; the document is discarded
/// and TextEdit quit if the test opened it.
/// `cargo test -p flowship mcp::tests::end_to_end_with_the_real_bridge -- --ignored --nocapture`
#[cfg(target_os = "macos")]
#[test]
#[ignore]
fn end_to_end_with_the_real_bridge() {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let bridge = server_path().expect("build.rs puts flowship-mcp in binaries/");
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(20), "e2e");
    *side.auto.lock().unwrap() = Some(true);
    assert!(side.uia.platform_trusted(), "this process needs Accessibility");

    let mut child = Command::new(&bridge).env("FLOWSHIP_SOCKET", &path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    struct Client {
        stdin: std::process::ChildStdin,
        stdout: BufReader<std::process::ChildStdout>,
        next_id: u64,
    }
    impl Client {
        fn rpc(&mut self, method: &str, params: Value) -> Value {
            self.next_id += 1;
            writeln!(self.stdin, "{}", json!({ "jsonrpc": "2.0", "id": self.next_id, "method": method, "params": params })).unwrap();
            loop {
                let mut line = String::new();
                self.stdout.read_line(&mut line).unwrap();
                let v: Value = serde_json::from_str(&line).unwrap_or_else(|_| panic!("bridge wrote {line:?}"));
                // Notifications (progress while waiting) pass by.
                if v["id"] == self.next_id {
                    return v;
                }
            }
        }
        fn notify(&mut self, method: &str) {
            writeln!(self.stdin, "{}", json!({ "jsonrpc": "2.0", "method": method })).unwrap();
        }
        fn call(&mut self, name: &str, args: Value) -> Value {
            let started = std::time::Instant::now();
            let result = self.rpc("tools/call", json!({ "name": name, "arguments": args }))["result"].clone();
            let text = result["content"].as_array().and_then(|b| b.iter().find(|b| b["type"] == "text")).and_then(|b| b["text"].as_str()).unwrap_or("").to_string();
            println!("{name} ({} ms){}: {}", started.elapsed().as_millis(), if result["isError"] == true { " ERROR" } else { "" }, text.lines().next().unwrap_or(""));
            result
        }
    }
    let mut mcp = Client { stdin: child.stdin.take().unwrap(), stdout: BufReader::new(child.stdout.take().unwrap()), next_id: 0 };

    let init = mcp.rpc("initialize", json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "flow-e2e", "title": "Flow end-to-end test", "version": "1.0" } }));
    println!("initialize: {} {}", init["result"]["serverInfo"]["name"], init["result"]["protocolVersion"]);
    mcp.notify("notifications/initialized");
    let tools = mcp.rpc("tools/list", json!({}));
    let names: Vec<String> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    println!("tools/list: {}", names.join(", "));
    assert!(["status", "screen", "find", "press", "point", "menu", "key"].iter().all(|n| names.iter().any(|x| x == n)));

    let status = mcp.call("status", json!({}));
    assert_eq!(status["structuredContent"]["enabled"], true);
    assert_eq!(status["structuredContent"]["client"]["approval"], "ask");

    let finder = mcp.call("screen", json!({ "app": "Finder" }));
    assert_ne!(finder["isError"], true, "{finder}");
    let elements = finder["structuredContent"]["elements"].as_array().cloned().unwrap_or_default();
    assert!(!elements.is_empty(), "Finder has elements");
    assert_eq!(server.client_status("flow-e2e"), Some(super::clients::Status::Allowed), "the test allowed the client");
    let target = elements.iter().find(|e| e["frame"][2].as_f64().unwrap_or(0.0) > 1.0 && e["role"] != "scroll area").unwrap_or(&elements[0]);
    let pointed = mcp.call("point", json!({ "element": target["id"], "caption": "This is what Finder shows." }));
    assert_ne!(pointed["isError"], true, "{pointed}");

    // TextEdit: a new document and a press in it.
    let was_running = { use crate::uia::Platform; side.uia.platform().find_app("com.apple.TextEdit").is_ok() };
    Command::new("open").args(["-b", "com.apple.TextEdit"]).status().unwrap();
    let mut new_doc = Value::Null;
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(200));
        new_doc = mcp.call("menu", json!({ "path": ["File", "New"], "app": "TextEdit" }));
        if new_doc["isError"] != true {
            break;
        }
    }
    assert_ne!(new_doc["isError"], true, "{new_doc}");
    std::thread::sleep(Duration::from_millis(400));
    let doc = mcp.call("screen", json!({ "app": "TextEdit" }));
    let els = doc["structuredContent"]["elements"].as_array().cloned().unwrap_or_default();
    for e in &els {
        println!("  {} {} {:?} {:?}", e["id"], e["role"], e["label"].as_str().unwrap_or(""), e["actions"]);
    }
    let pressable = |e: &&Value| e["actions"].as_array().is_some_and(|a| a.iter().any(|x| x == "press")) && e["enabled"] == true;
    let preferred = ["Bold", "Italic", "Underline", "Align Left", "Align Center"];
    let choice = preferred
        .iter()
        .find_map(|p| els.iter().filter(pressable).find(|e| e["label"].as_str() == Some(p)))
        .or_else(|| els.iter().filter(pressable).find(|e| matches!(e["role"].as_str(), Some("checkbox" | "radio button"))))
        .cloned()
        .expect("a harmless control to press in the document");
    // Type a sentence first, so the document has something to discard.
    let area = els.iter().find(|e| e["role"] == "text area").cloned().expect("a text area");
    let typed = mcp.call("type", json!({ "text": "Typed through Flow MCP.", "element": area["id"] }));
    assert_ne!(typed["isError"], true, "{typed}");
    println!("pressing {} {}", choice["role"], choice["label"]);
    let pressed = mcp.call("press", json!({ "element": choice["id"] }));
    assert_ne!(pressed["isError"], true, "{pressed}");
    assert_eq!(pressed["structuredContent"]["verdict"]["decision"], "run");

    // Discard the document through Flow too: Cmd+W, then Delete on the sheet (that one waits for an OK).
    mcp.call("key", json!({ "keys": "cmd+w", "app": "TextEdit" }));
    let mut discarded = false;
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(250));
        let found = mcp.call("find", json!({ "text": "Delete", "role": "button", "app": "TextEdit" }));
        if let Some(button) = found["structuredContent"]["matches"].as_array().and_then(|m| m.first()).cloned() {
            let delete = mcp.call("press", json!({ "element": button["id"] }));
            println!("  verdict for Delete: {}", delete["structuredContent"]["verdict"]);
            discarded = delete["isError"] != true;
            break;
        }
    }
    assert!(discarded, "the document was discarded");
    if !was_running {
        std::thread::sleep(Duration::from_millis(300));
        mcp.call("menu", json!({ "path": ["TextEdit", "Quit TextEdit"], "app": "TextEdit" }));
    }
    let log = mcp.call("log", json!({ "limit": 5 }));
    println!("log tool answered: {}", log["structuredContent"]["entries"].as_array().map_or(0, Vec::len));
    println!("approvals asked: {:?}", side.seen().asks.iter().map(|a| a.title.clone()).collect::<Vec<_>>());
    println!("actions logged: {}", side.seen().logged.len());

    drop(mcp);
    let status = child.wait().unwrap();
    let mut stderr = String::new();
    child.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
    println!("bridge exited with {status}; its log: {} lines", stderr.lines().count());
    server.close("disabled", "test over");
}
