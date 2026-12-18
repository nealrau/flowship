//! Why a request to a provider failed before the provider answered, in words
//! a person can act on. Pure: the app (`apps/desktop/src-tauri/src/code/net.rs`)
//! gathers the signs from the HTTP client and this picks the reason and the
//! sentence. Nothing here weakens or second-guesses a TLS check: a
//! certificate that did not check out is a failure, and this only says what
//! usually causes it.

/// What went wrong on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NetFail {
    /// No network at all.
    Offline,
    /// The provider's name could not be looked up.
    Dns,
    /// The network's proxy wants a sign-in (HTTP 407).
    ProxySignIn,
    /// The proxy itself could not be reached.
    ProxyDown,
    /// Something in between answered instead: a sign-in page, or a filter.
    Filtered,
    /// The network refused the connection to this address.
    Blocked,
    /// No answer in time.
    Timeout,
    /// The connection broke off partway.
    Broken,
}

/// What the HTTP client could tell. `chain`: its error and every cause, in one string.
#[derive(Clone, Copy, Debug, Default)]
pub struct Signs<'a> {
    pub timeout: bool,
    pub connect: bool,
    pub chain: &'a str,
    /// A proxy is in use for this request.
    pub proxied: bool,
    /// The system says there is a way to the internet (None: not known).
    pub online: Option<bool>,
}

/// The reason behind an error from the HTTP client.
pub fn classify(s: &Signs) -> NetFail {
    let chain = s.chain.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| chain.contains(w));
    if has(&["proxy authentication required", "proxy authorization required", "407"]) {
        return NetFail::ProxySignIn;
    }
    // A certificate that is not the provider's: a filter or a sign-in page answered in its place.
    if has(&["certificate", "unknownissuer", "unknown issuer", "notvalidforname"]) {
        return NetFail::Filtered;
    }
    if s.online == Some(false) || has(&["network is unreachable", "network is down", "no route to host", "host is down"]) {
        return NetFail::Offline;
    }
    if s.proxied && has(&["tunnel", "proxy", "socks"]) {
        return if has(&["unsuccessful", "not allowed", "forbidden", "ruleset"]) { NetFail::Blocked } else { NetFail::ProxyDown };
    }
    if has(&["dns error", "failed to lookup address", "nodename nor servname", "name or service not known", "no such host"]) {
        return NetFail::Dns;
    }
    if s.timeout || has(&["timed out", "deadline has elapsed"]) {
        return NetFail::Timeout;
    }
    if has(&["connection refused", "connection reset", "operation not permitted", "permission denied"]) && s.connect {
        return NetFail::Blocked;
    }
    if s.connect { NetFail::Blocked } else { NetFail::Broken }
}

/// An answer that did not come from the provider: a web page where its JSON belongs (a captive portal's sign-in
/// page, a filter's "blocked" page), or the proxy asking for a sign-in.
pub fn intercepted(status: u16, content_type: &str, body: &str) -> Option<NetFail> {
    if status == 407 {
        return Some(NetFail::ProxySignIn);
    }
    if status == 511 {
        return Some(NetFail::Filtered);
    }
    let html = content_type.to_ascii_lowercase().contains("text/html") || {
        let start = body.trim_start().get(..15).unwrap_or(body.trim_start()).to_ascii_lowercase();
        start.starts_with("<!doctype html") || start.starts_with("<html")
    };
    // A provider's own front end may answer a 5xx with a small web page: that is its trouble, not a filter.
    (html && !(500..=599).contains(&status)).then_some(NetFail::Filtered)
}

/// Whether trying again by itself can help: only for trouble that passes on its own.
pub fn may_retry(f: NetFail) -> bool {
    matches!(f, NetFail::Dns | NetFail::ProxyDown | NetFail::Blocked | NetFail::Broken)
}

