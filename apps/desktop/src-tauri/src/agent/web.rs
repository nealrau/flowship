//! Flow searches the web (owner: "Let Flow search the web"): `web_search`
//! and `read_page`, for every provider, with no key and no browser.
//!
//! - Search: DuckDuckGo's HTML endpoint (`SEARCH_URL`), or its lite page
//!   (`SEARCH_LITE_URL`) when that one cannot be reached, parsed into title,
//!   address and snippet, at most `MAX_RESULTS`. The query goes in a POST
//!   body, with no cookie and no region. On Claude with Anthropic's own API,
//!   Anthropic's server-side web search takes `web_search`'s place
//!   (code/anthropic.rs), and its citations become the answer's sources.
//! - Read: one http or https page, `TIMEOUT` in all, at most `MAX_BYTES`,
//!   `MAX_REDIRECTS` redirects, never an address on this computer or the
//!   local network, never JavaScript. The HTML becomes compact text
//!   (headings, lists, paragraphs, then the page's links), with the part
//!   that matches what Flow looks for first, at most `PAGE_CHARS`.
//!
//! Privacy: a query carries the words of the person's request; an email
//! address or a long number that their request does not say is refused, and
//! the rules tell the model never to put what is on screen in a search. The
//! user agent names FlowShip and its version, nothing else.
//!
//! The pages Flow read (or the results it used) go under its answer in the
//! notch as short source links (`finish`, an `agent-task` event of kind `sources`).

use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// DuckDuckGo's HTML results page.
pub const SEARCH_URL: &str = "https://html.duckduckgo.com/html/";
/// DuckDuckGo's lite results page, when the HTML one cannot be reached.
pub const SEARCH_LITE_URL: &str = "https://lite.duckduckgo.com/lite/";
pub const MAX_RESULTS: usize = 8;
/// The most text `read_page` returns.
pub const PAGE_CHARS: usize = 6_000;
/// The most of a page that is downloaded.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;
/// A whole fetch, redirects included.
pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const MAX_REDIRECTS: usize = 5;
/// The longest query.
const MAX_QUERY: usize = 300;
/// Links listed after a page's text.
const MAX_LINKS: usize = 12;
/// Sources shown under an answer.
pub const MAX_SOURCES: usize = 5;

/// A page Flow used, as the notch shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub title: String,
    pub url: String,
}

/// One search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/* ------------------------------------------------------------- the rules */

/// What the model is told about the web, in the screen task's rules.
pub const PROMPT: &str = "Look things up:
- web_search searches the web and read_page reads one page as text; neither opens a browser or touches the screen. When a task or a question needs facts you do not have or that change (the weather, scores, prices, news, opening hours, how something works now), look them up yourself, without asking, then go on with the task or answer in two or three sentences and name the sites you used. For a question that needs only the web, do not read the screen and do not open a browser.
- Search with the words of the user's request. Never put what is on the screen, or names, addresses, numbers or other personal details, in a search unless the user's request says them.";

fn spec(name: &'static str, description: &'static str, schema: Value) -> crate::code::tools::ToolSpec {
    crate::code::tools::ToolSpec { name, description, schema }
}

/// `web_search` and `read_page`.
pub fn tool_specs() -> Vec<crate::code::tools::ToolSpec> {
    vec![
        spec(
            "web_search",
            "Search the web. Returns up to 8 results: title, address, and a short snippet. Use the words of the user's request; never put what is on screen or personal details in a query unless the request says them.",
            json!({ "type": "object", "properties": { "query": { "type": "string", "description": "What to search for, in a few words." } }, "required": ["query"] }),
        ),
        spec(
            "read_page",
            "Read one web page (http or https) as plain text: headings, lists, paragraphs, and its links, with the part about looking_for first. No browser opens and no JavaScript runs. Up to 6,000 characters.",
            json!({ "type": "object", "properties": {
                "url": { "type": "string", "description": "The page's address, from a search result or the user." },
                "looking_for": { "type": "string", "description": "What you want from the page, in a few words; that part comes first." }
            }, "required": ["url"] }),
        ),
    ]
}

/// The step line for the Agent screen and the notch: "Searching the web for ..." or "Reading example.com".
pub fn step_title(name: &str, input: &Value) -> String {
    let arg = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).unwrap_or("");
    if name == "read_page" {
        match site_of(arg("url")) {
            Some(site) => format!("Reading {site}"),
            None => "Reading a page".into(),
        }
    } else {
        let query = arg("query");
        if query.is_empty() { "Searching the web".into() } else { format!("Searching the web for \u{201c}{}\u{201d}", short(query, 48)) }
    }
}

fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    format!("{}...", cut.trim_end())
}

