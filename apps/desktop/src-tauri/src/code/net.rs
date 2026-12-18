//! HTTP for the providers: one POST with a short retry on rate limits and
//! server errors, provider errors turned into plain sentences, and keys sent
//! only as sensitive headers (never in URLs, never logged). A request that never
//! reached the provider says why (`flowship_core::netfail`): offline, DNS, the
//! network's proxy, a filter, a firewall, or no answer in time.

use flowship_core::netfail::{self, NetFail};
use reqwest::header::{HeaderMap, HeaderValue};
use serde_json::Value;
use std::time::Duration;

const RETRIES: u32 = 2;

/// A header value for a key: marked sensitive so it never shows in debug output.
pub fn secret_header(value: &str) -> Result<HeaderValue, String> {
    let mut header = HeaderValue::from_str(value).map_err(|_| "The saved key has characters that cannot be sent. Save the key again.".to_string())?;
    header.set_sensitive(true);
    Ok(header)
}

/// Plain http is only for services on this computer (Ollama, LM Studio).
pub fn check_base_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if lower.starts_with("https://") {
        return Ok(());
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest.split(['/', '?']).next().unwrap_or("");
        let host = host.rsplit_once(':').filter(|(h, port)| !h.is_empty() && port.chars().all(|c| c.is_ascii_digit())).map(|(h, _)| h).unwrap_or(host);
        if matches!(host, "localhost" | "127.0.0.1" | "[::1]") || host.ends_with(".localhost") {
            return Ok(());
        }
    }
    Err("Use an https address for this provider. Plain http is only allowed for services on this computer.".into())
}

pub(crate) fn backoff(attempt: u32, retry_after: Option<u64>) -> Duration {
    match retry_after {
        Some(seconds) => Duration::from_secs(seconds.clamp(1, 20)),
        None => Duration::from_secs(2 * 3u64.pow(attempt.saturating_sub(1))),
    }
}

/// POSTs JSON and returns the successful response, retrying 408, 409, 429,
/// and 5xx answers (and failed connections) twice unless the provider says not to.
pub async fn post_json(http: &reqwest::Client, url: &str, headers: HeaderMap, body: &Value, provider: &str, timeout: Option<Duration>) -> Result<reqwest::Response, String> {
    let mut attempt = 0;
    loop {
        let mut request = http.post(url).headers(headers.clone()).json(body);
        if let Some(t) = timeout {
            request = request.timeout(t);
        }
        match request.send().await {
            Ok(response) if response.status().is_success() => {
                // A web page where the provider's answer belongs: a Wi-Fi sign-in page or a filter.
                if let Some(why) = netfail::intercepted(response.status().as_u16(), content_type(&response), "") {
                    crate::net::note(Some(why));
                    return Err(netfail::sentence(provider, why));
                }
                crate::net::note(None);
                return Ok(response);
            }
            Ok(response) => {
                let status = response.status().as_u16();
                let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
                let retry_after = header("retry-after").and_then(|s| s.trim().parse::<u64>().ok());
                let may_retry = header("x-should-retry").is_none_or(|v| v != "false");
                let kind = content_type(&response).to_string();
                let text = response.text().await.unwrap_or_default();
                if let Some(why) = netfail::intercepted(status, &kind, &text) {
                    crate::net::note(Some(why));
                    return Err(netfail::sentence(provider, why));
                }
                crate::net::note(None);
                if attempt < RETRIES && may_retry && matches!(status, 408 | 409 | 429 | 500..=599) {
                    attempt += 1;
                    log::info!("code: {provider} answered {status}; retrying");
                    tokio::time::sleep(backoff(attempt, retry_after)).await;
                    continue;
                }
                return Err(http_error(provider, status, &text));
            }
            Err(e) => {
                let why = crate::net::reason(url, &e);
                // Only trouble that can pass by itself, and only before anything was sent.
                if attempt < RETRIES && e.is_connect() && netfail::may_retry(why) {
                    attempt += 1;
                    tokio::time::sleep(backoff(attempt, None)).await;
                    continue;
                }
                return Err(said(provider, url, why));
            }
        }
    }
}

