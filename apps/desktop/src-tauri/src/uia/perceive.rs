//! Flow's compact screen state (Agent speed and tokens): the one text a model
//! reads about a window each turn, built from the outline `sight` makes.
//!
//! - A header: the app, the window, the focused element, and the size of the
//!   window picture (`View`), whose pixels are the coordinates Flow's pointer
//!   tools take.
//! - Controls keep their ids, with short role names (`btn`, `field`, `chk`)
//!   and, for the ones on screen, a coarse place in the picture (`@x,y wxh`,
//!   the centre and the size), so the text, the picture and a click line up.
//! - Static text is kept once; a long list or table is cut to the rows on
//!   screen with ids and a count of the rest.
//! - A hard budget (`budget_tokens`, about 1,500 tokens) filled by priority:
//!   the focus and its neighbours first, then controls on screen, then what
//!   the page says (status lines, headings), then other text on screen, then
//!   what is off screen. What is left out is counted, never silently dropped.
//!
//! Everything here is pure, so fixtures can measure it (`perception_test`).

use super::Frame;
use super::sight::{Line, SightNode};
use std::collections::{HashMap, HashSet};

/// The long edge of the window picture, in pixels (the live view and the coordinates).
pub const LONG_EDGE: u32 = 1024;
/// The text budget of one screen state, in tokens (estimated as characters / 4).
pub const DEFAULT_TOKENS: usize = 1_500;
/// A list or table longer than this many rows is summarized.
const LONG_LIST: usize = 10;
/// Rows of a long list kept as text when they have no id.
const LIST_ROWS: usize = 6;
/// Lines either side of the focused element that come first.
const FOCUS_NEIGHBOURS: usize = 2;

/// The text budget in tokens: `FLOWSHIP_SCREEN_TOKENS` when set (300 to 20,000), else `DEFAULT_TOKENS`.
pub fn budget_tokens() -> usize {
    std::env::var("FLOWSHIP_SCREEN_TOKENS").ok().and_then(|v| v.trim().parse::<usize>().ok()).map(|n| n.clamp(300, 20_000)).unwrap_or(DEFAULT_TOKENS)
}

/// An estimate of the tokens in `text`: characters / 4, rounded up. Labelled an estimate wherever it is shown.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

/* ------------------------------------------------------------ the picture */

/// How a picture of a window maps to the screen: `origin` is the window's top
/// left in screen points, `scale` is picture pixels per point, `size` is the
/// picture in pixels. One view serves the live frame, the `@x,y` places in the
/// text, and the pointer tools' coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub origin: (f64, f64),
    pub scale: f64,
    pub size: (u32, u32),
}

impl View {
    /// The picture of a window at most `long_edge` pixels on its long side (never larger than the window in points).
    pub fn of_window(window: Frame, long_edge: u32) -> View {
        let (w, h) = (window[2].max(1.0), window[3].max(1.0));
        let scale = (f64::from(long_edge) / w.max(h)).min(1.0);
        View { origin: (window[0], window[1]), scale, size: (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1)) }
    }

    /// A screen point as picture pixels.
    pub fn to_picture(self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.origin.0) * self.scale, (y - self.origin.1) * self.scale)
    }

    /// Picture pixels as a screen point, or None when the point is outside the picture.
    pub fn to_screen(self, x: f64, y: f64) -> Option<(f64, f64)> {
        if !x.is_finite() || !y.is_finite() || x < 0.0 || y < 0.0 || x > f64::from(self.size.0) || y > f64::from(self.size.1) || self.scale <= 0.0 {
            return None;
        }
        Some((self.origin.0 + x / self.scale, self.origin.1 + y / self.scale))
    }

    /// An element's place in the picture: `@cx,cy wxh` (centre and size, whole pixels).
    pub fn place(&self, frame: Frame) -> String {
        let (cx, cy) = self.to_picture(frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0);
        format!("@{},{} {}x{}", cx.round() as i64, cy.round() as i64, (frame[2] * self.scale).round() as i64, (frame[3] * self.scale).round() as i64)
    }
}

/* ------------------------------------------------------------- coverage */

