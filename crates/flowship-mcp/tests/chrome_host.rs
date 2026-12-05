//! The Chrome native messaging host mode of the real `flowship-mcp` binary: Chrome's
//! frames (a 4-byte length, then JSON) become lines on FlowShip's Chrome socket and
//! back, the host waits for FlowShip and reconnects, tells the extension where things
//! stand, and exits when Chrome closes the port. The app is a fake on a Unix socket.
#![cfg(unix)]

mod support;

use flowship_mcp::chrome::{read_frame, write_frame};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};
use support::{WAIT, temp_socket};

const BIN: &str = env!("CARGO_BIN_EXE_flowship-mcp");
const ORIGIN: &str = "chrome-extension://gibhhbigkpclpjpanjagojaapjdibdkm/";

/// The host as Chrome starts it, with frames in and out.
struct Host {
    child: Child,
    stdin: Option<ChildStdin>,
    frames: Receiver<Value>,
    stderr: Receiver<String>,
}

impl Host {
    fn start(socket: &Path) -> Host {
        Host::start_giving_up_after(socket, "60000")
    }

    fn start_giving_up_after(socket: &Path, give_up_ms: &str) -> Host {
        let mut child = Command::new(BIN)
            .arg(ORIGIN)
            .env("FLOWSHIP_CHROME_SOCKET", socket)
            .env("FLOWSHIP_HOST_RETRY_MS", "80")
            .env("FLOWSHIP_HOST_GIVE_UP_MS", give_up_ms)
            .env("FLOWSHIP_MCP_LOG", "debug")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start the host");
        let stdin = child.stdin.take();
        let mut stdout: ChildStdout = child.stdout.take().unwrap();
        let (tx, frames) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(Some(body)) = read_frame(&mut stdout, 64 * 1024 * 1024) {
                let value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({ "unparsable": String::from_utf8_lossy(&body) }));
                if tx.send(value).is_err() {
                    break;
                }
            }
        });
        let mut err = child.stderr.take().unwrap();
        let (etx, stderr) = mpsc::channel();
        thread::spawn(move || {
            let mut text = String::new();
            let _ = err.read_to_string(&mut text);
            let _ = etx.send(text);
        });
        Host { child, stdin, frames, stderr }
    }

    fn send(&mut self, message: &Value) {
        let body = message.to_string();
        let stdin = self.stdin.as_mut().expect("stdin is open");
        write_frame(stdin, body.as_bytes()).unwrap();
    }

    fn next(&self) -> Value {
        self.frames.recv_timeout(WAIT).expect("a frame from the host")
    }

    /// The next frame that is not a link note, plus the link states seen on the way.
    fn next_message(&self) -> Value {
        loop {
            let frame = self.next();
            if frame["method"] != "flowship/link" {
                return frame;
            }
        }
    }

    fn next_link(&self) -> Value {
        loop {
            let frame = self.next();
            if frame["method"] == "flowship/link" {
                return frame["params"].clone();
            }
        }
    }

    fn close_stdin(&mut self) {
        self.stdin.take();
    }

    fn wait_exit(&mut self) -> std::process::ExitStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "the host did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Accepts a connection, or fails the test after WAIT: a test never waits for ever.
fn accept_within(listener: &UnixListener) -> UnixStream {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + WAIT;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                return stream;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            Err(e) => panic!("the host never connected: {e}"),
        }
    }
}

/// FlowShip's side of the Chrome socket.
struct App {
    listener: UnixListener,
    path: PathBuf,
}

struct Conn {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl App {
    fn start() -> App {
        let path = temp_socket("chrome");
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        App { listener, path }
    }

    /// Takes a connection and reads its hello. The caller answers it.
    fn accept(&self) -> (Conn, Value) {
        let stream = accept_within(&self.listener);
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut conn = Conn { reader: BufReader::new(stream.try_clone().unwrap()), writer: stream };
        let hello = conn.line();
        (conn, hello)
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Conn {
    fn line(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).expect("a line from the host");
        serde_json::from_str(&line).unwrap_or_else(|_| panic!("not JSON: {line:?}"))
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.writer, "{message}").unwrap();
    }

