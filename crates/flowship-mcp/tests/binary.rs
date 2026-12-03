//! The real `flowship-mcp` binary: stdout carries nothing but JSON-RPC, logs
//! go to stderr, it exits when stdin closes, and its flags work.
#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use support::*;

const BIN: &str = env!("CARGO_BIN_EXE_flowship-mcp");

fn spawn(socket: &std::path::Path) -> Child {
    Command::new(BIN)
        .env("FLOWSHIP_SOCKET", socket)
        .env("FLOWSHIP_MCP_LOG", "debug")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start flowship-mcp")
}

fn wait_exit(child: &mut Child) -> std::process::ExitStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(
            Instant::now() < deadline,
            "flowship-mcp did not exit after stdin closed"
        );
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn stdout_carries_only_json_rpc() {
    let app = FakeApp::start(|r| r.reply(sample_result(r.tool())));
    let mut child = spawn(&app.path);
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let err_reader = thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });

    let session = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": {"name": "purity", "version": "1"}}}).to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "screen", "arguments": {}, "_meta": {"progressToken": 3}}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "look", "arguments": {}}}).to_string(),
        "this is not json".to_string(),
        json!({"jsonrpc": "2.0", "id": 5, "method": "server/discover", "params": {"_meta": modern_meta()}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "nope"}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "type", "arguments": {"text": "hello\nworld"}, "_meta": modern_meta()}}).to_string(),
        json!({"jsonrpc": "2.0", "id": 8, "method": "ping"}).to_string(),
    ];
    for line in &session {
        writeln!(stdin, "{line}").unwrap();
    }
    stdin.flush().unwrap();

    // Wait for every answer before closing stdin: closing cancels running calls.
    let mut lines = Vec::new();
    let mut answered = HashSet::new();
    let deadline = Instant::now() + WAIT;
    while answered.len() < 9 {
        let left = deadline.saturating_duration_since(Instant::now());
        let line = rx
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("missing answers; got {lines:?}"));
        if let Ok(v) = serde_json::from_str::<Value>(&line)
            && (v.get("result").is_some() || v.get("error").is_some())
        {
            answered.insert(v["id"].to_string());
        }
        lines.push(line);
    }
    drop(stdin);
    let status = wait_exit(&mut child);
    assert!(status.success(), "exit status {status:?}");
    lines.extend(rx.try_iter());
    let log = err_reader.join().unwrap();

    for line in &lines {
        let v: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("stdout line is not JSON ({e}): {line}"));
        assert_eq!(v["jsonrpc"], "2.0", "{line}");
        let is_response =
            v.get("id").is_some() && (v.get("result").is_some() != v.get("error").is_some());
        let is_notification = v.get("id").is_none() && v["method"].is_string();
        assert!(
            is_response || is_notification,
            "not a JSON-RPC message: {line}"
        );
        assert!(
            !line.contains("flowship-mcp info"),
            "a log line reached stdout: {line}"
        );
    }
    assert!(
        log.contains("flowship-mcp info: serving MCP on stdio"),
        "{log}"
    );
    assert!(
        log.contains("flowship-mcp debug: request tools/call"),
        "{log}"
    );
    assert!(
        !log.contains("hello\nworld") && !log.contains("hello\\nworld"),
        "tool arguments are never logged"
    );
    for line in log.lines() {
        assert!(
            line.starts_with("flowship-mcp "),
            "stray stderr output: {line}"
        );
    }
}

#[test]
fn exits_cleanly_when_flowship_is_missing() {
    let mut child = spawn(&temp_socket("gone"));
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    writeln!(stdin, "{}", json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "status", "_meta": modern_meta()}})).unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let v: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(v["result"]["isError"], true);
    assert!(
        v["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("open FlowShip")
    );
    drop(stdin);
    assert!(wait_exit(&mut child).success());
}

#[test]
fn version_and_help_flags() {
    let out = Command::new(BIN).arg("--version").output().unwrap();
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        format!("flowship-mcp {}", env!("CARGO_PKG_VERSION"))
    );
    let out = Command::new(BIN).arg("--help").output().unwrap();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    assert!(
        help.contains("FLOWSHIP_SOCKET") && help.contains("never starts FlowShip"),
        "{help}"
    );
    assert!(!help.contains('{'), "brand placeholders are filled: {help}");
    let out = Command::new(BIN).arg("--bogus").output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
}
