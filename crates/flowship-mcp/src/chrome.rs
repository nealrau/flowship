//! The Chrome native messaging host (idea 12): `flowship-mcp` started by Chrome,
//! not by an MCP client. Chrome starts the program named in the host manifest
//! with the extension's origin (`chrome-extension://<id>/`) as its only
//! argument, and talks to it on stdin and stdout, each message a 4-byte length
//! in native byte order and then that many bytes of UTF-8 JSON.
//!
//! The extension is an MCP server and FlowShip is its client, so this program
//! only relays: Chrome's frames become lines on FlowShip's Chrome socket
//! (`chrome.sock`, see docs/mcp-protocol.md), and lines from FlowShip become
//! frames. It adds nothing and reads nothing. While FlowShip is not running it
//! keeps trying, so the extension's port stays open and Chrome keeps the
//! extension's service worker alive; it tells the extension where things
//! stand with a `flowship/link` notification. Logs go to stderr, never stdout.
//!
//! The connection to FlowShip is a Unix socket on macOS and, on Windows, the
//! per-user named pipe `\\.\pipe\FlowShip-chrome-<SID>-<session>` with the
//! same checks as Flow MCP's (`winpipe`: FlowShip's own process, this user,
//! at least this program's rights). Not verified on hardware on Windows.

#[cfg(any(unix, windows))]
use crate::brand::app_name;
#[cfg(any(unix, windows))]
use crate::lines::{LineRead, read_line_capped, trim};
use crate::wire;
#[cfg(any(unix, windows))]
use crate::wire::Software;
#[cfg(any(unix, windows))]
use serde_json::{Value, json};
use std::io::{self, Read, Write};
use std::path::PathBuf;
#[cfg(any(unix, windows))]
use std::sync::mpsc;
use std::time::Duration;

/// Chrome refuses a message from a host larger than this.
pub const MAX_TO_CHROME: usize = 1024 * 1024;
/// The largest message Chrome sends to a host.
pub const MAX_FROM_CHROME: usize = 64 * 1024 * 1024;
/// Overrides the first wait between tries to reach FlowShip, in milliseconds (tests).
pub const RETRY_ENV: &str = "FLOWSHIP_HOST_RETRY_MS";
/// Overrides how long the host keeps trying before it gives up and exits, in milliseconds (tests).
pub const GIVE_UP_ENV: &str = "FLOWSHIP_HOST_GIVE_UP_MS";

/// True for the argument Chrome passes: the calling extension's origin.
pub fn is_origin(arg: &str) -> bool {
    arg.starts_with("chrome-extension://")
}

/// Reads one frame. `Ok(None)` when the input ended cleanly between frames.
pub fn read_frame<R: Read>(r: &mut R, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    let mut got = 0;
    while got < len.len() {
        match r.read(&mut len[got..]) {
            Ok(0) if got == 0 => return Ok(None),
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the input ended inside a message length")),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > max {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("a message of {len} bytes is over the {max} byte limit")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Writes one frame and flushes it.
pub fn write_frame<W: Write>(w: &mut W, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "message too large"))?;
    w.write_all(&len.to_ne_bytes())?;
    w.write_all(body)?;
    w.flush()
}

#[derive(Clone, Debug)]
pub struct HostConfig {
    /// FlowShip's Chrome socket; `None` when it cannot be located.
    pub socket: Option<PathBuf>,
    /// How long to wait before the first new try of FlowShip. Each failed try doubles it, up to `max_retry`.
    pub retry: Duration,
    pub max_retry: Duration,
    /// After this long without reaching FlowShip the host exits, so the extension's worker can sleep.
    /// The extension tries again later, on its own schedule.
    pub give_up: Duration,
    pub hello_timeout: Duration,
    pub max_to_chrome: usize,
    pub max_from_chrome: usize,
}

impl HostConfig {
    pub fn from_env() -> HostConfig {
        let retry = std::env::var(RETRY_ENV).ok().and_then(|v| v.parse::<u64>().ok()).map_or(Duration::from_secs(2), Duration::from_millis);
        let give_up = std::env::var(GIVE_UP_ENV).ok().and_then(|v| v.parse::<u64>().ok()).map_or(Duration::from_secs(10 * 60), Duration::from_millis);
        HostConfig { socket: wire::chrome_socket_path(), retry, max_retry: retry * 15, give_up, hello_timeout: Duration::from_secs(5), max_to_chrome: MAX_TO_CHROME, max_from_chrome: MAX_FROM_CHROME }
    }
}

/// The connection to FlowShip that the relay uses: a Unix socket on macOS, the per-user named pipe on Windows.
#[cfg(any(unix, windows))]
trait AppStream: Read + Write + Send + Sized + 'static {
    /// A second handle on the same connection, for the reader thread.
    fn another(&self) -> io::Result<Self>;
    /// Ends the connection both ways.
    fn close(&self);
}