    fn accept_hello(&mut self, hello: &Value) {
        let id = hello["id"].clone();
        self.send(&json!({ "id": id, "result": { "protocolVersion": 1, "app": { "name": "FlowShip", "version": "0.0.0-test" } } }));
    }
}

#[test]
fn chrome_host_relays_both_ways() {
    let app = App::start();
    let mut host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    assert_eq!(hello["method"], "hello");
    assert_eq!(hello["params"]["protocolVersion"], 1);
    assert_eq!(hello["params"]["origin"], ORIGIN);
    assert_eq!(hello["params"]["host"]["name"], "flowship-mcp");
    assert!(hello["params"]["pid"].as_u64().unwrap() > 0);
    conn.accept_hello(&hello);
    assert_eq!(host.next_link()["state"], "connected");

    // FlowShip is the MCP client: its request reaches the extension as one frame.
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    conn.send(&request);
    assert_eq!(host.next_message(), request);

    // The extension's answer reaches FlowShip as one line.
    let answer = json!({ "jsonrpc": "2.0", "id": 1, "result": { "tools": [] } });
    host.send(&answer);
    assert_eq!(conn.line(), answer);

    // Several messages keep their order, and text with newlines and unicode survives.
    for i in 2..12 {
        conn.send(&json!({ "jsonrpc": "2.0", "id": i, "method": "ping" }));
    }
    for i in 2..12 {
        assert_eq!(host.next_message()["id"], i);
    }
    let tricky = json!({ "jsonrpc": "2.0", "id": 99, "result": { "text": "line one\nline two \u{e9} \u{4e16}\u{754c}" } });
    host.send(&tricky);
    assert_eq!(conn.line(), tricky);
}

#[test]
fn chrome_host_reads_a_frame_that_arrives_in_pieces() {
    let app = App::start();
    let mut host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    conn.accept_hello(&hello);
    host.next_link();
    let body = json!({ "jsonrpc": "2.0", "id": 5, "result": { "ok": true } }).to_string();
    let mut frame = Vec::new();
    write_frame(&mut frame, body.as_bytes()).unwrap();
    let stdin = host.stdin.as_mut().unwrap();
    for piece in frame.chunks(3) {
        stdin.write_all(piece).unwrap();
        stdin.flush().unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(conn.line()["id"], 5);
}

#[test]
fn chrome_host_keeps_what_the_app_sends_right_after_hello() {
    let app = App::start();
    let host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    // The reply and the first request leave in one write, as a fast app would send them.
    let reply = json!({ "id": hello["id"], "result": { "protocolVersion": 1, "app": { "name": "FlowShip", "version": "t" } } });
    let first = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } });
    write!(conn.writer, "{reply}\n{first}\n").unwrap();
    assert_eq!(host.next_message(), first);
}

#[test]
fn chrome_host_carries_big_messages_up_and_refuses_oversize_ones_down() {
    let app = App::start();
    let mut host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    conn.accept_hello(&hello);
    host.next_link();

    // A page read of several MB goes from Chrome to FlowShip (Chrome allows 64 MiB that way).
    let big = "x".repeat(5 * 1024 * 1024);
    host.send(&json!({ "jsonrpc": "2.0", "id": 1, "result": { "text": big } }));
    let got = conn.line();
    assert_eq!(got["result"]["text"].as_str().unwrap().len(), 5 * 1024 * 1024);

    // Chrome accepts only 1 MB from a host: a larger request is answered with an error, and not sent.
    conn.send(&json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "type", "arguments": { "text": "y".repeat(2 * 1024 * 1024) } } }));
    let error = conn.line();
    assert_eq!(error["id"], 7);
    assert_eq!(error["error"]["code"], -32603);
    assert!(error["error"]["message"].as_str().unwrap().contains("too large"), "{error}");
    // The host is still working.
    let ping = json!({ "jsonrpc": "2.0", "id": 8, "method": "ping" });
    conn.send(&ping);
    assert_eq!(host.next_message(), ping);
}

