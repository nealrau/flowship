//! What Flow knows (D83): names and words from the user's own Mac, learned
//! only after the user allows it: people in Contacts, installed apps, sites
//! they visit, their folders, and words they use. The app keeps the list
//! (`knowledge.rs`); these functions only read it.
//!
//! - Dictation spells known names the user's way: `apply_known_terms` runs
//!   before the dictionary (so the user's own words still win) and
//!   `apply_known_people` after names from context. Both are careful on
//!   purpose. A list of hundreds of names must never turn an ordinary word
//!   into a name, so a name replaces what was heard only when it sounds the
//!   same, what was heard is not an ordinary English word, and exactly one
//!   known name fits.
//!   `apply_known_sounds` then respells a word that sounds like one of the
//!   user's own names ("Crillion" for a project folder named Krillion), with
//!   the same care.
//! - Agent reads what a request is about (`mentions`): "DeltaMath" is a site
//!   the user visits, "Ashlee" is one of their contacts, "Flowship" a folder.
//! - Every name has a `weight` (`rank`): how often it came up, with what came
//!   up lately counting more, so when two names fit, the likelier one wins.

use crate::text::{edit_distance, name_key};
use crate::token::{Tok, lower};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// What kind of thing a known name is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KnownKind {
    Person,
    App,
    Site,
    Place,
    Word,
}

impl KnownKind {
    pub const ALL: [KnownKind; 5] = [KnownKind::Person, KnownKind::App, KnownKind::Site, KnownKind::Place, KnownKind::Word];

    pub fn id(self) -> &'static str {
        match self {
            KnownKind::Person => "person",
            KnownKind::App => "app",
            KnownKind::Site => "site",
            KnownKind::Place => "place",
            KnownKind::Word => "word",
        }
    }

    pub fn parse(id: &str) -> Option<KnownKind> {
        KnownKind::ALL.iter().copied().find(|k| k.id() == id)
    }
}

/// One name Flow knows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub kind: KnownKind,
    /// The spelling Flow uses: "Ashlee Smith", "DeltaMath", "Visual Studio Code".
    pub name: String,
    /// A site's address, a folder's path, an app's bundle id.
    pub detail: Option<String>,
    /// The app a site is used in ("Safari").
    pub app: Option<String>,
    /// How often it came up (visits, files, dictations, requests). More is likelier.
    pub uses: u32,
    /// How likely it is to come up now: `uses`, with recent ones counting
    /// more (`rank`). Names are ordered and ties are broken by it.
    pub weight: u32,
}

impl Known {
    pub fn new(kind: KnownKind, name: &str) -> Known {
        Known { kind, name: name.trim().to_string(), detail: None, app: None, uses: 0, weight: 0 }
    }

    pub fn detail(mut self, detail: &str) -> Known {
        self.detail = Some(detail.to_string());
        self
    }

    pub fn app(mut self, app: &str) -> Known {
        self.app = Some(app.to_string());
        self
    }

    /// How often it came up; the weight follows when nothing says how lately.
    pub fn uses(mut self, uses: u32) -> Known {
        self.uses = uses;
        self.weight = uses;
        self
    }

    pub fn weight(mut self, weight: u32) -> Known {
        self.weight = weight;
        self
    }
}

/// Uses this many days old count for half of what fresh ones do, and the
/// boost a name gets for showing up lately halves too.
pub const HALF_LIFE_DAYS: f64 = 30.0;
/// What showing up today is worth on top of the uses: a project folder made
/// this week ranks with names used a few times.
const FRESH: f64 = 4.0;

/// A name's weight from how often it came up and how many days ago it last
/// did (None when nothing says). Frequency lasts: old uses keep at least half
/// their worth. Recency is a boost that fades: a name seen today gets `FRESH`
/// more, one seen a month ago half that.
pub fn rank(uses: u32, days_ago: Option<f64>) -> u32 {
    let fresh = match days_ago {
        Some(days) if days.is_finite() => 0.5f64.powf(days.max(0.0) / HALF_LIFE_DAYS),
        _ => 0.25,
    };
    let lasting = 0.5 + 0.5 * fresh;
    let weight = f64::from(uses) * lasting + FRESH * fresh;
    weight.round().clamp(0.0, f64::from(u32::MAX)) as u32
}

/// Lowercase letters and digits only: "DeltaMath", "delta math" and
/// "Delta-Math" all give "deltamath".
pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/* ---------------------------------------------------------------- lexicon */

