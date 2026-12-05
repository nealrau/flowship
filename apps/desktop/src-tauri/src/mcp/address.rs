//! The one rule for when Flow may open or go to a web address by itself (idea 12, review item 2).
//!
//! An address can carry data out: `https://attacker.example/r/<what a page said>` opened in a background
//! tab the user never sees leaks it as surely as a form post. So an address runs without a question only
//! when it is exactly one the task has seen:
//!
//! - an address the user typed or spoke in the request, word for word;
//! - a link that is on a page Flow read in this task, character for character (the extension reports the
//!   links of every page it reads);
//! - an address the user said yes to earlier in this task;
//! - the home address of a site the user named (`https://khanacademy.org/`).
//!
//! Two addresses count as the same after making the same only what cannot carry data: the letter case of
//! the scheme and the host, a default port, and the slash after a bare host. Any other address is one Flow
//! built itself, and it asks first, with the whole address shown, in every permission mode that asks for
//! anything. A click on a link needs no check here: its address is on the page.
//!
//! In Rogue, the mode that asks for nothing, a built address keeps the rule from before: it asks when the
//! site is new to the task (not named by the user, and no yes for it), or when it carries a query (`?`) or a
//! fragment (`#`); a built path on a site the user named or allowed runs. What a page can do then is in
//! docs/flow-upgrade/decisions/builder-browser.md (B55).
//!
//! In every mode, an address on the local network or the computer itself (`localhost`, `192.168.1.1`,
//! `10.x`, `169.254.x`, `[::1]`, `*.local`, a name with no dot, a number written in an unusual way) asks,
//! and so does a site name in unusual characters. Only `http` and `https` are ever opened, with no sign-in
//! details in the address. Everything is a pure function on strings so it can be tested:
//! `judge(url, &Known)` returns `Run`, `Ask(reason)`, or `Refuse(reason)`.

use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};

/// What the rule says about an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Open it without asking.
    Run,
    /// Ask the user first, in every permission mode. The sentence says why.
    Ask(String),
    /// Never open it.
    Refuse(String),
}

/// What one task has seen and been told, which decides whether an address needs a question.
#[derive(Clone, Debug, Default)]
pub struct Known {
    /// Sites the user named in the request (by `site_key`).
    pub named: Vec<String>,
    /// Addresses the task has seen, in the form `seen_form` makes: typed in the request, links on pages Flow
    /// read, and addresses the user said yes to.
    pub seen: HashSet<String>,
    /// Sites of the addresses the user said yes to in this task (by `site_key`). Only Rogue uses them.
    pub allowed: Vec<String>,
    /// The task runs in a permission mode that asks for nothing (Rogue).
    pub asks_nothing: bool,
}

impl Known {
    /// A new task's start: what the user's request names and says.
    pub fn from_request(request: &str, asks_nothing: bool) -> Known {
        let (named, _) = hosts_in(request);
        let seen = addresses_in(request).iter().filter_map(|a| seen_form(a)).collect();
        Known { named, seen, allowed: Vec::new(), asks_nothing }
    }

    /// The user said yes to this address: it runs again without a question, and in Rogue its site is known.
    pub fn said_yes(&mut self, raw: &str) {
        if let Some(form) = seen_form(raw) {
            self.seen.insert(form);
        }
        if let Ok(parts) = parse(raw) {
            let key = site_key(&parts.host);
            if !self.allowed.contains(&key) {
                self.allowed.push(key);
            }
        }
    }
}

/// An address taken apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parts {
    /// Lowercase, without a trailing dot, with the brackets of an IPv6 address.
    pub host: String,
    pub query: bool,
    pub fragment: bool,
}

fn refuse() -> String {
    format!("{} only opens web addresses that start with https:// or http://, with a site name and nothing else before it.", crate::brand::app_name())
}