#[test]
fn chrome_host_waits_for_flowship_and_connects_when_it_opens() {
    let path = temp_socket("late");
    let _ = std::fs::remove_file(&path);
    let host = Host::start(&path);
    let waiting = host.next_link();
    assert_eq!(waiting["state"], "waiting");
    assert!(waiting["message"].as_str().unwrap().contains("FlowShip is not open"), "{waiting}");
    // Only one note per change, not one per try.
    thread::sleep(Duration::from_millis(400));
    assert!(host.frames.try_recv().is_err(), "the extension is not told again and again");

    let listener = UnixListener::bind(&path).unwrap();
    let stream = accept_within(&listener);
    let mut conn = Conn { reader: BufReader::new(stream.try_clone().unwrap()), writer: stream };
    let hello = conn.line();
    conn.accept_hello(&hello);
    assert_eq!(host.next_link()["state"], "connected");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn chrome_host_reconnects_when_flowship_restarts() {
    let app = App::start();
    let mut host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    conn.accept_hello(&hello);
    assert_eq!(host.next_link()["state"], "connected");
    drop(conn);
    assert_eq!(host.next_link()["state"], "waiting");
    let (mut again, hello) = app.accept();
    again.accept_hello(&hello);
    assert_eq!(host.next_link()["state"], "connected");
    // The port to Chrome stayed open all along.
    again.send(&json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }));
    assert_eq!(host.next_message()["id"], 1);
    host.send(&json!({ "jsonrpc": "2.0", "id": 1, "result": {} }));
    assert_eq!(again.line()["id"], 1);
}

#[test]
fn chrome_host_explains_a_refusal_and_tries_again() {
    let app = App::start();
    let host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    conn.send(&json!({ "id": hello["id"], "error": { "code": "unknown_extension", "message": "FlowShip does not know this extension." } }));
    let note = host.next_link();
    assert_eq!(note["state"], "waiting");
    assert_eq!(note["message"], "FlowShip does not know this extension.");
    let (mut again, hello) = app.accept();
    again.accept_hello(&hello);
    assert_eq!(host.next_link()["state"], "connected");
}

#[test]
fn chrome_host_exits_when_chrome_closes_the_port() {
    let app = App::start();
    let mut host = Host::start(&app.path);
    let (mut conn, hello) = app.accept();
    conn.accept_hello(&hello);
    host.next_link();
    host.close_stdin();
    assert!(host.wait_exit().success());
    // FlowShip sees the connection end.
    let mut rest = String::new();
    let _ = conn.reader.read_line(&mut rest);
    assert!(rest.is_empty());
    // Nothing but frames went to stdout; logs went to stderr.
    let log = host.stderr.recv_timeout(WAIT).unwrap();
    assert!(log.contains("flowship-mcp"), "{log}");
    assert!(!log.contains("hunter2"));
}

#[test]
fn chrome_host_exits_when_chrome_closes_the_port_while_flowship_is_away() {
    let path = temp_socket("away");
    let _ = std::fs::remove_file(&path);
    let mut host = Host::start(&path);
    assert_eq!(host.next_link()["state"], "waiting");
    host.close_stdin();
    assert!(host.wait_exit().success());
}

#[test]
fn chrome_host_gives_up_when_flowship_stays_away() {
    let path = temp_socket("giveup");
    let _ = std::fs::remove_file(&path);
    let mut host = Host::start_giving_up_after(&path, "700");
    assert_eq!(host.next_link()["state"], "waiting");
    // Nobody closed stdin: the host leaves by itself, so the extension's worker can sleep.
    let started = Instant::now();
    assert!(host.wait_exit().success());
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn chrome_host_waits_longer_after_each_refusal() {
    let app = App::start();
    let host = Host::start(&app.path);
    let mut times = Vec::new();
    for _ in 0..4 {
        let (mut conn, hello) = app.accept();
        times.push(Instant::now());
        conn.send(&json!({ "id": hello["id"], "error": { "code": "already_connected", "message": "Chrome is already connected from another profile." } }));
    }
    let gaps: Vec<u128> = times.windows(2).map(|w| w[1].duration_since(w[0]).as_millis()).collect();
    // 80 ms, then 160, then 320: each wait is about twice the one before (and never shorter than the first).
    assert!(gaps[0] >= 70, "{gaps:?}");
    assert!(gaps[1] >= gaps[0] + 40, "{gaps:?}");
    assert!(gaps[2] >= gaps[1] + 60, "{gaps:?}");
    assert_eq!(host.next_link()["message"], "Chrome is already connected from another profile.");
}