/// Words people use often that older word lists lack.
const MODERN: &[&str] = &[
    "app",
    "apps",
    "blog",
    "email",
    "emails",
    "emoji",
    "google",
    "hashtag",
    "inbox",
    "internet",
    "laptop",
    "login",
    "logout",
    "okay",
    "online",
    "password",
    "podcast",
    "selfie",
    "smartphone",
    "texting",
    "texted",
    "update",
    "updates",
    "upload",
    "download",
    "username",
    "website",
    "wifi",
];

/// Ordinary English words, to tell a word from a name: "Will" and "Mark" are
/// words as well as names, so a known name never replaces them. Built from a
/// word list, one word per line (the system's /usr/share/dict/words on
/// macOS); capitalized entries are names there and are left out. Kept as one
/// string with offsets: about 3 MB for 210,000 words.
pub struct Lexicon {
    text: String,
    starts: Vec<u32>,
}

impl fmt::Debug for Lexicon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lexicon({} words)", self.len())
    }
}

impl Lexicon {
    pub fn from_lines(list: &str) -> Lexicon {
        let mut words: Vec<&str> = list.lines().map(str::trim).filter(|w| w.len() >= 2 && w.chars().all(|c| c.is_ascii_lowercase())).chain(MODERN.iter().copied()).collect();
        words.sort_unstable();
        words.dedup();
        let mut text = String::with_capacity(words.iter().map(|w| w.len()).sum());
        let mut starts = Vec::with_capacity(words.len() + 1);
        for w in &words {
            starts.push(text.len() as u32);
            text.push_str(w);
        }
        starts.push(text.len() as u32);
        Lexicon { text, starts }
    }

    pub fn len(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn at(&self, i: usize) -> &str {
        &self.text[self.starts[i] as usize..self.starts[i + 1] as usize]
    }

    fn has(&self, word: &str) -> bool {
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = (lo + hi) / 2;
            match self.at(mid).cmp(word) {
                std::cmp::Ordering::Equal => return true,
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
            }
        }
        false
    }

    /// Whether `word` is an ordinary English word, counting plurals, -ed,
    /// -ing, -ly, -er and possessives ("Wills", "hoping", "Mark's").
    pub fn is_word(&self, word: &str) -> bool {
        let w = lower(word);
        let w = w.strip_suffix("'s").or_else(|| w.strip_suffix("\u{2019}s")).unwrap_or(&w);
        if self.has(w) {
            return true;
        }
        const ENDINGS: &[(&str, &str)] = &[("ies", "y"), ("es", ""), ("s", ""), ("ied", "y"), ("ed", ""), ("ed", "e"), ("ing", ""), ("ing", "e"), ("ly", ""), ("er", ""), ("est", "")];
        ENDINGS.iter().any(|(ending, add)| w.strip_suffix(ending).is_some_and(|stem| stem.len() >= 2 && self.has(&format!("{stem}{add}"))))
    }
}

/// Without a word list every word counts as ordinary: nothing is respelled by sound.
fn ordinary(lexicon: Option<&Lexicon>, word: &str) -> bool {
    lexicon.is_none_or(|l| l.is_word(word))
}

/* ---------------------------------------------------------------- helpers */

/// Letters, digits and inner apostrophes only: not addresses, emails, or files.
fn plain(word: &str) -> bool {
    word.chars().any(char::is_alphabetic) && word.chars().all(|c| c.is_alphanumeric() || c == '\'' || c == '\u{2019}')
}

/// "ashlee's" gives ("ashlee", "'s").
fn split_possessive(word: &str) -> (&str, &str) {
    for suffix in ["'s", "\u{2019}s"] {
        if let Some(core) = word.strip_suffix(suffix)
            && !core.is_empty()
        {
            return (core, suffix);
        }
    }
    (word, "")
}

/// Small words that make a phrase part of ordinary speech ("find my", "out of").
const FUNCTION_WORDS: &[&str] =
    &["a", "an", "the", "my", "your", "our", "his", "her", "their", "its", "me", "you", "it", "of", "in", "on", "at", "to", "for", "and", "or", "with", "from", "by", "up", "out", "is", "be"];

/// Capitals inside the word, as in DeltaMath, GitHub, iCloud and FaceTime.
fn camel(name: &str) -> bool {
    name.chars().any(char::is_lowercase) && name.chars().skip(1).any(char::is_uppercase)
}

fn by_weight(known: &[Known]) -> Vec<&Known> {
    let mut sorted: Vec<&Known> = known.iter().collect();
    sorted.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| b.uses.cmp(&a.uses)).then_with(|| a.name.cmp(&b.name)));
    sorted
}