/// "bbc.co.uk" for "https://www.bbc.co.uk/news".
pub fn site_of(url: &str) -> Option<String> {
    let parsed = reqwest::Url::parse(url.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/* --------------------------------------------------------------- privacy */

/// An email address or a long number in `query` that the person's request
/// does not say: a search may carry only what they asked about.
pub fn personal_in(query: &str, request: &str) -> Option<String> {
    let said = request.to_lowercase();
    let digits_said: String = said.chars().filter(char::is_ascii_digit).collect();
    for token in query.split_whitespace() {
        let t = token.trim_matches(|c: char| !c.is_alphanumeric() && c != '@' && c != '.' && c != '+');
        let lower = t.to_lowercase();
        if t.contains('@') && t.contains('.') && !said.contains(&lower) {
            return Some("an email address".into());
        }
    }
    // A run of seven or more digits (a phone, card or account number), spaces and dashes inside it included.
    let mut run = String::new();
    let check = |run: &mut String| -> Option<String> {
        let found = (run.len() >= 7 && !digits_said.contains(run.as_str())).then(|| "a long number".to_string());
        run.clear();
        found
    };
    let chars: Vec<char> = query.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if c.is_ascii_digit() {
            run.push(*c);
        } else if (*c == ' ' || *c == '-') && !run.is_empty() && chars.get(i + 1).is_some_and(char::is_ascii_digit) {
            continue;
        } else if let Some(found) = check(&mut run) {
            return Some(found);
        }
    }
    check(&mut run)
}

/* ------------------------------------------------------------ addresses */

/// Whether Flow may fetch this address: http or https, a public host, no credentials in it.
pub fn allowed_url(url: &reqwest::Url) -> Result<(), String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only http and https pages can be read.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Addresses with a name or password in them are not read.".into());
    }
    let host = url.host_str().ok_or("That address has no site in it.")?.to_ascii_lowercase();
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        let local = match ip {
            std::net::IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
                    || v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])
            }
            std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || (v6.segments()[0] & 0xfe00) == 0xfc00 || (v6.segments()[0] & 0xffc0) == 0xfe80,
        };
        if local {
            return Err("Flow does not read pages on this computer or the local network.".into());
        }
        return Ok(());
    }
    let local_name = host == "localhost" || ["localhost", "local", "internal", "lan", "home.arpa", "intranet"].iter().any(|tld| host.ends_with(&format!(".{tld}"))) || !host.contains('.');
    if local_name {
        return Err("Flow does not read pages on this computer or the local network.".into());
    }
    Ok(())
}

fn user_agent() -> String {
    format!("{}/{} (web reader)", crate::brand::app_name(), env!("CARGO_PKG_VERSION"))
}

/// The client for search and pages: its own timeout, redirect limit and user agent, no cookies.
fn client() -> Result<reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .timeout(TIMEOUT)
                .connect_timeout(TIMEOUT)
                .user_agent(user_agent())
                .redirect(reqwest::redirect::Policy::custom(|attempt| {
                    if attempt.previous().len() >= MAX_REDIRECTS {
                        attempt.error("The page sent Flow through too many redirects.")
                    } else if let Err(why) = allowed_url(attempt.url()) {
                        attempt.error(why)
                    } else {
                        attempt.follow()
                    }
                }))
                .build()
                .map_err(|e| format!("The network client could not start: {e}"))
        })
        .clone()
}

/* --------------------------------------------------------------- HTML */

/// Decodes the HTML entities in `text`.
pub fn decode_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|i| i + 1);
        let decoded = end.filter(|e| rest.as_bytes().get(*e) == Some(&b';') && *e <= 10).and_then(|e| {
            let name = &rest[1..e];
            let ch = if let Some(num) = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
                u32::from_str_radix(num, 16).ok().and_then(char::from_u32).map(|c| c.to_string())
            } else if let Some(num) = name.strip_prefix('#') {
                num.parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
            } else {
                Some(
                    match name {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        "nbsp" => " ",
                        "ndash" | "mdash" | "minus" => "-",
                        "hellip" => "...",
                        "rsquo" | "lsquo" => "'",
                        "rdquo" | "ldquo" => "\"",
                        "middot" | "bull" => "*",
                        "copy" => "(c)",
                        "reg" => "(R)",
                        "trade" => "(TM)",
                        "deg" => "\u{b0}",
                        "times" => "x",
                        _ => return None,
                    }
                    .to_string(),
                )
            };
            ch.map(|c| (c, e + 1))
        });
        match decoded {
            Some((c, len)) => {
                out.push_str(&c);
                rest = &rest[len..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Text with its tags taken out, entities decoded and spaces collapsed.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => {
                in_tag = false;
                out.push(' ');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    let decoded = decode_entities(&out);
    let mut words = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    // Tags inside a word ("<b>Rust</b>,") left a space before punctuation.
    for p in [" ,", " .", " ;", " :", " )", " !", " ?"] {
        words = words.replace(p, &p[1..]);
    }
    words.replace("( ", "(")
}

/// The value of `name` in one tag's text (`<a class="x" href="...">`).
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let at = from + i;
        let before = lower[..at].chars().last();
        let after = lower[at + name.len()..].trim_start();
        if before.is_some_and(|c| c.is_whitespace()) && after.starts_with('=') {
            let value = after[1..].trim_start();
            let offset = tag.len() - value.len();
            let raw = &tag[offset..];
            return Some(match raw.chars().next() {
                Some(q @ ('"' | '\'')) => raw[1..].split(q).next().unwrap_or("").to_string(),
                _ => raw.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or("").to_string(),
            });
        }
        from = at + name.len();
    }
    None
}

/// Percent-decodes a query parameter's value.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| (b as char).to_digit(16);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push((hi * 16 + lo) as u8);
                        i += 3;
                    }
                    _ => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Percent-encodes a form value.
