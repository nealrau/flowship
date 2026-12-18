//! How FlowShip reaches the internet from a home, a school or an office: the
//! one place every HTTP client starts (`builder`), and what is known about
//! the connection from using it (`health`).
//!
//! - The system's proxy (HTTP, HTTPS, SOCKS, a PAC file) is followed for each
//!   address (`platform::proxy_for`); this computer itself is always direct.
//!   On Windows the HTTP client reads the system's proxy itself.
//! - Certificates are checked by the system (`rustls-platform-verifier`), so
//!   one an organization installed and trusts on its devices works here as it
//!   does in Safari, and one the system does not trust never does. No check is
//!   ever turned off.
//! - Nothing here asks the network anything by itself: `health` says what the
//!   last real request met.

use flowship_core::netfail::{self, NetFail, Signs};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

/// A client's start: the system's proxy and the system's certificates. Add timeouts and the user agent, then build.
pub fn builder() -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder();
    #[cfg(target_os = "macos")]
    let builder = builder.proxy(reqwest::Proxy::custom(|url| proxy_of(url.as_str())));
    match tls() {
        Some(config) => builder.use_preconfigured_tls(config),
        // Falls back to the roots built into the app, a stricter set, never to no check.
        None => builder,
    }
}

/// TLS with the system's own certificate check, or None when it could not be set up.
fn tls() -> Option<rustls::ClientConfig> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let made = rustls::ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().and_then(BuilderVerifierExt::with_platform_verifier);
    match made {
        Ok(config) => Some(config.with_no_client_auth()),
        Err(e) => {
            log::warn!("net: the system's certificate check could not be used ({e}); using the built-in certificates");
            None
        }
    }
}

/// The proxy for `url`, never for this computer itself.
pub fn proxy_of(url: &str) -> Option<String> {
    if is_this_computer(url) { None } else { crate::platform::proxy_for(url) }
}

fn is_this_computer(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else { return false };
    match url.host_str() {
        Some(host) => host == "localhost" || host.ends_with(".localhost") || host.trim_matches(['[', ']']).parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback()),
        None => false,
    }
}

/* ----------------------------------------------------- what went wrong */