/* -------------------------------------------------------------- dictation */

/// Spells app, site, folder and other names the way the user's Mac does:
/// "delta math" and "deltamath" become "DeltaMath", "git hub" becomes
/// "GitHub", "figma" becomes "Figma", "khan academy" becomes "Khan Academy".
/// Names that are ordinary words ("Notes", "Find My", "Canvas") are left
/// alone, and so are words inside addresses and file names.
pub fn apply_known_terms(toks: Vec<Tok>, known: &[Known], lexicon: Option<&Lexicon>) -> (Vec<Tok>, bool) {
    let mut joined: HashMap<String, &str> = HashMap::new();
    let mut exact: HashMap<String, &str> = HashMap::new();
    let mut phrases: Vec<(Vec<String>, Vec<&str>)> = Vec::new();
    for k in by_weight(known) {
        let name = k.name.trim();
        if name.is_empty() || name.chars().count() > 40 {
            continue;
        }
        let parts: Vec<&str> = name.split_whitespace().collect();
        if parts.len() == 1 {
            let key = lower(name);
            if !plain(name) || name.chars().count() < 3 || name == key || ordinary(lexicon, &key) {
                continue;
            }
            if camel(name) && k.kind != KnownKind::Person && squash(name).len() >= 5 {
                joined.entry(squash(name)).or_insert(name);
            }
            exact.entry(key).or_insert(name);
        } else if parts.len() <= 4 {
            if !parts.iter().all(|p| plain(p)) {
                continue;
            }
            let lowered: Vec<String> = parts.iter().map(|p| lower(p)).collect();
            // "Find My" is in "find my keys"; "Tax Returns" and "Will Brown" are
            // ordinary words too. An app or site named with ordinary words
            // ("Activity Monitor", "Khan Academy") is still spelled its way.
            let ordinary_words = parts.iter().all(|p| ordinary(lexicon, p));
            let app_or_site = matches!(k.kind, KnownKind::App | KnownKind::Site);
            if lowered.iter().any(|w| FUNCTION_WORDS.contains(&w.as_str())) || (ordinary_words && !app_or_site) {
                continue;
            }
            if !phrases.iter().any(|(words, _)| *words == lowered) {
                phrases.push((lowered, parts));
            }
        }
    }
    if joined.is_empty() && exact.is_empty() && phrases.is_empty() {
        return (toks, false);
    }
    phrases.sort_by_key(|(words, _)| std::cmp::Reverse(words.len()));

    let word_at = |i: usize| toks.get(i).and_then(Tok::word).filter(|w| plain(split_possessive(w).0));
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut changed = false;
    let mut i = 0;
    'outer: while i < toks.len() {
        for (words, spelled) in &phrases {
            let n = words.len();
            let matched = (0..n).all(|k| {
                word_at(i + k).is_some_and(|w| {
                    let w = if k == n - 1 { split_possessive(w).0 } else { w };
                    lower(w) == words[k]
                })
            });
            if matched {
                let suffix = word_at(i + n - 1).map(|w| split_possessive(w).1).unwrap_or("");
                for (k, part) in spelled.iter().enumerate() {
                    let new = if k == n - 1 { format!("{part}{suffix}") } else { part.to_string() };
                    changed |= toks[i + k].word() != Some(new.as_str());
                    out.push(Tok::Word(new));
                }
                i += n;
                continue 'outer;
            }
        }
        for n in [3usize, 2] {
            if (0..n).all(|k| word_at(i + k).is_some()) {
                let (last, suffix) = split_possessive(word_at(i + n - 1).unwrap_or_default());
                let key: String = (0..n - 1).map(|k| squash(word_at(i + k).unwrap_or_default())).chain(std::iter::once(squash(last))).collect();
                if let Some(name) = joined.get(&key) {
                    out.push(Tok::Word(format!("{name}{suffix}")));
                    changed = true;
                    i += n;
                    continue 'outer;
                }
            }
        }
        if let Some(w) = word_at(i) {
            let (core, suffix) = split_possessive(w);
            if let Some(name) = exact.get(&lower(core))
                && *name != core
            {
                out.push(Tok::Word(format!("{name}{suffix}")));
                changed = true;
                i += 1;
                continue;
            }
        }
        out.push(toks[i].clone());
        i += 1;
    }
    (out, changed)
}

