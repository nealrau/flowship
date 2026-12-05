//! The connection to the running FlowShip app: one Unix socket per bridge
//! process, opened on the first tool call (so starting a client never shows a
//! prompt in FlowShip), shared by every call, and multiplexed by request id.
//! The bridge never launches FlowShip and never acts on the system itself.

use crate::brand::{app_name, assistant_name};
use crate::lines::{LineRead, read_line_capped, trim};
use crate::wire::{self, CallParams, CancelParams, ClientInfo, ErrorBody, Incoming, Reply, Software};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// A write to the socket that takes longer than this closes the connection.
#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
pub struct RelayConfig {
    pub socket: Option<PathBuf>,
    /// FlowShip answers `hello` at once; this bounds a stuck app.
    pub hello_timeout: Duration,
    /// Longest line accepted from the app (screenshots travel inline).
    pub max_line: usize,
}

/// What a waiting call hears about its request.
#[derive(Debug)]
pub enum Wake {
    Reply(Reply),
    Event {
        name: String,
        data: Value,
    },
    /// The connection closed before the reply; the sentence says why.
    Lost(String),
    /// The MCP client cancelled the call, or the bridge is shutting down.
    Cancelled(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum RelayError {
    /// No socket, or nobody listening: FlowShip is not running, or
    /// "Let other agents use Flow" is off.
    NotRunning,
    /// FlowShip refused the connection, for example `disabled` or `client_denied`.
    Refused(ErrorBody),
    /// Anything else; the sentence says what happened.
    Failed(String),
}

pub struct Relay {
    config: RelayConfig,
    conn: Mutex<Option<Arc<Conn>>>,
    next_id: AtomicU64,
}

/// A call in flight on a connection.
pub struct Ticket {
    pub id: u64,
    conn: Arc<Conn>,
}

struct Conn {
    writer: Mutex<Box<dyn Write + Send>>,
    pending: Mutex<HashMap<u64, Sender<Wake>>>,
    alive: AtomicBool,
    closing: Mutex<Option<String>>,
    shutdown: Box<dyn Fn() + Send + Sync>,
    app: Software,
    /// Whether FlowShip's first-time setup is done, from `hello` and later replies.
    interview: Mutex<Option<bool>>,
}

/// Locks a mutex, carrying on after a panic elsewhere poisoned it.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn default_lost() -> String {
    format!("{} closed the connection (it quit, or \"Let other agents use {}\" was turned off).", app_name(), assistant_name())
}

impl Conn {
    fn send(&self, msg: &Value) -> io::Result<()> {
        let mut line = serde_json::to_vec(msg).map_err(io::Error::other)?;
        line.push(b'\n');
        let mut w = lock(&self.writer);
        let result = w.write_all(&line).and_then(|()| w.flush());
        if result.is_err() {
            self.alive.store(false, Ordering::SeqCst);
        }
        result
    }

    fn lost_reason(&self) -> String {
        lock(&self.closing).clone().unwrap_or_else(default_lost)
    }

    /// Marks the connection closed and tells every waiting call.
    fn close_pending(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let reason = self.lost_reason();
        let waiting: Vec<Sender<Wake>> = lock(&self.pending).drain().map(|(_, tx)| tx).collect();
        for tx in waiting {
            let _ = tx.send(Wake::Lost(reason.clone()));
        }
    }
}

impl Relay {
    pub fn new(config: RelayConfig) -> Relay {
        Relay { config, conn: Mutex::new(None), next_id: AtomicU64::new(1) }
    }

    /// Sends a call to FlowShip, connecting first when needed. The reply and
    /// any events for it arrive on `wake`.
    pub fn call(&self, params: &CallParams, wake: Sender<Wake>) -> Result<Ticket, RelayError> {
        let conn = self.connection(&params.client, &params.mcp_protocol_version, self.config.hello_timeout)?;
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        {
            // Registering under the lock and checking `alive` there means a call
            // is either refused here or told when the connection closes.
            let mut pending = lock(&conn.pending);
            if !conn.alive.load(Ordering::SeqCst) {
                return Err(RelayError::Failed(conn.lost_reason()));
            }
            pending.insert(id, wake);
        }
        if let Err(e) = conn.send(&wire::request(id, "call", params)) {
            lock(&conn.pending).remove(&id);
            return Err(RelayError::Failed(format!("Could not send the request to {}: {e}.", app_name())));
        }
        log_debug!("{} sent as request {id}", params.tool);
        Ok(Ticket { id, conn })
    }