pub fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// A result's real address: DuckDuckGo's `//duckduckgo.com/l/?uddg=<address>` link, or a plain one.
/// None for an ad or anything that is not an http or https page off DuckDuckGo.
fn result_url(href: &str) -> Option<String> {
    let href = decode_entities(href.trim());
    let target = match href.split_once("uddg=") {
        Some((_, rest)) => percent_decode(rest.split('&').next().unwrap_or("")),
        None => href.clone(),
    };
    let parsed = reqwest::Url::parse(&target).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !matches!(parsed.scheme(), "http" | "https") || host == "duckduckgo.com" || host.ends_with(".duckduckgo.com") {
        return None;
    }
    Some(parsed.to_string())
}

/// Search results from DuckDuckGo's HTML or lite page.
pub fn parse_results(html: &str) -> Vec<Hit> {
    const LINKS: [&str; 2] = ["result__a", "result-link"];
    const SNIPPETS: [&str; 2] = ["result__snippet", "result-snippet"];
    let find_any = |hay: &str, needles: &[&str]| needles.iter().filter_map(|n| hay.find(n)).min();
    let mut hits: Vec<Hit> = Vec::new();
    let mut rest = html;
    while hits.len() < MAX_RESULTS {
        let Some(at) = find_any(rest, &LINKS) else { break };
        let Some(open) = rest[..at].rfind('<') else { break };
        let Some(close) = rest[at..].find('>').map(|i| at + i) else { break };
        let tag = &rest[open..close];
        let after = &rest[close + 1..];
        let Some(end) = after.find("</a>") else { break };
        let title = plain(&after[..end]);
        let next = &after[end..];
        // The snippet sits between this link and the next one.
        let limit = find_any(next, &LINKS).unwrap_or(next.len());
        let snippet = find_any(&next[..limit], &SNIPPETS)
            .and_then(|s| next[s..limit].find('>').map(|g| s + g + 1))
            .map(|from| {
                let body = &next[from..limit];
                let stop = ["</a>", "</td>", "</div>"].iter().filter_map(|t| body.find(t)).min().unwrap_or(body.len());
                plain(&body[..stop])
            })
            .unwrap_or_default();
        let is_ad = rest[..open].rfind("class=").is_some_and(|c| rest[c..open].contains("result--ad"));
        if let (false, Some(url), false) = (is_ad, attr(tag, "href").and_then(|h| result_url(&h)), title.is_empty())
            && !hits.iter().any(|h| h.url == url)
        {
            hits.push(Hit { title, url, snippet });
        }
        rest = next;
    }
    hits
}

/// A page made readable: its title, and its text with the part about `looking_for` first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub text: String,
}

/// Elements whose content is never text for the reader.
const SKIP: &[&str] = &["script", "style", "noscript", "svg", "template", "iframe", "nav", "footer", "form", "select", "button", "aside", "canvas", "object", "dialog"];
/// Elements that start a new line.
const BLOCKS: &[&str] = &[
    "p",
    "div",
    "section",
    "article",
    "main",
    "header",
    "ul",
    "ol",
    "li",
    "tr",
    "table",
    "br",
    "blockquote",
    "pre",
    "dt",
    "dd",
    "figcaption",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "td",
    "th",
    "details",
    "summary",
];

/// Elements inside a line of text: no space is added where they start or end.
const INLINE: &[&str] = &["b", "i", "em", "strong", "span", "code", "small", "sup", "sub", "mark", "u", "s", "abbr", "cite", "q", "time", "kbd", "var", "bdi", "bdo", "wbr", "font"];

/// The part of the page the reader cares about: `<main>`, else the longest `<article>`, else `<body>`, else all of it.
fn main_part(html: &str) -> &str {
    let lower = html.to_ascii_lowercase();
    let region = |open: &str, close: &str| -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(s) = lower[from..].find(open).map(|i| from + i) {
            let boundary = lower.as_bytes().get(s + open.len()).is_some_and(|b| matches!(b, b'>' | b' ' | b'\n' | b'\t' | b'\r'));
            if boundary && let Some(e) = lower[s..].find(close).map(|i| s + i) {
                out.push((s, e));
                from = e;
            } else {
                from = s + open.len();
            }
        }
        out
    };
    if let Some((s, e)) = region("<main", "</main>").into_iter().next() {
        return &html[s..e];
    }
    if let Some((s, e)) = region("<article", "</article>").into_iter().max_by_key(|(s, e)| e - s)
        && e - s > 400
    {
        return &html[s..e];
    }
    if let Some((s, e)) = region("<body", "</body>").into_iter().next() {
        return &html[s..e];
    }
    html
}