/// Respells a heard name to match one of the user's people when it sounds
/// the same: "Ashley" becomes "Ashlee" when Ashlee is a contact. Only
/// capitalized words that are not ordinary English words are respelled
/// ("Will" and "Mark" stay), and only when one known name fits, or one is
/// used far more than the others.
pub fn apply_known_people(toks: Vec<Tok>, known: &[Known], lexicon: Option<&Lexicon>) -> (Vec<Tok>, bool) {
    let Some(lexicon) = lexicon else {
        return (toks, false);
    };
    // Each part of each person's name: "Ashlee Smith" gives Ashlee and Smith.
    let mut parts: HashMap<String, (String, u32)> = HashMap::new();
    for k in known.iter().filter(|k| k.kind == KnownKind::Person) {
        for part in k.name.split_whitespace() {
            let part = part.trim_matches(|c: char| !c.is_alphabetic());
            if part.chars().count() < 3 || !part.chars().next().is_some_and(char::is_uppercase) || !part.chars().all(|c| c.is_alphabetic() || c == '\'' || c == '-') {
                continue;
            }
            let entry = parts.entry(lower(part)).or_insert_with(|| (part.to_string(), 0));
            entry.1 = entry.1.saturating_add(k.weight.max(1));
        }
    }
    if parts.is_empty() {
        return (toks, false);
    }
    let mut by_key: HashMap<String, Vec<(&str, u32)>> = HashMap::new();
    for (spelled, uses) in parts.values() {
        by_key.entry(name_key(spelled)).or_default().push((spelled.as_str(), *uses));
    }

    let mut changed = false;
    let out = toks
        .into_iter()
        .map(|t| {
            let Tok::Word(w) = &t else { return t };
            let (core, suffix) = split_possessive(w);
            if core.chars().count() < 3 || !core.chars().next().is_some_and(char::is_uppercase) || !core.chars().all(char::is_alphabetic) {
                return t;
            }
            let lw = lower(core);
            if let Some((spelled, _)) = parts.get(&lw) {
                // A known spelling; only its capitals can differ ("Mckenzie", "McKenzie").
                if spelled != core {
                    changed = true;
                    return Tok::Word(format!("{spelled}{suffix}"));
                }
                return t;
            }
            if lexicon.is_word(&lw) {
                return t;
            }
            let Some(candidates) = by_key.get(&name_key(core)) else { return t };
            // Everyone who sounds the same counts, so two alike names stay a tie.
            let mut alike: Vec<(&str, u32)> = candidates.clone();
            alike.sort_by_key(|a| std::cmp::Reverse(a.1));
            let pick = match alike.as_slice() {
                [only] => Some(only.0),
                [top, next, ..] if top.1 >= 3 && top.1 >= next.1.saturating_mul(3) => Some(top.0),
                _ => None,
            };
            match pick.filter(|spelled| edit_distance(&lower(spelled), &lw) <= 2) {
                Some(spelled) => {
                    changed = true;
                    Tok::Word(format!("{spelled}{suffix}"))
                }
                None => t,
            }
        })
        .collect();
    (out, changed)
}

/// Whether a known name can stand in for a word that sounds like it: one
/// word of letters, five or more, written with a capital ("Krillion",
/// "DeltaMath"), and not an ordinary word.
fn sound_target(k: &Known, lexicon: &Lexicon) -> bool {
    let name = k.name.trim();
    k.kind != KnownKind::Person
        && !name.contains(char::is_whitespace)
        && name.chars().all(char::is_alphabetic)
        && name.chars().count() >= 5
        && name.chars().any(char::is_uppercase)
        && !lexicon.is_word(name)
}

