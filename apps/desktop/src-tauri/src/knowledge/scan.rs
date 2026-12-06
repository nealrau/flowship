//! Reading names from this Mac for what Flow knows (D83): installed apps,
//! folder names and the names in file names, and site names from browser
//! history. Only names are kept: an app's name and bundle id, a folder's name
//! and path, a name from a file's name and the folder it is in, a site's name
//! and address. Page titles are read to find a site's own name and then
//! dropped. What is inside a file is never read.

use super::{Note, Source};
use crate::db::KnownInput;
use flowship_core::known::{Lexicon, rank, squash};
use rusqlite::{Connection, OpenFlags};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/* ------------------------------------------------------------------- apps */

/// Where apps are installed.
pub fn app_roots(home: &Path) -> Vec<PathBuf> {
    [
        PathBuf::from("/Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
        PathBuf::from("/System/Library/CoreServices/Applications"),
        home.join("Applications"),
    ]
    .into_iter()
    .filter(|p| p.is_dir())
    .collect()
}

/// Installed apps by name, with their bundle ids. Folders of apps one level
/// down count too ("/Applications/Adobe Photoshop 2026/").
pub fn apps(roots: &[PathBuf]) -> Vec<KnownInput> {
    #[cfg(windows)]
    {
        // Windows: the Start menu's shortcuts (idea 9, `platform::windows::known`).
        let _ = roots;
        return crate::platform::windows::known::apps().into_iter().map(|(name, detail)| KnownInput { kind: "app".into(), name, detail, ..KnownInput::default() }).collect();
    }
    #[allow(unreachable_code)]
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut add = |bundle: &Path| {
        let Some(stem) = bundle.file_stem().and_then(|s| s.to_str()) else { return };
        let plist = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok();
        let dict = plist.as_ref().and_then(plist::Value::as_dictionary);
        let read = |key: &str| dict.and_then(|d| d.get(key)).and_then(plist::Value::as_string).map(str::trim).filter(|s| !s.is_empty());
        // "zoom.us" names itself Zoom in its bundle; most names are the file name.
        let name = if stem.contains('.') { read("CFBundleDisplayName").or_else(|| read("CFBundleName")).unwrap_or(stem) } else { stem };
        let lower = name.to_lowercase();
        if name.chars().count() < 2 || name.contains('.') || ["uninstall", "installer", "helper", "updater"].iter().any(|w| lower.contains(w)) || !seen.insert(lower) {
            return;
        }
        out.push(KnownInput { kind: "app".into(), name: name.to_string(), detail: read("CFBundleIdentifier").map(str::to_string), ..KnownInput::default() });
    };
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        entries.sort();
        for path in entries {
            if is_app(&path) {
                add(&path);
            } else if path.is_dir() && !hidden(&path) && root.starts_with("/Applications") {
                for inner in std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path()) {
                    if is_app(&inner) {
                        add(&inner);
                    }
                }
            }
        }
    }
    let finder = Path::new("/System/Library/CoreServices/Finder.app");
    if finder.is_dir() {
        add(finder);
    }
    out
}

fn is_app(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "app") && path.is_dir()
}

fn hidden(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_none_or(|n| n.starts_with('.'))
}

/* ---------------------------------------------------------------- folders */

/// How deep below each folder names are read.
const FOLDER_DEPTH: usize = 3;
/// Folders and files looked at, at most.
const MAX_FOLDERS: usize = 6000;
const MAX_FILES: usize = 40_000;
/// Folder names, and names from file names, kept at most: the likeliest
/// (`flowship_core::known::rank`), so a folder made today gets in even when
/// there are more names than fit.
const MAX_PLACES: usize = 600;
const MAX_WORDS: usize = 800;

/// Folder names that say nothing about the user: build output, code layout,
/// caches. They are not kept, and nothing inside them is read.
const GENERIC: &[&str] = &[
    "node_modules",
    "target",
    "build",
    "builds",
    "dist",
    "out",
    "vendor",
    "pods",
    "deriveddata",
    "venv",
    "env",
    "__pycache__",
    "coverage",
    "tmp",
    "temp",
    "cache",
    "caches",
    "logs",
    "log",
    "library",
    "applications",
    "bin",
    "obj",
    "packages",
    "site-packages",
    "bower_components",
    "public",
    "static",
    "assets",
    "images",
    "img",
    "icons",
    "fonts",
    "src",
    "lib",
    "libs",
    "test",
    "tests",
    "spec",
    "specs",
    "docs",
    "doc",
    "scripts",
    "config",
    "configs",
    "components",
    "pages",
    "styles",
    "css",
    "js",
    "utils",
    "helpers",
    "types",
    "models",
    "views",
    "controllers",
    "migrations",
    "fixtures",
    "examples",
    "samples",
    "new folder",
    "untitled folder",
    "resources",
    "res",
    "data",
    "gen",
    "generated",
    "include",
    "includes",
    "internal",
    "vendor_modules",
    "artifacts",
];