/// What the person reads.
pub fn sentence(provider: &str, f: NetFail) -> String {
    match f {
        NetFail::Offline => format!("This computer is offline, so {provider} could not be reached."),
        NetFail::Dns => format!("The address of {provider} could not be looked up. Check the internet connection or the DNS settings."),
        NetFail::ProxySignIn => {
            format!("This network's proxy wants a sign-in before {provider} can be reached. Enter it in System Settings, Network, Details, Proxies, or ask whoever runs the network.")
        }
        NetFail::ProxyDown => format!("This network's proxy did not answer, so {provider} could not be reached. Check System Settings, Network, Details, Proxies."),
        NetFail::Filtered => format!("Something on this network answered instead of {provider}: a Wi-Fi sign-in page or a content filter. Open a web page to sign in, or use another network."),
        NetFail::Blocked => format!("This network did not let FlowShip connect to {provider}. A firewall may block it."),
        NetFail::Timeout => format!("{provider} took too long to answer. Try again."),
        NetFail::Broken => format!("The connection to {provider} broke off. Try again."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why(chain: &str, connect: bool, timeout: bool, proxied: bool, online: Option<bool>) -> NetFail {
        classify(&Signs { timeout, connect, chain, proxied, online })
    }

    #[test]
    fn each_cause_has_its_own_reason() {
        type Row = (&'static str, bool, bool, bool, Option<bool>, NetFail);
        let table: &[Row] = &[
            ("error sending request: client error (Connect): dns error: failed to lookup address information: nodename nor servname provided, or not known", true, false, false, None, NetFail::Dns),
            // The same words while the system says there is no way out: offline, not DNS.
            ("client error (Connect): dns error: failed to lookup address information", true, false, false, Some(false), NetFail::Offline),
            ("client error (Connect): tcp connect error: Network is unreachable (os error 51)", true, false, false, None, NetFail::Offline),
            ("client error (Connect): proxy authentication required", true, false, true, Some(true), NetFail::ProxySignIn),
            ("client error (Connect): tunnel error: unsuccessful", true, false, true, Some(true), NetFail::Blocked),
            ("client error (Connect): tunnel error: failed to create underlying connection", true, false, true, Some(true), NetFail::ProxyDown),
            ("client error (Connect): invalid peer certificate: UnknownIssuer", true, false, false, Some(true), NetFail::Filtered),
            ("client error (Connect): invalid peer certificate: certificate not valid for name \"api.openai.com\"", true, false, false, None, NetFail::Filtered),
            ("client error (Connect): tcp connect error: Connection refused (os error 61)", true, false, false, Some(true), NetFail::Blocked),
            ("client error (Connect): tcp connect error: deadline has elapsed", true, true, false, Some(true), NetFail::Timeout),
            ("operation timed out", false, true, false, None, NetFail::Timeout),
            ("client error (SendRequest): connection closed before message completed", false, false, false, None, NetFail::Broken),
        ];
        for (chain, connect, timeout, proxied, online, want) in table {
            assert_eq!(why(chain, *connect, *timeout, *proxied, *online), *want, "{chain}");
        }
    }

    #[test]
    fn a_web_page_in_place_of_the_provider_is_a_filter() {
        assert_eq!(intercepted(200, "text/html; charset=utf-8", "<html>Sign in to Wi-Fi</html>"), Some(NetFail::Filtered));
        assert_eq!(intercepted(403, "", "  <!DOCTYPE html><title>Blocked</title>"), Some(NetFail::Filtered));
        assert_eq!(intercepted(511, "application/json", ""), Some(NetFail::Filtered));
        assert_eq!(intercepted(407, "text/html", "<html>"), Some(NetFail::ProxySignIn));
        // The provider's own answers stay its own.
        assert_eq!(intercepted(200, "text/event-stream", "data: {}"), None);
        assert_eq!(intercepted(403, "application/json", "{\"error\":{}}"), None);
        assert_eq!(intercepted(502, "text/html", "<html>bad gateway</html>"), None);
        assert_eq!(intercepted(400, "", "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"), None);
    }

    #[test]
    fn every_reason_reads_differently_and_names_the_provider() {
        let all = [NetFail::Offline, NetFail::Dns, NetFail::ProxySignIn, NetFail::ProxyDown, NetFail::Filtered, NetFail::Blocked, NetFail::Timeout, NetFail::Broken];
        let mut seen = std::collections::HashSet::new();
        for f in all {
            let s = sentence("OpenAI", f);
            assert!(s.contains("OpenAI") && s.ends_with('.'), "{s}");
            assert!(seen.insert(s));
        }
    }

    #[test]
    fn only_passing_trouble_is_tried_again() {
        assert!(may_retry(NetFail::Dns) && may_retry(NetFail::Broken));
        for f in [NetFail::Offline, NetFail::ProxySignIn, NetFail::Filtered, NetFail::Timeout] {
            assert!(!may_retry(f), "{f:?}");
        }
    }
}
