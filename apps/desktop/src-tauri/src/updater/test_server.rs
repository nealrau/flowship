//! A small update server for the tests, written with the standard library only.
//! It listens on 127.0.0.1 and nothing else, so no test reaches the real network.
//! A test gives it one function that decides each answer, so it can serve a
//! manifest, honor `Range`, cut a connection off halfway, or fail on purpose.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    /// The byte a `Range: bytes=N-` header asked to start from.
    pub range_from: Option<u64>,
    pub if_range: Option<String>,
}

pub enum Reply {
    /// A complete answer.
    Full { status: u16, headers: Vec<(String, String)>, body: Vec<u8> },
    /// Promises `declared` bytes, sends `body` (fewer), then hangs up: a dropped connection.
    Cut { status: u16, headers: Vec<(String, String)>, declared: usize, body: Vec<u8> },
}

impl Reply {
    pub fn ok(body: &[u8]) -> Reply {
        Reply::Full { status: 200, headers: Vec::new(), body: body.to_vec() }
    }

    pub fn status(status: u16) -> Reply {
        Reply::Full { status, headers: Vec::new(), body: Vec::new() }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Reply {
        match &mut self {
            Reply::Full { headers, .. } | Reply::Cut { headers, .. } => headers.push((name.into(), value.into())),
        }
        self
    }

    /// Serves `file` the way a file server does: the whole thing, or the part after `Range: bytes=N-`.
    pub fn file(file: &[u8], request: &Request) -> Reply {
        match request.range_from {
            Some(from) if (from as usize) < file.len() => {
                Reply::Full { status: 206, headers: vec![("Content-Range".into(), format!("bytes {}-{}/{}", from, file.len() - 1, file.len()))], body: file[from as usize..].to_vec() }
            }
            Some(_) => Reply::status(416),
            None => Reply::ok(file),
        }
    }

    /// Like `file`, but the connection drops after `after` bytes of the body.
    pub fn file_cut(file: &[u8], request: &Request, after: usize) -> Reply {
        match Reply::file(file, request) {
            Reply::Full { status, headers, body } => {
                let sent = body[..after.min(body.len())].to_vec();
                Reply::Cut { status, headers, declared: body.len(), body: sent }
            }
            other => other,
        }
    }
}

pub struct Server {
    /// `http://127.0.0.1:PORT`
    pub base: String,
    log: Arc<Mutex<Vec<Request>>>,
    stop: Arc<AtomicBool>,
    port: u16,
}

impl Server {
    /// `answer` gets the request and how many requests for that path came before it.
    pub fn start(answer: impl Fn(&Request, usize) -> Reply + Send + Sync + 'static) -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        let port = listener.local_addr().expect("address").port();
        let log: Arc<Mutex<Vec<Request>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let answer = Arc::new(answer);
        let (thread_log, thread_stop) = (log.clone(), stop.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (answer, log) = (answer.clone(), thread_log.clone());
                std::thread::spawn(move || handle(stream, &*answer, &log));
            }
        });
        Server { base: format!("http://127.0.0.1:{port}"), log, stop, port }
    }

    pub fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    /// Every request received so far, in order.
    pub fn requests(&self) -> Vec<Request> {
        self.log.lock().unwrap().clone()
    }

    pub fn hits(&self, path: &str) -> usize {
        self.requests().iter().filter(|r| r.path == path).count()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so the thread ends.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

fn handle(mut stream: TcpStream, answer: &(dyn Fn(&Request, usize) -> Reply + Send + Sync), log: &Mutex<Vec<Request>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut raw = Vec::new();
    let mut buf = [0u8; 1024];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&raw).to_string();
    let mut lines = text.lines();
    let Some(first) = lines.next() else { return };
    let path = first.split_whitespace().nth(1).unwrap_or("/").to_string();
    let (mut range_from, mut if_range) = (None, None);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { continue };
        match name.trim().to_ascii_lowercase().as_str() {
            "range" => range_from = value.trim().strip_prefix("bytes=").and_then(|r| r.split('-').next()).and_then(|n| n.parse().ok()),
            "if-range" => if_range = Some(value.trim().to_string()),
            _ => {}
        }
    }
    let request = Request { path: path.clone(), range_from, if_range };
    let nth = {
        let mut log = log.lock().unwrap();
        let before = log.iter().filter(|r| r.path == path).count();
        log.push(request.clone());
        before
    };
    let (status, headers, declared, body, cut) = match answer(&request, nth) {
        Reply::Full { status, headers, body } => (status, headers, body.len(), body, false),
        Reply::Cut { status, headers, declared, body } => (status, headers, declared, body, true),
    };
    let reason = match status {
        200 => "OK",
        206 => "Partial Content",
        404 => "Not Found",
        416 => "Range Not Satisfiable",
        503 => "Service Unavailable",
        _ => "Status",
    };
    let mut head = format!("HTTP/1.1 {status} {reason}\r\nContent-Length: {declared}\r\nConnection: close\r\n");
    for (k, v) in headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
    if cut {
        // Hang up with bytes still owed.
        let _ = stream.shutdown(Shutdown::Both);
    }
}