/// Files that mark a code project: its folder is kept, its insides are not read.
const PROJECT_MARKERS: &[&str] = &["package.json", "Cargo.toml", ".git", "pyproject.toml", "go.mod", "Package.swift", "pom.xml", "build.gradle", "Gemfile", "composer.json"];

/// Folders whose names Flow reads: the folders Agent may use (D71) and
/// common project folders in the home folder.
pub fn folder_roots(home: &Path, approved: &[String]) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = approved.iter().map(|f| expand(f, home)).collect();
    for name in ["Developer", "Projects", "Code", "code", "dev", "src", "GitHub", "repos", "workspace", "Sites"] {
        roots.push(home.join(name));
    }
    let mut seen = HashSet::new();
    roots.retain(|p| p.is_dir() && seen.insert(p.clone()));
    roots
}

fn expand(raw: &str, home: &Path) -> PathBuf {
    match raw.strip_prefix('~') {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(raw),
    }
}

/// "~/Desktop/Projects/Flowship" for a folder in the home folder, with forward
/// slashes on Windows too, so the same folder reads the same everywhere.
fn tilde(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")),
        Err(_) => path.display().to_string(),
    }
}

/// A folder name worth knowing: "Flowship", "Figment Projects", "AP Music
/// Theory". Not bundles ("Photos Library.photoslibrary"), dates, or numbers.
fn folder_name(name: &str) -> bool {
    let len = name.chars().count();
    if !(3..=40).contains(&len) || name.starts_with('.') || !name.chars().any(char::is_alphabetic) {
        return false;
    }
    if let Some((_, ext)) = name.rsplit_once('.')
        && (2..=15).contains(&ext.len())
        && ext.chars().all(|c| c.is_ascii_alphabetic())
    {
        return false;
    }
    let letters = name.chars().filter(|c| c.is_alphabetic()).count();
    letters * 2 >= len && !GENERIC.contains(&name.to_lowercase().as_str())
}

/// Words file names are full of that name nothing of the user's: what
/// cameras, screenshots and exports call files, and words the word list
/// writes with a capital (months, days).
const FILE_NOISE: &[&str] = &[
    "screenshot",
    "screenshots",
    "untitled",
    "unnamed",
    "image",
    "photo",
    "video",
    "recording",
    "capture",
    "captura",
    "bildschirmfoto",
    "readme",
    "changelog",
    "license",
    "todo",
    "todos",
    "jpeg",
    "heic",
    "webp",
    "docx",
    "xlsx",
    "pptx",
    "macos",
    "iphone",
    "ipad",
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

/// Shaped like a word someone named: a vowel, and no run of five consonants
/// ("Krillion" yes, "Xkcdfjq" no).
fn wordlike(token: &str) -> bool {
    let mut run = 0;
    let mut vowel = false;
    for c in token.chars().flat_map(char::to_lowercase) {
        if "aeiouy".contains(c) {
            vowel = true;
            run = 0;
        } else {
            run += 1;
            if run >= 5 {
                return false;
            }
        }
    }
    vowel
}

/// "DeltaMath" gives "Delta" and "Math".
fn camel_parts(token: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in token.char_indices().skip(1) {
        if c.is_uppercase() && token[..i].chars().last().is_some_and(char::is_lowercase) {
            parts.push(&token[start..i]);
            start = i;
        }
    }
    parts.push(&token[start..]);
    parts
}

/// The names in a file's name: "Krillion" in "Krillion pitch v3.key",
/// "DeltaMath" in "DeltaMath_unit4.pdf", "Acme" in "Invoice Acme 2026.pdf".
/// A name is written with a capital, has four letters or more, and is not an
/// ordinary word (so "Pitch" and "Invoice" are not names), not all capitals
/// ("IMG"), and not what cameras and screenshots call files. One run of
/// capitals in two parts stays whole ("DeltaMath"); longer runs are read part
/// by part ("KrillionPitchDeck" gives "Krillion").
pub fn file_words(file: &str, lexicon: &Lexicon) -> Vec<String> {
    let stem = match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && (1..=8).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => stem,
        _ => file,
    };
    let mut out: Vec<String> = Vec::new();
    let mut push = |token: &str| {
        let len = token.chars().count();
        let first_capital = token.chars().next().is_some_and(char::is_uppercase);
        let has_lower = token.chars().any(char::is_lowercase);
        if (4..=24).contains(&len)
            && first_capital
            && has_lower
            && token.chars().all(char::is_alphabetic)
            && wordlike(token)
            && !FILE_NOISE.contains(&token.to_lowercase().as_str())
            && !lexicon.is_word(token)
            && !out.iter().any(|o| o.eq_ignore_ascii_case(token))
        {
            out.push(token.to_string());
        }
    };
    // Letters only: "Krillion2026" gives "Krillion".
    for token in stem.split(|c: char| !c.is_alphabetic()).filter(|t| !t.is_empty()) {
        let parts = camel_parts(token);
        if parts.len() <= 2 {
            push(token);
        } else {
            for part in parts {
                push(part);
            }
        }
    }
    out
}

