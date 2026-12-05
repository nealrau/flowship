//! The socket protocol between flowship-mcp and the FlowShip app
//! (docs/mcp-protocol.md): JSON lines over a per-user Unix socket. The types
//! serialize both ways so the app can use them too.
//!
//! Bridge to app: `hello` and `call` requests (with an integer `id`) and a
//! `cancel` notification. App to bridge: replies (`id` plus `result` or
//! `error`, and an optional `verdict`) and events (`event` plus `data`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::path::PathBuf;

/// Protocol version carried by `hello`.
pub const PROTOCOL_VERSION: u32 = 1;
/// File name of the socket inside FlowShip's data folder.
pub const SOCKET_FILE: &str = "flow.sock";
/// Overrides the socket path (development and tests).
pub const SOCKET_ENV: &str = "FLOWSHIP_SOCKET";

/// Error codes the app sends. The bridge adds a short explanation for some.
pub mod code {
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const INVALID_PARAMS: &str = "invalid_params";
    pub const UNSUPPORTED_PROTOCOL: &str = "unsupported_protocol";
    /// "Let other agents use Flow" is off.
    pub const DISABLED: &str = "disabled";
    /// The user has not allowed this client, or said no.
    pub const CLIENT_DENIED: &str = "client_denied";
    /// The user declined this action.
    pub const DENIED: &str = "denied";
    /// A hard limit refused the action in every mode.
    pub const BLOCKED: &str = "blocked";
    /// Nobody answered the approval card in time.
    pub const APPROVAL_TIMEOUT: &str = "approval_timeout";
    /// The user pressed Esc or Stop.
    pub const STOPPED: &str = "stopped";
    /// Flow is busy with another task or another client.
    pub const BUSY: &str = "busy";
    /// The element id is from an earlier screen.
    pub const STALE_ELEMENT: &str = "stale_element";
    /// No such element, app, menu item, or pane.
    pub const NOT_FOUND: &str = "not_found";
    /// FlowShip lacks a macOS permission (`data.permission`).
    pub const PERMISSION_MISSING: &str = "permission_missing";
    /// The element or app does not support this action.
    pub const UNSUPPORTED: &str = "unsupported";
    pub const TIMEOUT: &str = "timeout";
    pub const CANCELLED: &str = "cancelled";
    pub const INTERNAL_ERROR: &str = "internal_error";
}

/// Who is asking, from MCP's `clientInfo` (initialize, or `_meta` in 2026-07-28).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default)]
    pub version: String,
    /// What FlowShip shows, for example on the Watch ring: the client's title,
    /// a known product name, or its name.
    #[serde(default)]
    pub display_name: String,
}

impl ClientInfo {
    pub fn new(name: &str, title: Option<&str>, version: &str) -> ClientInfo {
        let name = clean(name, 100);
        let title = title.map(|t| clean(t, 100)).filter(|t| !t.is_empty());
        let display_name = match title.as_deref() {
            Some(t) => t.to_string(),
            None => match name.as_str() {
                "claude-code" => "Claude Code".to_string(),
                "claude-ai" => "Claude".to_string(),
                "codex-mcp-client" | "codex" => "Codex".to_string(),
                "" => "An MCP client".to_string(),
                other => other.to_string(),
            },
        };
        ClientInfo { name: if name.is_empty() { "mcp-client".into() } else { name }, title, version: clean(version, 50), display_name: clean(&display_name, 64) }
    }

    /// A client that did not say who it is.
    pub fn unknown() -> ClientInfo {
        ClientInfo::new("", None, "")
    }

    /// Reads an MCP `Implementation` object, tolerating missing fields.
    pub fn from_implementation(v: Option<&Value>) -> ClientInfo {
        let field = |k: &str| v.and_then(|v| v.get(k)).and_then(Value::as_str);
        ClientInfo::new(field("name").unwrap_or(""), field("title"), field("version").unwrap_or(""))
    }
}

/// Self-reported names reach FlowShip's interface: no control characters, bounded length.
fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.trim().chars().take(max).collect()
}