/// How much of a window the accessibility tree describes (for when a picture adds something).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// Elements on screen with ids (controls, fields, pictures).
    pub controls: usize,
    /// Text elements on screen.
    pub texts: usize,
    /// One element with nothing readable inside covers much of the window (a canvas, a game, a video, a remote screen).
    pub opaque: bool,
}

impl Coverage {
    /// The text alone leaves the model blind here, so a picture goes along.
    pub fn poor(&self) -> bool {
        self.opaque || (self.controls < 3 && self.texts < 4)
    }
}

/// What the accessibility tree covers of a window, from the walked nodes.
pub fn coverage(nodes: &[SightNode], window: Option<Frame>) -> Coverage {
    let on_screen = |f: Option<Frame>| match (f, window) {
        (Some(f), Some(w)) => f[0] < w[0] + w[2] && f[0] + f[2] > w[0] && f[1] < w[1] + w[3] && f[1] + f[3] > w[1],
        (_, None) => true,
        (None, Some(_)) => false,
    };
    let area = window.map(|w| w[2] * w[3]).unwrap_or(0.0);
    let mut out = Coverage::default();
    for (i, node) in nodes.iter().enumerate() {
        if !on_screen(node.info.frame) {
            continue;
        }
        if node.id.is_some() {
            out.controls += 1;
        }
        if node.info.role == "AXStaticText" && node.info.value.as_deref().or(Some(node.info.title.as_str())).is_some_and(|t| !t.trim().is_empty()) {
            out.texts += 1;
        }
        // An element with no readable children over at least 40% of the window.
        let leafish = nodes.get(i + 1).is_none_or(|next| next.depth <= node.depth);
        let big = node.info.frame.is_some_and(|f| area > 0.0 && f[2] * f[3] >= area * 0.4);
        let opaque_role =
            matches!(node.info.role.as_str(), "AXImage" | "AXGroup" | "AXUnknown" | "AXLayoutArea" | "AXScrollArea" | "AXWebArea") || node.info.subrole.to_ascii_lowercase().contains("canvas");
        if big && leafish && opaque_role {
            out.opaque = true;
        }
    }
    out
}

/* ----------------------------------------------------------- the lines */

/// Short role names, longest first (the system prompt lists them once).
const ROLES: &[(&str, &str)] = &[
    ("disclosure triangle", "disclosure"),
    ("minimize button", "min"),
    ("password field", "pwd"),
    ("pop-up button", "popup"),
    ("menu bar item", "menubar"),
    ("search field", "search"),
    ("radio button", "radio"),
    ("close button", "close"),
    ("menu button", "menubtn"),
    ("zoom button", "zoom"),
    ("scroll area", "scroll"),
    ("text field", "field"),
    ("text area", "textarea"),
    ("menu item", "item"),
    ("combo box", "combo"),
    ("tab group", "tabs"),
    ("web area", "web"),
    ("clickable", "click"),
    ("checkbox", "chk"),
    ("button", "btn"),
    ("option", "opt"),
    ("image", "img"),
];

/// Every `[id] role` in a line with the short role name.
pub fn abbreviate(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find("] ") {
        let (head, tail) = rest.split_at(at + 2);
        out.push_str(head);
        rest = tail;
        // Only after an id: "[e3-12] ".
        if !head.rfind('[').is_some_and(|open| is_id(&head[open + 1..head.len() - 2])) {
            continue;
        }
        if let Some((long, short)) = ROLES.iter().find(|(long, _)| rest.starts_with(long) && rest[long.len()..].chars().next().is_none_or(|c| c == ' ' || c == ')')) {
            out.push_str(short);
            rest = &rest[long.len()..];
        }
    }
    out.push_str(rest);
    out
}

/// An element id as the registry writes it: letters, digits and dashes, with a digit ("e3-12").
fn is_id(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && s.chars().any(|c| c.is_ascii_digit())
}

/// The id a line starts with (`[e3-12] ...` or `- [e3-12] ...`), if any.
fn leading_id(line: &str) -> Option<&str> {
    let line = line.strip_prefix("- ").unwrap_or(line);
    let inner = line.strip_prefix('[')?;
    let end = inner.find(']')?;
    let id = &inner[..end];
    is_id(id).then_some(id)
}