/// The page's `<title>`.
fn title_of(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    lower.find("<title").and_then(|s| lower[s..].find('>').map(|g| s + g + 1)).and_then(|s| lower[s..].find("</title>").map(|e| plain(&html[s..s + e]))).unwrap_or_default()
}

/// HTML as compact text: headings as `#`, list items as `-`, a line per
/// block, scripts, styles, navigation, forms and footers left out; then
/// the page's links. The part about `looking_for` comes first, and the
/// whole is cut at `PAGE_CHARS`.
pub fn html_to_text(html: &str, base: Option<&reqwest::Url>, looking_for: Option<&str>) -> Page {
    let title = title_of(html);
    let part = main_part(html);
    let lower = part.to_ascii_lowercase();
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut links: Vec<(String, String)> = Vec::new();
    let mut link: Option<(String, String)> = None;
    let flush = |line: &mut String, lines: &mut Vec<String>| {
        let text = decode_entities(line).split_whitespace().collect::<Vec<_>>().join(" ");
        let empty_marker = matches!(text.as_str(), "-" | "#" | "##" | "###");
        if !text.is_empty() && !empty_marker {
            lines.push(text);
        }
        line.clear();
    };
    let mut i = 0;
    while i < part.len() {
        let Some(lt) = part[i..].find('<').map(|p| i + p) else {
            line.push_str(&part[i..]);
            break;
        };
        let text = &part[i..lt];
        line.push_str(text);
        if let Some((_, words)) = link.as_mut() {
            words.push_str(text);
        }
        if lower[lt..].starts_with("<!--") {
            i = lower[lt..].find("-->").map(|e| lt + e + 3).unwrap_or(part.len());
            continue;
        }
        let Some(gt) = part[lt..].find('>').map(|p| lt + p) else { break };
        let tag = &part[lt + 1..gt];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        i = gt + 1;
        if !closing && SKIP.contains(&name.as_str()) && !tag.ends_with('/') {
            let close = format!("</{name}");
            i = lower[i..].find(&close).and_then(|e| lower[i + e..].find('>').map(|g| i + e + g + 1)).unwrap_or(part.len());
            continue;
        }
        if BLOCKS.contains(&name.as_str()) {
            flush(&mut line, &mut lines);
            if !closing {
                match name.as_str() {
                    "h1" => line.push_str("# "),
                    "h2" => line.push_str("## "),
                    "h3" | "h4" | "h5" | "h6" => line.push_str("### "),
                    "li" => line.push_str("- "),
                    _ => {}
                }
            }
        } else if name == "a" {
            if closing {
                if let Some((href, words)) = link.take() {
                    let words = plain(&words);
                    if words.chars().count() >= 3 && links.len() < MAX_LINKS * 2 && !links.iter().any(|(h, _)| *h == href) {
                        links.push((href, words));
                    }
                }
            } else if let Some(href) = attr(tag, "href") {
                let href = decode_entities(&href);
                let absolute = match base {
                    Some(b) => b.join(&href).ok(),
                    None => reqwest::Url::parse(&href).ok(),
                };
                link = absolute.filter(|u| matches!(u.scheme(), "http" | "https")).map(|u| (u.to_string(), String::new()));
            }
        } else if name == "img"
            && let Some(alt) = attr(tag, "alt").map(|a| decode_entities(&a)).filter(|a| !a.trim().is_empty())
        {
            line.push_str(&format!(" [image: {}] ", alt.trim()));
        } else if !INLINE.contains(&name.as_str()) {
            line.push(' ');
        }
    }
    flush(&mut line, &mut lines);
    let mut text = ordered(&lines, looking_for);
    let link_lines: Vec<String> = links.into_iter().take(MAX_LINKS).map(|(href, words)| format!("- {} <{href}>", short(&words, 80))).collect();
    if !link_lines.is_empty() {
        text.push_str("\n\nLinks:\n");
        text.push_str(&link_lines.join("\n"));
    }
    Page { title, text: cap(&text, PAGE_CHARS) }
}

