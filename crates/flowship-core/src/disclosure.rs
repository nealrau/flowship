//! Personal data and the cloud: exactly which personal items a request would send to a cloud model (idea 14). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! What Flow knows (D83) stays on the device. A request may bring along a
//! few personal items because they make a plan or a task work: lines about
//! the names it mentions ("Ashlee is a person the user knows"), the text the
//! user dictated just before the wake word and the window it went into, and
//! the paths of the folders Agent may use. When the model that gets the
//! request is in the cloud, the user is asked first, with the items in plain
//! words; on the device nothing is asked. A denial sends the request without
//! them.

use crate::known::{Known, KnownKind, Lexicon, mentions};
use std::net::{Ipv4Addr, Ipv6Addr};

/// Where a request goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// A model on this device (Flow's own, or a server at a loopback address).
    Device,
    /// A model run by a company over the internet.
    Cloud,
}

/// The host of an address: after the scheme, after any `user:pass@`, before the port and path.
pub fn host(url: &str) -> String {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = if let Some(inner) = host_port.strip_prefix('[') { inner.split(']').next().unwrap_or_default() } else { host_port.split(':').next().unwrap_or_default() };
    host.to_ascii_lowercase()
}

/// Whether a model's address is on this device: only an exact loopback host
/// (`localhost`, an IPv4 loopback address, `::1`) counts. Anything else,
/// unreadable addresses included, is the cloud.
pub fn destination(base_url: &str) -> Destination {
    let h = host(base_url);
    let loopback = h == "localhost" || h.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()) || h.parse::<Ipv6Addr>().is_ok_and(|ip| ip.is_loopback());
    if loopback { Destination::Device } else { Destination::Cloud }
}

/// What a personal item is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ItemKind {
    Known(KnownKind),
    /// Text the user dictated just before the wake word.
    Dictated,
    /// The app and window title the dictation went into.
    Window,
    /// A folder path Agent may use.
    Folder,
}

/// One personal item, by what it is and its name (the dictated text is named by a short excerpt).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Item {
    pub kind: ItemKind,
    pub name: String,
}

impl Item {
    pub fn known(k: &Known) -> Item {
        Item { kind: ItemKind::Known(k.kind), name: k.name.clone() }
    }
}

/// The known items a request mentions, each once, most certain first. Nothing else from what Flow knows.
pub fn items<'a>(request: &str, known: &'a [Known], lexicon: Option<&Lexicon>) -> Vec<&'a Known> {
    let mut out: Vec<&Known> = Vec::new();
    for k in mentions(request, known, lexicon) {
        if !out.iter().any(|o| o.kind == k.kind && o.name == k.name) {
            out.push(k);
        }
    }
    out
}

/// What the user decided about sending the items this time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed,
    Denied,
}

/// Whether to ask before a request goes out with this many items.
pub fn must_ask(destination: Destination, count: usize) -> bool {
    destination == Destination::Cloud && count > 0
}

/// Whether the items go with the request: always on the device, in the
/// cloud only when allowed (a denial or no answer keeps them back).
pub fn may_send(destination: Destination, decision: Option<Decision>) -> bool {
    matches!((destination, decision), (Destination::Device, _) | (Destination::Cloud, Some(Decision::Allowed)))
}

/// The items that go with the request.
pub fn to_send<T: Clone>(destination: Destination, items: &[T], decision: Option<Decision>) -> Vec<T> {
    if may_send(destination, decision) { items.to_vec() } else { Vec::new() }
}

fn kind_words(kind: ItemKind, many: bool) -> &'static str {
    match (kind, many) {
        (ItemKind::Known(KnownKind::Person), false) => "a person you know",
        (ItemKind::Known(KnownKind::Person), true) => "people you know",
        (ItemKind::Known(KnownKind::App), false) => "an app on this computer",
        (ItemKind::Known(KnownKind::App), true) => "apps on this computer",
        (ItemKind::Known(KnownKind::Site), false) => "a site you visit",
        (ItemKind::Known(KnownKind::Site), true) => "sites you visit",
        (ItemKind::Known(KnownKind::Place), false) => "a folder of yours",
        (ItemKind::Known(KnownKind::Place), true) => "folders of yours",
        (ItemKind::Known(KnownKind::Word), false) => "a name you use",
        (ItemKind::Known(KnownKind::Word), true) => "names you use",
        (ItemKind::Dictated, _) => "what you just dictated",
        (ItemKind::Window, _) => "the window it went into",
        (ItemKind::Folder, false) => "a folder Flow may use",
        (ItemKind::Folder, true) => "folders Flow may use",
    }
}

const ORDER: [ItemKind; 8] = [
    ItemKind::Known(KnownKind::Person),
    ItemKind::Known(KnownKind::App),
    ItemKind::Known(KnownKind::Site),
    ItemKind::Known(KnownKind::Place),
    ItemKind::Known(KnownKind::Word),
    ItemKind::Dictated,
    ItemKind::Window,
    ItemKind::Folder,
];

/// The items in plain words, grouped by kind: "Ashlee and Priya (people you
/// know); DeltaMath (a site you visit)".
pub fn listing(items: &[Item]) -> String {
    let mut parts = Vec::new();
    for kind in &ORDER {
        let names: Vec<&str> = items.iter().filter(|k| k.kind == *kind).map(|k| k.name.as_str()).collect();
        if names.is_empty() {
            continue;
        }
        let joined = match names.as_slice() {
            [one] => one.to_string(),
            [a, b] => format!("{a} and {b}"),
            [rest @ .., last] => format!("{}, and {last}", rest.join(", ")),
            [] => String::new(),
        };
        parts.push(format!("{joined} ({})", kind_words(*kind, names.len() > 1)));
    }
    parts.join("; ")
}