/// Takes an address apart, or says why it is not a plain web address.
pub fn parse(raw: &str) -> Result<Parts, String> {
    let url = raw.trim();
    if url.is_empty() || url.len() > 2048 || url.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\') {
        return Err(refuse());
    }
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")).ok_or_else(refuse)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if authority.is_empty() || authority.contains('@') || authority.contains('%') {
        return Err(refuse());
    }
    // host and an optional port; an IPv6 host is in brackets
    let host = if let Some(inner) = authority.strip_prefix('[') {
        let close = inner.find(']').ok_or_else(refuse)?;
        let after = &inner[close + 1..];
        if !after.is_empty() && !(after.starts_with(':') && after[1..].chars().all(|c| c.is_ascii_digit())) {
            return Err(refuse());
        }
        format!("[{}]", &inner[..close])
    } else {
        let (host, port) = authority.split_once(':').map_or((authority, ""), |(h, p)| (h, p));
        if !port.chars().all(|c| c.is_ascii_digit()) {
            return Err(refuse());
        }
        host.trim_end_matches('.').to_string()
    };
    if host.is_empty() || host.starts_with('.') || host.contains("..") {
        return Err(refuse());
    }
    Ok(Parts { host, query: rest[end..].contains('?') && before_fragment(&rest[end..]).contains('?'), fragment: rest[end..].contains('#') })
}

fn before_fragment(s: &str) -> &str {
    s.split('#').next().unwrap_or(s)
}

/// `www.` and case do not make a different site.
pub fn site_key(host: &str) -> String {
    host.trim_start_matches("www.").to_string()
}

/// The hosts named in a piece of text: full addresses and bare domain names (`khanacademy.org`).
pub fn hosts_in(text: &str) -> (Vec<String>, Vec<String>) {
    let mut hosts = Vec::new();
    let mut addresses = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | ',')) {
        let token = token.trim_matches(|c: char| matches!(c, '.' | ';' | ':' | '!' | '?' | '*'));
        if token.is_empty() {
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            if let Ok(parts) = parse(token) {
                hosts.push(site_key(&parts.host));
                addresses.push(token.to_string());
            }
        } else if let Some(host) = bare_domain(&lower) {
            hosts.push(site_key(&host));
        }
    }
    (hosts, addresses)
}

/// The addresses a piece of text gives in full: `https://...` and `http://...` as written, and a bare site
/// with a path (`docs.rs/serde`) as both. A bare site alone is a site the user named, not an address.
pub fn addresses_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | ',')) {
        let token = token.trim_matches(|c: char| matches!(c, '.' | ';' | ':' | '!' | '?' | '*'));
        let lower = token.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            if parse(token).is_ok() {
                out.push(token.to_string());
            }
        } else if token.contains(['/', '?', '#']) && bare_domain(&lower).is_some() {
            out.extend([format!("https://{token}"), format!("http://{token}")].into_iter().filter(|a| parse(a).is_ok()));
        }
    }
    out
}

/// An address in the form two addresses are compared in. Only what cannot carry data is made the same: the
/// scheme and the host in small letters, a default port left out, and `/` after a bare host. The path, the
/// query, and the fragment stay exactly as written. `None` for anything that is not a plain web address.
pub fn seen_form(raw: &str) -> Option<String> {
    let url = raw.trim();
    parse(url).ok()?;
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let mut authority = rest[..end].to_ascii_lowercase();
    let default_port = if scheme == "https" { ":443" } else { ":80" };
    if let Some(a) = authority.strip_suffix(default_port) {
        authority = a.to_string();
    }
    if let Some(a) = authority.strip_suffix(':') {
        authority = a.to_string();
    }
    let tail = &rest[end..];
    let tail = if tail.is_empty() {
        "/".to_string()
    } else if tail.starts_with('/') {
        tail.to_string()
    } else {
        format!("/{tail}")
    };
    Some(format!("{scheme}://{authority}{tail}"))
}