    /// Tells FlowShip to stop a call (withdrawing its approval card) and forgets it.
    pub fn cancel(&self, ticket: &Ticket, reason: &str) {
        lock(&ticket.conn.pending).remove(&ticket.id);
        if ticket.conn.alive.load(Ordering::SeqCst) {
            let params = CancelParams { id: ticket.id, reason: reason.to_string() };
            if let Err(e) = ticket.conn.send(&wire::notification("cancel", &params)) {
                log_debug!("cancel for request {} not sent: {e}", ticket.id);
            }
        }
    }

    /// Forgets a finished call.
    pub fn finish(&self, ticket: &Ticket) {
        lock(&ticket.conn.pending).remove(&ticket.id);
    }

    /// The FlowShip build the bridge is connected to, if any.
    pub fn app(&self) -> Option<Software> {
        lock(&self.conn).as_ref().filter(|c| c.alive.load(Ordering::SeqCst)).map(|c| c.app.clone())
    }

    /// Closes the connection. Calls still waiting hear that it closed.
    pub fn close(&self) {
        if let Some(conn) = lock(&self.conn).take() {
            (conn.shutdown)();
            conn.close_pending();
        }
    }

    /// Whether FlowShip's first-time setup is done, as the live connection last
    /// heard it: `Some(false)` means the MCP client should offer to finish it.
    /// Connects if needed (a hello shows nothing in FlowShip); `None` when
    /// FlowShip is not reachable within `timeout` or did not say.
    pub fn interview_complete(&self, client: &ClientInfo, mcp_version: &str, timeout: Duration) -> Option<bool> {
        let conn = self.connection(client, mcp_version, timeout).ok()?;
        *lock(&conn.interview)
    }

    /// Records what a reply said about the setup. True when that changed what was known.
    pub fn set_interview(&self, complete: bool) -> bool {
        let Some(conn) = lock(&self.conn).as_ref().filter(|c| c.alive.load(Ordering::SeqCst)).cloned() else {
            return false;
        };
        let mut known = lock(&conn.interview);
        let changed = *known != Some(complete);
        *known = Some(complete);
        changed
    }

    fn connection(&self, client: &ClientInfo, mcp_version: &str, hello_timeout: Duration) -> Result<Arc<Conn>, RelayError> {
        let mut slot = lock(&self.conn);
        if let Some(c) = slot.as_ref()
            && c.alive.load(Ordering::SeqCst)
        {
            return Ok(Arc::clone(c));
        }
        *slot = None;
        let conn = self.connect(client, mcp_version, hello_timeout)?;
        *slot = Some(Arc::clone(&conn));
        Ok(conn)
    }

    #[cfg(unix)]
    fn connect(&self, client: &ClientInfo, mcp_version: &str, hello_timeout: Duration) -> Result<Arc<Conn>, RelayError> {
        use std::io::BufReader;
        use std::net::Shutdown;
        use std::os::unix::net::UnixStream;

        let Some(path) = self.config.socket.clone() else {
            return Err(RelayError::Failed(format!("Could not find {}'s socket because the home folder is unknown.", app_name())));
        };
        let stream = match UnixStream::connect(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                return Err(RelayError::Failed(format!("{}'s socket at {} cannot be opened ({e}); it should belong to the same user.", app_name(), path.display())));
            }
            Err(e) => {
                log_debug!("nothing listening at {}: {e}", path.display());
                return Err(RelayError::NotRunning);
            }
        };
        let failed = |e: io::Error| RelayError::Failed(format!("The connection to {} failed: {e}.", app_name()));
        let read_half = stream.try_clone().map_err(failed)?;
        let closer = stream.try_clone().map_err(failed)?;
        read_half.set_read_timeout(Some(hello_timeout)).map_err(failed)?;
        // A FlowShip that stops reading must not hold every call on the writer lock.
        stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(failed)?;
        let mut reader = BufReader::new(read_half);
        let mut writer: Box<dyn Write + Send> = Box::new(stream);

        let hello_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let params = wire::HelloParams {
            protocol_version: wire::PROTOCOL_VERSION,
            bridge: Software { name: "flowship-mcp".into(), version: crate::VERSION.into() },
            client: client.clone(),
            mcp_protocol_version: mcp_version.into(),
            pid: std::process::id(),
        };
        let mut line = serde_json::to_vec(&wire::request(hello_id, "hello", &params)).map_err(|e| RelayError::Failed(e.to_string()))?;
        line.push(b'\n');
        writer.write_all(&line).and_then(|()| writer.flush()).map_err(failed)?;