/// The question, in one line and one sentence: (title, detail).
pub fn question(items: &[Item], model: &str) -> (String, String) {
    let n = items.len();
    let title = format!("Send {} to {model}?", if n == 1 { "1 personal item".to_string() } else { format!("{n} personal items") });
    let detail = format!("This task goes to {model} in the cloud. To do it well, Flow would send: {}. Deny, and the task goes without them.", listing(items));
    (title, detail)
}

/// A short excerpt of dictated text, for the question.
pub fn excerpt(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= 8 { format!("\"{}\"", words.join(" ")) } else { format!("\"{} ...\"", words[..8].join(" ")) }
}

/// What a remembered answer is about: the same items to the same place.
pub fn memory_key(items: &[Item], base_url: &str, model: &str) -> String {
    let mut names: Vec<String> = items.iter().map(|k| format!("{:?}:{}", k.kind, k.name)).collect();
    names.sort();
    format!("{}|{}|{}", host(base_url), model, names.join("|"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known() -> Vec<Known> {
        vec![
            Known::new(KnownKind::Person, "Ashlee Smith").uses(3),
            Known::new(KnownKind::Person, "Priya Patel").uses(2),
            Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com").app("Safari").uses(9),
            Known::new(KnownKind::App, "Visual Studio Code"),
            Known::new(KnownKind::Place, "Taxes 2026").detail("~/Documents/Taxes 2026"),
        ]
    }

    fn as_items(k: &[&Known]) -> Vec<Item> {
        k.iter().map(|k| Item::known(k)).collect()
    }

    #[test]
    fn disclosure_lists_exactly_what_the_request_mentions() {
        let k = known();
        let got: Vec<&str> = items("Send Ashlee the DeltaMath scores", &k, None).iter().map(|k| k.name.as_str()).collect();
        assert_eq!(got.len(), 2);
        assert!(got.contains(&"Ashlee Smith") && got.contains(&"DeltaMath"));
        assert!(!got.contains(&"Taxes 2026") && !got.contains(&"Priya Patel"), "nothing the request does not mention");
        assert!(items("What is the weather tomorrow?", &k, None).is_empty());
    }

    #[test]
    fn disclosure_asks_only_for_the_cloud_and_only_with_items() {
        let k = known();
        let found = as_items(&items("Email Priya about Taxes 2026", &k, None));
        assert!(must_ask(Destination::Cloud, found.len()));
        assert!(!must_ask(Destination::Device, found.len()));
        assert!(!must_ask(Destination::Cloud, 0));
        assert_eq!(to_send(Destination::Cloud, &found, Some(Decision::Allowed)).len(), found.len());
        assert!(to_send(Destination::Cloud, &found, Some(Decision::Denied)).is_empty());
        assert!(to_send(Destination::Cloud, &found, None).is_empty(), "no answer counts as no");
        assert_eq!(to_send(Destination::Device, &found, None).len(), found.len());
    }

    #[test]
    fn disclosure_says_it_in_plain_words() {
        let k = known();
        let mut found = as_items(&items("Send Ashlee and Priya the DeltaMath scores", &k, None));
        assert_eq!(listing(&found), "Ashlee Smith and Priya Patel (people you know); DeltaMath (a site you visit)");
        found.push(Item { kind: ItemKind::Dictated, name: excerpt("Hi team, the numbers for the third quarter are in the deck") });
        found.push(Item { kind: ItemKind::Window, name: "Mail, New Message".into() });
        let (title, detail) = question(&found, "Claude");
        assert_eq!(title, "Send 5 personal items to Claude?");
        assert!(detail.contains("\"Hi team, the numbers for the third quarter ...\" (what you just dictated)"), "{detail}");
        assert!(detail.contains("Deny, and the task goes without them."));
    }

    #[test]
    fn disclosure_tells_device_from_cloud() {
        assert_eq!(destination("http://localhost:11434/v1"), Destination::Device);
        assert_eq!(destination("http://127.0.0.1:8080"), Destination::Device);
        assert_eq!(destination("http://127.0.0.2"), Destination::Device);
        assert_eq!(destination("http://[::1]:1234/v1"), Destination::Device);
        assert_eq!(destination("https://api.anthropic.com"), Destination::Cloud);
        assert_eq!(destination("https://localhost.evil.com/v1"), Destination::Cloud);
        assert_eq!(destination("https://127.0.0.1:443@evil.com/v1"), Destination::Cloud, "user info before @ is not the host");
        assert_eq!(destination("https://127.1.example.com"), Destination::Cloud);
        assert_eq!(destination("https://evil.localhost"), Destination::Cloud);
        assert_eq!(destination("not a url"), Destination::Cloud);
        assert_eq!(destination(""), Destination::Cloud);
    }

    #[test]
    fn disclosure_memory_is_per_destination() {
        let items = vec![Item { kind: ItemKind::Known(KnownKind::Person), name: "Ashlee".into() }];
        assert_ne!(memory_key(&items, "https://api.anthropic.com", "claude"), memory_key(&items, "https://api.openai.com/v1", "gpt"));
        assert_eq!(memory_key(&items, "https://api.anthropic.com/v1", "claude"), memory_key(&items, "https://api.anthropic.com", "claude"));
    }
}