/// Ids anywhere in a line.
pub fn ids_in(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        match after.find(']') {
            Some(end) if is_id(&after[..end]) => {
                out.push(after[..end].to_string());
                rest = &after[end..];
            }
            _ => rest = after,
        }
    }
    out
}

/// A label that only repeats the role says nothing: `[e1-1] close "close"` is `[e1-1] close`.
fn drop_echo(text: String) -> String {
    let Some(id_end) = text.find("] ") else { return text };
    let rest = &text[id_end + 2..];
    let Some(space) = rest.find(" \"") else { return text };
    let (role, after) = rest.split_at(space);
    let after = &after[1..];
    let Some(close) = after[1..].find('"') else { return text };
    let label = &after[1..close + 1];
    let long = ROLES.iter().find(|(_, short)| *short == role).map(|(long, _)| *long).unwrap_or(role);
    let echo = label.eq_ignore_ascii_case(role) || label.eq_ignore_ascii_case(long) || long.split(' ').next().is_some_and(|w| label.eq_ignore_ascii_case(w));
    if echo { format!("{}{role}{}", &text[..id_end + 2], &after[close + 2..]) } else { text }
}

/// Sentences said again and again in a row within one line are said once.
fn once(line: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for sentence in line.split_inclusive(['.', '!', '?']) {
        if out.last().is_some_and(|last| last.trim() == sentence.trim()) && sentence.trim().len() > 12 {
            continue;
        }
        out.push(sentence);
    }
    out.concat()
}

/// One line of the compact state: short roles, and the place of the control it starts with.
pub fn compact_line(line: &str, places: &HashMap<String, Frame>, view: Option<&View>) -> String {
    let mut text = drop_echo(abbreviate(&once(line)));
    if let (Some(id), Some(view)) = (leading_id(line), view)
        && let Some(frame) = places.get(id)
    {
        text.push(' ');
        text.push_str(&view.place(*frame));
    }
    text
}