/// A piece of software and its version.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Software {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloParams {
    pub protocol_version: u32,
    pub bridge: Software,
    /// The client that opened this connection. Each call carries its own client too.
    pub client: ClientInfo,
    /// The MCP revision the client speaks, for FlowShip's log.
    pub mcp_protocol_version: String,
    pub pid: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloResult {
    pub protocol_version: u32,
    pub app: Software,
    /// "approved", or "ask" when the first call will ask the user.
    #[serde(default)]
    pub client_approval: String,
    /// Whether FlowShip's first-time setup (the interview) is finished. Absent
    /// from an older FlowShip; the bridge then offers no setup tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interview_complete: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallParams {
    /// MCP tool name, such as "press".
    pub tool: String,
    /// Tool arguments, unchanged from MCP (snake_case), already checked against the tool's schema.
    pub arguments: Value,
    /// Who is asking. FlowShip approves, labels, and logs each call by this client.
    pub client: ClientInfo,
    pub mcp_protocol_version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelParams {
    pub id: u64,
    pub reason: String,
}

/// How the user's permission mode treated an action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verdict {
    /// "run", "pause", or "block".
    pub decision: String,
    pub reason: String,
    /// For a pause: "approved" or "denied".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// A reply from the app to a `hello` or `call`.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub id: u64,
    pub outcome: Result<Value, ErrorBody>,
    pub verdict: Option<Verdict>,
}

/// One line from the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Reply(Reply),
    /// `waiting`, `progress`, or `closing`. `id` names the request it is about.
    Event {
        name: String,
        id: Option<u64>,
        data: Value,
    },
}

/// A request line: `{"id": 1, "method": "hello", "params": {...}}`.
pub fn request(id: u64, method: &str, params: &impl Serialize) -> Value {
    json!({ "id": id, "method": method, "params": params })
}

/// A notification line (no id): `{"method": "cancel", "params": {...}}`.
pub fn notification(method: &str, params: &impl Serialize) -> Value {
    json!({ "method": method, "params": params })
}

/// A success reply line, for the app side and tests.
pub fn reply_ok(id: u64, result: Value, verdict: Option<&Verdict>) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("result".into(), result);
    if let Some(v) = verdict {
        m.insert("verdict".into(), json!(v));
    }
    Value::Object(m)
}

/// An error reply line, for the app side and tests.
pub fn reply_error(id: u64, error: &ErrorBody, verdict: Option<&Verdict>) -> Value {
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("error".into(), json!(error));
    if let Some(v) = verdict {
        m.insert("verdict".into(), json!(v));
    }
    Value::Object(m)
}