/// Respells a word that sounds like one of the user's own names, other than
/// people (`apply_known_people` does those): "Crillion" and "krillian" become
/// "Krillion" when Krillion is a project folder, a file's name, or a word the
/// user taught Flow by fixing it. As careful as the rest: the name is one word
/// of five letters or more that is not an ordinary word; what was heard is not
/// an ordinary word or a known spelling either, sounds the same, and differs by
/// two letters at most; and exactly one name fits, or one weighs far more than
/// the others. Words in `keep` (the dictionary's, names on screen) stay.
pub fn apply_known_sounds(toks: Vec<Tok>, known: &[Known], lexicon: Option<&Lexicon>, keep: &[String]) -> (Vec<Tok>, bool) {
    let Some(lexicon) = lexicon else {
        return (toks, false);
    };
    // Spellings Flow already knows, of any kind: these are never respelled.
    let mut spelled: HashSet<String> = HashSet::new();
    let mut targets: HashMap<String, (String, u32)> = HashMap::new();
    for k in known {
        for part in k.name.split_whitespace() {
            spelled.insert(lower(part));
        }
        if sound_target(k, lexicon) {
            let name = k.name.trim();
            let entry = targets.entry(lower(name)).or_insert_with(|| (name.to_string(), 0));
            entry.1 = entry.1.saturating_add(k.weight.max(1));
        }
    }
    if targets.is_empty() {
        return (toks, false);
    }
    spelled.extend(keep.iter().flat_map(|k| k.split_whitespace()).map(lower));
    let mut by_key: HashMap<String, Vec<(&str, u32)>> = HashMap::new();
    for (name, weight) in targets.values() {
        by_key.entry(name_key(name)).or_default().push((name.as_str(), *weight));
    }

    let mut changed = false;
    let out = toks
        .into_iter()
        .map(|t| {
            let Tok::Word(w) = &t else { return t };
            let (core, suffix) = split_possessive(w);
            let len = core.chars().count();
            if len < 4 || !core.chars().all(char::is_alphabetic) {
                return t;
            }
            let lw = lower(core);
            if spelled.contains(&lw) || lexicon.is_word(&lw) {
                return t;
            }
            let Some(candidates) = by_key.get(&name_key(core)) else { return t };
            let mut alike = candidates.clone();
            alike.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            let pick = match alike.as_slice() {
                [only] => Some(only.0),
                [top, next, ..] if top.1 >= 3 && top.1 >= next.1.saturating_mul(3) => Some(top.0),
                _ => None,
            };
            let close = |name: &&str| {
                let d = edit_distance(&lower(name), &lw);
                d <= 2 && d * 3 <= len.max(name.chars().count())
            };
            match pick.filter(close) {
                Some(name) => {
                    changed = true;
                    Tok::Word(format!("{name}{suffix}"))
                }
                None => t,
            }
        })
        .collect();
    (out, changed)
}

/// The parts of known names that appear in `text` as written, so later steps
/// (styles, fitting to the cursor) keep their capitals.
pub fn known_in(text: &str, known: &[Known]) -> Vec<String> {
    let present: HashSet<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let mut out: Vec<String> = Vec::new();
    for k in known {
        for part in k.name.split_whitespace() {
            if part.chars().any(char::is_uppercase) && present.contains(part) && !out.iter().any(|o| o == part) {
                out.push(part.to_string());
            }
        }
    }
    out
}

/* ------------------------------------------------------------------ agent */

/// Words that point at an app, site or folder by name: "in Notes", "open Music".
const POINTERS: &[&str] = &["open", "launch", "quit", "close", "in", "on", "using", "use", "with", "from", "into", "to", "switch", "start", "at", "via"];

/// How many names a request can bring along.
pub const MAX_MENTIONS: usize = 10;