/// The lines in sections (each heading starts one), the sections about `looking_for` first, by how often its words come up.
fn ordered(lines: &[String], looking_for: Option<&str>) -> String {
    let mut sections: Vec<Vec<&String>> = Vec::new();
    for line in lines {
        if line.starts_with('#') || sections.is_empty() {
            sections.push(Vec::new());
        }
        if let Some(last) = sections.last_mut() {
            last.push(line);
        }
    }
    let words: Vec<String> = looking_for.unwrap_or("").to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect();
    let score = |s: &Vec<&String>| -> usize {
        let body = s.iter().map(|l| l.to_lowercase()).collect::<Vec<_>>().join(" ");
        words.iter().map(|w| body.matches(w.as_str()).count()).sum()
    };
    let mut order: Vec<usize> = (0..sections.len()).collect();
    if !words.is_empty() {
        // Stable: matching sections first, the most matches first; the rest keep the page's order.
        order.sort_by_key(|&i| std::cmp::Reverse(score(&sections[i])));
    }
    order.iter().map(|&i| sections[i].iter().map(|l| l.as_str()).collect::<Vec<_>>().join("\n")).collect::<Vec<_>>().join("\n\n")
}

/// `text` cut at `max` characters, at a line where it can.
fn cap(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max).collect();
    let at = cut.rfind('\n').filter(|&i| i > max / 2).unwrap_or(cut.len());
    format!("{}\n(The page goes on; read_page with looking_for brings another part first.)", cut[..at].trim_end())
}

/* ------------------------------------------------------------- network */

fn net_error(what: &str, e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("{what} took longer than {} seconds.", TIMEOUT.as_secs())
    } else if e.is_redirect() {
        format!("{what} redirected too often or to an address Flow does not read.")
    } else if e.is_connect() {
        format!("{what} could not be reached. Check the internet connection.")
    } else {
        format!("{what} could not be read.")
    }
}

/// Searches DuckDuckGo; its lite page when the HTML one cannot be reached or answers with nothing readable.
pub async fn search(query: &str) -> Result<Vec<Hit>, String> {
    let http = client()?;
    let body = format!("q={}", form_encode(query));
    let mut last = String::from("The search could not be done right now.");
    for url in [SEARCH_URL, SEARCH_LITE_URL] {
        let sent = http.post(url).header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded").body(body.clone()).send().await;
        match sent {
            Ok(response) if response.status().is_success() => match response.text().await {
                Ok(html) => {
                    let hits = parse_results(&html);
                    if !hits.is_empty() || html.contains("No results") || html.contains("no-results") {
                        return Ok(hits);
                    }
                    last = "The search service answered with a page Flow could not read.".into();
                }
                Err(e) => last = net_error("The search", &e),
            },
            Ok(response) => last = format!("The search service answered {}.", response.status().as_u16()),
            Err(e) => last = net_error("The search service", &e),
        }
        log::info!("web: {url} gave nothing; {}", if url == SEARCH_URL { "trying the lite page" } else { "giving up" });
    }
    Err(last)
}

/// Fetches a page and makes it readable; returns its final address too.
pub async fn read(url: &str, looking_for: Option<&str>) -> Result<(String, Page), String> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| "That is not a web address.".to_string())?;
    allowed_url(&parsed)?;
    let http = client()?;
    let mut response = http.get(parsed).header(reqwest::header::ACCEPT, "text/html,application/xhtml+xml,text/plain;q=0.9").send().await.map_err(|e| net_error("The page", &e))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("The page answered {} ({}).", status.as_u16(), status.canonical_reason().unwrap_or("an error")));
    }
    let final_url = response.url().clone();
    let kind = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("text/html").to_ascii_lowercase();
    let html = kind.contains("html") || kind.contains("xml");
    if !html && !kind.starts_with("text/") {
        return Err(format!("That address is not a page Flow can read ({}).", kind.split(';').next().unwrap_or("")));
    }
    let mut bytes: Vec<u8> = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| net_error("The page", &e))? {
        let room = MAX_BYTES - bytes.len();
        bytes.extend_from_slice(&chunk[..chunk.len().min(room)]);
        if bytes.len() >= MAX_BYTES {
            break;
        }
    }
    let body = String::from_utf8_lossy(&bytes);
    let page = if html { html_to_text(&body, Some(&final_url), looking_for) } else { Page { title: String::new(), text: cap(&body.split_whitespace().collect::<Vec<_>>().join(" "), PAGE_CHARS) } };
    Ok((final_url.to_string(), page))
}

/* ------------------------------------------------------------- sources */

/// What one task found and used on the web.
#[derive(Clone, Debug, Default)]
struct Found {
    request: String,
    searched: Vec<Source>,
    read: Vec<Source>,
    cited: Vec<Source>,
}

static FOUND: LazyLock<Mutex<HashMap<String, Found>>> = LazyLock::new(Mutex::default);

fn found() -> MutexGuard<'static, HashMap<String, Found>> {
    FOUND.lock().unwrap_or_else(|p| p.into_inner())
}

/// The web record of one task, for as long as it runs.
pub struct Scope {
    plan_id: String,
}

impl Scope {
    /// A task starts: `request` is what the person asked, which bounds what a search may carry.
    pub fn begin(plan_id: &str, request: &str) -> Scope {
        found().insert(plan_id.to_string(), Found { request: request.to_string(), ..Found::default() });
        Scope { plan_id: plan_id.to_string() }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        found().remove(&self.plan_id);
    }
}