#[cfg(unix)]
impl AppStream for std::os::unix::net::UnixStream {
    fn another(&self) -> io::Result<Self> {
        self.try_clone()
    }
    fn close(&self) {
        let _ = self.shutdown(std::net::Shutdown::Both);
    }
}

#[cfg(windows)]
impl AppStream for crate::winpipe::PipeStream {
    fn another(&self) -> io::Result<Self> {
        Ok(self.clone())
    }
    fn close(&self) {
        self.shutdown();
    }
}

/// The note the extension hears about FlowShip: `connected`, or `waiting` with why.
#[cfg(any(unix, windows))]
fn link_note(state: &str, why: Option<&str>) -> Vec<u8> {
    let mut params = json!({ "state": state });
    if let Some(why) = why {
        params["message"] = json!(why);
    }
    json!({ "jsonrpc": "2.0", "method": "flowship/link", "params": params }).to_string().into_bytes()
}

#[cfg(any(unix, windows))]
enum Event {
    /// A message from Chrome.
    Chrome(Vec<u8>),
    /// Chrome closed the port (or sent something unreadable).
    ChromeGone,
    /// A line from FlowShip on connection `n`.
    App(u64, Vec<u8>),
    AppGone(u64),
}

/// Relays between Chrome (`input`, `output`) and FlowShip until Chrome closes the port.
#[cfg(any(unix, windows))]
pub fn run<R, W>(origin: &str, input: R, mut output: W, config: &HostConfig) -> io::Result<()>
where
    R: Read + Send + 'static,
    W: Write,
{
    let (tx, rx) = mpsc::channel::<Event>();
    let chrome_tx = tx.clone();
    let max_in = config.max_from_chrome;
    std::thread::Builder::new().name("flowship-chrome-stdin".into()).spawn(move || {
        let mut input = input;
        loop {
            match read_frame(&mut input, max_in) {
                Ok(Some(body)) => {
                    if chrome_tx.send(Event::Chrome(body)).is_err() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    log_warn!("reading from Chrome failed: {e}");
                    break;
                }
            }
        }
        let _ = chrome_tx.send(Event::ChromeGone);
    })?;

    let mut told: Option<String> = None;
    let mut next_conn = 0u64;

    loop {
        // Connect phase: try FlowShip until it answers, or Chrome goes away, or too long has passed.
        let started = std::time::Instant::now();
        let mut failures = 0u32;
        let (mut writer, conn) = loop {
            let attempt = connect(origin, config);
            match attempt {
                Ok(stream) => {
                    next_conn += 1;
                    let conn = next_conn;
                    let reader = stream.another()?;
                    let app_tx = tx.clone();
                    std::thread::Builder::new().name("flowship-chrome-socket".into()).spawn(move || {
                        let mut reader = io::BufReader::new(reader);
                        let mut buf = Vec::new();
                        loop {
                            match read_line_capped(&mut reader, 32 * 1024 * 1024, &mut buf) {
                                Ok(LineRead::Line) => {
                                    let text = trim(&buf);
                                    if !text.is_empty() && app_tx.send(Event::App(conn, text.to_vec())).is_err() {
                                        return;
                                    }
                                }
                                Ok(LineRead::TooLong) => log_warn!("{} sent a line that is too long; ignored", app_name()),
                                Ok(LineRead::Eof) | Err(_) => break,
                            }
                        }
                        let _ = app_tx.send(Event::AppGone(conn));
                    })?;
                    tell(&mut told, &mut output, "connected", None)?;
                    log_info!("connected to {}", app_name());
                    break (stream, conn);
                }
                Err(why) => {
                    log_debug!("not connected: {why}");
                    tell(&mut told, &mut output, "waiting", Some(&why))?;
                    if started.elapsed() >= config.give_up {
                        // FlowShip has been away (or has refused this profile) for a long time. Stop, so Chrome's
                        // worker is not kept awake for nothing; the extension tries again on its own schedule.
                        log_info!("{} has not answered for {} seconds; giving up", app_name(), config.give_up.as_secs());
                        return Ok(());
                    }
                    // Wait for the next try (a little longer each time), but notice Chrome closing the port.
                    let wait = config.retry.saturating_mul(1 << failures.min(10)).min(config.max_retry);
                    failures += 1;
                    let deadline = std::time::Instant::now() + wait;
                    loop {
                        let left = deadline.saturating_duration_since(std::time::Instant::now());
                        match rx.recv_timeout(left) {
                            Ok(Event::ChromeGone) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                            Ok(Event::Chrome(_)) => log_debug!("a message from Chrome was dropped: {} is not connected", app_name()),
                            Ok(_) => {}
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                        }
                    }
                }
            }
        };

        // Relay phase.
        loop {
            match rx.recv() {
                Ok(Event::Chrome(body)) => {
                    // One line on the socket: parse and write the message compactly.
                    match serde_json::from_slice::<Value>(&body) {
                        Ok(message) => {
                            let mut line = message.to_string().into_bytes();
                            line.push(b'\n');
                            if let Err(e) = writer.write_all(&line).and_then(|()| writer.flush()) {
                                log_warn!("writing to {} failed: {e}", app_name());
                                writer.close();
                            }
                        }
                        Err(e) => log_warn!("Chrome sent a message that is not JSON: {e}"),
                    }
                }
                Ok(Event::App(id, line)) if id == conn => {
                    let Ok(message) = serde_json::from_slice::<Value>(&line) else {
                        log_warn!("{} sent a line that is not JSON; ignored", app_name());
                        continue;
                    };
                    if line.len() > config.max_to_chrome {
                        // Chrome would drop the whole connection for a message this big. Tell FlowShip instead.
                        log_warn!("a message of {} bytes is too large for Chrome", line.len());
                        if let Some(id) = message.get("id").filter(|i| !i.is_null()) {
                            let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": "That request was too large to send to Chrome (the limit is 1 MB)." } });
                            let mut out = error.to_string().into_bytes();
                            out.push(b'\n');
                            let _ = writer.write_all(&out).and_then(|()| writer.flush());
                        }
                        continue;
                    }
                    write_frame(&mut output, &line)?;
                }
                Ok(Event::App(..)) => {}
                Ok(Event::AppGone(id)) if id == conn => {
                    log_info!("{} closed the connection", app_name());
                    tell(&mut told, &mut output, "waiting", Some(&format!("{} closed the connection.", app_name())))?;
                    break;
                }
                Ok(Event::AppGone(_)) => {}
                Ok(Event::ChromeGone) | Err(_) => {
                    writer.close();
                    return Ok(());
                }
            }
        }
        told = None;
    }
}

