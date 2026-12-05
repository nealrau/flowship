//! FlowShip Premium for Flow tasks (idea 8, check 8.9; the contract is in
//! docs/flow-upgrade/contracts.md, "Account and Premium").
//!
//! With Premium active and no key of the user's marked "In use"
//! (`super::choose_for_flow`), a screen task, its Buddies, and the remote
//! planner send their requests to the service `crate::account::premium_access`
//! names, with the account's session token as the bearer, and to that address
//! only. Code mode stays on the user's own key (`super::choose`).
//!
//! The service is OpenAI-compatible and forwards only an allowed list of
//! fields byte for byte (messages, tools, cache_control among them); it sets
//! the model and the output cap (4,096 tokens) and adds the usage flag. So the
//! request keeps Flow's stable prefix: the same system rules and tools every
//! turn, with a cache breakpoint on the rules and one for the conversation.
//! Usage shown to the user is what the service's reply says.
//!
//! When the account's allowance is used up, the service holds a request up
//! to 20 seconds and then answers 429 with the code `flow_pacing` and a
//! `Retry-After`. Flow then waits as told (`flowship_core::plan::pace_wait`)
//! and sends the same request again; the task goes on. While it waits, the
//! user reads one plain line saying so and for about how long; a long wait
//! also says they can stop or use their own key. Stop ends the wait at once
//! (the task loop races each turn against Stop). Any other answer from the
//! service becomes a plain line; its body is never shown and the token never
//! reaches a log or an error.

use super::net;
use reqwest::header::HeaderMap;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

/// The service caps every answer at this many tokens; Flow asks for the same.
pub const OUTPUT_LIMIT: u64 = 4_096;
/// A wait longer than this is said with the choice to stop or to use an own key.
pub const LONG_WAIT: Duration = Duration::from_secs(3 * 60);
/// The remote planner waits out pacing only this long in all; a longer wait
/// plans another way (planning is short and nothing on screen waits for it).
pub const PLAN_WAIT: Duration = Duration::from_secs(20);
const RETRIES: u32 = 2;

/// Called when a wait for pacing starts, with its length: the caller tells
/// the user (`pace_line`) and notes until when Flow is waiting.
pub type Notice = Arc<dyn Fn(Duration) + Send + Sync>;

/// "FlowShip Premium", as the user sees it.
pub fn name() -> String {
    format!("{} Premium", crate::brand::app_name())
}

/// How long the service asks Flow to wait: only a 429 whose error code is
/// `flow_pacing` is pacing; any other answer is not.
pub fn pacing(status: u16, retry_after: Option<&str>, body: &str) -> Option<Duration> {
    if status != 429 {
        return None;
    }
    let v: Value = serde_json::from_str(body).ok()?;
    (v.pointer("/error/code").and_then(Value::as_str) == Some("flow_pacing")).then(|| flowship_core::plan::pace_wait(retry_after))
}

/// "about 40 seconds", "about 12 minutes".
pub fn about(wait: Duration) -> String {
    let secs = wait.as_secs().max(1);
    match secs {
        1 => "about 1 second".into(),
        2..=89 => format!("about {secs} seconds"),
        _ => format!("about {} minutes", secs.div_ceil(60)),
    }
}

/// What the user reads while a task waits for the allowance to refill.
pub fn pace_line(wait: Duration) -> String {
    let flow = crate::brand::assistant_name();
    if wait > LONG_WAIT {
        format!("{flow} is pacing itself after heavy use on Premium and goes on in {}. You can stop the task now, or run it again with your own key marked In use.", about(wait))
    } else {
        format!("{flow} is pacing itself after heavy use on Premium. It goes on in {}.", about(wait))
    }
}

/// What the user reads at once when they send a note while the task waits
/// for pacing: the note is read when the task goes on, `left` from now.
pub fn note_line(left: Duration) -> String {
    format!("{} is pacing itself on Premium, so it will read your note when it goes on, in {}.", crate::brand::assistant_name(), about(left))
}

/// Why planning with Premium did not wait: the pacing wait was too long for planning.
pub fn plan_pace_line(wait: Duration) -> String {
    format!("{} is pacing itself after heavy use and could plan again in {}", name(), about(wait))
}

/// A plain line for any answer from the service that is not a reply or a
/// pacing wait. Only the status and the error code are read; the body,
/// whatever it holds, is never shown.
pub fn error_line(status: u16, body: &str) -> String {
    let name = name();
    let code = serde_json::from_str::<Value>(body).ok().and_then(|v| v.pointer("/error/code").and_then(Value::as_str).map(str::to_string));
    match (status, code.as_deref()) {
        (401, _) => format!("Your sign-in to {name} has ended. Sign in again in Account, or use your own key."),
        (402, _) => format!("{name} is not active on this account. Check Account, or use your own key."),
        (413, _) => format!("This step is too large for {name}. Run the task with your own key."),
        (429, _) => format!("{name} is limiting requests right now. Wait a minute, then try again."),
        (503, Some("models_not_configured")) => format!("{name} is not ready yet. Use your own key for now."),
        (500..=599, _) => format!("{name} could not answer just now. Try again in a moment."),
        _ => format!("{name} did not take this request. Try again, or use your own key."),
    }
}