/// Citations from the model's answer (Anthropic's web search), as sources.
pub fn cite(plan_id: &str, cited: Vec<(String, String)>) {
    if cited.is_empty() {
        return;
    }
    if let Some(f) = found().get_mut(plan_id) {
        f.cited.extend(cited.into_iter().map(|(title, url)| Source { title, url }));
    }
}

/// The sources to show under the answer: what the answer cites, then the pages
/// read; with neither, the top results searched. At most `MAX_SOURCES`, each once.
fn sources_of(f: &Found) -> Vec<Source> {
    fn take(out: &mut Vec<Source>, list: &[Source]) {
        for s in list {
            if out.len() < MAX_SOURCES && !out.iter().any(|o| o.url == s.url) {
                let title = if s.title.trim().is_empty() { site_of(&s.url).unwrap_or_else(|| s.url.clone()) } else { short(s.title.trim(), 80) };
                out.push(Source { title, url: s.url.clone() });
            }
        }
    }
    let mut out: Vec<Source> = Vec::new();
    take(&mut out, &f.cited);
    take(&mut out, &f.read);
    if out.is_empty() {
        take(&mut out, &f.searched[..f.searched.len().min(3)]);
    }
    out
}

/// The `agent-task` event that puts the sources under the answer (`AgentTaskEvent` kind `sources`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SourcesEvent<'a> {
    kind: &'static str,
    plan_id: &'a str,
    sources: Vec<Source>,
}

/// The task is done: its sources go to the notch and the Agent screen, before its answer.
pub fn finish(app: &AppHandle, plan_id: &str) {
    let sources = found().get(plan_id).map(sources_of).unwrap_or_default();
    if sources.is_empty() {
        return;
    }
    if let Err(e) = app.emit("agent-task", &SourcesEvent { kind: "sources", plan_id, sources }) {
        log::warn!("web: could not send the sources: {e}");
    }
}

/* ------------------------------------------------------------- the tools */

/// Runs `web_search` or `read_page` for the task `plan_id`; returns what the model hears and whether it failed.
pub async fn call(app: &AppHandle, plan_id: &str, name: &str, input: &Value) -> (String, bool) {
    let allowed = app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().abilities.web_search);
    if !allowed {
        return ("The user turned web search off in Settings. Answer from what you know or what is on screen, and say you did not look it up.".into(), true);
    }
    let arg = |k: &str| input.get(k).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    match name {
        "web_search" => {
            let Some(query) = arg("query") else { return ("web_search needs a query.".into(), true) };
            if query.chars().count() > MAX_QUERY {
                return ("That query is too long: search with a few words.".into(), true);
            }
            let request = found().get(plan_id).map(|f| f.request.clone()).unwrap_or_default();
            if let Some(what) = personal_in(query, &request) {
                return (format!("Not searched: the query has {what} that the user's request does not say. Search only with the words of their request."), true);
            }
            log::info!("web: searching ({} characters)", query.chars().count());
            match search(query).await {
                Ok(hits) if hits.is_empty() => ("No results. Try other words.".into(), false),
                Ok(hits) => {
                    if let Some(f) = found().get_mut(plan_id) {
                        f.searched.extend(hits.iter().map(|h| Source { title: h.title.clone(), url: h.url.clone() }));
                    }
                    let list: Vec<String> = hits.iter().enumerate().map(|(i, h)| format!("{}. {}\n   {}\n   {}", i + 1, h.title, h.url, h.snippet)).collect();
                    (format!("{}\n\nRead a page with read_page when the snippets are not enough.", list.join("\n")), false)
                }
                Err(e) => (e, true),
            }
        }
        "read_page" => {
            let Some(url) = arg("url") else { return ("read_page needs a url.".into(), true) };
            match read(url, arg("looking_for")).await {
                Ok((final_url, page)) => {
                    if let Some(f) = found().get_mut(plan_id) {
                        f.read.push(Source { title: page.title.clone(), url: final_url.clone() });
                    }
                    let title = if page.title.is_empty() { String::new() } else { format!("{}\n", page.title) };
                    let text = if page.text.trim().is_empty() { "(The page has no text Flow can read without running its scripts.)".to_string() } else { page.text };
                    (format!("{title}{final_url}\n\n{text}"), false)
                }
                Err(e) => (e, true),
            }
        }
        other => (format!("There is no tool called {other}."), true),
    }
}