        let hello = read_hello(&mut reader, hello_id, &RelayConfig { hello_timeout, ..self.config.clone() })?;
        if hello.protocol_version != wire::PROTOCOL_VERSION {
            return Err(RelayError::Failed(format!(
                "{} speaks socket protocol {}, and this bridge speaks {}. Update {} so both match.",
                app_name(),
                hello.protocol_version,
                wire::PROTOCOL_VERSION,
                app_name()
            )));
        }
        reader.get_ref().set_read_timeout(None).map_err(failed)?;
        log_info!("connected to {} {} (client approval: {})", hello.app.name, hello.app.version, if hello.client_approval.is_empty() { "unknown" } else { &hello.client_approval });

        let conn = Arc::new(Conn {
            writer: Mutex::new(writer),
            pending: Mutex::new(HashMap::new()),
            alive: AtomicBool::new(true),
            closing: Mutex::new(None),
            shutdown: Box::new(move || {
                let _ = closer.shutdown(Shutdown::Both);
            }),
            app: hello.app,
            interview: Mutex::new(hello.interview_complete),
        });
        let reader_conn = Arc::clone(&conn);
        let max = self.config.max_line;
        std::thread::Builder::new()
            .name("flowship-mcp-socket".into())
            .spawn(move || reader_loop(&reader_conn, reader, max))
            .map_err(|e| RelayError::Failed(format!("Could not start the socket reader: {e}.")))?;
        Ok(conn)
    }

    /// Windows: the same handshake over the per-user named pipe (`winpipe`, idea 9).
    #[cfg(windows)]
    fn connect(&self, client: &ClientInfo, mcp_version: &str, hello_timeout: Duration) -> Result<Arc<Conn>, RelayError> {
        use crate::winpipe::{OpenError, PipeStream};
        use std::io::BufReader;

        let Some(path) = self.config.socket.clone() else {
            return Err(RelayError::Failed(format!("Could not find {}'s pipe because the current user is unknown.", app_name())));
        };
        let stream = match PipeStream::connect(&path, Duration::from_secs(2), WRITE_TIMEOUT) {
            Ok(s) => s,
            Err(OpenError::NotRunning(e)) => {
                log_debug!("nothing listening at {}: {e}", path.display());
                return Err(RelayError::NotRunning);
            }
            Err(OpenError::Denied(e)) => return Err(RelayError::Failed(format!("{}'s pipe cannot be opened ({e}); it should belong to the same user.", app_name()))),
            Err(OpenError::WrongOwner(owner)) => {
                return Err(RelayError::Failed(crate::pipe_owner::refusal(owner, &path.display().to_string(), app_name())));
            }
            Err(OpenError::Other(e)) => return Err(RelayError::Failed(format!("The connection to {} failed: {e}.", app_name()))),
        };
        let failed = |e: io::Error| RelayError::Failed(format!("The connection to {} failed: {e}.", app_name()));
        stream.set_read_timeout(Some(hello_timeout));
        let mut reader = BufReader::new(stream.clone());
        let mut writer: Box<dyn Write + Send> = Box::new(stream.clone());

        let hello_id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let params = wire::HelloParams {
            protocol_version: wire::PROTOCOL_VERSION,
            bridge: Software { name: "flowship-mcp".into(), version: crate::VERSION.into() },
            client: client.clone(),
            mcp_protocol_version: mcp_version.into(),
            pid: std::process::id(),
        };
        let mut line = serde_json::to_vec(&wire::request(hello_id, "hello", &params)).map_err(|e| RelayError::Failed(e.to_string()))?;
        line.push(b'\n');
        writer.write_all(&line).and_then(|()| writer.flush()).map_err(failed)?;

        let hello = read_hello(&mut reader, hello_id, &RelayConfig { hello_timeout, ..self.config.clone() })?;
        if hello.protocol_version != wire::PROTOCOL_VERSION {
            return Err(RelayError::Failed(format!(
                "{} speaks socket protocol {}, and this bridge speaks {}. Update {} so both match.",
                app_name(),
                hello.protocol_version,
                wire::PROTOCOL_VERSION,
                app_name()
            )));
        }
        stream.set_read_timeout(None);
        log_info!("connected to {} {} (client approval: {})", hello.app.name, hello.app.version, if hello.client_approval.is_empty() { "unknown" } else { &hello.client_approval });

        let closer = stream.clone();
        let conn = Arc::new(Conn {
            writer: Mutex::new(writer),
            pending: Mutex::new(HashMap::new()),
            alive: AtomicBool::new(true),
            closing: Mutex::new(None),
            shutdown: Box::new(move || closer.shutdown()),
            app: hello.app,
            interview: Mutex::new(hello.interview_complete),
        });
        let reader_conn = Arc::clone(&conn);
        let max = self.config.max_line;
        std::thread::Builder::new()
            .name("flowship-mcp-pipe".into())
            .spawn(move || reader_loop(&reader_conn, reader, max))
            .map_err(|e| RelayError::Failed(format!("Could not start the pipe reader: {e}.")))?;
        Ok(conn)
    }