/// Tells the extension where things stand, once per change.
#[cfg(any(unix, windows))]
fn tell<W: Write>(told: &mut Option<String>, output: &mut W, state: &str, why: Option<&str>) -> io::Result<()> {
    let key = format!("{state}:{}", why.unwrap_or(""));
    if told.as_deref() == Some(key.as_str()) {
        return Ok(());
    }
    *told = Some(key);
    write_frame(output, &link_note(state, why))
}

/// One line read a byte at a time, so nothing after it is taken from the stream.
#[cfg(any(unix, windows))]
fn read_line_exact<R: Read>(r: &mut R, max: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match r.read(&mut byte) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "closed")),
            Ok(_) if byte[0] == b'\n' => return Ok(out),
            Ok(_) => {
                out.push(byte[0]);
                if out.len() > max {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "line too long"));
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Connects and says hello. The error is a sentence for the extension's popup.
#[cfg(unix)]
fn connect(origin: &str, config: &HostConfig) -> Result<std::os::unix::net::UnixStream, String> {
    use std::os::unix::net::UnixStream;
    let Some(path) = config.socket.clone() else {
        return Err("The home folder is unknown, so the socket cannot be found.".into());
    };
    let mut stream = UnixStream::connect(&path).map_err(|_| format!("{} is not open, or Chrome is not connected in its settings.", app_name()))?;
    stream.set_read_timeout(Some(config.hello_timeout)).map_err(|e| e.to_string())?;
    hello(origin, &mut stream)?;
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    Ok(stream)
}

/// Windows: the same, over the per-user named pipe.
#[cfg(windows)]
fn connect(origin: &str, config: &HostConfig) -> Result<crate::winpipe::PipeStream, String> {
    connect_pipe(origin, config)
}

