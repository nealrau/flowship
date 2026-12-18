//! What FlowShip can see about the place the text will go (macOS).
//!
//! - Frontmost app: `NSWorkspace.frontmostApplication` (bundle id, name, pid).
//! - Focused element: `AXUIElementCreateSystemWide` + `AXFocusedUIElement`.
//! - Secure: subrole `AXSecureTextField` or Secure Event Input on. Values are
//!   never read from a secure element.
//! - Text around the caret: `AXSelectedTextRange` plus `AXStringForRange` over
//!   a small window (falls back to `AXValue` for short fields), sliced in
//!   UTF-16 units and trimmed to `max_chars` characters.
//! - Browser URL (known browsers only): `AXURL` of the outermost `AXWebArea`
//!   above the focus, else the focused window's `AXDocument`.
//! - Nearby text: the window title plus a few sibling static texts, capped at
//!   2,000 characters and 50 ms.
//! - Electron and some Chromium apps build their AX tree only on request; when
//!   no useful focused element comes back, FlowShip sets
//!   `AXManualAccessibility = true` on that app once per process id (never
//!   `AXEnhancedUserInterface`, which disturbs window managers).
//!
//! Nothing here fails: unreadable parts stay empty.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use objc2::rc::autoreleasepool;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSString, NSURL};

use super::super::{AppInfo, FieldContext};
use super::ax::{AxElement, AxReader, secure_input_enabled};

/// Time budget for one context capture (each AX call is also capped at 0.25 s).
const CAPTURE_BUDGET: Duration = Duration::from_millis(300);
const NEARBY_BUDGET: Duration = Duration::from_millis(50);
const NEARBY_MAX_CHARS: usize = 2_000;
/// Largest field value read in full when `AXStringForRange` is unsupported.
const MAX_FULL_VALUE_UNITS: usize = 1_000_000;
const MAX_SELECTION_CHARS: usize = 100_000;
const MAX_PARENT_HOPS: usize = 40;

const TEXT_ROLES: [&str; 4] = ["AXTextField", "AXTextArea", "AXComboBox", "AXSearchField"];
const SECURE_ROLE: &str = "AXSecureTextField";

/// Roles that clearly cannot take typed text. Anything not listed here and not
/// a text role counts as "unknown", and unknown never blocks a paste.
const NON_TEXT_ROLES: [&str; 26] = [
    "AXButton",
    "AXCheckBox",
    "AXRadioButton",
    "AXPopUpButton",
    "AXMenuButton",
    "AXMenu",
    "AXMenuItem",
    "AXMenuBar",
    "AXMenuBarItem",
    "AXSlider",
    "AXScrollBar",
    "AXImage",
    "AXLink",
    "AXToolbar",
    "AXTabGroup",
    "AXDisclosureTriangle",
    "AXIncrementor",
    "AXColorWell",
    "AXList",
    "AXOutline",
    "AXBrowser",
    "AXDockItem",
    "AXProgressIndicator",
    "AXSplitter",
    "AXValueIndicator",
    "AXLevelIndicator",
];

/// Bundle id prefixes of browsers whose page address FlowShip may read.
const BROWSER_BUNDLE_PREFIXES: [&str; 18] = [
    "com.apple.Safari",
    "com.google.Chrome",
    "org.chromium.Chromium",
    "com.microsoft.edgemac",
    "com.brave.Browser",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "org.mozilla.firefox",
    "org.mozilla.firefoxdeveloperedition",
    "org.mozilla.nightly",
    "com.operasoftware.Opera",
    "com.vivaldi.Vivaldi",
    "com.kagi.kagimacOS",
    "app.zen-browser.zen",
    "com.duckduckgo.macos.browser",
    "ai.perplexity.comet",
    "net.waterfox.waterfox",
    "io.gitlab.librewolf-community",
];

/// Process ids that already got `AXManualAccessibility`.
static MANUAL_AX_PIDS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

/* ------------------------------------------------------------- public API */

pub(crate) fn frontmost_app() -> AppInfo {
    front_process().0
}

pub(crate) fn default_browser() -> Option<AppInfo> {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let probe = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
        let app_url = workspace.URLForApplicationToOpenURL(&probe)?;
        let id = NSBundle::bundleWithURL(&app_url).and_then(|bundle| bundle.bundleIdentifier()).map(|id| id.to_string()).unwrap_or_default();
        let name = app_url.lastPathComponent().map(|component| app_display_name(&component.to_string())).unwrap_or_default();
        if id.is_empty() && name.is_empty() {
            return None;
        }
        Some(AppInfo { id, name })
    })
}