/// One name a folder walk found: how many folders and files carry it, the
/// newest of them, and where it first showed up.
struct Seen {
    name: String,
    detail: String,
    uses: u32,
    touched: Option<SystemTime>,
}

impl Seen {
    fn add(&mut self, touched: Option<SystemTime>) {
        self.uses = self.uses.saturating_add(1);
        self.touched = self.touched.max(touched);
    }

    fn weight(&self, now: SystemTime) -> u32 {
        let days = self.touched.map(|t| now.duration_since(t).map(|d| d.as_secs_f64() / 86_400.0).unwrap_or(0.0));
        rank(self.uses, days)
    }

    fn into_input(self, kind: &str) -> KnownInput {
        let touched = self.touched.map(|t| crate::db::iso(time::OffsetDateTime::from(t)));
        KnownInput { kind: kind.into(), name: self.name, detail: Some(self.detail), app: None, uses: self.uses, touched }
    }
}

/// The likeliest `max` names, likeliest first.
fn likeliest(seen: Vec<Seen>, max: usize, now: SystemTime, kind: &str) -> Vec<KnownInput> {
    let mut seen: Vec<(u32, Seen)> = seen.into_iter().map(|s| (s.weight(now), s)).collect();
    seen.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    seen.into_iter().take(max).map(|(_, s)| s.into_input(kind)).collect()
}

/// Folder names under `roots`, a few levels down, shallow ones first, and the
/// names in the names of the files in them (with a word list to tell names
/// from words; none without one). Each name counts the folders and files that
/// carry it and keeps the newest one's time, and the likeliest are kept, so
/// what was made or changed lately always gets in. Code projects are named
/// but not read inside, and no file is ever opened.
pub fn folders(roots: &[PathBuf], home: &Path, lexicon: Option<&Lexicon>) -> Vec<KnownInput> {
    let mut places: Vec<Seen> = Vec::new();
    let mut place_at: HashMap<String, usize> = HashMap::new();
    let mut words: Vec<Seen> = Vec::new();
    let mut word_at: HashMap<String, usize> = HashMap::new();
    let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    let (mut visited, mut files) = (0, 0);
    while let Some((dir, depth)) = queue.pop_front() {
        visited += 1;
        if visited > MAX_FOLDERS {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<std::fs::DirEntry> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let Ok(kind) = entry.file_type() else { continue };
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else { continue };
            if kind.is_dir() {
                let child = entry.path();
                if !folder_name(name) {
                    continue;
                }
                let touched = entry.metadata().and_then(|m| m.modified()).ok();
                match place_at.get(&name.to_lowercase()) {
                    Some(&i) => places[i].add(touched),
                    None => {
                        place_at.insert(name.to_lowercase(), places.len());
                        places.push(Seen { name: name.to_string(), detail: tilde(&child, home), uses: 1, touched });
                    }
                }
                let project = PROJECT_MARKERS.iter().any(|m| child.join(m).exists());
                if depth + 1 < FOLDER_DEPTH && !project {
                    queue.push_back((child, depth + 1));
                }
            } else if kind.is_file() && !name.starts_with('.') {
                let Some(lexicon) = lexicon else { continue };
                files += 1;
                if files > MAX_FILES {
                    continue;
                }
                let found = file_words(name, lexicon);
                if found.is_empty() {
                    continue;
                }
                let touched = entry.metadata().and_then(|m| m.modified()).ok();
                for word in found {
                    match word_at.get(&word.to_lowercase()) {
                        Some(&i) => words[i].add(touched),
                        None => {
                            word_at.insert(word.to_lowercase(), words.len());
                            words.push(Seen { name: word, detail: tilde(&dir, home), uses: 1, touched });
                        }
                    }
                }
            }
        }
    }
    // A file named after its folder ("Krillion/Krillion deck.key") makes the folder likelier, not a second name.
    let by_squash: HashMap<String, usize> = places.iter().enumerate().map(|(i, p)| (squash(&p.name), i)).collect();
    let mut kept: Vec<Seen> = Vec::new();
    for word in words {
        match by_squash.get(&squash(&word.name)) {
            Some(&i) => {
                let place = &mut places[i];
                place.uses = place.uses.saturating_add(word.uses);
                place.touched = place.touched.max(word.touched);
            }
            None => kept.push(word),
        }
    }
    let now = SystemTime::now();
    let mut out = likeliest(places, MAX_PLACES, now, "place");
    out.extend(likeliest(kept, MAX_WORDS, now, "word"));
    out
}