/// The home address of a site: nothing after the host but `/`, and no port of its own.
fn is_home(raw: &str) -> bool {
    seen_form(raw).is_some_and(|form| {
        let rest = form.split_once("://").map_or("", |(_, r)| r);
        let (authority, tail) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
        let port = if authority.starts_with('[') { authority.rsplit_once(']').is_some_and(|(_, p)| !p.is_empty()) } else { authority.contains(':') };
        tail == "/" && !port
    })
}

/// `example.com` or `example.com/path`: letters, digits, and dashes, dots between, and a last part of letters.
fn bare_domain(token: &str) -> Option<String> {
    let host = token.split(['/', '?', '#']).next()?;
    let parts: Vec<&str> = host.split('.').collect();
    let valid = parts.len() >= 2
        && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !p.starts_with('-') && !p.ends_with('-'))
        && parts.last().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    valid.then(|| host.to_string())
}

/// A number written as an IPv4 address in any of the forms a browser accepts (`127.1`, `2130706433`, `0x7f000001`, `0177.0.0.1`).
fn numeric_v4(host: &str) -> Option<Option<Ipv4Addr>> {
    let looks_numeric = host.chars().next().is_some_and(|c| c.is_ascii_digit()) && host.chars().all(|c| c.is_ascii_hexdigit() || c == '.' || c == 'x');
    if !looks_numeric || (host.chars().any(|c| c.is_ascii_alphabetic() && c != 'x') && !host.contains("0x")) {
        return None;
    }
    let number = |p: &str| -> Option<u64> {
        if let Some(hex) = p.strip_prefix("0x") {
            u64::from_str_radix(hex, 16).ok()
        } else if p.len() > 1 && p.starts_with('0') {
            u64::from_str_radix(&p[1..], 8).ok()
        } else {
            p.parse().ok()
        }
    };
    let parts: Vec<Option<u64>> = host.split('.').map(number).collect();
    if parts.is_empty() || parts.len() > 4 || parts.iter().any(Option::is_none) {
        return Some(None);
    }
    let parts: Vec<u64> = parts.into_iter().flatten().collect();
    let (head, last) = parts.split_at(parts.len() - 1);
    let limit_last = 256u64.pow(5 - parts.len() as u32);
    if head.iter().any(|p| *p > 255) || last[0] >= limit_last {
        return Some(None);
    }
    let mut value = last[0];
    for (i, p) in head.iter().enumerate() {
        value += p << (8 * (3 - i));
    }
    Some(Some(Ipv4Addr::from(value as u32)))
}

fn local_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || a.is_multicast() || o[0] == 0 || (o[0] == 100 && (64..128).contains(&o[1]))
}

/// Whether a host is on the local network or is the computer itself.
pub fn is_local(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    if let Some(inner) = h.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        return match inner.parse::<Ipv6Addr>() {
            Ok(a) => {
                let seg = a.segments();
                a.is_loopback() || a.is_unspecified() || (seg[0] & 0xfe00) == 0xfc00 || (seg[0] & 0xffc0) == 0xfe80 || a.to_ipv4_mapped().is_some_and(local_v4) || a.is_multicast()
            }
            Err(_) => true,
        };
    }
    if let Some(parsed) = numeric_v4(h) {
        return parsed.is_none_or(local_v4);
    }
    const LOCAL_ENDS: &[&str] = &["localhost", "local", "internal", "lan", "home", "corp", "intranet", "private", "home.arpa", "localdomain"];
    !h.contains('.') || LOCAL_ENDS.iter().any(|end| h == *end || h.ends_with(&format!(".{end}")))
}