/// What one POST to the service came to.
pub enum Sent {
    Reply(reqwest::Response),
    /// Pacing: wait this long, then send the same request again.
    Paced(Duration),
}

/// One POST to the service: a reply, a pacing wait, or a plain error. Server
/// errors and failed connections are tried again twice, as for any provider.
pub async fn post(http: &reqwest::Client, url: &str, headers: HeaderMap, body: &Value, timeout: Option<Duration>) -> Result<Sent, String> {
    let name = name();
    let mut attempt = 0;
    loop {
        let mut request = http.post(url).headers(headers.clone()).json(body);
        if let Some(t) = timeout {
            request = request.timeout(t);
        }
        match request.send().await {
            Ok(response) if response.status().is_success() => return Ok(Sent::Reply(response)),
            Ok(response) => {
                let status = response.status().as_u16();
                let retry_after = response.headers().get("retry-after").and_then(|v| v.to_str().ok()).map(str::to_string);
                let text = response.text().await.unwrap_or_default();
                if let Some(wait) = pacing(status, retry_after.as_deref(), &text) {
                    return Ok(Sent::Paced(wait));
                }
                if attempt < RETRIES && matches!(status, 408 | 500..=599) {
                    attempt += 1;
                    log::info!("premium: the service answered {status}; trying again");
                    tokio::time::sleep(net::backoff(attempt, retry_after.and_then(|s| s.trim().parse().ok()))).await;
                    continue;
                }
                log::info!("premium: the service answered {status}");
                return Err(error_line(status, &text));
            }
            Err(e) => {
                if attempt < RETRIES && e.is_connect() {
                    attempt += 1;
                    tokio::time::sleep(net::backoff(attempt, None)).await;
                    continue;
                }
                return Err(net::network_error(&name, &e));
            }
        }
    }
}