pub(crate) fn capture_context(max_chars: usize) -> FieldContext {
    let (app, pid) = front_process();
    let mut ctx = FieldContext { app, ..FieldContext::default() };
    let secure_input = secure_input_enabled();
    ctx.secure = secure_input;
    // Dictating into FlowShip itself: its fields take a paste, and reading
    // them here would run WebKit off the main thread, which stops the app (D89).
    if flowship_in_front(pid) {
        ctx.editable = true;
        return ctx;
    }

    let reader = AxReader::new(CAPTURE_BUDGET);
    let Some(system) = AxElement::system_wide() else {
        ctx.editable = true;
        return ctx;
    };

    let mut focused = reader.element(&system, "AXFocusedUIElement");
    if needs_manual_accessibility(&reader, focused.as_ref()) && enable_manual_accessibility(pid) {
        focused = reader.element(&system, "AXFocusedUIElement");
    }

    let window =
        focused.as_ref().and_then(|element| reader.element(element, "AXWindow")).or_else(|| reader.element(&system, "AXFocusedApplication").and_then(|app| reader.element(&app, "AXFocusedWindow")));
    // An app holds this Mac in a controlled session: nothing of the screen is read but what typing safely needs.
    let look = crate::restricted::may_look();
    ctx.window_title = window.as_ref().filter(|_| look).and_then(|w| reader.string(w, "AXTitle")).unwrap_or_default();

    let Some(element) = focused else {
        // Nothing readable is focused (no AX tree, or no permission): do not
        // block a paste on what we cannot see.
        ctx.editable = true;
        return ctx;
    };

    let role = reader.string(&element, "AXRole");
    let subrole = reader.string(&element, "AXSubrole");
    ctx.secure = secure_input || is_secure_role(role.as_deref(), subrole.as_deref());
    let is_browser = is_browser_bundle(&ctx.app.id);

    if ctx.secure {
        ctx.editable = classify_editable(role.as_deref(), subrole.as_deref(), false, false, is_browser) != Editability::No;
        return ctx;
    }

    let settable_text = element.is_settable("AXValue") && reader.is_text_or_absent(&element, "AXValue");
    let editable_hint = reader.boolean(&element, "AXEditable").unwrap_or(false) || reader.exists(&element, "AXEditableAncestor");
    ctx.editable = classify_editable(role.as_deref(), subrole.as_deref(), settable_text, editable_hint, is_browser) != Editability::No;

    if !look {
        return ctx;
    }
    read_text_around(&reader, &element, max_chars, &mut ctx);
    if is_browser {
        ctx.url = browser_url(&reader, &element, window.as_ref());
    }
    ctx.nearby_text = nearby_text(&reader, &element, &ctx.window_title);
    ctx
}

pub(crate) fn read_focused_text() -> Option<String> {
    if secure_input_enabled() || !crate::restricted::may_look() || flowship_in_front(front_process().1) {
        return None;
    }
    let reader = AxReader::new(CAPTURE_BUDGET);
    let system = AxElement::system_wide()?;
    let element = reader.element(&system, "AXFocusedUIElement")?;
    let role = reader.string(&element, "AXRole");
    let subrole = reader.string(&element, "AXSubrole");
    if is_secure_role(role.as_deref(), subrole.as_deref()) {
        return None;
    }
    let units = reader.utf16(&element, "AXValue", MAX_FULL_VALUE_UNITS)?;
    Some(String::from_utf16_lossy(&units))
}

/// Accessibility write: replaces the selection (or inserts at the caret) by
/// setting `AXSelectedText`, then checks that the field really changed (AX
/// writes report success but do nothing in some Chromium and Electron views).
/// Never writes into secure fields.
pub(crate) fn ax_replace_selection(text: &str) -> bool {
    if text.is_empty() || secure_input_enabled() || flowship_in_front(front_process().1) {
        return false;
    }
    let reader = AxReader::new(Duration::from_millis(500));
    let Some(system) = AxElement::system_wide() else {
        return false;
    };
    let Some(element) = reader.element(&system, "AXFocusedUIElement") else {
        return false;
    };
    let role = reader.string(&element, "AXRole");
    let subrole = reader.string(&element, "AXSubrole");
    if is_secure_role(role.as_deref(), subrole.as_deref()) || !element.is_settable("AXSelectedText") {
        return false;
    }
    let before = (reader.range(&element, "AXSelectedTextRange"), reader.count(&element, "AXNumberOfCharacters"));
    if !element.set_string("AXSelectedText", text) {
        return false;
    }
    let after = (reader.range(&element, "AXSelectedTextRange"), reader.count(&element, "AXNumberOfCharacters"));
    write_took_effect(before, after)
}