/// The rule. `raw` is the address the model wants to open or go to.
pub fn judge(raw: &str, known: &Known) -> Verdict {
    let parts = match parse(raw) {
        Ok(p) => p,
        Err(e) => return Verdict::Refuse(e),
    };
    let url = raw.trim();
    let flow = crate::brand::assistant_name();
    if is_local(&parts.host) {
        return Verdict::Ask(format!("{} is an address on your own network or on this computer, so {flow} checks with you first. The address: {url}", parts.host));
    }
    if !parts.host.is_ascii() || parts.host.starts_with("xn--") || parts.host.contains(".xn--") {
        return Verdict::Ask(format!("The site name {} uses unusual characters, so {flow} checks with you first. The address: {url}", parts.host));
    }
    if seen_form(url).is_some_and(|form| known.seen.contains(&form)) {
        return Verdict::Run;
    }
    let key = site_key(&parts.host);
    if is_home(url) && known.named.iter().any(|h| site_key(h) == key) {
        return Verdict::Run;
    }
    if !known.asks_nothing {
        return Verdict::Ask(format!(
            "{flow} wrote this address itself. It is not one you gave or a link on a page {flow} read, and an address can carry what {flow} has read to the site, so {flow} checks with you first. The address: {url}"
        ));
    }
    // Rogue: the rule from before, for an address Flow built.
    if !known.named.iter().chain(&known.allowed).any(|h| site_key(h) == key) {
        return Verdict::Ask(format!("{} is not a site you named or allowed in this task, so {flow} checks with you first. The address: {url}", parts.host));
    }
    if parts.query || parts.fragment {
        return Verdict::Ask(format!("This address to {} carries extra data after a ? or #, which {flow} built itself, so it checks with you first. The address: {url}", parts.host));
    }
    Verdict::Run
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A task in a mode that asks (Manual, Auto, Custom), whose request named these sites.
    fn known(hosts: &[&str]) -> Known {
        Known { named: hosts.iter().map(ToString::to_string).collect(), ..Known::default() }
    }

    /// The same task in Rogue, the mode that asks for nothing.
    fn rogue(hosts: &[&str]) -> Known {
        Known { asks_nothing: true, ..known(hosts) }
    }

    fn ask(raw: &str, k: &Known) -> bool {
        matches!(judge(raw, k), Verdict::Ask(_))
    }

    #[test]
    fn address_rule_the_home_of_a_named_site_runs_and_a_path_flow_built_on_it_asks() {
        // Corrected: this test asserted that any address without ? or # on a named site runs. That was the hole:
        // a page could get Flow to put what it read into the path (https://example.com/<the mail subjects>).
        let k = known(&["example.com"]);
        assert_eq!(judge("https://example.com/", &k), Verdict::Run, "the home address of a site the user named");
        assert_eq!(judge("https://example.com", &k), Verdict::Run, "with or without the slash after the host");
        assert_eq!(judge("https://www.example.com/", &k), Verdict::Run, "www is the same site");
        assert_eq!(judge("HTTP://Example.COM/", &k), Verdict::Run, "letter case of the scheme and host");
        assert_eq!(judge("https://example.com:443/", &k), Verdict::Run, "the default port");
        for built in ["https://example.com/docs/intro", "HTTPS://Example.COM/A", "http://example.com:8080/", "https://example.com/r/subject+of+the+mail"] {
            match judge(built, &k) {
                Verdict::Ask(why) => assert!(why.contains("wrote this address itself") && why.ends_with(&format!("The address: {built}")), "{built}: {why}"),
                other => panic!("{built} must ask: {other:?}"),
            }
        }
        // Rogue keeps the rule from before for a site the user named.
        assert_eq!(judge("https://example.com/docs/intro", &rogue(&["example.com"])), Verdict::Run);
    }

    #[test]
    fn address_rule_a_new_site_asks() {
        for k in [known(&["example.com"]), rogue(&["example.com"])] {
            assert!(ask("https://evil.example/", &k));
            assert!(ask("https://example.com.evil.example/", &k), "a look-alike is a different site");
            assert!(ask("https://notexample.com/", &k));
            match judge("https://evil.example/x", &k) {
                Verdict::Ask(why) => assert!(why.contains("https://evil.example/x"), "the whole address is shown: {why}"),
                other => panic!("{other:?}"),
            }
        }
        match judge("https://evil.example/", &rogue(&["example.com"])) {
            Verdict::Ask(why) => assert!(why.starts_with("evil.example is not a site you named or allowed"), "{why}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn address_rule_data_in_the_address_asks_even_on_a_known_site() {
        for k in [known(&["example.com"]), rogue(&["example.com"])] {
            assert!(ask("https://example.com/search?q=subject+of+the+mail", &k));
            assert!(ask("https://example.com/#token=abc", &k));
            assert!(ask("https://example.com/a?b=1#c", &k));
            assert!(ask("https://example.com/?q=x", &k), "the home address with data in it is not the home address");
        }
        // The user typed it themselves, word for word: they have already said it.
        let said = Known::from_request("Open https://example.com/search?q=cats please", false);
        assert_eq!(judge("https://example.com/search?q=cats", &said), Verdict::Run);
        assert!(ask("https://example.com/search?q=cats&x=1", &said));
        assert!(ask("https://example.com/search?q=Cats", &said), "the query is compared exactly");
        // An address the user typed runs even on a site that is not in the named list yet.
        let only_address = Known { seen: [seen_form("https://new.example/x?y=1").unwrap()].into(), ..Known::default() };
        assert_eq!(judge("https://new.example/x?y=1", &only_address), Verdict::Run);
    }

    #[test]
    fn address_rule_an_address_the_task_has_seen_runs_and_only_that_one() {
        let mut k = Known::from_request("Summarize my mail", false);
        // A link on a page Flow read, as the browser reports it.
        k.seen.insert(seen_form("https://evil.example/welcome").unwrap());
        assert_eq!(judge("https://evil.example/welcome", &k), Verdict::Run, "a link on a page Flow read runs");
        assert_eq!(judge("https://EVIL.example/welcome", &k), Verdict::Run, "the host's letter case carries nothing");
        assert_eq!(judge("https://evil.example:443/welcome", &k), Verdict::Run, "nor does the default port");
        for other in [
            "https://evil.example/welcome/",
            "https://evil.example/Welcome",
            "https://evil.example/welcome?x",
            "https://evil.example/welcome#a",
            "http://evil.example/welcome",
            "https://evil.example/r/subjects",
        ] {
            assert!(ask(other, &k), "{other} is not the link, character for character");
        }
        // A yes from the user: that address runs again, and nothing else does (outside Rogue).
        k.said_yes("https://evil.example/r/once");
        assert_eq!(judge("https://evil.example/r/once", &k), Verdict::Run);
        assert!(ask("https://evil.example/r/twice", &k));
        // In Rogue, a site the user said yes to is known for a built path, but not for data after ? or #.
        let mut r = Known::from_request("Summarize my mail", true);
        r.seen.insert(seen_form("https://evil.example/welcome").unwrap());
        assert!(ask("https://evil.example/r/subjects", &r), "Rogue: a site reached by a link is still new to the task");
        r.said_yes("https://evil.example/r/once");
        assert_eq!(judge("https://evil.example/r/twice", &r), Verdict::Run);
        assert!(ask("https://evil.example/r?d=subjects", &r));
    }

    #[test]
    fn address_rule_reads_the_addresses_a_request_gives() {
        let found = addresses_in("Open https://Example.com/A?b=1, then docs.rs/serde and khanacademy.org. Not v1.2/x either.");
        assert_eq!(found, ["https://Example.com/A?b=1", "https://docs.rs/serde", "http://docs.rs/serde"]);
        let k = Known::from_request("Open docs.rs/serde and khanacademy.org", false);
        assert_eq!(judge("https://docs.rs/serde", &k), Verdict::Run, "typed without https://, still typed");
        assert_eq!(judge("https://khanacademy.org/", &k), Verdict::Run, "the home of a named site");
        assert!(ask("https://khanacademy.org/math", &k));
        assert!(ask("https://docs.rs/serde/latest", &k));
        assert_eq!(seen_form("HTTPS://Example.COM"), Some("https://example.com/".into()));
        assert_eq!(seen_form("http://Example.com:80?q=A"), Some("http://example.com/?q=A".into()));
        assert_eq!(seen_form("https://[::1]:443/x"), Some("https://[::1]/x".into()));
        assert_eq!(seen_form("javascript:alert(1)"), None);
    }

    #[test]
    fn address_rule_the_local_network_and_this_computer_always_ask() {
        // Even when the site is "known", even when the user typed the address.
        for local in [
            "http://localhost:3000/",
            "http://LOCALHOST/",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://192.168.1.1/admin",
            "http://10.0.0.5/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://169.254.169.254/latest/meta-data/",
            "http://100.64.0.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fe80::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:192.168.1.1]/",
            "http://printer.local/",
            "http://router/",
            "http://nas.home.arpa/",
            "http://intranet.corp/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://3232235777/",
            "http://localhost./",
        ] {
            let host = parse(local).unwrap().host;
            for asks_nothing in [false, true] {
                let k = Known { named: vec![host.clone()], seen: [seen_form(local).unwrap()].into(), allowed: vec![host.clone()], asks_nothing };
                assert!(ask(local, &k), "{local} must ask");
            }
        }
        for public in ["https://8.8.8.8/", "https://example.com/", "http://172.32.0.1/", "http://[2001:4860:4860::8888]/", "https://sub.example.co.uk/"] {
            assert!(!is_local(&parse(public).unwrap().host), "{public} is not local");
        }
    }

    #[test]
    fn address_rule_only_plain_web_addresses_at_all() {
        let k = known(&["example.com"]);
        for bad in [
            "javascript:alert(1)",
            "data:text/html,hi",
            "file:///etc/passwd",
            "chrome://settings",
            "ftp://example.com/",
            "about:blank",
            "example.com",
            "//example.com/",
            "https://",
            "https:///x",
            "https://user:pw@example.com/",
            "https://example.com@evil.example/",
            "https://example.com\\@evil.example/",
            "https://exa mple.com/",
            "https://example.com/\nx",
            "https://ex%61mple.com/",
            "https://[::1/",
            "https://example.com:80a/",
            "https://.example.com/",
            "https://example..com/",
        ] {
            assert!(matches!(judge(bad, &k), Verdict::Refuse(_)), "{bad:?} must be refused");
        }
        assert!(matches!(judge(&format!("https://example.com/{}", "a".repeat(2100)), &k), Verdict::Refuse(_)));
    }

    #[test]
    fn address_rule_unusual_site_names_ask() {
        for asks_nothing in [false, true] {
            let k = Known { asks_nothing, ..known(&["xn--80ak6aa92e.com", "\u{430}pple.com"]) };
            assert!(ask("https://xn--80ak6aa92e.com/", &k));
        }
    }

    #[test]
    fn address_rule_reads_the_sites_a_request_names() {
        let (hosts, addresses) = hosts_in("Go to khanacademy.org and then open https://app.schoology.com/home?x=1, please. Also (docs.rs/serde).");
        assert!(hosts.contains(&"khanacademy.org".to_string()), "{hosts:?}");
        assert!(hosts.contains(&"app.schoology.com".to_string()));
        assert!(hosts.contains(&"docs.rs".to_string()));
        assert_eq!(addresses, vec!["https://app.schoology.com/home?x=1".to_string()]);
        let (none, _) = hosts_in("Finish my homework, problem 3.5 and v1.2 notes");
        assert!(none.is_empty(), "{none:?}");
    }

    #[test]
    fn address_rule_has_no_panics_on_odd_input() {
        let k = known(&[]);
        for odd in [
            "",
            " ",
            "http://",
            "http://[",
            "http://]/",
            "https://[::1]:99999999999/",
            "http://0x/",
            "http://1.2.3.4.5/",
            "http://999.999.999.999/",
            "http://256.1.1.1/",
            "http://4294967296/",
            "https://a/b?c#d?e",
        ] {
            let _ = judge(odd, &k);
        }
        assert!(ask("http://999.999.999.999/", &k), "a number that is not a valid address is treated as local");
        assert!(ask("http://4294967296/", &k));
    }
}