/// Sends until the service replies: each pacing answer is waited out, the
/// user is told through `notice`, and the same request goes again. The task
/// is never ended by pacing; Stop ends it by dropping this future.
/// Returns the reply and how long the waits took.
pub async fn post_paced(http: &reqwest::Client, url: &str, headers: HeaderMap, body: &Value, timeout: Option<Duration>, notice: Option<&Notice>) -> Result<(reqwest::Response, Duration), String> {
    let mut paced = Duration::ZERO;
    loop {
        match post(http, url, headers.clone(), body, timeout).await? {
            Sent::Reply(response) => return Ok((response, paced)),
            Sent::Paced(wait) => {
                paced += wait;
                log::info!("premium: pacing for {} s", wait.as_secs());
                if let Some(notice) = notice {
                    notice(wait);
                }
                tokio::time::sleep(wait).await;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;

    /// One scripted answer: the status line, extra headers, and the body.
    pub(crate) type Answer = (&'static str, Vec<(&'static str, String)>, String);

    /// A header the stand-in reads and does not send: answer this many milliseconds later.
    pub(crate) const DELAY: &str = "x-stand-in-delay-ms";

    /// A local stand-in for the FlowShip service (standard library only): it
    /// answers requests in order from a script, records each request, never
    /// waits without a limit, and stops when dropped.
    pub(crate) struct StandIn {
        /// `http://127.0.0.1:<port>`
        pub base: String,
        seen: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    /// The whole request: the head, then as many body bytes as Content-Length says.
    fn read_request(stream: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 16384];
        loop {
            let n = match stream.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            buf.extend_from_slice(&chunk[..n]);
            if let Some(end) = find(&buf, b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                if buf.len() >= end + 4 + len {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&buf).into_owned()
    }

    impl StandIn {
        pub(crate) fn start(answers: Vec<Answer>) -> StandIn {
            let script = Mutex::new(answers.into_iter());
            StandIn::start_with(move |_, _| script.lock().unwrap().next().unwrap_or(("500 Internal Server Error", vec![], "{}".into())))
        }

        /// A stand-in whose answer is made from each request and the ones before it.
        pub(crate) fn start_with(answer: impl Fn(&str, &[String]) -> Answer + Send + 'static) -> StandIn {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
            listener.set_nonblocking(true).unwrap();
            let seen: Arc<Mutex<Vec<String>>> = Arc::default();
            let stop = Arc::new(AtomicBool::new(false));
            let (record, halt) = (seen.clone(), stop.clone());
            let thread = std::thread::spawn(move || {
                // Never runs for ever: thirty seconds at most, and it ends when the test drops it.
                let deadline = Instant::now() + Duration::from_secs(30);
                while !halt.load(Ordering::SeqCst) && Instant::now() < deadline {
                    let mut stream = match listener.accept() {
                        Ok((s, _)) => s,
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                    };
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    let request = read_request(&mut stream);
                    let before = record.lock().unwrap().clone();
                    let (status, headers, body) = answer(&request, &before);
                    record.lock().unwrap().push(request);
                    // `DELAY` is for the stand-in only: it answers that many milliseconds later.
                    if let Some(ms) = headers.iter().find(|(k, _)| *k == DELAY).and_then(|(_, v)| v.parse::<u64>().ok()) {
                        std::thread::sleep(Duration::from_millis(ms.min(5_000)));
                    }
                    let kind = headers.iter().find(|(k, _)| *k == "content-type").map_or("application/json", |(_, v)| v.as_str());
                    let extra: String = headers.iter().filter(|(k, _)| *k != DELAY && *k != "content-type").map(|(k, v)| format!("{k}: {v}\r\n")).collect();
                    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n{extra}\r\n{body}", body.len());
                    let _ = stream.flush();
                }
            });
            StandIn { base, seen, stop, thread: Some(thread) }
        }

        /// Every request so far, head and body.
        pub(crate) fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// The body of a recorded request.
    pub(crate) fn body_of(request: &str) -> &str {
        request.split_once("\r\n\r\n").map(|(_, b)| b).unwrap_or("")
    }

    pub(crate) fn pacing_answer(seconds: u64) -> Answer {
        let body = serde_json::json!({ "error": { "type": "pacing", "code": "flow_pacing", "message": "Flow is pacing itself after heavy use.", "retry_after_seconds": seconds } });
        ("429 Too Many Requests", vec![("retry-after", seconds.to_string())], body.to_string())
    }

    /// Everything the `log` crate records while the tests run, so a test can
    /// check that a secret never reaches a log.
    pub(crate) fn captured_logs() -> Vec<String> {
        struct Capture;
        static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
        impl log::Log for Capture {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }
            fn log(&self, record: &log::Record) {
                LINES.lock().unwrap_or_else(|p| p.into_inner()).push(format!("{} {}", record.target(), record.args()));
            }
            fn flush(&self) {}
        }
        static CAPTURE: Capture = Capture;
        if log::set_logger(&CAPTURE).is_ok() {
            log::set_max_level(log::LevelFilter::Trace);
        }
        LINES.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    #[test]
    fn premium_task_pacing_answers_and_plain_lines() {
        let paced = r#"{"error":{"type":"pacing","code":"flow_pacing","message":"Flow is pacing itself.","retry_after_seconds":90}}"#;
        assert_eq!(pacing(429, Some("90"), paced), Some(Duration::from_secs(90)));
        assert_eq!(pacing(429, None, paced), Some(Duration::from_secs(30)), "no Retry-After: the plan's own default");
        assert_eq!(pacing(429, Some("90"), r#"{"error":{"code":"rate_limited"}}"#), None, "another 429 is not pacing");
        assert_eq!(pacing(503, Some("90"), paced), None);
        assert_eq!(pacing(429, Some("90"), "<html>busy</html>"), None);

        let short = pace_line(Duration::from_secs(40));
        assert_eq!(short, "Flow is pacing itself after heavy use on Premium. It goes on in about 40 seconds.");
        let long = pace_line(Duration::from_secs(14 * 60));
        assert!(long.contains("about 14 minutes") && long.contains("stop the task") && long.contains("your own key"), "{long}");
        assert!(pace_line(Duration::from_secs(1)).ends_with("about 1 second."));
        // The longer line starts just over 3 minutes: up to 3 minutes the short one.
        for (secs, long) in [(179, false), (180, false), (181, true)] {
            let line = pace_line(Duration::from_secs(secs));
            assert_eq!(line.contains("You can stop the task now, or run it again with your own key marked In use."), long, "{secs} s: {line}");
            assert!(line.contains("about 3 minutes") || line.contains("about 4 minutes"), "{secs} s: {line}");
        }
        assert_eq!(LONG_WAIT, Duration::from_secs(180));
        assert_eq!(note_line(Duration::from_secs(40)), "Flow is pacing itself on Premium, so it will read your note when it goes on, in about 40 seconds.");
        for line in [&short, &long] {
            assert!(!line.contains('\u{2014}'));
        }

        // Never the body: only the status and the code are read.
        let secret = r#"{"error":{"type":"x","code":"sign_in_required","message":"session tok-SECRET-123 expired; upstream said 'acct 991'"}}"#;
        for status in [400, 401, 402, 404, 413, 429, 500, 502, 503] {
            let line = error_line(status, secret);
            assert!(line.contains("FlowShip Premium"), "{line}");
            assert!(!line.contains("SECRET") && !line.contains('{') && !line.contains("upstream"), "{line}");
        }
        assert!(error_line(401, "").starts_with("Your sign-in to FlowShip Premium has ended"));
        assert!(error_line(503, r#"{"error":{"code":"models_not_configured"}}"#).contains("not ready"));
        assert!(plan_pace_line(Duration::from_secs(240)).contains("about 4 minutes"));
    }
}