/// Undo for text Flow wrote (`platform::take_out_text`).
pub(crate) fn take_out_text(pid: i32, text: &str, before: &str) -> bool {
    if text.is_empty() || secure_input_enabled() || flowship_in_front(pid) {
        return false;
    }
    let reader = AxReader::new(Duration::from_millis(500));
    let Some(element) = AxElement::application(pid).and_then(|app| reader.element(&app, "AXFocusedUIElement")) else { return false };
    if is_secure_role(reader.string(&element, "AXRole").as_deref(), reader.string(&element, "AXSubrole").as_deref()) || !element.is_settable("AXSelectedText") {
        return false;
    }
    let Some(units) = reader.utf16(&element, "AXValue", MAX_FULL_VALUE_UNITS) else { return false };
    let wanted: Vec<u16> = text.encode_utf16().collect();
    let Some(at) = only_place(&units, &wanted) else { return false };
    if !element.set_range("AXSelectedTextRange", at, wanted.len()) || reader.range(&element, "AXSelectedTextRange") != Some((at, wanted.len())) {
        return false;
    }
    element.set_string("AXSelectedText", before) && reader.utf16(&element, "AXValue", MAX_FULL_VALUE_UNITS).is_some_and(|now| now != units)
}

/// Where `wanted` is in `units`, when it is there exactly once.
fn only_place(units: &[u16], wanted: &[u16]) -> Option<usize> {
    if wanted.is_empty() {
        return None;
    }
    let mut places = units.windows(wanted.len()).enumerate().filter(|(_, w)| *w == wanted).map(|(i, _)| i);
    let first = places.next()?;
    places.next().is_none().then_some(first)
}

/* ------------------------------------------------------- internal helpers */

/// FlowShip itself is the front app. The system-wide element would then ask
/// this process for its focused field on the calling thread, which WebKit
/// does not allow off the main thread.
fn flowship_in_front(front_pid: i32) -> bool {
    front_pid > 0 && i64::from(front_pid) == i64::from(std::process::id())
}

/// The frontmost app and its process id.
fn front_process() -> (AppInfo, i32) {
    autoreleasepool(|_| {
        let workspace = NSWorkspace::sharedWorkspace();
        let Some(app) = workspace.frontmostApplication() else {
            return (AppInfo::default(), 0);
        };
        let info = AppInfo { id: app.bundleIdentifier().map(|s| s.to_string()).unwrap_or_default(), name: app.localizedName().map(|s| s.to_string()).unwrap_or_default() };
        (info, app.processIdentifier())
    })
}

fn needs_manual_accessibility(reader: &AxReader, focused: Option<&AxElement>) -> bool {
    let Some(element) = focused else {
        return true;
    };
    matches!(reader.string(element, "AXRole").as_deref(), None | Some("AXWindow" | "AXApplication" | "AXGroup"))
}

/// Sets `AXManualAccessibility` on an app once per pid. Returns true when it
/// was set just now (so a second look is worth it).
fn enable_manual_accessibility(pid: i32) -> bool {
    if pid <= 0 || pid == std::process::id() as i32 {
        return false;
    }
    {
        let mut pids = MANUAL_AX_PIDS.lock().unwrap_or_else(|p| p.into_inner());
        if pids.contains(&pid) {
            return false;
        }
        if pids.len() >= 64 {
            pids.clear();
        }
        pids.push(pid);
    }
    AxElement::application(pid).is_some_and(|app| app.set_bool("AXManualAccessibility", true))
}