/* ------------------------------------------------------------------ sites */

/// A host must be visited this often before its name is kept.
const MIN_VISITS: u32 = 3;
/// Most sites kept, most visited first.
const MAX_SITES: usize = 200;
/// History rows read per browser profile.
const HISTORY_ROWS: u32 = 4000;

/// Suffixes with two parts, so "bbc.co.uk" gives "bbc".
const TWO_PART: &[&str] =
    &["co.uk", "org.uk", "ac.uk", "gov.uk", "com.au", "net.au", "org.au", "edu.au", "co.nz", "co.jp", "co.in", "com.br", "com.mx", "co.za", "com.sg", "com.tr", "com.cn", "com.hk", "co.kr", "com.ar"];

/// The host of an http or https address, lowercase, without "www.".
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit('@').next()?.split(':').next()?.trim_end_matches('.').to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    let ip = host.parse::<std::net::IpAddr>().is_ok();
    (!host.is_empty() && host.contains('.') && !ip && !host.ends_with(".local") && !host.ends_with(".localhost")).then_some(host)
}

/// The site's own label: "deltamath" for app.deltamath.com, "bbc" for
/// bbc.co.uk; and the part before it, if any ("docs" for docs.google.com).
fn labels(host: &str) -> Option<(String, Option<String>)> {
    let parts: Vec<&str> = host.split('.').filter(|p| !p.is_empty()).collect();
    let n = parts.len();
    if n < 2 {
        return None;
    }
    let tail = format!("{}.{}", parts[n - 2], parts[n - 1]);
    let at = if n >= 3 && TWO_PART.contains(&tail.as_str()) { n - 3 } else { n - 2 };
    let sub = (at > 0).then(|| parts[at - 1].to_string()).filter(|s| s != "m" && s != "app");
    Some((parts[at].to_string(), sub))
}

/// Title parts: "Assignment 4 - DeltaMath" gives "Assignment 4" and "DeltaMath".
fn title_parts(title: &str) -> Vec<&str> {
    let mut parts = vec![title.trim()];
    for sep in [" - ", " | ", " \u{2014} ", " \u{2013} ", " \u{00b7} ", " \u{2022} ", ": "] {
        parts = parts.into_iter().flat_map(|p| p.split(sep)).map(str::trim).filter(|p| !p.is_empty()).collect();
    }
    parts
}

/// A site's name as its own pages write it: "DeltaMath" from "Assignment 4 -
/// DeltaMath" on deltamath.com, "Google Docs" from "Essay - Google Docs" on
/// docs.google.com. Only a title part that spells the site's own address
/// counts, so the rest of a page title (which can be personal) is never kept.
pub fn site_name(host: &str, titles: &[(String, u32)]) -> Option<String> {
    let (label, sub) = labels(host)?;
    if label.len() < 3 {
        return None;
    }
    let mut votes: HashMap<&str, u32> = HashMap::new();
    for (title, weight) in titles {
        for part in title_parts(title) {
            if part.chars().count() > 40 || !part.chars().any(char::is_alphabetic) {
                continue;
            }
            let key = squash(part);
            let fits = key == label || sub.as_ref().is_some_and(|s| key == format!("{label}{s}") || key == format!("{s}{label}"));
            if fits {
                *votes.entry(part).or_default() += (*weight).max(1);
            }
        }
    }
    votes.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0))).map(|(name, _)| name.to_string())
}