/// A difference description (`sight::describe`) in the compact form: each changed line shortened the same way.
pub fn compact_changes(described: &str, places: &HashMap<String, Frame>, view: Option<&View>) -> String {
    described
        .lines()
        .map(|l| match l.split_at_checked(2) {
            Some((sign @ ("+ " | "- "), rest)) => format!("{sign}{}", compact_line(rest, places, view)),
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What one screen state is built from.
pub struct State<'a> {
    /// "Safari window \"Inbox\" (still loading)".
    pub header: String,
    pub lines: &'a [Line],
    pub places: &'a HashMap<String, Frame>,
    pub window: Option<Frame>,
    pub focused: Option<&'a str>,
    /// Places in the window picture (`@x,y wxh`): when a picture goes along (the text covers the
    /// window poorly) or the model works with points. Elsewhere the ids are enough, and cost less.
    pub with_places: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Tier {
    Focus,
    Control,
    Says,
    Text,
    OffControl,
    OffText,
}

/// The compact state within `budget_chars`.
pub fn render(state: &State, budget_chars: usize) -> String {
    let view = state.window.filter(|_| state.with_places).map(|w| View::of_window(w, LONG_EDGE));
    let mut header = state.header.clone();
    if let Some(focus) = state.focused {
        header.push_str(&format!("\nfocus [{focus}]"));
    }
    if let Some(v) = &view {
        header.push_str(&format!("\npicture {}x{}", v.size.0, v.size.1));
    }
    // Each line once: (text, visible, has an id, tier).
    let focus_at = state.focused.and_then(|f| state.lines.iter().position(|l| ids_in(&l.text).iter().any(|id| id == f)));
    let mut seen_text: HashSet<&str> = HashSet::new();
    let mut rows: Vec<(String, Tier)> = Vec::new();
    let mut i = 0;
    while i < state.lines.len() {
        // A long list or table: rows with ids stay (they can be acted on); a few others; a count of the rest.
        let is_row = |l: &Line| l.text.starts_with("- ") || l.text.starts_with("| ");
        if is_row(&state.lines[i]) {
            let end = (i..state.lines.len()).find(|&k| !is_row(&state.lines[k])).unwrap_or(state.lines.len());
            if end - i > LONG_LIST {
                let mut kept_plain = 0usize;
                let mut left = 0usize;
                for k in i..end {
                    let line = &state.lines[k];
                    let near_focus = focus_at.is_some_and(|f| f.abs_diff(k) <= FOCUS_NEIGHBOURS);
                    let has_id = !ids_in(&line.text).is_empty();
                    if near_focus || (has_id && line.visible) || (line.visible && kept_plain < LIST_ROWS) {
                        if !has_id {
                            kept_plain += 1;
                        }
                        rows.push((compact_line(&line.text, state.places, view.as_ref()), tier_of(line, has_id, near_focus)));
                    } else {
                        left += 1;
                    }
                }
                if left > 0 {
                    rows.push((format!("({} rows in all; {left} more not shown: scroll, find, or read_screen more)", end - i), Tier::Says));
                }
                i = end;
                continue;
            }
        }
        let line = &state.lines[i];
        let has_id = !ids_in(&line.text).is_empty();
        // Repeated text is said once; it costs the model nothing to leave out.
        if !has_id && !seen_text.insert(line.text.as_str()) {
            i += 1;
            continue;
        }
        let near_focus = focus_at.is_some_and(|f| f.abs_diff(i) <= FOCUS_NEIGHBOURS);
        rows.push((compact_line(&line.text, state.places, view.as_ref()), tier_of(line, has_id, near_focus)));
        i += 1;
    }
    // Fill by priority, then print in the window's order.
    let mut used = header.len() + 1;
    let mut keep = vec![false; rows.len()];
    for tier in [Tier::Focus, Tier::Control, Tier::Says, Tier::Text, Tier::OffControl, Tier::OffText] {
        for (k, (text, t)) in rows.iter().enumerate() {
            if *t == tier && used + text.len() < budget_chars {
                used += text.len() + 1;
                keep[k] = true;
            }
        }
    }
    let mut out = header;
    for (k, (text, _)) in rows.iter().enumerate() {
        if keep[k] {
            out.push('\n');
            out.push_str(text);
        }
    }
    let left: Vec<&(String, Tier)> = rows.iter().zip(&keep).filter(|(_, k)| !**k).map(|(r, _)| r).collect();
    if !left.is_empty() {
        let controls = left.iter().filter(|(t, _)| !ids_in(t).is_empty()).count();
        let off = left.iter().filter(|(_, t)| matches!(t, Tier::OffControl | Tier::OffText)).count();
        out.push_str(&format!("\n(Not shown to save space: {} lines, {controls} with ids, {off} off screen. Use find, scroll, or read_screen with more: true.)", left.len()));
    }
    out
}

fn tier_of(line: &Line, has_id: bool, near_focus: bool) -> Tier {
    let says = ["status:", "alert:", "dialog:", "sheet:", "#"].iter().any(|p| line.text.starts_with(p));
    match (near_focus, line.visible, has_id) {
        (true, _, _) => Tier::Focus,
        (false, true, true) => Tier::Control,
        (false, true, false) if says => Tier::Says,
        (false, true, false) => Tier::Text,
        (false, false, true) => Tier::OffControl,
        (false, false, false) => Tier::OffText,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, visible: bool) -> Line {
        Line { text: text.to_string(), visible }
    }

    #[test]
    fn skydive_see_views_map_picture_pixels_to_screen_points() {
        // A Retina-sized window 1440x900 points at (100, 50): the picture is 1024 wide.
        let v = View::of_window([100.0, 50.0, 1440.0, 900.0], LONG_EDGE);
        assert_eq!(v.size, (1024, 640));
        assert!((v.scale - 1024.0 / 1440.0).abs() < 1e-9);
        let (x, y) = v.to_screen(512.0, 320.0).unwrap();
        assert!((x - 820.0).abs() < 1e-6 && (y - 500.0).abs() < 1e-6, "the middle of the picture is the middle of the window");
        let (px, py) = v.to_picture(x, y);
        assert!((px - 512.0).abs() < 1e-6 && (py - 320.0).abs() < 1e-6, "round trip");
        assert_eq!(v.to_screen(-1.0, 10.0), None, "outside the picture");
        assert_eq!(v.to_screen(10.0, 641.0), None);
        assert_eq!(v.to_screen(f64::NAN, 1.0), None);
        // A small window is never blown up.
        let small = View::of_window([0.0, 0.0, 400.0, 300.0], LONG_EDGE);
        assert_eq!((small.size, small.scale), ((400, 300), 1.0));
        assert_eq!(small.to_screen(10.0, 20.0), Some((10.0, 20.0)));
        // A tall window: its height is the long edge.
        assert_eq!(View::of_window([0.0, 0.0, 600.0, 2048.0], LONG_EDGE).size, (300, 1024));
        // Places are centre and size in the same pixels.
        assert_eq!(v.place([100.0 + 144.0, 50.0 + 90.0, 144.0, 45.0]), "@154,80 102x32");
    }

    #[test]
    fn skydive_see_roles_are_short_and_ids_stay() {
        assert_eq!(abbreviate("[e3-12] button \"Submit answer\""), "[e3-12] btn \"Submit answer\"");
        assert_eq!(abbreviate("- [e3-4] option \"Large\" (selected)"), "- [e3-4] opt \"Large\" (selected)");
        assert_eq!(abbreviate("Read the [e3-9] link \"terms\" and [e3-10] checkbox \"I agree\" (not checked)"), "Read the [e3-9] link \"terms\" and [e3-10] chk \"I agree\" (not checked)");
        assert_eq!(abbreviate("[e1-2] text field \"To\" (empty)"), "[e1-2] field \"To\" (empty)");
        assert_eq!(abbreviate("[e1-3] password field \"Password\" (secret: Flow never reads or types here)"), "[e1-3] pwd \"Password\" (secret: Flow never reads or types here)");
        assert_eq!(abbreviate("a [note] button here"), "a [note] button here", "only after an id");
        assert_eq!(abbreviate("[e1-2] buttonish"), "[e1-2] buttonish", "whole role words only");
        assert_eq!(ids_in("Read the [e3-9] link and [e3-10] chk, not [note]"), ["e3-9", "e3-10"]);
    }

    #[test]
    fn skydive_see_the_budget_keeps_focus_and_controls_first() {
        let mut lines = vec![line("# Settings", true), line("[e1-1] text field \"Name\" = \"Ada\" (focused)", true), line("[e1-2] button \"Save\"", true)];
        for n in 0..200 {
            lines.push(line(&format!("A long paragraph of help text number {n} that explains something nobody reads."), n < 20));
        }
        lines.push(line("[e1-3] button \"Delete account\"", false));
        let places: HashMap<String, Frame> = [("e1-1".to_string(), [10.0, 10.0, 200.0, 20.0]), ("e1-2".to_string(), [10.0, 40.0, 60.0, 20.0])].into_iter().collect();
        let state = State { header: "Settings window \"General\"".into(), lines: &lines, places: &places, window: Some([0.0, 0.0, 800.0, 600.0]), focused: Some("e1-1"), with_places: true };
        let out = render(&state, 1_200);
        assert!(out.len() <= 1_200 + 200, "the budget holds, with the one note after it ({} chars)", out.len());
        assert!(out.contains("[e1-1] field \"Name\" = \"Ada\" (focused) @110,20 200x20"), "{out}");
        assert!(out.contains("[e1-2] btn \"Save\" @40,50 60x20"));
        assert!(out.contains("[e1-3] btn \"Delete account\""), "a control off screen comes before plain text off screen");
        assert!(out.starts_with("Settings window \"General\"\nfocus [e1-1]\npicture 800x600"));
        assert!(out.contains("Not shown to save space"), "what is left out is counted");
        assert!(!out.contains("number 150"), "off-screen prose goes first");
    }

    #[test]
    fn skydive_see_long_lists_are_summarized_and_text_is_said_once() {
        let mut lines = vec![line("Footer text", true)];
        for n in 0..40 {
            let text = if n % 10 == 0 { format!("- [e2-{n}] option \"Row {n}\"") } else { format!("- Row {n}") };
            lines.push(line(&text, n < 15));
        }
        lines.push(line("Footer text", true));
        let places = HashMap::new();
        let state = State { header: "Finder window \"Downloads\"".into(), lines: &lines, places: &places, window: None, focused: None, with_places: true };
        let out = render(&state, 50_000);
        assert_eq!(out.matches("Footer text").count(), 1, "repeated text is said once");
        assert!(out.contains("[e2-0] opt") && out.contains("[e2-10] opt"), "rows on screen with ids stay");
        assert!(!out.contains("[e2-20]"), "rows off screen are counted");
        assert!(out.contains("(40 rows in all;"), "{out}");
        assert!(estimate_tokens(&out) < 120, "{} tokens (estimate)", estimate_tokens(&out));
    }

    #[test]
    fn skydive_see_coverage_says_when_a_picture_adds_something() {
        let node = |depth: usize, role: &str, frame: Frame, id: Option<&str>| SightNode {
            id: id.map(str::to_string),
            depth,
            info: super::super::Info { role: role.into(), frame: Some(frame), ..Default::default() },
        };
        let window = Some([0.0, 0.0, 1000.0, 800.0]);
        // A game: one big canvas-like group with nothing inside.
        let game = vec![node(0, "AXWindow", [0.0, 0.0, 1000.0, 800.0], None), node(1, "AXGroup", [0.0, 30.0, 1000.0, 770.0], None)];
        assert!(coverage(&game, window).poor());
        // A form: many controls and words.
        let mut form = vec![node(0, "AXWindow", [0.0, 0.0, 1000.0, 800.0], None)];
        for n in 0..6 {
            form.push(node(1, "AXButton", [10.0, 40.0 * n as f64, 80.0, 30.0], Some("e1")));
        }
        assert!(!coverage(&form, window).poor());
        assert_eq!(coverage(&form, window).controls, 6);
    }

    #[test]
    fn skydive_see_echoes_repeats_and_places_cost_nothing_when_unneeded() {
        let none = HashMap::new();
        assert_eq!(compact_line("[e1-1] close button \"close\"", &none, None), "[e1-1] close");
        assert_eq!(compact_line("[e1-4] button \"Button\" (off)", &none, None), "[e1-4] btn (off)");
        assert_eq!(compact_line("[e1-5] button \"Save\"", &none, None), "[e1-5] btn \"Save\"", "a real label stays");
        assert_eq!(compact_line("It can change during the day. It can change during the day. Done.", &none, None), "It can change during the day. Done.");
        let lines = vec![line("[e1-2] button \"Save\"", true)];
        let places: HashMap<String, Frame> = [("e1-2".to_string(), [10.0, 40.0, 60.0, 20.0])].into_iter().collect();
        let state = |with_places| State { header: "W".into(), lines: &lines, places: &places, window: Some([0.0, 0.0, 800.0, 600.0]), focused: None, with_places };
        assert_eq!(render(&state(false), 5_000), "W\n[e1-2] btn \"Save\"", "the text covers the window: ids alone");
        assert_eq!(render(&state(true), 5_000), "W\npicture 800x600\n[e1-2] btn \"Save\" @40,50 60x20");
    }

    #[test]
    fn skydive_see_changes_are_shortened_the_same_way() {
        let places: HashMap<String, Frame> = [("e3-1".to_string(), [0.0, 0.0, 100.0, 20.0])].into_iter().collect();
        let view = View::of_window([0.0, 0.0, 500.0, 400.0], LONG_EDGE);
        let out = compact_changes("What changed on screen:\n+ [e3-1] button \"Next\"\n- status: Wrong", &places, Some(&view));
        assert_eq!(out, "What changed on screen:\n+ [e3-1] btn \"Next\" @50,10 100x20\n- status: Wrong");
    }

    #[test]
    fn skydive_see_the_budget_is_configurable() {
        assert_eq!(DEFAULT_TOKENS, 1_500);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
    }
}
