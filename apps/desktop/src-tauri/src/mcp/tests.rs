//! The socket server over a real Unix socket with a test app side: hello,
//! client approval, timeouts, cancel, stop, closing, argument checks, and the
//! approval of an action. The end-to-end test at the bottom (ignored) drives
//! the real `flowship-mcp` binary like an MCP client against real apps.

use super::server::{AppSide, Ask, Server};
use super::*;
use crate::uia::{Hooks, Native, Uia};
#[cfg(windows)]
use flowship_mcp::winpipe::PipeStream as UnixStream;
use std::io::{BufRead, BufReader, Write};
#[cfg(unix)]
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
    /// The interview's answers, as (question id, what was saved).
    interview: Vec<(String, String)>,
}

struct TestSide {
    enabled: std::sync::atomic::AtomicBool,
    mode: Mutex<PermissionMode>,
    uia: Arc<Uia<Native>>,
    seen: Mutex<Seen>,
    /// Answers every question the moment it is asked, like a user clicking.
    auto: Mutex<Option<bool>>,
    server: OnceLock<Weak<Server>>,
    /// When set, the interview is the real engine (`crate::interview`) instead of the three test questions.
    real: OnceLock<RealInterview>,
}

/// The real interview engine on an in-memory database and a settings file
/// in a temporary folder, with a stand-in for the approval queue: it records
/// each request and answers what the test says.
struct RealInterview {
    db: crate::db::Db,
    settings: crate::settings::SettingsStore,
    dir: PathBuf,
    queue: Mutex<flowship_core::approvals::Outcome>,
    /// The real approval queue, when a test hands one over: the person answers in it.
    real_queue: Mutex<Option<Arc<crate::approvals::Approvals>>>,
    requests: Mutex<Vec<flowship_core::approvals::Request>>,
    /// The callers the server handed over, in order.
    callers: Mutex<Vec<crate::interview::Caller>>,
}