/// Opens FlowShip's Chrome pipe with the bridge's checks (`winpipe::PipeStream::connect`: FlowShip's own
/// process on the other end, as this Windows user, with at least this program's rights; the pipe's name holds
/// the user and the session) and says hello. The error is a sentence for the extension's popup.
#[cfg(windows)]
fn connect_pipe(origin: &str, config: &HostConfig) -> Result<crate::winpipe::PipeStream, String> {
    use crate::winpipe::{OpenError, PipeStream};
    let Some(path) = config.socket.clone() else {
        return Err(format!("The current Windows user is unknown, so {}'s pipe cannot be found.", app_name()));
    };
    let mut stream = PipeStream::connect(&path, Duration::from_secs(2), Duration::from_secs(10)).map_err(|e| match e {
        OpenError::NotRunning(_) => format!("{} is not open, or Chrome is not connected in its settings.", app_name()),
        OpenError::Denied(_) => format!("{}'s pipe cannot be opened; it should belong to the same Windows user.", app_name()),
        OpenError::WrongOwner(owner) => crate::pipe_owner::refusal(owner, &path.display().to_string(), app_name()),
        OpenError::Other(e) => format!("The connection to {} failed: {e}.", app_name()),
    })?;
    stream.set_read_timeout(Some(config.hello_timeout));
    hello(origin, &mut stream)?;
    stream.set_read_timeout(None);
    Ok(stream)
}

/// Says hello on a fresh connection and checks FlowShip's answer.
#[cfg(any(unix, windows))]
fn hello<S: Read + Write>(origin: &str, stream: &mut S) -> Result<(), String> {
    let params = json!({
        "protocolVersion": wire::PROTOCOL_VERSION,
        "origin": origin,
        "host": Software { name: "flowship-mcp".into(), version: crate::VERSION.into() },
        "pid": std::process::id(),
    });
    let mut line = wire::request(1, "hello", &params).to_string().into_bytes();
    line.push(b'\n');
    stream.write_all(&line).and_then(|()| stream.flush()).map_err(|e| e.to_string())?;
    let answer = read_line_exact(stream, 1 << 20).map_err(|_| format!("{} did not answer.", app_name()))?;
    let reply: Value = serde_json::from_slice(trim(&answer)).map_err(|_| format!("{} sent an answer this program does not understand.", app_name()))?;
    if let Some(error) = reply.get("error") {
        return Err(error.get("message").and_then(Value::as_str).unwrap_or("FlowShip refused the connection.").to_string());
    }
    if reply.get("result").and_then(|r| r.get("protocolVersion")).and_then(Value::as_u64) != Some(u64::from(wire::PROTOCOL_VERSION)) {
        return Err(format!("{} speaks another version of this connection. Update {} and the extension.", app_name(), app_name()));
    }
    Ok(())
}

/// Another system: there is no connection to FlowShip here.
#[cfg(not(any(unix, windows)))]
pub fn run<R, W>(_origin: &str, _input: R, _output: W, _config: &HostConfig) -> io::Result<()>
where
    R: Read + Send + 'static,
    W: Write,
{
    Err(io::Error::new(io::ErrorKind::Unsupported, "The Chrome connection needs FlowShip for macOS; this system is not supported yet."))
}

/// Used by the binary: reads Chrome's frames from stdin and writes to stdout.
pub fn run_stdio(origin: &str) -> io::Result<()> {
    run(origin, io::stdin(), io::stdout(), &HostConfig::from_env())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn chrome_host_frames_round_trip_in_native_byte_order() {
        let mut out = Vec::new();
        write_frame(&mut out, br#"{"a":1}"#).unwrap();
        assert_eq!(&out[..4], &7u32.to_ne_bytes());
        assert_eq!(&out[4..], br#"{"a":1}"#);
        write_frame(&mut out, b"{}").unwrap();
        let mut cur = Cursor::new(out);
        assert_eq!(read_frame(&mut cur, 100).unwrap().unwrap(), br#"{"a":1}"#);
        assert_eq!(read_frame(&mut cur, 100).unwrap().unwrap(), b"{}");
        assert!(read_frame(&mut cur, 100).unwrap().is_none(), "a clean end between frames");
    }

    #[test]
    fn chrome_host_frames_reject_a_cut_or_oversize_message() {
        let mut whole = Vec::new();
        write_frame(&mut whole, b"{\"x\":true}").unwrap();
        let cut = &whole[..whole.len() - 3];
        assert_eq!(read_frame(&mut Cursor::new(cut), 100).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(read_frame(&mut Cursor::new(&whole[..2]), 100).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(read_frame(&mut Cursor::new(&whole), 4).unwrap_err().kind(), io::ErrorKind::InvalidData);
        let mut empty = Vec::new();
        write_frame(&mut empty, b"").unwrap();
        assert_eq!(read_frame(&mut Cursor::new(empty), 10).unwrap().unwrap(), b"");
    }

    #[test]
    fn chrome_host_knows_chromes_argument() {
        assert!(is_origin("chrome-extension://gibhhbigkpclpjpanjagojaapjdibdkm/"));
        assert!(!is_origin("install"));
        assert!(!is_origin("--version"));
    }
}