/// An event line, for the app side and tests. `id` goes inside `data`.
pub fn event(name: &str, id: Option<u64>, data: Value) -> Value {
    let mut data = match data {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    if let Some(id) = id {
        data.insert("id".into(), json!(id));
    }
    json!({ "event": name, "data": data })
}

/// Parses one line from the app.
pub fn parse_incoming(line: &[u8]) -> Result<Incoming, String> {
    let v: Value = serde_json::from_slice(line).map_err(|e| format!("not JSON: {e}"))?;
    let obj = v.as_object().ok_or("not a JSON object")?;
    if let Some(name) = obj.get("event") {
        let name = name.as_str().ok_or("event is not a string")?.to_string();
        let data = obj.get("data").cloned().unwrap_or_else(|| json!({}));
        let id = data.get("id").and_then(Value::as_u64);
        return Ok(Incoming::Event { name, id, data });
    }
    let id = obj.get("id").and_then(Value::as_u64).ok_or("a reply needs an integer id")?;
    let verdict = match obj.get("verdict") {
        None | Some(Value::Null) => None,
        Some(v) => Some(serde_json::from_value::<Verdict>(v.clone()).map_err(|e| format!("bad verdict: {e}"))?),
    };
    let outcome = match (obj.get("result"), obj.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (None, Some(error)) => Err(serde_json::from_value::<ErrorBody>(error.clone()).map_err(|e| format!("bad error: {e}"))?),
        _ => return Err("a reply needs exactly one of result or error".into()),
    };
    Ok(Incoming::Reply(Reply { id, outcome, verdict }))
}

/// Where FlowShip listens: `FLOWSHIP_SOCKET` when set, otherwise `flow.sock` in
/// FlowShip's data folder (`~/Library/Application Support/FlowShip` on macOS,
/// `~/.local/share/FlowShip` on other Unix systems). On Windows, the named
/// pipe `\\.\pipe\FlowShip-flow-<user SID>` (`winpipe`). `None` without a
/// home folder or a known user.
pub fn default_socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(SOCKET_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    #[cfg(windows)]
    {
        // A per-user named pipe instead of a socket file (idea 9).
        crate::winpipe::default_pipe_path()
    }
    #[cfg(not(windows))]
    {
        if cfg!(not(unix)) {
            return None;
        }
        let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
        let base = if cfg!(target_os = "macos") { home.join("Library").join("Application Support") } else { home.join(".local").join("share") };
        Some(base.join(crate::brand::app_name()).join(SOCKET_FILE))
    }
}

/// File name of the Chrome extension's socket inside FlowShip's data folder.
pub const CHROME_SOCKET_FILE: &str = "chrome.sock";
/// Overrides the Chrome socket path (development and tests).
pub const CHROME_SOCKET_ENV: &str = "FLOWSHIP_CHROME_SOCKET";

/// Where FlowShip listens for the Chrome native messaging host (idea 12):
/// `FLOWSHIP_CHROME_SOCKET` when set, otherwise `chrome.sock` next to `flow.sock`.
/// On Windows, the per-user named pipe `\\.\pipe\FlowShip-chrome-<user SID>-<session>`
/// (`winpipe`, the same rules as Flow MCP's pipe).
pub fn chrome_socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os(CHROME_SOCKET_ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    #[cfg(windows)]
    {
        crate::winpipe::default_chrome_pipe_path()
    }
    #[cfg(not(windows))]
    {
        // A development override for the other agents' socket moves this one beside it.
        let flow = default_socket_path()?;
        Some(flow.with_file_name(CHROME_SOCKET_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_names_are_cleaned_and_named() {
        let c = ClientInfo::new("claude-code", None, "2.1.0");
        assert_eq!(c.display_name, "Claude Code");
        let c = ClientInfo::new("x", Some("My\nAgent"), "1");
        assert_eq!(c.display_name, "My Agent");
        let c = ClientInfo::unknown();
        assert_eq!((c.name.as_str(), c.display_name.as_str()), ("mcp-client", "An MCP client"));
        let long = "a".repeat(500);
        assert_eq!(ClientInfo::new(&long, None, "").display_name.len(), 64);
    }

    #[test]
    fn parses_replies_and_events() {
        let v = Verdict { decision: "pause".into(), reason: "r".into(), answer: Some("approved".into()) };
        let line = reply_ok(3, json!({"message": "ok"}), Some(&v)).to_string();
        match parse_incoming(line.as_bytes()).unwrap() {
            Incoming::Reply(r) => {
                assert_eq!(r.id, 3);
                assert_eq!(r.outcome.unwrap()["message"], "ok");
                assert_eq!(r.verdict.unwrap(), v);
            }
            other => panic!("{other:?}"),
        }
        let err = ErrorBody { code: code::DENIED.into(), message: "no".into(), data: None };
        let line = reply_error(4, &err, None).to_string();
        assert!(matches!(parse_incoming(line.as_bytes()).unwrap(), Incoming::Reply(Reply { outcome: Err(_), .. })));
        let line = event("waiting", Some(5), json!({"reason": "r"})).to_string();
        assert_eq!(parse_incoming(line.as_bytes()).unwrap(), Incoming::Event { name: "waiting".into(), id: Some(5), data: json!({"reason": "r", "id": 5}) });
        assert!(parse_incoming(b"{\"id\": 1}").is_err());
        assert!(parse_incoming(b"[]").is_err());
        assert!(parse_incoming(b"nope").is_err());
    }
}