impl RealInterview {
    fn new() -> RealInterview {
        let dir = std::env::temp_dir().join(format!("flowship-mcp-interview-{}", crate::db::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        RealInterview {
            db: crate::db::Db::open_in_memory().unwrap(),
            settings: crate::settings::SettingsStore::load(dir.join("settings.json")),
            dir,
            queue: Mutex::new(flowship_core::approvals::Outcome::Denied),
            real_queue: Mutex::default(),
            requests: Mutex::default(),
            callers: Mutex::default(),
        }
    }

    /// The session for a caller, as the app builds it (`interview::with_session`).
    fn with<T>(&self, caller: &crate::interview::Caller, f: impl FnOnce(&crate::interview::Session) -> T) -> T {
        self.callers.lock().unwrap().push(caller.clone());
        let granted = |_: &str| crate::platform::PermissionState::Granted;
        f(&crate::interview::Session { db: &self.db, settings: &self.settings, permission: &granted, wake_allowed: true, account_name: "Sam Rivera".into(), caller: caller.clone() })
    }

    /// One answer through the app's own path (`interview::answer_via`), with the stand-in queue.
    fn answer(&self, caller: &crate::interview::Caller, id: &str, answer: &str) -> Result<Value, String> {
        fn no_pane(_: &str) -> crate::platform::PermissionState {
            crate::platform::PermissionState::Granted
        }
        let run = |f: &mut dyn FnMut(&crate::interview::Session)| {
            self.with(caller, |s| f(s));
            true
        };
        let real_queue = self.real_queue.lock().unwrap().clone();
        let queue = |request: flowship_core::approvals::Request| {
            self.requests.lock().unwrap().push(request.clone());
            let answer = *self.queue.lock().unwrap();
            async move {
                match real_queue {
                    // As the app does (`interview::answer`): only the person's own Allow on this question is a yes.
                    Some(queue) => crate::approvals::person_answer(&queue, request, Duration::from_secs(3)).await,
                    None => answer,
                }
            }
        };
        tauri::async_runtime::block_on(crate::interview::answer_via(run, caller, id, answer, no_pane, queue)).map(|(reply, _)| reply)
    }
}

impl Drop for RealInterview {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl TestSide {
    fn new(mode: PermissionMode) -> Arc<TestSide> {
        Arc::new(TestSide {
            enabled: true.into(),
            mode: Mutex::new(mode),
            uia: Arc::new(Uia::new(Native::default(), Hooks::quiet(Mode::Ghost))),
            seen: Mutex::default(),
            auto: Mutex::default(),
            server: OnceLock::new(),
            real: OnceLock::new(),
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
        Mode::Ghost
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
    fn interview_status(&self, client: &ClientInfo) -> Value {
        if let Some(real) = self.real.get() {
            return real.with(&interview_caller(client), |s| s.status());
        }
        let seen = self.seen();
        let done: Vec<&str> = seen.interview.iter().map(|(id, _)| id.as_str()).collect();
        let remaining: Vec<&str> = INTERVIEW.iter().map(|q| q.0).filter(|id| !done.contains(id)).collect();
        json!({ "complete": remaining.is_empty(), "answered": done, "remaining": remaining, "permissions": [{ "kind": "accessibility", "state": "denied", "required": true }] })
    }
    fn interview_next(&self, client: &ClientInfo) -> Option<Value> {
        if let Some(real) = self.real.get() {
            return real.with(&interview_caller(client), |s| s.next());
        }
        self.next_test_question()
    }
    fn interview_answer(&self, client: &ClientInfo, id: &str, answer: &str) -> Result<Value, String> {
        if let Some(real) = self.real.get() {
            return real.answer(&interview_caller(client), id, answer);
        }
        self.interview_step(id, answer.to_string(), format!("Got it: {answer}."))
    }
    fn interview_skip(&self, client: &ClientInfo, id: &str) -> Result<Value, String> {
        if let Some(real) = self.real.get() {
            return real.with(&interview_caller(client), |s| s.skip(id));
        }
        self.interview_step(id, String::new(), "Skipped.".into())
    }
}

/// The test interview: (id, prompt, kind).
const INTERVIEW: [(&str, &str, &str); 3] = [("name", "What should Flow call you?", "text"), ("tone", "How should Flow write?", "choice"), ("accessibility", "Allow Accessibility?", "permission")];

fn question(q: &(&str, &str, &str)) -> Value {
    // The engine may send empty fields; the MCP side drops them.
    json!({ "id": q.0, "prompt": q.1, "hint": null, "kind": q.2, "choices": if q.2 == "choice" { json!(["Casual", "Formal"]) } else { json!([]) } })
}

impl TestSide {
    fn next_test_question(&self) -> Option<Value> {
        let seen = self.seen();
        INTERVIEW.iter().find(|q| !seen.interview.iter().any(|(id, _)| id == q.0)).map(question)
    }

    fn interview_step(&self, id: &str, saved: String, said: String) -> Result<Value, String> {
        if !INTERVIEW.iter().any(|q| q.0 == id) {
            return Err(format!("The interview has no question \"{id}\"."));
        }
        self.seen().interview.push((id.to_string(), saved));
        let next = self.next_test_question();
        Ok(json!({ "saidBack": said, "complete": next.is_none(), "next": next }))
    }
}

fn socket(tag: &str) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    // A socket's whole path must stay under about 100 characters, so the tag is cut short (the counter keeps names apart).
    let tag: String = tag.chars().take(8).collect();
    #[cfg(windows)]
    return PathBuf::from(format!(r"\\.\pipe\fs-mcp-{}-{tag}-{n}", std::process::id()));
    #[cfg(unix)]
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
            #[cfg(windows)]
            let opened = UnixStream::connect(path, Duration::from_secs(2), Duration::from_secs(10)).map_err(|_| "the pipe did not open");
            #[cfg(unix)]
            let opened = UnixStream::connect(path);
            match opened {
                Ok(s) => break s,
                Err(_) if tries < 50 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => panic!("connect: {e}"),
            }
        };
        #[cfg(windows)]
        {
            stream.set_read_timeout(Some(Duration::from_secs(10)));
            Peer { write: stream.clone(), read: BufReader::new(stream) }
        }
        #[cfg(unix)]
        {
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            Peer { write: stream.try_clone().unwrap(), read: BufReader::new(stream) }
        }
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
fn ghost_run_mcp_sessions_have_their_own_key_and_are_forgotten_on_disconnect() {
    use super::server::{session_key, session_prefix};
    // Each connection is one session of one client, and its calls act under
    // that key in Ghost mode: two clients, and two sessions of one client,
    // never share a field one of them typed into (uia: ghost_run_own_fields_are_kept_per_caller).
    assert_eq!(session_key(3, "claude-code"), "mcp:3:claude-code");
    assert_ne!(session_key(3, "claude-code"), session_key(4, "claude-code"), "another session of the same client");
    assert_ne!(session_key(3, "claude-code"), session_key(3, "codex"), "another client");
    assert!(session_key(3, "codex").starts_with(&session_prefix(3)) && !session_key(31, "codex").starts_with(&session_prefix(3)));

    // End to end with the stand-in client: a connection, a call, the key the
    // call acts under, and the forgetting when the connection closes. The
    // first connection of a server is session 1, the second session 2.
    let (side, _server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "session");
    *side.auto.lock().unwrap() = Some(true);
    let mut one = Peer::connect(&path);
    assert_eq!(one.hello("claude-code")["result"]["protocolVersion"], 1);
    let mut two = Peer::connect(&path);
    assert_eq!(two.hello("codex")["result"]["protocolVersion"], 1);
    // Each sends a key step for an app that does not exist: the call reaches
    // the see-and-act layer under its session's key and ends there, before
    // anything could be pressed.
    let nowhere = json!({ "keys": "return", "app": "No Such App 4242" });
    one.call(2, "claude-code", "key", nowhere.clone());
    assert!(one.reply(2).0.get("error").is_some());
    two.call(2, "codex", "key", nowhere.clone());
    assert!(two.reply(2).0.get("error").is_some());
    let seen = side.uia.runs_seen();
    assert!(seen.contains(&session_key(1, "claude-code")), "the first client's call acted under its own session: {seen:?}");
    assert!(seen.contains(&session_key(2, "codex")), "{seen:?}");
    assert!(seen.iter().all(|key| key.starts_with("mcp:")), "no MCP call acts under the empty key any more: {seen:?}");
    // A second session of the same client is another caller.
    let mut three = Peer::connect(&path);
    assert_eq!(three.hello("claude-code")["result"]["protocolVersion"], 1);
    three.call(2, "claude-code", "key", nowhere);
    assert!(three.reply(2).0.get("error").is_some());
    assert!(side.uia.runs_seen().contains(&session_key(3, "claude-code")));
    // What Ghost mode keeps for them (here: "Use it now" for an app).
    for (session, client) in [(1, "claude-code"), (2, "codex"), (3, "claude-code")] {
        side.uia.grant_for_test(&session_key(session, client), 4242);
    }
    assert!((1..=3).all(|session| side.uia.remembers_runs(&session_prefix(session))));
    // The first client disconnects: its session is forgotten, the others' are kept,
    // the same client's other session included.
    drop(one);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while side.uia.remembers_runs(&session_prefix(1)) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!side.uia.remembers_runs(&session_prefix(1)), "forgotten when the client disconnected");
    assert!(side.uia.remembers_runs(&session_prefix(2)) && side.uia.remembers_runs(&session_prefix(3)), "the sessions that are still connected keep their own");
    drop(two);
    drop(three);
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
    #[cfg(unix)]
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
    assert_eq!(status["result"]["execution_mode"], "ghost");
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
fn ghost_run_update_probe_another_agents_call_in_flight_counts_as_busy() {
    // The updater's probe (`agent::Work::mcp_works`): in Watch mode a call of another agent holds no
    // element and starts no run, so the server itself says when one is in flight.
    let (_side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "probe");
    assert!(!server.working(), "nothing is connected");
    let mut peer = Peer::connect(&path);
    peer.hello("codex");
    assert!(!server.working(), "a connected client that asks for nothing is not work");
    // A call that waits (here for the person's answer about the client): in flight.
    peer.call(2, "codex", "log", json!({}));
    assert_eq!(peer.next()["event"], "waiting");
    assert!(server.working(), "a call is in flight");
    server.stop(Some("codex"));
    assert_eq!(peer.reply(2).0["error"]["code"], "stopped");
    let free = std::time::Instant::now();
    while server.working() && free.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!server.working(), "the call ended");
    // An action that has the turn (what `perform` holds while it presses or types), with no call listed.
    let turn = server.acting.try_lock().expect("no action runs");
    assert!(server.working(), "an action is running");
    drop(turn);
    assert!(!server.working());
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
    let ask = Ask {
        plan_id: "mcp-7".into(),
        client: "Claude Code".into(),
        client_id: "claude-code".into(),
        title: "Press \"Send\" in Mail".into(),
        tool: "ui.press".into(),
        reason: "It sends.".into(),
        person_only: None,
    };
    let plan = approval_plan(&ask, "waiting-approval", None);
    assert_eq!(plan["id"], "mcp-7");
    assert_eq!(plan["steps"][0]["status"], "waiting-approval");
    assert_eq!(plan["steps"][0]["needsApproval"], true);
    assert_eq!(plan["reply"], "Claude Code wants me to press \"Send\" in Mail. It sends.");
    assert!(plan["steps"][0].get("result").is_none());
    assert_eq!(approval_plan(&ask, "done", Some("You said yes."))["steps"][0]["result"], "You said yes.");
    assert!(is_approval("mcp-7") && !is_approval("p-7"));
}

#[test]
fn ghost_run_mcp_a_field_with_the_persons_text_asks_the_person_and_tells_the_client_no_text() {
    // Decision L37 for another agent: the question about a field that holds
    // text Flow did not write. The person's card shows the text; the client,
    // the Agent screen and Flow's voice get the reason without it.
    use crate::uia::{FieldQuestion, Would};
    let question = FieldQuestion { app: "Slack".into(), window: "general".into(), field: "\"Message\"".into(), holds: Some("Half a secret message".into()), would: Would::Type };
    let ask = Ask {
        plan_id: "mcp-9".into(),
        client: "Claude Code".into(),
        client_id: "claude-code".into(),
        title: question.title(),
        tool: "ui.type".into(),
        reason: FieldQuestion::REASON.into(),
        person_only: Some(question.detail_for("Claude Code")),
    };
    // The card in the queue: who asks, the app and the field, the window, the text, Allow and Deny only.
    let request = queue_request(&ask);
    assert_eq!(request.title, "Let Flow type into \"Message\" in Slack?");
    assert_eq!(
        request.detail,
        "This field, in the window \"general\", already holds text that Flow did not write: \"Half a secret message\". Flow's text would be added to it. If you allow, Claude Code will read this text."
    );
    assert_eq!(request.choices, flowship_core::approvals::Request::choices(false));
    assert!(!request.offers_allow_all());
    assert_eq!(request.scope.name, "mcp:claude-code");
    // An ordinary action of the same client still offers Allow All.
    assert!(queue_request(&Ask { person_only: None, reason: "It changes the note.".into(), ..ask.clone() }).offers_allow_all());
    // Everything that is not the person's card: none of the field's text.
    let plan = approval_plan(&ask, "waiting-approval", None).to_string();
    assert!(plan.contains("only you can allow this") && !plan.contains("secret"), "{plan}");
    for said in [question.title(), FieldQuestion::REASON.to_string(), FieldQuestion::ALLOWED.to_string(), question.not_allowed(), question.not_allowed_logged()] {
        assert!(!said.contains("secret") && !said.contains("Half"), "{said}");
    }
    assert_eq!(
        question.not_allowed(),
        "\"Message\" in Slack already holds text that Flow did not write. The person was asked and did not allow Flow to use it, so Flow did nothing. Do not try it again; use another field or stop."
    );

    // The tool path: the question comes right after the action is described and before the permission mode
    // is asked at all (so Rogue and the client's Allow All do not skip it); a no ends the call as denied
    // with words that hold none of the text; a yes is recorded for this session before the action runs.
    let code: String = include_str!("tools.rs").lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    let at = |needle: &str| code.find(needle).unwrap_or_else(|| panic!("tools.rs no longer has: {needle}"));
    let described = at("let target = blocking(move || describer.in_run(caller, || describer.describe(&described))).await?");
    let asked = at("if let Some(question) = target.person.clone() {");
    let person = at("server.ask_person_only(&display, &question.title(), &tool, FieldQuestion::REASON, &question.detail_for(&display), cancel, events).await");
    let denied = at("if !allowed { side.log(Some(&display), &tool, &question.not_allowed_logged(), Outcome::Denied); return Err((error(code::DENIED, question.not_allowed()), None)); }");
    let recorded = at("recorder.in_run(caller, || recorder.person_allowed(&allowed_act))");
    let judged = at("let verdict = judge(&target, server);");
    assert!(described < asked && asked < person && person < denied && denied < recorded && recorded < judged);
    // The server sends the client the reason, never the card's words.
    let server_code: String = include_str!("server.rs").split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(server_code.contains("self.side.ask(&ask); events.waiting(reason);"));
    assert!(server_code.contains("self.ask_with(client, title, tool, reason, Some(detail.to_string()), cancel, events).await"));
}

#[test]
fn ghost_run_mcp_the_question_about_a_menu_command_names_its_window() {
    // Decision L36: the card for a menu command that acts on a window says which window.
    use crate::uia::{Act, UiTarget};
    let act = Act::Menu { app: Some("Mail".into()), path: vec!["Message".into(), "Send".into()] };
    let target = UiTarget { kind: "menu", app: "Mail".into(), window: "Reply to Ada".into(), ..UiTarget::default() };
    assert_eq!(super::tools::title_of(&act, &target), "Choose Message > Send in Mail in the window \"Reply to Ada\"");
    // An app-wide or editing command names no window.
    let target = UiTarget { kind: "menu", app: "Mail".into(), ..UiTarget::default() };
    assert_eq!(super::tools::title_of(&act, &target), "Choose Message > Send in Mail");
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
    let was_running = {
        use crate::uia::Platform;
        side.uia.platform().find_app("com.apple.TextEdit").is_ok()
    };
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

#[test]
fn mcp_interview_hello_says_whether_the_setup_is_finished() {
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "interview-hello");
    let mut peer = Peer::connect(&path);
    assert_eq!(peer.hello("claude")["result"]["interviewComplete"], false);
    for (id, _, _) in INTERVIEW {
        side.seen().interview.push((id.to_string(), String::new()));
    }
    let mut again = Peer::connect(&path);
    assert_eq!(again.hello("claude")["result"]["interviewComplete"], true);
    server.close("disabled", "test over");
}

#[test]
fn mcp_interview_status_needs_no_approval_but_every_setup_tool_does() {
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "interview-flow");
    let mut peer = Peer::connect(&path);
    peer.hello("claude");

    // Only whether it is finished: no prompts, no permission states, and no approval.
    peer.call(2, "claude", "setup_status", json!({}));
    let (status, events) = peer.reply(2);
    assert!(events.is_empty(), "{events:?}");
    assert_eq!(status["result"], json!({ "complete": false }));
    assert_eq!(server.client_status("claude"), None, "reading the flag asked nothing of the user");

    // A client the user has not allowed gets no question, no prompt, and no permission state.
    *side.auto.lock().unwrap() = Some(false);
    peer.call(3, "claude", "setup_next", json!({}));
    let (refused, events) = peer.reply(3);
    assert_eq!(events[0]["event"], "waiting", "the first use asks the user");
    // Turned away: the call ends (a turned-away client is also stopped), and no question or state comes back.
    assert!(matches!(refused["error"]["code"].as_str(), Some("client_denied" | "stopped")), "{refused}");
    assert!(refused["result"].is_null(), "{refused}");

    // Once the user allows it, the question comes.
    server.set_client("claude", true).unwrap();
    *side.auto.lock().unwrap() = Some(true);
    peer.call(4, "claude", "setup_next", json!({}));
    let (next, events) = peer.reply(4);
    assert!(events.is_empty(), "already allowed: {events:?}");
    let result = &next["result"];
    assert_eq!(result["complete"], false);
    assert_eq!(result["question"]["id"], "name");
    assert_eq!(result["question"]["prompt"], "What should Flow call you?");
    assert!(result["question"].get("hint").is_none(), "empty fields are dropped: {result}");
    assert_eq!(result["remaining"], json!(["name", "tone", "accessibility"]));
    assert_eq!(result["answered"], json!([]));
    assert_eq!(result["permissions"][0]["kind"], "accessibility");

    // An answer goes to the engine.
    peer.call(5, "claude", "setup_answer", json!({ "id": "name", "answer": "Sam" }));
    let (answered, _) = peer.reply(5);
    assert_eq!(answered["result"]["said_back"], "Got it: Sam.");
    assert_eq!(answered["result"]["complete"], false);
    assert_eq!(answered["result"]["next"]["id"], "tone");
    assert_eq!(answered["result"]["next"]["choices"], json!(["Casual", "Formal"]));
    assert_eq!(side.seen().interview, vec![("name".to_string(), "Sam".to_string())]);

    // Skipping, then the last question completes it.
    peer.call(6, "claude", "setup_skip", json!({ "id": "tone" }));
    let (skipped, _) = peer.reply(6);
    assert_eq!(skipped["result"]["said_back"], "Skipped.");
    assert_eq!(skipped["result"]["next"]["kind"], "permission");
    peer.call(7, "claude", "setup_answer", json!({ "id": "accessibility", "answer": "ok" }));
    let (last, _) = peer.reply(7);
    assert_eq!(last["result"]["complete"], true);
    assert!(last["result"]["next"].is_null());

    peer.call(8, "claude", "setup_next", json!({}));
    let (done, _) = peer.reply(8);
    assert_eq!(done["result"]["complete"], true);
    assert!(done["result"]["question"].is_null());
    peer.call(9, "claude", "setup_status", json!({}));
    assert_eq!(peer.reply(9).0["result"], json!({ "complete": true }));

    // The log says an answer was handled, never what it was.
    let logged = side.seen().logged.clone();
    let setup: Vec<_> = logged.iter().filter(|l| l.1.starts_with("setup.")).collect();
    assert_eq!(setup.len(), 3, "{logged:?}");
    assert!(logged.iter().all(|l| !l.2.contains("Sam")), "{logged:?}");
    server.close("disabled", "test over");
}

/// An MCP client answers the wake word question with yes, through the real
/// server and the real interview engine. The server hands the engine the
/// client as the caller, never the setup window, so the change becomes one
/// request in the approval queue: the answer alone does not turn the
/// always-on listener on, a denial (or no answer) leaves it off, and the
/// person's yes turns it on. The setup window's own interview needs no queue.
#[test]
fn mcp_interview_a_clients_answer_cannot_turn_the_listener_on_without_the_person() {
    use crate::interview::Caller;
    use flowship_core::approvals::{Choice, Outcome, Source};
    use flowship_core::interview::WAKE_YES;
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "interview-real");
    assert!(side.real.set(RealInterview::new()).is_ok());
    let real = side.real.get().unwrap();
    // The person allowed this client to use Flow (its first-use question).
    *side.auto.lock().unwrap() = Some(true);
    let mut peer = Peer::connect(&path);
    assert_eq!(peer.hello("claude")["result"]["interviewComplete"], false);
    assert!(!real.settings.get().triggers.listen, "off to begin with");

    // The approval queue as it is today answers no; a person who never answers counts as no.
    for (n, no) in [(2, Outcome::Denied), (3, Outcome::TimedOut)] {
        *real.queue.lock().unwrap() = no;
        peer.call(n, "claude", "setup_answer", json!({ "id": "wake", "answer": WAKE_YES }));
        let (reply, _) = peer.reply(n);
        assert!(reply["error"].is_null(), "{reply}");
        assert!(reply["result"]["said_back"].as_str().unwrap().contains("did not approve"), "{reply}");
        assert!(!real.settings.get().triggers.listen, "{no:?}: the client's answer did not turn the listener on");
        let requests = real.requests.lock().unwrap().clone();
        let last = requests.last().expect("the change went to the approval queue");
        assert_eq!(last.source, Source::Mcp("claude app".into()), "asked in the client's name");
        assert_eq!(last.title, "claude app wants to change your setup");
        assert_eq!(last.detail, "Turn on listening for \u{201c}Hey Flow\u{201d} without a key.");
        assert_eq!(last.choices, vec![Choice::Allow, Choice::Deny]);
        // Open the question again for the next round (the person's own reset).
        real.with(&Caller::Setup, |s| s.reset()).unwrap();
    }
    assert_eq!(real.requests.lock().unwrap().len(), 2, "one request for each answer");

    // The person says yes in the queue: now, and only now, the listener is on.
    *real.queue.lock().unwrap() = Outcome::Allowed;
    peer.call(4, "claude", "setup_answer", json!({ "id": "wake", "answer": WAKE_YES }));
    let (reply, _) = peer.reply(4);
    assert!(!reply["result"]["said_back"].as_str().unwrap_or("").contains("did not approve"), "{reply}");
    assert!(real.settings.get().triggers.listen, "allowed by the person");

    // Every call the server made named the client. The setup caller appears only where this test used it itself.
    let callers = real.callers.lock().unwrap().clone();
    let from_server: Vec<&Caller> = callers.iter().filter(|c| **c != Caller::Setup).collect();
    assert!(from_server.len() >= 7, "hello and three answers, each in two steps: {callers:?}");
    assert!(from_server.iter().all(|c| **c == Caller::Mcp("claude app".into())), "{callers:?}");
    assert_eq!(callers.iter().filter(|c| **c == Caller::Setup).count(), 2, "the two resets above");

    // The setup window is the person: the same answer there needs no queue.
    real.with(&Caller::Setup, |s| s.reset()).unwrap();
    real.settings.apply_patch(&json!({ "triggers": { "listen": false } })).unwrap();
    let before = real.requests.lock().unwrap().len();
    *real.queue.lock().unwrap() = Outcome::Denied;
    real.answer(&Caller::Setup, "wake", WAKE_YES).unwrap();
    assert!(real.settings.get().triggers.listen, "the person's own interview turns it on");
    assert_eq!(real.requests.lock().unwrap().len(), before, "and asks nothing of the queue");

    // The app's side does the same: each of its four calls passes the client, and none names the setup caller.
    let app_side: String = include_str!("mod.rs").split_whitespace().collect::<Vec<_>>().join(" ");
    for call in [
        "crate::interview::status(&self.app, &interview_caller(client))",
        "crate::interview::next(&self.app, &interview_caller(client))",
        "crate::interview::answer(&self.app, &interview_caller(client), id, answer)",
        "crate::interview::skip(&self.app, &interview_caller(client), id)",
    ] {
        assert!(app_side.contains(call), "{call}");
    }
    assert!(!app_side.contains("Caller::Setup"), "Flow MCP never speaks as the setup window");
    assert_eq!(interview_caller(&ClientInfo { name: "codex".into(), display_name: String::new(), ..ClientInfo::default() }), Caller::Mcp("codex".into()));
    assert_eq!(interview_caller(&ClientInfo::default()), Caller::Mcp("Another agent".into()), "a client without a name is still a client");
    server.close("disabled", "test over");
}

#[test]
fn mcp_interview_the_persons_allow_in_the_real_queue_turns_the_listener_on() {
    use crate::approvals::{Approvals, Card, Shell, mcp_action_request};
    use crate::interview::Caller;
    use flowship_core::approvals::Choice;
    use flowship_core::interview::WAKE_YES;
    struct NoWindow;
    impl Shell for NoWindow {
        fn changed(&self, _cards: &[Card]) {}
    }
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "interview-queue");
    assert!(side.real.set(RealInterview::new()).is_ok());
    let real = side.real.get().unwrap();
    let queue = Arc::new(Approvals::new(Arc::new(NoWindow)));
    *real.real_queue.lock().unwrap() = Some(queue.clone());
    *side.auto.lock().unwrap() = Some(true);
    let mut peer = Peer::connect(&path);
    assert_eq!(peer.hello("claude")["result"]["interviewComplete"], false);
    // The question as it waits in the queue, once it does.
    let waiting = || {
        for _ in 0..600 {
            if let Some(card) = queue.cards().into_iter().next() {
                return card;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the client's change never reached the approval queue");
    };
    let listening = || real.settings.get().triggers.listen;
    let reopen = || {
        real.with(&Caller::Setup, |s| s.reset()).unwrap();
        real.settings.apply_patch(&json!({ "triggers": { "listen": false } })).unwrap();
    };

    // The person gave this client Allow All for its actions earlier. That is a standing answer for
    // those actions; it must not answer a change to their setup.
    let standing = mcp_action_request("mcp-standing", "claude", "claude app", "Press \"Next\" in Keynote", "Flow cannot tell what this does.");
    let asker = queue.clone();
    let earlier = std::thread::spawn(move || tauri::async_runtime::block_on(asker.ask(standing, Duration::from_secs(5))));
    queue.answer(&waiting().id, Choice::AllowAll).unwrap();
    assert!(earlier.join().unwrap().allowed());

    // 1. The client answers that the listener should be on. The change waits in the queue, in the
    // client's name, with Allow and Deny only, and nothing is on while it waits.
    peer.call(2, "claude", "setup_answer", json!({ "id": "wake", "answer": WAKE_YES }));
    let card = waiting();
    assert_eq!((card.source, card.client.as_deref()), ("mcp", Some("claude app")));
    assert_eq!(card.title, "claude app wants to change your setup");
    assert_eq!(card.detail, "Turn on listening for \u{201c}Hey Flow\u{201d} without a key.");
    assert_eq!(card.choices, vec!["allow", "deny"]);
    assert!(!listening(), "not on before the person answers");
    // The request leaves the queue without the person's answer: still off.
    queue.withdraw(&card.id);
    let (reply, _) = peer.reply(2);
    assert!(reply["result"]["said_back"].as_str().unwrap().contains("did not approve"), "{reply}");
    assert!(!listening(), "a no that nobody said is a no");
    reopen();

    // 2. The person presses Allow: now, and only now, the listener is on.
    peer.call(3, "claude", "setup_answer", json!({ "id": "wake", "answer": WAKE_YES }));
    queue.answer(&waiting().id, Choice::Allow).unwrap();
    let (reply, _) = peer.reply(3);
    assert!(!reply["result"]["said_back"].as_str().unwrap_or("").contains("did not approve"), "{reply}");
    assert!(listening(), "allowed by the person, in the real queue");
    reopen();

    // 3. That yes was for that once. The same answer from the client asks again, and so does one
    // after an Allow All sent by hand, which the queue counts as a single Allow.
    for (n, choice, on) in [(4, Choice::AllowAll, true), (5, Choice::Deny, false), (6, Choice::Allow, true)] {
        peer.call(n, "claude", "setup_answer", json!({ "id": "wake", "answer": WAKE_YES }));
        let card = waiting();
        assert_eq!(card.choices, vec!["allow", "deny"], "call {n} was asked again, with no standing answer on offer");
        queue.answer(&card.id, choice).unwrap();
        let (reply, _) = peer.reply(n);
        assert!(reply["error"].is_null(), "{reply}");
        assert_eq!(listening(), on, "call {n}");
        reopen();
    }
    assert_eq!(real.requests.lock().unwrap().len(), 5, "one question for each of the client's five answers");
    assert!(queue.cards().is_empty());
    server.close("disabled", "test over");
}

#[test]
fn mcp_interview_checks_arguments_and_unknown_questions() {
    let (side, server, path) = start(PermissionMode::Auto, Duration::from_secs(5), "interview-bad");
    *side.auto.lock().unwrap() = Some(true);
    let mut peer = Peer::connect(&path);
    peer.hello("claude");
    peer.call(2, "claude", "setup_answer", json!({ "id": "name" }));
    assert_eq!(peer.reply(2).0["error"]["code"], "invalid_params");
    peer.call(3, "claude", "setup_answer", json!({ "id": "name", "answer": "  " }));
    assert_eq!(peer.reply(3).0["error"]["code"], "invalid_params");
    peer.call(4, "claude", "setup_skip", json!({}));
    assert_eq!(peer.reply(4).0["error"]["code"], "invalid_params");
    peer.call(5, "claude", "setup_skip", json!({ "id": "nope" }));
    let (unknown, _) = peer.reply(5);
    assert_eq!(unknown["error"]["code"], "invalid_params");
    assert!(unknown["error"]["message"].as_str().unwrap().contains("no question \"nope\""));
    assert!(side.seen().interview.is_empty());

    // A client the user turned away cannot answer.
    server.set_client("claude", false).unwrap();
    peer.call(6, "claude", "setup_answer", json!({ "id": "name", "answer": "Sam" }));
    assert_eq!(peer.reply(6).0["error"]["code"], "client_denied");
    assert!(side.seen().interview.is_empty());

    // With the setting off, nothing is answered.
    side.enabled.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut off = Peer::connect(&path);
    assert_eq!(off.hello("claude")["error"]["code"], "disabled");
    server.close("disabled", "test over");
}