/// Whether this computer has any way out: an interface that is up with an address of its own. Asks the system, never the network.
fn online() -> Option<bool> {
    #[cfg(unix)]
    {
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: a valid out pointer; the list is freed below.
        if unsafe { libc::getifaddrs(&mut list) } != 0 {
            return None;
        }
        let mut found = false;
        let mut at = list;
        while !at.is_null() {
            // SAFETY: `at` walks the live list.
            let item = unsafe { &*at };
            let up = item.ifa_flags & (libc::IFF_UP | libc::IFF_RUNNING) as u32 == (libc::IFF_UP | libc::IFF_RUNNING) as u32 && item.ifa_flags & libc::IFF_LOOPBACK as u32 == 0;
            if up && !item.ifa_addr.is_null() {
                // SAFETY: the family says which address it is.
                found |= unsafe {
                    match i32::from((*item.ifa_addr).sa_family) {
                        libc::AF_INET => {
                            let ip = std::net::Ipv4Addr::from(u32::from_be((*item.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr));
                            !ip.is_link_local() && !ip.is_unspecified()
                        }
                        // A global address only: every interface has a local one.
                        libc::AF_INET6 => (*item.ifa_addr.cast::<libc::sockaddr_in6>()).sin6_addr.s6_addr[0] & 0xE0 == 0x20,
                        _ => false,
                    }
                };
            }
            at = item.ifa_next;
        }
        // SAFETY: the list from getifaddrs, once.
        unsafe { libc::freeifaddrs(list) };
        Some(found)
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// Why a request failed before the provider answered. `url`: where it went.
pub fn reason(url: &str, e: &reqwest::Error) -> NetFail {
    let mut chain = e.to_string();
    let mut source = std::error::Error::source(e);
    while let Some(cause) = source {
        chain.push_str(": ");
        chain.push_str(&cause.to_string());
        source = cause.source();
    }
    let local = is_this_computer(url);
    let why = netfail::classify(&Signs { timeout: e.is_timeout(), connect: e.is_connect(), chain: &chain, proxied: !local && proxy_of(url).is_some(), online: if local { None } else { online() } });
    if !local {
        note(Some(why));
    }
    why
}

/* ----------------------------------------------------------- how it goes */

/// The last real request's end: 0 nothing yet, 1 fine, else a failure (`CODES`).
static LAST: AtomicU8 = AtomicU8::new(0);
const CODES: [NetFail; 8] = [NetFail::Offline, NetFail::Dns, NetFail::ProxySignIn, NetFail::ProxyDown, NetFail::Filtered, NetFail::Blocked, NetFail::Timeout, NetFail::Broken];

/// A request to the internet ended: None, it got its answer.
pub fn note(failed: Option<NetFail>) {
    let code = failed.map_or(1, |f| CODES.iter().position(|c| *c == f).unwrap_or(0) as u8 + 2);
    LAST.store(code, Ordering::Relaxed);
}

/// The connection, for the Mac access page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub online: Option<bool>,
    pub tried: bool,
    pub last: Option<NetFail>,
    pub proxied: bool,
}

impl Health {
    pub fn trouble(&self) -> bool {
        self.online == Some(false) || self.last.is_some()
    }

    pub fn words(&self) -> String {
        if self.online == Some(false) {
            return "Offline".into();
        }
        match self.last {
            Some(NetFail::Offline) => "Was offline at the last try".into(),
            Some(NetFail::Dns) => "Addresses could not be looked up at the last try".into(),
            Some(NetFail::ProxySignIn) => "The network's proxy wants a sign-in".into(),
            Some(NetFail::ProxyDown) => "The network's proxy did not answer".into(),
            Some(NetFail::Filtered) => "A sign-in page or a filter answered instead".into(),
            Some(NetFail::Blocked) => "The network refused the last connection".into(),
            Some(NetFail::Timeout) => "The last request got no answer in time".into(),
            Some(NetFail::Broken) => "The last connection broke off".into(),
            None if self.tried => "Working".into(),
            None => "Not used yet".into(),
        }
    }
}

/// Reads only what is known here and on this computer; the proxy is the one for an ordinary https address.
pub fn health() -> Health {
    let last = LAST.load(Ordering::Relaxed);
    Health { online: online(), tried: last != 0, last: last.checked_sub(2).and_then(|i| CODES.get(usize::from(i)).copied()), proxied: proxy_of("https://api.anthropic.com/").is_some() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_is_never_proxied() {
        for url in ["http://localhost:11434/v1", "http://127.0.0.1:1234/", "http://[::1]:80/", "http://x.localhost/"] {
            assert!(is_this_computer(url), "{url}");
            assert_eq!(proxy_of(url), None);
        }
        for url in ["https://api.openai.com/v1", "http://localhost.evil.com/", "https://10.0.0.1/", "nonsense"] {
            assert!(!is_this_computer(url), "{url}");
        }
    }

    #[test]
    fn the_client_is_built_with_the_systems_certificates() {
        assert!(tls().is_some());
        assert!(builder().build().is_ok());
    }

    #[test]
    fn the_last_request_is_what_the_page_says() {
        assert_eq!(Health { online: Some(false), ..Health::default() }.words(), "Offline");
        assert_eq!(Health { online: Some(true), ..Health::default() }.words(), "Not used yet");
        let mut seen = std::collections::HashSet::new();
        for f in CODES {
            let h = Health { online: Some(true), tried: true, last: Some(f), proxied: false };
            assert!(h.trouble() && seen.insert(h.words()));
        }
        assert!(!Health { online: Some(true), tried: true, ..Health::default() }.trouble());
    }

    #[test]
    fn a_connection_that_is_refused_is_not_called_a_timeout() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        // A port that was free a moment ago: nothing listens there.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let url = format!("http://127.0.0.1:{port}/");
        let e = rt.block_on(builder().build().unwrap().get(&url).send()).unwrap_err();
        assert_eq!(reason(&url, &e), NetFail::Blocked);
    }
}