/// The provider's own explanation from an error body, when it gave one.
fn detail(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let message = ["/error/message", "/message", "/error", "/detail"].iter().find_map(|p| v.pointer(p).and_then(Value::as_str).map(str::to_string))?;
    let message = message.trim();
    (!message.is_empty()).then(|| message.chars().take(300).collect())
}

pub fn http_error(provider: &str, status: u16, body: &str) -> String {
    let more = detail(body).map(|d| format!(" ({d})")).unwrap_or_default();
    match status {
        401 => format!("{provider} did not accept the API key. Check the key in Code settings."),
        402 => format!("{provider} {PAYMENT} to use this model{more}."),
        403 => format!("{provider} says this key may not do that{more}."),
        404 => format!("{provider} could not find the model or address{more}."),
        413 => format!("The request was too large for {provider}. Start a new session with a smaller task."),
        429 => format!("{provider} is limiting requests for this key right now. Wait a minute, then try again."),
        503 | 529 => format!("{provider} is busy right now. Try again in a moment."),
        500..=599 => format!("{provider} had a problem answering. Try again in a moment."),
        _ => format!("{provider} did not accept the request{more}."),
    }
}

/// The words of a payment error (HTTP 402): the key cannot pay for the model.
const PAYMENT: &str = "asks for payment";

/// Whether an error from `http_error` was a payment error.
pub fn is_payment_error(error: &str) -> bool {
    error.contains(PAYMENT)
}

fn content_type(response: &reqwest::Response) -> &str {
    response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default()
}

/// The sentence for a request that never reached the provider. A service on this computer that refuses is simply not running.
fn said(provider: &str, url: &str, why: NetFail) -> String {
    if why == NetFail::Blocked && url.starts_with("http://") {
        return format!("Could not reach {provider}. Check that it is running on this computer.");
    }
    netfail::sentence(provider, why)
}

/// The sentence for an error from the HTTP client on a request to `url`.
pub fn network_error(provider: &str, e: &reqwest::Error) -> String {
    let url = e.url().map(|u| u.as_str().to_string()).unwrap_or_default();
    said(provider, &url, crate::net::reason(&url, e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_are_plain_and_never_echo_keys() {
        let body = r#"{"type":"error","error":{"type":"invalid_request_error","message":"model: claude-x not found"}}"#;
        assert_eq!(http_error("Anthropic", 404, body), "Anthropic could not find the model or address (model: claude-x not found).");
        assert_eq!(http_error("OpenAI", 401, r#"{"error":{"message":"Incorrect API key provided: sk-proj-abc"}}"#), "OpenAI did not accept the API key. Check the key in Code settings.");
        assert!(http_error("Groq", 529, "").contains("busy"));
        assert!(http_error("Groq", 400, "not json").ends_with("did not accept the request."));
        let paid = http_error("OpenRouter", 402, r#"{"error":{"message":"Insufficient credits","code":402}}"#);
        assert_eq!(paid, "OpenRouter asks for payment to use this model (Insufficient credits).");
        assert!(is_payment_error(&paid) && !is_payment_error(&http_error("OpenRouter", 403, "")));
        let header = secret_header("sk-ant-api03-SECRET").unwrap();
        assert!(header.is_sensitive());
        assert!(!format!("{header:?}").contains("SECRET"));
        assert!(secret_header("bad\nkey").is_err());
    }

    #[test]
    fn plain_http_only_for_this_computer() {
        assert!(check_base_url("https://api.openai.com/v1").is_ok());
        assert!(check_base_url("http://localhost:11434/v1").is_ok());
        assert!(check_base_url("http://127.0.0.1:1234/v1").is_ok());
        assert!(check_base_url("http://example.com/v1").is_err());
        assert!(check_base_url("http://localhost.evil.com/v1").is_err());
        assert!(check_base_url("ftp://x").is_err());
    }
}