fn read_text_around(reader: &AxReader, element: &AxElement, max_chars: usize, ctx: &mut FieldContext) {
    let Some((location, length)) = reader.range(element, "AXSelectedTextRange") else {
        return;
    };
    if length > 0 {
        ctx.selection = reader.string(element, "AXSelectedText").filter(|s| !s.is_empty()).map(|s| truncate_chars(&s, MAX_SELECTION_CHARS));
    }
    if max_chars == 0 {
        return;
    }
    // A UTF-16 window wide enough for `max_chars` characters even if every one
    // of them is a surrogate pair.
    let span = max_chars.saturating_mul(2);
    let start = location.saturating_sub(span);
    let mut end = location.saturating_add(length).saturating_add(span);
    if let Some(total) = reader.count(element, "AXNumberOfCharacters") {
        end = end.min(total);
    }
    let window_cap = end.saturating_sub(start).saturating_add(16);
    let window = reader
        .string_for_range_utf16(element, start, end.saturating_sub(start), window_cap)
        .map(|units| (start, units))
        .or_else(|| reader.utf16(element, "AXValue", MAX_FULL_VALUE_UNITS).map(|units| (0, units)));
    let Some((base, units)) = window else {
        return;
    };
    let (before, selected, after) = split_around(&units, base, location, length, max_chars);
    ctx.before_cursor = before;
    ctx.after_cursor = after;
    if ctx.selection.is_none() && length > 0 && !selected.is_empty() {
        ctx.selection = Some(selected);
    }
}

fn browser_url(reader: &AxReader, element: &AxElement, window: Option<&AxElement>) -> Option<String> {
    let mut outermost = None;
    let mut node = Some(element.clone());
    for _ in 0..MAX_PARENT_HOPS {
        let Some(current) = node.take() else { break };
        match reader.string(&current, "AXRole").as_deref() {
            Some("AXWebArea") => {
                if let Some(url) = reader.url(&current, "AXURL").filter(|u| is_web_url(u)) {
                    outermost = Some(url);
                }
            }
            Some("AXWindow" | "AXApplication") | None => break,
            _ => {}
        }
        node = reader.element(&current, "AXParent");
    }
    outermost.or_else(|| window.and_then(|w| reader.url(w, "AXDocument")).filter(|u| is_web_url(u)))
}

fn nearby_text(reader: &AxReader, element: &AxElement, window_title: &str) -> String {
    let deadline = Instant::now() + NEARBY_BUDGET;
    let mut collected = Collected::default();
    collected.push(window_title);

    let mut node = element.clone();
    'levels: for _ in 0..2 {
        let Some(parent) = reader.element(&node, "AXParent") else {
            break;
        };
        for child in reader.children(&parent, 40) {
            if Instant::now() >= deadline || collected.chars >= NEARBY_MAX_CHARS || !reader.alive() {
                break 'levels;
            }
            if child.same_as(element) {
                continue;
            }
            if reader.string(&child, "AXRole").as_deref() == Some("AXStaticText")
                && let Some(text) = reader.string(&child, "AXValue")
            {
                collected.push(&text);
            }
        }
        node = parent;
    }
    truncate_chars(&collected.pieces.join("\n"), NEARBY_MAX_CHARS)
}

/// Distinct, trimmed snippets of nearby text and their running length.
#[derive(Default)]
struct Collected {
    pieces: Vec<String>,
    chars: usize,
}

impl Collected {
    fn push(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() || self.pieces.iter().any(|piece| piece == text) {
            return;
        }
        self.chars += text.chars().count() + 1;
        self.pieces.push(text.to_string());
    }
}

/* ------------------------------------------------- pure, unit-tested logic */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Editability {
    Yes,
    No,
    Unknown,
}

/// Decides whether the focused element takes typed text. `Unknown` (no AX
/// tree, generic containers, canvas editors) must not block a paste.
pub(crate) fn classify_editable(role: Option<&str>, subrole: Option<&str>, value_is_settable_text: bool, editable_hint: bool, is_browser: bool) -> Editability {
    let is_text = |s: &str| TEXT_ROLES.contains(&s) || s == SECURE_ROLE;
    if role.is_some_and(is_text) || subrole.is_some_and(is_text) {
        return Editability::Yes;
    }
    if value_is_settable_text || editable_hint {
        return Editability::Yes;
    }
    match role {
        None => Editability::Unknown,
        // Browsers expose real fields; focus on the page itself is not a field.
        Some("AXWebArea") if is_browser => Editability::No,
        Some(r) if NON_TEXT_ROLES.contains(&r) => Editability::No,
        Some(_) => Editability::Unknown,
    }
}

pub(crate) fn is_secure_role(role: Option<&str>, subrole: Option<&str>) -> bool {
    role == Some(SECURE_ROLE) || subrole == Some(SECURE_ROLE)
}

pub(crate) fn is_browser_bundle(bundle_id: &str) -> bool {
    !bundle_id.is_empty() && BROWSER_BUNDLE_PREFIXES.iter().any(|prefix| bundle_id == *prefix || bundle_id.starts_with(&format!("{prefix}.")))
}