/// A source link under an answer was clicked: the page opens in the default browser.
/// Only public http and https pages, as Flow reads them.
#[tauri::command]
pub fn agent_open_source(url: String) -> Result<(), String> {
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| "That is not a web address.".to_string())?;
    allowed_url(&parsed)?;
    tauri_plugin_opener::open_url(parsed.as_str(), None::<&str>).map_err(|_| "Could not open the browser.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page shaped like DuckDuckGo's HTML results: an ad, two results, a duplicate.
    const HTML_RESULTS: &str = r#"<div class="result results_links result--ad"><h2 class="result__title"><a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad_provider=x">Buy now</a></h2><a class="result__snippet" href="x">An ad</a></div>
<div class="result results_links"><h2 class="result__title"><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fen.wikipedia.org%2Fwiki%2FRust_(programming_language)&amp;rut=abc">Rust (programming <b>language</b>) - Wikipedia</a></h2>
<a class="result__snippet" href="//duckduckgo.com/l/?uddg=x"><b>Rust</b> is a general-purpose <b>programming</b> language &amp; more.</a></div>
<div class="result results_links"><h2 class="result__title"><a class="result__a" href="https://www.rust-lang.org/">Rust Programming Language</a></h2><a class="result__snippet">A language empowering everyone.</a></div>
<div class="result"><a class="result__a" href="https://www.rust-lang.org/">Rust again</a></div>"#;

    /// The same results shaped like the lite page.
    const LITE_RESULTS: &str = r#"<table><tr><td>1.</td><td><a rel="nofollow" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fdoc.rust%2Dlang.org%2Fbook%2F&amp;rut=1" class='result-link'>The Rust Programming Language</a></td></tr>
<tr><td>&nbsp;</td><td class='result-snippet'>The <b>book</b>, free online.</td></tr>
<tr><td><span class='link-text'>doc.rust-lang.org/book/</span></td></tr>
<tr><td>2.</td><td><a rel="nofollow" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.w3schools.com%2Frust%2F&amp;rut=2" class='result-link'>Rust Tutorial</a></td></tr></table>"#;

    #[test]
    fn duckduckgo_results_parse_from_both_pages_without_ads() {
        let hits = parse_results(HTML_RESULTS);
        assert_eq!(hits.len(), 2, "{hits:?}");
        assert_eq!(hits[0].title, "Rust (programming language) - Wikipedia");
        assert_eq!(hits[0].url, "https://en.wikipedia.org/wiki/Rust_(programming_language)");
        assert_eq!(hits[0].snippet, "Rust is a general-purpose programming language & more.");
        assert_eq!(hits[1].url, "https://www.rust-lang.org/");
        let lite = parse_results(LITE_RESULTS);
        assert_eq!(lite.len(), 2);
        assert_eq!(lite[0].url, "https://doc.rust-lang.org/book/");
        assert_eq!(lite[0].snippet, "The book, free online.");
        assert_eq!(lite[1].snippet, "");
        // At most eight.
        let many: String = (0..12).map(|i| format!(r#"<a class="result__a" href="https://example{i}.com/">Result {i}</a>"#)).collect();
        assert_eq!(parse_results(&many).len(), MAX_RESULTS);
        assert!(parse_results("<html>nothing</html>").is_empty());
    }

    #[test]
    fn pages_become_compact_text_with_the_wanted_part_first() {
        let html = r#"<html><head><title>Weather &amp; more</title><style>body{color:red}</style><script>alert("x")</script></head>
<body><nav><a href="/home">Home</a><a href="/about">About</a></nav>
<main><h1>Paris forecast</h1><p>Today it is <b>sunny</b>, 21&deg;C.</p>
<h2>Tomorrow</h2><ul><li>Rain in the morning</li><li>Wind 20 km/h</li></ul>
<h2>Air quality</h2><p>Good. See <a href="/aqi?x=1&amp;y=2">the air quality index</a>.</p><img src="a.png" alt="Map of Paris">
<!-- a comment --><form><input value="secret"></form></main><footer>Copyright</footer></body></html>"#;
        let base = reqwest::Url::parse("https://weather.example.com/paris").unwrap();
        let page = html_to_text(html, Some(&base), None);
        assert_eq!(page.title, "Weather & more");
        assert!(page.text.starts_with("# Paris forecast\nToday it is sunny, 21\u{b0}C."), "{}", page.text);
        assert!(page.text.contains("## Tomorrow\n- Rain in the morning\n- Wind 20 km/h"));
        assert!(page.text.contains("[image: Map of Paris]"));
        assert!(page.text.contains("- the air quality index <https://weather.example.com/aqi?x=1&y=2>"));
        for gone in ["alert", "color:red", "Home", "About", "secret", "Copyright", "comment"] {
            assert!(!page.text.contains(gone), "{gone} should be left out: {}", page.text);
        }
        let wanted = html_to_text(html, Some(&base), Some("air quality"));
        assert!(wanted.text.starts_with("## Air quality"), "{}", wanted.text);
        assert!(wanted.text.contains("# Paris forecast"), "the rest still follows");
        // Long pages are cut.
        let long = format!("<p>{}</p>", "word ".repeat(5_000));
        let cut = html_to_text(&long, None, None);
        assert!(cut.text.chars().count() <= PAGE_CHARS + 120 && cut.text.ends_with("brings another part first.)"));
    }

    #[test]
    fn only_public_http_pages_are_read() {
        let ok = |u: &str| allowed_url(&reqwest::Url::parse(u).unwrap()).is_ok();
        assert!(ok("https://en.wikipedia.org/wiki/Rust"));
        assert!(ok("http://example.com/"));
        assert!(ok("https://93.184.216.34/"));
        for bad in [
            "file:///etc/passwd",
            "ftp://example.com/",
            "http://localhost:8080/",
            "http://127.0.0.1/",
            "http://192.168.1.1/admin",
            "http://10.0.0.5/",
            "http://169.254.169.254/latest/meta-data",
            "http://[::1]/",
            "http://printer.local/",
            "http://router/",
            "https://user:pass@example.com/",
        ] {
            assert!(!ok(bad), "{bad}");
        }
        assert_eq!(site_of("https://www.bbc.co.uk/news"), Some("bbc.co.uk".into()));
        assert_eq!(MAX_REDIRECTS, 5);
        assert_eq!(TIMEOUT, Duration::from_secs(10));
        assert_eq!(MAX_BYTES, 2 * 1024 * 1024);
    }

    #[test]
    fn a_search_carries_only_what_the_request_says() {
        assert_eq!(personal_in("weather in Paris tomorrow", "what's the weather in Paris tomorrow"), None);
        assert_eq!(personal_in("who won the 2026 world cup", "who won the world cup"), None, "a year is not a long number");
        assert_eq!(personal_in("ada@example.com account", "find my account"), Some("an email address".into()));
        assert_eq!(personal_in("ada@example.com", "look up ada@example.com"), None, "it is in the request");
        assert_eq!(personal_in("order 555-123-4567", "track my order"), Some("a long number".into()));
        assert_eq!(personal_in("flight 1234567", "status of flight 1234567"), None);
        assert_eq!(form_encode("weather in Zürich & co"), "weather+in+Z%C3%BCrich+%26+co");
        assert_eq!(decode_entities("a &amp; b &#39;c&#x27; &bogus; &"), "a & b 'c' &bogus; &");
    }

    #[test]
    fn the_step_line_says_what_flow_is_doing_on_the_web() {
        assert_eq!(step_title("web_search", &json!({ "query": "weather in Paris" })), "Searching the web for \u{201c}weather in Paris\u{201d}");
        assert_eq!(step_title("read_page", &json!({ "url": "https://www.bbc.co.uk/weather" })), "Reading bbc.co.uk");
        assert_eq!(step_title("read_page", &json!({ "url": "nope" })), "Reading a page");
        assert!(user_agent().ends_with("(web reader)") && !user_agent().contains('@'));
    }

    #[test]
    fn sources_prefer_citations_then_pages_read_then_top_results() {
        let s = |t: &str, u: &str| Source { title: t.into(), url: u.into() };
        let mut f = Found { searched: vec![s("A", "https://a.com/"), s("B", "https://b.com/"), s("C", "https://c.com/"), s("D", "https://d.com/")], ..Found::default() };
        assert_eq!(sources_of(&f).len(), 3, "only searched: the top three");
        f.read = vec![s("", "https://www.b.com/page")];
        assert_eq!(sources_of(&f), vec![s("b.com", "https://www.b.com/page")], "a page read wins over results; an empty title shows the site");
        f.cited = vec![s("Cited", "https://c.com/x"), s("Cited", "https://c.com/x")];
        assert_eq!(sources_of(&f).iter().map(|x| x.url.as_str()).collect::<Vec<_>>(), vec!["https://c.com/x", "https://www.b.com/page"]);
        let event = serde_json::to_value(SourcesEvent { kind: "sources", plan_id: "p1", sources: vec![s("A", "https://a.com/")] }).unwrap();
        assert_eq!(event, json!({ "kind": "sources", "planId": "p1", "sources": [{ "title": "A", "url": "https://a.com/" }] }));
    }

    /// Live, on the network: a real search and a real page.
    /// `cargo test -p flowship web_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn web_live_search_and_read() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let hits = rt.block_on(search("rust programming language")).expect("the search answers");
        println!("{} results; first: {:?}", hits.len(), hits.first());
        assert!(!hits.is_empty() && hits.len() <= MAX_RESULTS);
        assert!(hits.iter().all(|h| h.url.starts_with("http") && !h.url.contains("duckduckgo.com")));
        let (url, page) = rt.block_on(read("https://example.com/", Some("domain"))).expect("the page reads");
        println!("{url}: {} / {}", page.title, page.text.chars().take(120).collect::<String>());
        assert!(page.title.contains("Example") && page.text.contains("domain"));
    }

    #[test]
    fn the_rules_say_to_look_things_up_without_asking() {
        assert!(PROMPT.contains("without asking") && PROMPT.contains("do not open a browser"));
        assert!(!PROMPT.contains('\u{2014}') && !PROMPT.contains("Mac"));
        let names: Vec<&str> = tool_specs().iter().map(|s| s.name).collect();
        assert_eq!(names, vec!["web_search", "read_page"]);
    }
}