/// One row of browser history.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub url: String,
    pub title: String,
    pub visits: u32,
}

struct HostStats {
    visits: u32,
    origin: String,
    titles: Vec<(String, u32)>,
}

/// Site names from history rows of one browser.
pub fn sites_from(visits: &[Visit], browser: &str) -> Vec<KnownInput> {
    let mut hosts: HashMap<String, HostStats> = HashMap::new();
    for v in visits {
        let Some(host) = host_of(&v.url) else { continue };
        let scheme = if v.url.starts_with("http://") { "http" } else { "https" };
        let full = v.url.split("://").nth(1).and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or(&host).to_lowercase();
        let stats = hosts.entry(host).or_insert_with(|| HostStats { visits: 0, origin: format!("{scheme}://{full}"), titles: Vec::new() });
        stats.visits = stats.visits.saturating_add(v.visits);
        if !v.title.trim().is_empty() && stats.titles.len() < 40 {
            stats.titles.push((v.title.clone(), v.visits));
        }
    }
    let mut out: Vec<KnownInput> = hosts
        .into_iter()
        .filter(|(_, s)| s.visits >= MIN_VISITS)
        .filter_map(|(host, s)| {
            let name = site_name(&host, &s.titles)?;
            Some(KnownInput { kind: "site".into(), name, detail: Some(s.origin), app: Some(browser.to_string()), uses: s.visits, touched: None })
        })
        .collect();
    out.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Browser history files: (browser, kind, file).
fn history_files(home: &Path) -> Vec<(&'static str, HistoryKind, PathBuf)> {
    #[cfg(windows)]
    {
        // Windows: profiles under %LOCALAPPDATA% and %APPDATA% (idea 9, `platform::windows::known`).
        let _ = home;
        return crate::platform::windows::known::history_files().into_iter().map(|(b, chromium, f)| (b, if chromium { HistoryKind::Chromium } else { HistoryKind::Firefox }, f)).collect();
    }
    #[allow(unreachable_code)]
    let support = home.join("Library/Application Support");
    let mut out = vec![("Safari", HistoryKind::Safari, home.join("Library/Safari/History.db"))];
    for (browser, dir) in [
        ("Google Chrome", "Google/Chrome"),
        ("Arc", "Arc/User Data"),
        ("Brave Browser", "BraveSoftware/Brave-Browser"),
        ("Microsoft Edge", "Microsoft Edge"),
        ("Vivaldi", "Vivaldi"),
        ("Chromium", "Chromium"),
    ] {
        let root = support.join(dir);
        let Ok(entries) = std::fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "Default" || name.starts_with("Profile ") {
                out.push((browser, HistoryKind::Chromium, entry.path().join("History")));
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(support.join("Firefox/Profiles")) {
        for entry in entries.flatten() {
            out.push(("Firefox", HistoryKind::Firefox, entry.path().join("places.sqlite")));
        }
    }
    out.retain(|(_, _, f)| f.is_file() || f.ends_with("Safari/History.db"));
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HistoryKind {
    Safari,
    Chromium,
    Firefox,
}

/// Why a history file could not be read.
enum ReadError {
    /// macOS keeps it private (Safari needs Full Disk Access).
    Private,
    Missing,
    Other(String),
}

/// Copies a history database (and its journal files) aside and reads it, so
/// a running browser is never disturbed and its locks never get in the way.
fn read_history(kind: HistoryKind, file: &Path, scratch: &Path) -> Result<Vec<Visit>, ReadError> {
    let copy = scratch.join(format!("history-{}.sqlite", std::process::id()));
    let side = |suffix: &str| PathBuf::from(format!("{}{suffix}", file.display()));
    let copied_side = |suffix: &str| PathBuf::from(format!("{}{suffix}", copy.display()));
    if let Err(e) = std::fs::copy(file, &copy) {
        // Windows: a running browser keeps its history locked (sharing or lock
        // violation, or access denied). That is not a privacy setting to send
        // the user to; the next scan tries again (idea 9).
        #[cfg(windows)]
        if matches!(e.raw_os_error(), Some(5) | Some(32) | Some(33)) {
            return Err(ReadError::Other("the browser is open and keeps its history locked; the next scan tries again".into()));
        }
        return Err(match e.kind() {
            std::io::ErrorKind::PermissionDenied => ReadError::Private,
            std::io::ErrorKind::NotFound => ReadError::Missing,
            _ => ReadError::Other(e.to_string()),
        });
    }
    for suffix in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(copied_side(suffix));
        if side(suffix).is_file() {
            let _ = std::fs::copy(side(suffix), copied_side(suffix));
        }
    }
    let result = query_history(kind, &copy).map_err(|e| ReadError::Other(e.to_string()));
    for path in [copy.clone(), copied_side("-wal"), copied_side("-shm"), copied_side("-journal")] {
        let _ = std::fs::remove_file(path);
    }
    result
}

fn query_history(kind: HistoryKind, file: &Path) -> rusqlite::Result<Vec<Visit>> {
    let conn = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    let sql = match kind {
        HistoryKind::Safari => {
            "SELECT i.url,
                    COALESCE((SELECT v.title FROM history_visits v WHERE v.history_item = i.id AND v.title IS NOT NULL AND v.title <> '' ORDER BY v.visit_time DESC LIMIT 1), ''),
                    i.visit_count
             FROM history_items i ORDER BY i.visit_count DESC LIMIT ?1"
        }
        HistoryKind::Chromium => "SELECT url, COALESCE(title, ''), visit_count FROM urls WHERE hidden = 0 ORDER BY visit_count DESC LIMIT ?1",
        HistoryKind::Firefox => "SELECT url, COALESCE(title, ''), visit_count FROM moz_places WHERE visit_count > 0 ORDER BY visit_count DESC LIMIT ?1",
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([HISTORY_ROWS], |r| Ok(Visit { url: r.get(0)?, title: r.get(1)?, visits: u32::try_from(r.get::<_, i64>(2)?.max(0)).unwrap_or(u32::MAX) }))?;
    rows.collect()
}

/// Site names from every browser's history. Safari's history is private to
/// apps with Full Disk Access; without it Flow says so and reads the rest.
pub fn browsers(home: &Path, scratch: &Path) -> (Vec<KnownInput>, Vec<Note>) {
    let _ = std::fs::create_dir_all(scratch);
    let mut notes = Vec::new();
    let mut best: HashMap<String, KnownInput> = HashMap::new();
    for (browser, kind, file) in history_files(home) {
        match read_history(kind, &file, scratch) {
            Ok(visits) => {
                for site in sites_from(&visits, browser) {
                    let key = site.name.to_lowercase();
                    match best.get_mut(&key) {
                        Some(found) => {
                            // The browser it is used in most is where it lives.
                            if site.uses > found.uses {
                                found.app = site.app.clone();
                                found.detail = site.detail.clone();
                            }
                            found.uses = found.uses.saturating_add(site.uses);
                        }
                        None => {
                            best.insert(key, site);
                        }
                    }
                }
            }
            Err(ReadError::Private) => {
                notes.push(Note { source: Source::Browser, text: format!("{browser}'s history is private to apps with Full Disk Access, so its sites were not read."), fix: Some("full-disk".into()) })
            }
            Err(ReadError::Missing) => {}
            Err(ReadError::Other(e)) => log::info!("context: {browser}'s history could not be read ({e})"),
        }
    }
    let mut out: Vec<KnownInput> = best.into_values().collect();
    out.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
    out.truncate(MAX_SITES);
    (out, notes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(list: &[&str]) -> Vec<(String, u32)> {
        list.iter().map(|t| (t.to_string(), 5)).collect()
    }

    #[test]
    fn sites_are_named_the_way_their_pages_spell_them() {
        assert_eq!(site_name("deltamath.com", &titles(&["Assignment 4 - DeltaMath", "DeltaMath"])), Some("DeltaMath".into()));
        assert_eq!(site_name("app.deltamath.com", &titles(&["DeltaMath | Student"])), Some("DeltaMath".into()));
        assert_eq!(site_name("docs.google.com", &titles(&["My essay - Google Docs"])), Some("Google Docs".into()));
        assert_eq!(site_name("github.com", &titles(&["GitHub - owner/repo: a thing", "Pull requests"])), Some("GitHub".into()));
        assert_eq!(site_name("khanacademy.org", &titles(&["Unit 3 | Khan Academy"])), Some("Khan Academy".into()));
        assert_eq!(site_name("bbc.co.uk", &titles(&["Home - BBC News", "BBC"])), Some("BBC".into()));
        // A title that never spells the address gives no name: page titles are not kept.
        assert_eq!(site_name("mail.google.com", &titles(&["Inbox (3) - someone@example.com - Gmail"])), None);
        assert_eq!(site_name("example.com", &[]), None);
    }

    #[test]
    fn hosts_skip_local_addresses() {
        assert_eq!(host_of("https://www.DeltaMath.com/app/student"), Some("deltamath.com".into()));
        assert_eq!(host_of("http://user@intranet.example.org:8080/x"), Some("intranet.example.org".into()));
        assert_eq!(host_of("http://localhost:3000/"), None);
        assert_eq!(host_of("http://192.168.1.4/"), None);
        assert_eq!(host_of("http://printer.local/"), None);
        assert_eq!(host_of("file:///Users/x"), None);
    }

    #[test]
    fn history_rows_become_sites_seen_often_enough() {
        let visits = vec![
            Visit { url: "https://www.deltamath.com/app/student/123".into(), title: "Assignment - DeltaMath".into(), visits: 30 },
            Visit { url: "https://www.deltamath.com/".into(), title: "DeltaMath".into(), visits: 10 },
            Visit { url: "https://github.com/x".into(), title: "GitHub".into(), visits: 2 },
            Visit { url: "https://news.example.com/a".into(), title: "A story about someone".into(), visits: 50 },
        ];
        let sites = sites_from(&visits, "Safari");
        assert_eq!(sites.len(), 1, "{sites:?}");
        assert_eq!(sites[0].name, "DeltaMath");
        assert_eq!(sites[0].detail.as_deref(), Some("https://www.deltamath.com"));
        assert_eq!((sites[0].app.as_deref(), sites[0].uses), (Some("Safari"), 40));
    }

    #[test]
    fn folder_names_worth_knowing() {
        for good in ["Flowship", "Figment Projects", "AP Music Theory", "Unit 3 notes", "Taxes 2026"] {
            assert!(folder_name(good), "{good}");
        }
        for bad in ["node_modules", "src", "Photos Library.photoslibrary", ".git", "2026-01-03", "IMG_1234_5678", "ab", "New Folder"] {
            assert!(!folder_name(bad), "{bad}");
        }
    }

    #[test]
    fn folders_are_read_a_few_levels_down_and_not_inside_projects() {
        let home = std::env::temp_dir().join(format!("flowship-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for dir in ["Desktop/Projects/Flowship/apps/desktop", "Desktop/Figment Projects/Client A/Drafts/Old", "Desktop/node_modules/thing", "Documents/School"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        std::fs::write(home.join("Desktop/Projects/Flowship/Cargo.toml"), "").unwrap();
        let roots = folder_roots(&home, &["~/Desktop".to_string(), "~/Documents".to_string()]);
        assert_eq!(roots.len(), 2);
        let found = folders(&roots, &home, None);
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"Flowship") && names.contains(&"Projects") && names.contains(&"School"), "{names:?}");
        assert!(names.contains(&"Client A") && names.contains(&"Drafts"), "three levels down: {names:?}");
        assert!(!names.contains(&"Old"), "deeper than three levels: {names:?}");
        assert!(!names.contains(&"apps") && !names.contains(&"node_modules") && !names.contains(&"thing"), "{names:?}");
        let flowship = found.iter().find(|f| f.name == "Flowship").unwrap();
        assert_eq!(flowship.detail.as_deref(), Some("~/Desktop/Projects/Flowship"));
        let _ = std::fs::remove_dir_all(&home);
    }

    fn words() -> Lexicon {
        Lexicon::from_lines("pitch\ndeck\ninvoice\nnotes\nfinal\nmath\ndelta\nreport\nplan\nunit\nthe\nsend\nme")
    }

    #[test]
    fn names_in_file_names_but_not_words_or_noise() {
        let l = words();
        assert_eq!(file_words("Krillion pitch v3.key", &l), ["Krillion"]);
        assert_eq!(file_words("Krillion_Pitch_Deck.pdf", &l), ["Krillion"]);
        assert_eq!(file_words("KrillionPitchDeck.key", &l), ["Krillion"], "a long run of capitals is read part by part");
        assert_eq!(file_words("DeltaMath unit 4 notes.pdf", &l), ["DeltaMath"], "two parts stay whole");
        assert_eq!(file_words("Invoice Acme 2026.pdf", &l), ["Acme"]);
        assert_eq!(file_words("Krillion2026Q3 report.docx", &l), ["Krillion"]);
        // Words, capitals only, noise, lowercase, junk: nothing.
        for none in ["Final Report.pdf", "IMG_1234.HEIC", "Screenshot 2026-12-06 at 10.31.22.png", "notes about krillion.txt", "Xkcdfjq.txt", "December plan.txt", "a.b"] {
            assert!(file_words(none, &l).is_empty(), "{none}: {:?}", file_words(none, &l));
        }
    }

    fn touch(path: &Path, days_ago: u64) {
        let when = SystemTime::now() - std::time::Duration::from_secs(days_ago * 86_400);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
    }

    #[test]
    fn folder_and_file_names_are_counted_and_ranked() {
        let home = std::env::temp_dir().join(format!("flowship-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for dir in ["Desktop/Krillion", "Desktop/Clients", "Desktop/Projects/Flowship"] {
            std::fs::create_dir_all(home.join(dir)).unwrap();
        }
        std::fs::write(home.join("Desktop/Projects/Flowship/Cargo.toml"), "").unwrap();
        std::fs::write(home.join("Desktop/Projects/Flowship/Zorbanite plan.txt"), "").unwrap();
        for file in ["Desktop/Krillion/Krillion deck.key", "Desktop/Clients/Invoice Acme.pdf", "Desktop/Clients/Acme notes.txt", "Desktop/Clients/Vellora pitch.key"] {
            std::fs::write(home.join(file), "never read").unwrap();
        }
        touch(&home.join("Desktop/Clients/Vellora pitch.key"), 400);
        let roots = folder_roots(&home, &["~/Desktop".to_string()]);
        let found = folders(&roots, &home, Some(&words()));
        let get = |kind: &str, name: &str| found.iter().find(|f| f.kind == kind && f.name == name).cloned();
        // A file named after its folder makes the folder likelier, not a second name.
        let krillion = get("place", "Krillion").unwrap();
        assert_eq!((krillion.uses, krillion.detail.as_deref()), (2, Some("~/Desktop/Krillion")));
        assert!(get("word", "Krillion").is_none());
        // Two files name Acme; the folder it is in is kept, never the file's insides.
        let acme = get("word", "Acme").unwrap();
        assert_eq!((acme.uses, acme.detail.as_deref()), (2, Some("~/Desktop/Clients")));
        assert!(acme.touched.as_deref().is_some_and(|t| t.ends_with('Z')));
        // Inside a code project nothing is read.
        assert!(get("word", "Zorbanite").is_none());
        // Likeliest first: Acme (two files, today) before Vellora (one file, a year ago).
        let order: Vec<&str> = found.iter().filter(|f| f.kind == "word").map(|f| f.name.as_str()).collect();
        assert_eq!(order, ["Acme", "Vellora"]);
        // Without a word list, only folder names.
        assert!(folders(&roots, &home, None).iter().all(|f| f.kind == "place"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn when_names_do_not_all_fit_the_recent_ones_stay() {
        let now = SystemTime::now();
        let ago = |days: u64| Some(now - std::time::Duration::from_secs(days * 86_400));
        let seen = |name: &str, uses: u32, touched| Seen { name: name.into(), detail: "~/Desktop".into(), uses, touched };
        let kept = likeliest(vec![seen("Oldproj", 3, ago(700)), seen("Krillion", 1, ago(0)), seen("Midproj", 2, ago(60))], 2, now, "place");
        let names: Vec<&str> = kept.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["Krillion", "Midproj"]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn this_macs_apps_are_found() {
        let found = apps(&app_roots(Path::new("/nonexistent")));
        let names: Vec<&str> = found.iter().map(|f| f.name.as_str()).collect();
        assert!(names.contains(&"Safari") && names.contains(&"Finder"), "{names:?}");
        let safari = found.iter().find(|f| f.name == "Safari").unwrap();
        assert_eq!(safari.detail.as_deref(), Some("com.apple.Safari"));
    }
}