fn is_web_url(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// "Google Chrome.app" -> "Google Chrome".
pub(crate) fn app_display_name(file_name: &str) -> String {
    file_name.strip_suffix(".app").unwrap_or(file_name).to_string()
}

/// Did an AX write change the field? Compares (selected range, character
/// count) before and after. When nothing could be read, trust the write.
pub(crate) fn write_took_effect(before: (Option<(usize, usize)>, Option<usize>), after: (Option<(usize, usize)>, Option<usize>)) -> bool {
    let range_known = before.0.is_some() && after.0.is_some();
    let count_known = before.1.is_some() && after.1.is_some();
    if !range_known && !count_known {
        return true;
    }
    (range_known && before.0 != after.0) || (count_known && before.1 != after.1)
}

fn is_high_surrogate(unit: u16) -> bool {
    (0xD800..0xDC00).contains(&unit)
}

fn is_low_surrogate(unit: u16) -> bool {
    (0xDC00..0xE000).contains(&unit)
}

/// Splits a UTF-16 window around a selection. `base` is the absolute offset of
/// `units[0]`; `location` and `length` are absolute (as AX reports them).
/// Returns (up to `max_chars` characters before, the selected text, up to
/// `max_chars` characters after). Never splits a surrogate pair.
pub(crate) fn split_around(units: &[u16], base: usize, location: usize, length: usize, max_chars: usize) -> (String, String, String) {
    let clamp = |absolute: usize| absolute.saturating_sub(base).min(units.len());
    let mut start = clamp(location);
    let mut end = clamp(location.saturating_add(length)).max(start);
    // Move boundaries off the middle of a surrogate pair: the start backward,
    // the end forward, and a bare caret stays a bare caret.
    let splits_pair = |i: usize| i > 0 && i < units.len() && is_low_surrogate(units[i]) && is_high_surrogate(units[i - 1]);
    if splits_pair(start) {
        start -= 1;
    }
    if length == 0 {
        end = start;
    } else if splits_pair(end) {
        end += 1;
    }
    let mut before_units = &units[..start];
    let mut after_units = &units[end..];
    // The window edges may cut a pair in half; drop the orphan halves.
    if before_units.first().is_some_and(|&u| is_low_surrogate(u)) {
        before_units = &before_units[1..];
    }
    if after_units.last().is_some_and(|&u| is_high_surrogate(u)) {
        after_units = &after_units[..after_units.len() - 1];
    }
    let before = String::from_utf16_lossy(before_units);
    let after = String::from_utf16_lossy(after_units);
    let selected = String::from_utf16_lossy(&units[start..end]);
    (last_chars(&before, max_chars), selected, truncate_chars(&after, max_chars))
}

/// The first `max` characters of `text`.
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((index, _)) => text[..index].to_string(),
        None => text.to_string(),
    }
}