    #[cfg(not(any(unix, windows)))]
    fn connect(&self, _client: &ClientInfo, _mcp_version: &str, _hello_timeout: Duration) -> Result<Arc<Conn>, RelayError> {
        Err(RelayError::Failed(format!("{}'s tools need {} for macOS; this system is not supported yet.", assistant_name(), app_name())))
    }
}

#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn read_hello<R: BufRead>(reader: &mut R, hello_id: u64, config: &RelayConfig) -> Result<wire::HelloResult, RelayError> {
    let mut buf = Vec::new();
    loop {
        match read_line_capped(reader, config.max_line, &mut buf) {
            Ok(LineRead::Line) => {}
            Ok(LineRead::TooLong) => continue,
            Ok(LineRead::Eof) => return Err(RelayError::Failed(default_lost())),
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                return Err(RelayError::Failed(format!("{} did not answer within {} seconds.", app_name(), config.hello_timeout.as_secs_f64().ceil())));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                return Err(RelayError::Failed(format!("The connection to {} failed: {e}.", app_name())));
            }
        }
        let text = trim(&buf);
        if text.is_empty() {
            continue;
        }
        match wire::parse_incoming(text) {
            Ok(Incoming::Reply(r)) if r.id == hello_id => {
                return match r.outcome {
                    Ok(v) => serde_json::from_value(v).map_err(|e| RelayError::Failed(format!("{} sent an unexpected hello reply: {e}.", app_name()))),
                    Err(body) => Err(RelayError::Refused(body)),
                };
            }
            Ok(other) => log_debug!("ignored before the hello reply: {other:?}"),
            Err(e) => log_warn!("ignored a line from {}: {e}", app_name()),
        }
    }
}

#[cfg_attr(not(any(unix, windows)), allow(dead_code))]
fn reader_loop<R: BufRead>(conn: &Conn, mut reader: R, max: usize) {
    let mut buf = Vec::new();
    loop {
        match read_line_capped(&mut reader, max, &mut buf) {
            Ok(LineRead::Line) => {}
            Ok(LineRead::TooLong) => {
                log_warn!("{} sent a line longer than {max} bytes; closing", app_name());
                *lock(&conn.closing) = Some(format!("{} sent a reply larger than {} MB.", app_name(), max / (1024 * 1024)));
                (conn.shutdown)();
                break;
            }
            Ok(LineRead::Eof) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                log_debug!("socket read ended: {e}");
                break;
            }
        }
        let text = trim(&buf);
        if text.is_empty() {
            continue;
        }
        match wire::parse_incoming(text) {
            Ok(Incoming::Reply(reply)) => {
                let waiting = lock(&conn.pending).remove(&reply.id);
                match waiting {
                    Some(tx) => {
                        let _ = tx.send(Wake::Reply(reply));
                    }
                    None => log_debug!("reply for request {} that is no longer waiting", reply.id),
                }
            }
            Ok(Incoming::Event { name, id: Some(id), data }) => {
                let waiting = lock(&conn.pending).get(&id).cloned();
                if let Some(tx) = waiting {
                    let _ = tx.send(Wake::Event { name, data });
                }
            }
            Ok(Incoming::Event { name, id: None, data }) => {
                if name == "closing" {
                    let reason =
                        data.get("reason").and_then(Value::as_str).map(str::trim).filter(|r| !r.is_empty()).map(|r| format!("{} closed the connection: {r}", app_name())).unwrap_or_else(default_lost);
                    *lock(&conn.closing) = Some(reason);
                } else {
                    log_debug!("ignored event {name}");
                }
            }
            Err(e) => log_warn!("ignored a line from {}: {e}", app_name()),
        }
    }
    conn.close_pending();
    log_info!("connection to {} closed", app_name());
}