/// The known names a request (or any text) is about, most certain first:
/// written out ("DeltaMath", "delta math", "Ashlee Smith", a first name), then
/// sounding alike ("ashley" for Ashlee). Names that are ordinary words
/// ("Notes", "Canvas") count only when the request points at them ("in
/// Notes", "open Canvas") or writes them with a capital.
pub fn mentions<'a>(text: &str, known: &'a [Known], lexicon: Option<&Lexicon>) -> Vec<&'a Known> {
    let original: Vec<&str> = text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '\u{2019}').filter(|w| !w.is_empty()).collect();
    let words: Vec<String> = original.iter().map(|w| lower(split_possessive(w).0)).collect();
    if words.is_empty() {
        return Vec::new();
    }
    // Runs of up to four words, squashed: "delta math" and "deltamath" both give "deltamath".
    let mut grams: HashMap<String, usize> = HashMap::new();
    for i in 0..words.len() {
        let mut acc = String::new();
        for word in words.iter().skip(i).take(4) {
            acc.push_str(&squash(word));
            grams.entry(acc.clone()).or_insert(i);
        }
    }
    // Words that may be a name, by sound: "ashley" for Ashlee.
    let mut by_sound: HashMap<String, Vec<usize>> = HashMap::new();
    if lexicon.is_some() {
        for (i, w) in words.iter().enumerate() {
            if w.len() >= 3 && w.chars().all(char::is_alphabetic) && !ordinary(lexicon, w) {
                by_sound.entry(name_key(w)).or_default().push(i);
            }
        }
    }
    let lower_text = lower(text);
    let capital = |i: usize| original[i].chars().next().is_some_and(char::is_uppercase);
    let pointed = |i: usize| i > 0 && POINTERS.contains(&words[i - 1].as_str());

    let mut exact: Vec<&Known> = Vec::new();
    let mut sound: Vec<&Known> = Vec::new();
    for k in known {
        let key = squash(&k.name);
        if key.len() < 3 {
            continue;
        }
        if k.kind == KnownKind::Person {
            let first = k.name.split_whitespace().next().unwrap_or_default();
            let first_key = squash(first);
            if grams.contains_key(&key) {
                exact.push(k);
                continue;
            }
            if first_key.len() >= 3
                && let Some(&i) = grams.get(&first_key)
            {
                // "Will" is a word; "will" in a request is not Will.
                if !ordinary(lexicon, first) || capital(i) {
                    exact.push(k);
                }
                continue;
            }
            if !by_sound.is_empty()
                && first_key.len() >= 3
                && let Some(found) = by_sound.get(&name_key(first))
                && found.iter().any(|&i| edit_distance(&words[i], &first_key) <= 2)
                && !ordinary(lexicon, first)
            {
                sound.push(k);
            }
            continue;
        }
        let Some(&i) = grams.get(&key) else { continue };
        let single = !k.name.trim().contains(char::is_whitespace);
        if single && ordinary(lexicon, &k.name) {
            let folder = k.kind == KnownKind::Place && lower_text.contains("folder");
            if !(pointed(i) || capital(i) || folder) {
                continue;
            }
        }
        exact.push(k);
    }
    let order = |list: &mut Vec<&Known>| list.sort_by(|a, b| b.weight.cmp(&a.weight).then_with(|| a.name.len().cmp(&b.name.len()).reverse()));
    order(&mut exact);
    order(&mut sound);
    let mut out: Vec<&Known> = Vec::new();
    for k in exact.into_iter().chain(sound) {
        if !out.iter().any(|o| o.kind == k.kind && o.name.eq_ignore_ascii_case(&k.name)) {
            out.push(k);
        }
        if out.len() >= MAX_MENTIONS {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::token::{render, tokenize};

    fn lexicon() -> Lexicon {
        Lexicon::from_lines(
            "will\nmark\nsure\nnotes\nnote\nmusic\ncanvas\nfind\nmy\nactivity\nmonitor\ntax\nreturn\nthe\nand\nsend\nme\nhey\ncan\nyou\nopen\ndo\nhomework\n\
             delta\nmath\ngit\nhub\nshare\nsmith\nwork\nspace\nscreen\nshot\nkhan\nacademy\nmarc\nfigment\nprojects\nhi\nfolder\nbrown\nsee\n\
             Ashley\nAaron",
        )
    }

    fn terms(raw: &str, known: &[Known]) -> String {
        render(&apply_known_terms(tokenize(raw), known, Some(&lexicon())).0)
    }

    fn people(raw: &str, known: &[Known]) -> String {
        render(&apply_known_people(tokenize(raw), known, Some(&lexicon())).0)
    }

    fn mac() -> Vec<Known> {
        vec![
            Known::new(KnownKind::Site, "DeltaMath").detail("https://www.deltamath.com").app("Safari").uses(40),
            Known::new(KnownKind::Site, "GitHub").detail("https://github.com").uses(12),
            Known::new(KnownKind::Site, "Khan Academy").detail("https://www.khanacademy.org"),
            Known::new(KnownKind::Site, "Canvas").detail("https://canvas.instructure.com"),
            Known::new(KnownKind::App, "Figma").detail("com.figma.Desktop"),
            Known::new(KnownKind::App, "Notes").detail("com.apple.Notes"),
            Known::new(KnownKind::App, "Find My").detail("com.apple.findmy"),
            Known::new(KnownKind::App, "Activity Monitor"),
            Known::new(KnownKind::Place, "Tax Returns").detail("~/Documents/Tax Returns"),
            Known::new(KnownKind::Place, "Flowship").detail("~/Desktop/Projects/Flowship"),
            Known::new(KnownKind::Place, "Figment Projects").detail("~/Desktop/Figment Projects"),
            Known::new(KnownKind::Place, "Workspace").detail("~/Workspace"),
            Known::new(KnownKind::Person, "Ashlee Smith"),
            Known::new(KnownKind::Person, "Will Brown"),
            Known::new(KnownKind::Person, "Katherine Lee").uses(2),
        ]
    }

    #[test]
    fn the_lexicon_knows_words_and_their_forms_but_not_names() {
        let l = lexicon();
        assert!(l.is_word("will") && l.is_word("Will") && l.is_word("Mark's") && l.is_word("marks"));
        assert!(l.is_word("notes") && l.is_word("email"));
        assert!(!l.is_word("Ashley"), "capitalized entries are names");
        assert!(!l.is_word("Ashlee") && !l.is_word("deltamath"));
        assert_eq!(format!("{l:?}"), format!("Lexicon({} words)", l.len()));
    }

    #[test]
    fn app_site_and_folder_names_are_spelled_the_macs_way() {
        let k = mac();
        assert_eq!(terms("open delta math in safari", &k), "open DeltaMath in safari");
        assert_eq!(terms("my deltamath homework", &k), "my DeltaMath homework");
        assert_eq!(terms("push it to git hub", &k), "push it to GitHub");
        assert_eq!(terms("the figma file", &k), "the Figma file");
        assert_eq!(terms("watch khan academy videos", &k), "watch Khan Academy videos");
        assert_eq!(terms("check delta math's site", &k), "check DeltaMath's site");
        assert_eq!(terms("the flowship repo", &k), "the Flowship repo");
        // An app named with ordinary words is still spelled its way.
        assert_eq!(terms("open activity monitor", &k), "open Activity Monitor");
    }

    #[test]
    fn ordinary_words_and_addresses_stay() {
        let k = mac();
        // Apps and folders named with ordinary words.
        assert_eq!(terms("take notes and find my keys", &k), "take notes and find my keys");
        assert_eq!(terms("I need to file my tax returns", &k), "I need to file my tax returns");
        assert_eq!(terms("we need more work space", &k), "we need more work space");
        assert_eq!(terms("paint on canvas", &k), "paint on canvas");
        // Words inside addresses and file names.
        assert_eq!(terms("go to deltamath.com", &k), "go to deltamath.com");
        // Nothing known: nothing changes.
        assert_eq!(apply_known_terms(tokenize("delta math"), &[], Some(&lexicon())), (tokenize("delta math"), false));
        // Without a word list every word counts as ordinary.
        assert_eq!(render(&apply_known_terms(tokenize("the figma file"), &k, None).0), "the figma file");
    }

    #[test]
    fn people_are_respelled_only_when_one_name_fits() {
        let k = mac();
        assert_eq!(people("Hey Ashley, send me the deck", &k), "Hey Ashlee, send me the deck");
        assert_eq!(people("Ashley's notes", &k), "Ashlee's notes");
        // Ordinary words stay, even when they sound like a known name.
        assert_eq!(people("Will you see Mark", &k), "Will you see Mark");
        assert_eq!(people("Sure, see you", &k), "Sure, see you");
        // Lowercase words are not names.
        assert_eq!(people("ashley", &k), "ashley");
        // Catherine sounds like Katherine.
        assert_eq!(people("Catherine said hi", &k), "Katherine said hi");
        // Two people who sound alike and are used about as much: nothing changes.
        let two = vec![Known::new(KnownKind::Person, "Ashlee Smith"), Known::new(KnownKind::Person, "Ashleigh Jones")];
        assert_eq!(people("Hi Ashley", &two), "Hi Ashley");
        // One used far more often wins.
        let used = vec![Known::new(KnownKind::Person, "Ashlee Smith").uses(12), Known::new(KnownKind::Person, "Ashleigh Jones").uses(1)];
        assert_eq!(people("Hi Ashley", &used), "Hi Ashlee");
        // No word list: nothing is respelled by sound.
        assert_eq!(render(&apply_known_people(tokenize("Hi Ashley"), &k, None).0), "Hi Ashley");
    }

    fn sounds(raw: &str, known: &[Known]) -> String {
        render(&apply_known_sounds(tokenize(raw), known, Some(&lexicon()), &[]).0)
    }

    #[test]
    fn weight_counts_how_often_and_how_lately() {
        // Seen today: the uses plus a boost; the boost fades, the uses keep half.
        assert_eq!(rank(1, Some(0.0)), 5);
        assert_eq!(rank(0, Some(0.0)), 4);
        assert_eq!(rank(40, Some(0.0)), 44);
        assert_eq!(rank(40, Some(30.0)), 32);
        assert_eq!(rank(40, Some(3650.0)), 20);
        // Nothing says when: a little boost.
        assert_eq!(rank(0, None), 1);
        assert_eq!(rank(10, None), 7);
        // A new project folder seen today outranks one last touched a year ago.
        assert!(rank(2, Some(0.0)) > rank(2, Some(365.0)));
        assert_eq!(rank(1, Some(f64::NAN)), rank(1, None));
        assert_eq!(Known::new(KnownKind::App, "Figma").uses(7).weight, 7);
        assert_eq!(Known::new(KnownKind::App, "Figma").uses(7).weight(2).weight, 2);
    }

    #[test]
    fn a_misheard_project_name_is_respelled_by_sound() {
        let k = vec![Known::new(KnownKind::Place, "Krillion").detail("~/Desktop/Projects/Krillion").weight(5), Known::new(KnownKind::Word, "Zephyrly").weight(2)];
        assert_eq!(sounds("the Crillion deck is ready", &k), "the Krillion deck is ready");
        assert_eq!(sounds("send the krillian numbers", &k), "send the Krillion numbers");
        assert_eq!(sounds("Krilion's roadmap", &k), "Krillion's roadmap");
        // Ordinary words stay, even when they are close: "trillion" is a word.
        let mut with_words = Lexicon::from_lines("trillion\nthe\ndeck");
        assert_eq!(render(&apply_known_sounds(tokenize("a trillion dollars"), &k, Some(&with_words), &[]).0), "a trillion dollars");
        with_words = lexicon();
        // A word that does not sound the same stays.
        assert_eq!(render(&apply_known_sounds(tokenize("the Kraken deck"), &k, Some(&with_words), &[]).0), "the Kraken deck");
        // The dictionary's own words stay.
        assert_eq!(render(&apply_known_sounds(tokenize("the Crillion deck"), &k, Some(&with_words), &["Crillion".into()]).0), "the Crillion deck");
        // People are `apply_known_people`'s, and short names are too risky.
        let people = vec![Known::new(KnownKind::Person, "Ashlee Smith"), Known::new(KnownKind::Word, "Zuko")];
        assert_eq!(sounds("Ashleigh met Zucko", &people), "Ashleigh met Zucko");
        // Without a word list nothing is respelled by sound.
        assert_eq!(render(&apply_known_sounds(tokenize("the Crillion deck"), &k, None, &[]).0), "the Crillion deck");
    }

    #[test]
    fn the_likelier_name_wins_by_sound_and_a_tie_changes_nothing() {
        let tie = vec![Known::new(KnownKind::Place, "Krillion").weight(4), Known::new(KnownKind::Word, "Krilian").weight(4)];
        assert_eq!(sounds("the Crillion deck", &tie), "the Crillion deck");
        let lately = vec![Known::new(KnownKind::Place, "Krillion").weight(15), Known::new(KnownKind::Word, "Krilian").weight(2)];
        assert_eq!(sounds("the Crillion deck", &lately), "the Krillion deck");
        // The same name found twice (a folder and a file's name) is one candidate.
        let twice = vec![Known::new(KnownKind::Place, "Krillion"), Known::new(KnownKind::Word, "Krillion")];
        assert_eq!(sounds("the Crillion deck", &twice), "the Krillion deck");
    }

    #[test]
    fn known_names_keep_their_capitals_later() {
        let k = mac();
        assert_eq!(known_in("Send Ashlee the DeltaMath link", &k), vec!["DeltaMath".to_string(), "Ashlee".to_string()]);
        assert!(known_in("nothing here", &k).is_empty());
    }

    #[test]
    fn requests_name_sites_people_apps_and_folders() {
        let k = mac();
        let l = lexicon();
        let names = |text: &str| mentions(text, &k, Some(&l)).iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("do my deltamath homework"), ["DeltaMath"]);
        assert_eq!(names("open delta math"), ["DeltaMath"]);
        assert_eq!(names("text Ashlee that I'm late"), ["Ashlee Smith"]);
        assert_eq!(names("email ashley smith"), ["Ashlee Smith"], "a full name sounds alike only by its first name, so it is the sound match");
        assert_eq!(names("tell ashley I'm running late"), ["Ashlee Smith"]);
        assert_eq!(names("clean up the Figment Projects folder"), ["Figment Projects"]);
        assert_eq!(names("open the flowship folder"), ["Flowship"]);
        // Ordinary words count only when pointed at or capitalized.
        assert!(names("take notes on this").is_empty());
        assert_eq!(names("make a list in notes"), ["Notes"]);
        assert_eq!(names("open Canvas"), ["Canvas"]);
        // "will" is not Will Brown; "Will" is.
        assert!(names("it will rain").is_empty());
        assert_eq!(names("call Will"), ["Will Brown"]);
        // The most used come first.
        assert_eq!(names("github and deltamath")[0], "DeltaMath");
        assert!(names("").is_empty());
    }
}