/// The last `max` characters of `text`.
pub(crate) fn last_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    text.chars().skip(count - max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn undo_takes_out_a_text_only_when_it_is_there_once() {
        let find = |field: &str, text: &str| only_place(&field.encode_utf16().collect::<Vec<_>>(), &text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(find("Dear all, Hi there! Bye", "Hi there!"), Some(10));
        assert_eq!(find("\u{1F600} Hi", "Hi"), Some(3), "counted as the field counts");
        assert_eq!(find("Hi Hi", "Hi"), None, "which one is not certain");
        assert_eq!(find("Hi ther", "Hi there!"), None, "changed since");
        assert_eq!(find("Hi", ""), None);
    }

    #[test]
    fn split_plain_caret() {
        let u = utf16("hello world");
        let (b, s, a) = split_around(&u, 0, 5, 0, 100);
        assert_eq!((b.as_str(), s.as_str(), a.as_str()), ("hello", "", " world"));
    }

    #[test]
    fn split_with_selection_and_limits() {
        let u = utf16("one two three four");
        let (b, s, a) = split_around(&u, 0, 4, 3, 3);
        assert_eq!(b, "ne ");
        assert_eq!(s, "two");
        assert_eq!(a, " th");
    }

    #[test]
    fn split_respects_window_base() {
        // Window covers absolute offsets 10..20 of a longer field.
        let u = utf16("0123456789");
        let (b, _, a) = split_around(&u, 10, 15, 0, 100);
        assert_eq!(b, "01234");
        assert_eq!(a, "56789");
        // Caret outside the window clamps instead of panicking.
        let (b, s, a) = split_around(&u, 10, 99, 5, 100);
        assert_eq!((b.as_str(), s.as_str(), a.as_str()), ("0123456789", "", ""));
    }

    #[test]
    fn split_never_breaks_surrogate_pairs() {
        // "a", U+1F600, "b": the middle character is two UTF-16 units (offsets 1 and 2).
        let u = utf16("a\u{1F600}b");
        assert_eq!(u.len(), 4);
        // A caret reported in the middle of the pair moves before it.
        let (b, _, a) = split_around(&u, 0, 2, 0, 10);
        assert_eq!(b, "a");
        assert_eq!(a, "\u{1F600}b");
        // A window that starts in the middle of a pair drops the orphan half.
        let (b, _, _) = split_around(&u[2..], 2, 4, 0, 10);
        assert_eq!(b, "b");
        assert!(!b.contains('\u{FFFD}'));
    }

    #[test]
    fn char_limits_count_characters_not_units() {
        assert_eq!(last_chars("ab\u{1F600}\u{1F600}", 2), "\u{1F600}\u{1F600}");
        assert_eq!(truncate_chars("\u{1F600}xyz", 2), "\u{1F600}x");
        assert_eq!(truncate_chars("abc", 10), "abc");
        assert_eq!(last_chars("abc", 0), "");
    }

    #[test]
    fn text_roles_are_editable() {
        for role in TEXT_ROLES {
            assert_eq!(classify_editable(Some(role), None, false, false, false), Editability::Yes);
        }
        assert_eq!(classify_editable(Some("AXTextField"), Some("AXSearchField"), false, false, true), Editability::Yes);
    }

    #[test]
    fn settable_text_or_editable_ancestor_is_editable() {
        assert_eq!(classify_editable(Some("AXGroup"), None, true, false, false), Editability::Yes);
        assert_eq!(classify_editable(Some("AXStaticText"), None, false, true, true), Editability::Yes);
    }

    #[test]
    fn controls_are_not_editable_and_unknowns_do_not_block() {
        assert_eq!(classify_editable(Some("AXButton"), None, false, false, false), Editability::No);
        assert_eq!(classify_editable(Some("AXOutline"), None, false, false, false), Editability::No);
        assert_eq!(classify_editable(None, None, false, false, false), Editability::Unknown);
        assert_eq!(classify_editable(Some("AXGroup"), None, false, false, false), Editability::Unknown);
        assert_eq!(classify_editable(Some("AXWebArea"), None, false, false, false), Editability::Unknown);
        assert_eq!(classify_editable(Some("AXWebArea"), None, false, false, true), Editability::No);
    }

    #[test]
    fn secure_roles() {
        assert!(is_secure_role(Some("AXTextField"), Some("AXSecureTextField")));
        assert!(is_secure_role(Some("AXSecureTextField"), None));
        assert!(!is_secure_role(Some("AXTextField"), Some("AXSearchField")));
        assert!(!is_secure_role(None, None));
    }

    #[test]
    fn browser_bundles() {
        assert!(is_browser_bundle("com.apple.Safari"));
        assert!(is_browser_bundle("com.google.Chrome"));
        assert!(is_browser_bundle("com.google.Chrome.canary"));
        assert!(is_browser_bundle("company.thebrowser.Browser"));
        assert!(!is_browser_bundle("com.google.ChromeRemoteDesktop"));
        assert!(!is_browser_bundle("com.tinyspeck.slackmacgap"));
        assert!(!is_browser_bundle(""));
    }

    #[test]
    fn web_urls_only() {
        assert!(is_web_url("https://example.com/a"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(!is_web_url("file:///Users/me/doc.txt"));
        assert!(!is_web_url("about:blank"));
    }

    #[test]
    fn app_names_drop_the_bundle_suffix() {
        assert_eq!(app_display_name("Google Chrome.app"), "Google Chrome");
        assert_eq!(app_display_name("Safari"), "Safari");
    }

    #[test]
    fn ax_write_verification() {
        // Insert at caret: range moved and count grew.
        assert!(write_took_effect((Some((3, 0)), Some(10)), (Some((8, 0)), Some(15))));
        // Replaced a selection with text of the same length: the range moved.
        assert!(write_took_effect((Some((3, 3)), Some(10)), (Some((6, 0)), Some(10))));
        // Nothing changed: the write was silently ignored.
        assert!(!write_took_effect((Some((3, 0)), Some(10)), (Some((3, 0)), Some(10))));
        // Nothing readable: trust the write rather than paste twice.
        assert!(write_took_effect((None, None), (None, None)));
    }
}
