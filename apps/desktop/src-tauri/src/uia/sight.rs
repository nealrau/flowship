//! Flow's reading of a window as plain text (D79), the eyes of screen tasks.
//!
//! Instead of a screenshot after every step, Flow reads the window's
//! accessibility tree as a short outline, the way a screen reader would:
//!
//! - headings as `#`, paragraphs as one line each, with math written out as
//!   text (`3x + 5 = 20`, `6/8`, `2^3 + √(16)`) from MathML that web pages
//!   expose (KaTeX and MathJax keep it for assistive technology);
//! - every control as `[e3-12] button "Submit answer"`, with its value and
//!   state, so an action can name it by id;
//! - pictures, graphs, and media as `[e3-20] image "Coordinate graph"` or
//!   `[e3-21] video "Lecture"`, so Flow knows when to `look` or `listen`;
//! - live regions as `status: Correct!`, which is how most pages answer.
//!
//! After an action, [`changes`] compares two readings line by line, so Flow
//! hears only what changed ("+ Correct!", "- [e3-13] button "Submit answer""),
//! the way a person notices the page react.
//!
//! Everything here is pure: it takes the nodes a platform walked, in depth
//! first order with their depth, and returns lines. Secret fields never show a
//! value. Text the page hides far off to the side (skip links) is left out.

use super::{Frame, Info, element_actions, label_of, password_like, plain_role, truncate, value_of};

/// One element of a walk, with the id the registry gave it, if any.
#[derive(Clone, Debug)]
pub struct SightNode {
    pub id: Option<String>,
    pub info: Info,
    pub depth: usize,
}

/// One line of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// At least part of it is inside the window's visible area.
    pub visible: bool,
}

/// What a reading includes.
#[derive(Clone, Copy, Debug)]
pub struct SightOptions {
    /// Characters of outline to keep; the rest is summarized by count.
    pub max_chars: usize,
}

impl Default for SightOptions {
    fn default() -> SightOptions {
        SightOptions { max_chars: 9_000 }
    }
}

/// Characters of a value shown in a line.
const VALUE_CHARS: usize = 160;
/// Characters of one paragraph line.
const PARAGRAPH_CHARS: usize = 1_200;
/// Pages put "skip to content" links this far off to the side.
const OFF_TO_THE_SIDE: f64 = 2_000.0;

/// Whether an element (by id) deserves one: controls, fields, pictures,
/// media, and the focused element. Static text and layout do not.
pub fn wants_id(info: &Info) -> bool {
    if info.focused {
        return true;
    }
    if is_media(info) || matches!(info.role.as_str(), "AXImage" | "AXWebArea" | "AXScrollArea" | "AXTable" | "AXList" | "AXOutline") {
        return true;
    }
    if is_math(info) || info.role == "AXStaticText" || info.role == "AXHeading" {
        return !element_actions(info).is_empty() && info.actions.iter().any(|a| a != "AXScrollToVisible" && a != "AXShowMenu");
    }
    !element_actions(info).is_empty()
}

fn is_math(info: &Info) -> bool {
    info.subrole.starts_with("AXMath") || info.subrole == "AXDocumentMath" || info.role.starts_with("AXMath")
}

fn is_media(info: &Info) -> bool {
    let kind = |s: &str| {
        let s = s.to_ascii_lowercase();
        s.contains("video") || s.contains("audio")
    };
    kind(&info.subrole) || kind(&info.role) || matches!(info.role_description.to_ascii_lowercase().as_str(), "video" | "audio" | "video player" | "audio player")
}

/// Text inside a static text element: its value, else its label.
fn own_text(info: &Info) -> String {
    let value = info.value.clone().unwrap_or_default();
    if !value.trim().is_empty() {
        return value;
    }
    [&info.title, &info.description].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_default()
}

/// Collapses runs of whitespace and trims.
fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A JSON-style quoted label, with inner quotes kept readable.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "'"))
}

struct Tree<'a> {
    nodes: &'a [SightNode],
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    window: Option<Frame>,
}

impl<'a> Tree<'a> {
    fn new(nodes: &'a [SightNode], window: Option<Frame>) -> Tree<'a> {
        let mut children = vec![Vec::new(); nodes.len()];
        let mut roots = Vec::new();
        // The nearest earlier node one level up is the parent.
        let mut stack: Vec<usize> = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            while let Some(&top) = stack.last() {
                if nodes[top].depth >= node.depth {
                    stack.pop();
                } else {
                    break;
                }
            }
            match stack.last() {
                Some(&parent) => children[parent].push(i),
                None => roots.push(i),
            }
            stack.push(i);
        }
        Tree { nodes, children, roots, window }
    }

    fn info(&self, i: usize) -> &Info {
        &self.nodes[i].info
    }

    fn id(&self, i: usize) -> Option<&str> {
        self.nodes[i].id.as_deref()
    }

    /// Hidden on purpose: zero-sized with nothing inside, or parked far off to the side.
    fn hidden(&self, i: usize) -> bool {
        let info = self.info(i);
        if info.focused {
            return false;
        }
        let Some(f) = info.frame else { return false };
        if let Some(w) = self.window
            && (f[0] + f[2] < w[0] - OFF_TO_THE_SIDE || f[0] > w[0] + w[2] + OFF_TO_THE_SIDE)
        {
            return true;
        }
        (f[2] < 1.0 || f[3] < 1.0) && self.children[i].is_empty() && !matches!(info.role.as_str(), "AXTextArea" | "AXTextField" | "AXComboBox")
    }

    fn visible(&self, i: usize) -> bool {
        match (self.info(i).frame, self.window) {
            (Some(f), Some(w)) => f[0] < w[0] + w[2] && f[0] + f[2] > w[0] && f[1] < w[1] + w[3] && f[1] + f[3] > w[1],
            _ => true,
        }
    }

    /* ------------------------------------------------------------ math */

    fn math(&self, i: usize) -> String {
        let info = self.info(i);
        let kids: Vec<usize> = self.children[i].iter().copied().filter(|&k| !self.hidden(k)).collect();
        let slot = |name: &str| kids.iter().copied().find(|&k| self.info(k).slot == name);
        match info.subrole.as_str() {
            "AXMathFraction" => {
                let num = slot("numerator").or(kids.first().copied()).map(|k| self.math(k)).unwrap_or_default();
                let den = slot("denominator").or(kids.get(1).copied()).map(|k| self.math(k)).unwrap_or_default();
                format!("{}/{}", grouped(&num), grouped(&den))
            }
            "AXMathSquareRoot" => format!("√({})", self.math_join(&kids)),
            "AXMathRoot" => {
                let radicand = slot("radicand").or(kids.first().copied()).map(|k| self.math(k)).unwrap_or_default();
                let index = slot("index").or(kids.get(1).copied()).map(|k| self.math(k)).unwrap_or_default();
                match index.trim() {
                    "" | "2" => format!("√({radicand})"),
                    "3" => format!("∛({radicand})"),
                    "4" => format!("∜({radicand})"),
                    n => format!("({radicand})^(1/{n})"),
                }
            }
            "AXMathSubscriptSuperscript" | "AXMathUnderOver" | "AXMathMultiscript" => {
                let (low, high) = if info.subrole == "AXMathUnderOver" { ("under", "over") } else { ("sub", "sup") };
                let base = slot("base").or(kids.first().copied());
                let mut lower = slot(low);
                let mut upper = slot(high);
                if lower.is_none() && upper.is_none() {
                    // Without the platform's slots: base and one script read as a power, three as both.
                    match kids.len() {
                        2 => upper = kids.get(1).copied(),
                        n if n >= 3 => {
                            lower = kids.get(1).copied();
                            upper = kids.get(2).copied();
                        }
                        _ => {}
                    }
                }
                let mut out = base.map(|k| self.math(k)).unwrap_or_default();
                if let Some(k) = lower {
                    out.push('_');
                    out.push_str(&script(&self.math(k)));
                }
                if let Some(k) = upper {
                    out.push('^');
                    out.push_str(&script(&self.math(k)));
                }
                out
            }
            "AXMathTable" => format!("[{}]", kids.iter().map(|&k| self.math(k)).collect::<Vec<_>>().join("; ")),
            "AXMathTableRow" => kids.iter().map(|&k| self.math(k)).collect::<Vec<_>>().join(", "),
            _ if kids.is_empty() => tidy(&own_text(info)),
            _ => self.math_join(&kids),
        }
    }

    /// Joins math pieces: names and numbers run together ("3x"), operators get spaces.
    fn math_join(&self, kids: &[usize]) -> String {
        let mut out = String::new();
        for (n, &k) in kids.iter().enumerate() {
            let piece = self.math(k);
            if piece.is_empty() {
                continue;
            }
            let operator = self.info(k).subrole == "AXMathOperator" && is_spaced_operator(&piece);
            let unary = operator && (n == 0 || out.is_empty() || out.ends_with(['(', ' ']));
            if operator && !unary {
                out.truncate(out.trim_end().len());
                out.push(' ');
                out.push_str(&piece);
                out.push(' ');
            } else if piece == "," {
                out.push_str(", ");
            } else {
                out.push_str(&piece);
            }
        }
        out.trim().to_string()
    }

    /* ---------------------------------------------------------- inline */

    /// A node whose content reads as part of a sentence.
    fn is_inline(&self, i: usize) -> bool {
        let info = self.info(i);
        if is_math(info) || info.role == "AXStaticText" {
            return true;
        }
        if matches!(info.role.as_str(), "AXLink" | "AXImage") && !self.is_block_link(i) {
            return true;
        }
        // Groups are block elements (WebKit gives a div or a p one; plain spans get none).
        false
    }

    /// Links that hold headings or several lines are blocks of their own.
    fn is_block_link(&self, i: usize) -> bool {
        self.children[i].iter().any(|&k| matches!(self.info(k).role.as_str(), "AXHeading" | "AXList" | "AXTable"))
    }

    fn inline(&self, i: usize, out: &mut Vec<String>) {
        if self.hidden(i) {
            return;
        }
        let info = self.info(i);
        if info.subrole == "AXDocumentMath" || (is_math(info) && !self.children[i].is_empty()) {
            out.push(self.math(i));
            return;
        }
        match info.role.as_str() {
            "AXStaticText" => out.push(own_text(info)),
            "AXLink" => {
                let mut words = Vec::new();
                for &k in &self.children[i] {
                    self.inline(k, &mut words);
                }
                let text = tidy(&join_pieces(&words));
                let label = if text.is_empty() { label_of(info) } else { text };
                out.push(match self.id(i) {
                    Some(id) => format!(" [{id}] link {} ", quote(&truncate(&label, 120))),
                    None => label,
                });
            }
            "AXImage" => {
                let label = label_of(info);
                let shown = if label.is_empty() { "image".to_string() } else { format!("image {}", quote(&label)) };
                out.push(match self.id(i) {
                    Some(id) => format!(" [{id}] {shown} "),
                    None => format!(" [{shown}] "),
                });
            }
            _ => {
                for &k in &self.children[i] {
                    self.inline(k, out);
                }
            }
        }
    }

    fn inline_text(&self, i: usize) -> String {
        let mut pieces = Vec::new();
        self.inline(i, &mut pieces);
        tidy(&join_pieces(&pieces))
    }

    /* ----------------------------------------------------------- lines */

    fn push(&self, out: &mut Vec<Line>, i: usize, text: String) {
        let text = tidy(&text);
        if text.is_empty() {
            return;
        }
        out.push(Line { text: truncate(&text, PARAGRAPH_CHARS), visible: self.visible(i) });
    }

    /// One control as a line: `[id] role "label" = "value" (state)`.
    fn control(&self, i: usize) -> String {
        let info = self.info(i);
        let mut role = plain_role(&info.role, &info.subrole);
        if info.role == "AXRadioButton" && info.subrole == "AXTabButton" {
            role = "tab".into();
        }
        if is_media(info) {
            role = if info.subrole.to_ascii_lowercase().contains("audio") || info.role_description.to_ascii_lowercase().contains("audio") { "audio" } else { "video" }.into();
        }
        let mut label = label_of(info);
        if label.is_empty() && matches!(info.role.as_str(), "AXLink" | "AXButton" | "AXRadioButton" | "AXCheckBox" | "AXMenuItem" | "AXCell" | "AXRow") {
            label = truncate(&self.inline_text(i), 120);
        }
        let mut text = match self.id(i) {
            Some(id) => format!("[{id}] {role}"),
            None => role,
        };
        if !label.is_empty() {
            text.push(' ');
            text.push_str(&quote(&label));
        }
        if password_like(info) {
            text.push_str(" (secret: Flow never reads or types here)");
            return text;
        }
        let value = match info.role.as_str() {
            "AXTextField" | "AXTextArea" | "AXComboBox" => info.value.clone().filter(|v| !v.is_empty()).map(|v| truncate(&v, VALUE_CHARS)),
            _ => value_of(info),
        };
        match (info.role.as_str(), value.as_deref()) {
            ("AXCheckBox" | "AXRadioButton", Some("true")) if info.subrole != "AXTabButton" => text.push_str(" (checked)"),
            ("AXCheckBox" | "AXRadioButton", Some("false")) if info.subrole != "AXTabButton" => text.push_str(" (not checked)"),
            ("AXTextField" | "AXTextArea" | "AXComboBox", None) => text.push_str(" (empty)"),
            (_, Some(v)) if !matches!(info.role.as_str(), "AXCheckBox" | "AXRadioButton") && v != label => {
                text.push_str(" = ");
                text.push_str(&quote(v));
            }
            _ => {}
        }
        if info.selected || (info.subrole == "AXTabButton" && value.as_deref() == Some("true")) {
            text.push_str(" (selected)");
        }
        if info.focused {
            text.push_str(" (focused)");
        }
        if !info.enabled {
            text.push_str(" (off)");
        }
        text
    }

    fn block(&self, i: usize, out: &mut Vec<Line>) {
        if self.hidden(i) {
            return;
        }
        let info = self.info(i);
        let role = info.role.as_str();
        match role {
            "AXWebArea" => {
                let title = [&info.description, &info.title].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_default();
                let mut line = if title.is_empty() { "page".to_string() } else { format!("page {}", quote(&title)) };
                if info.busy {
                    line.push_str(" (loading)");
                }
                self.push(out, i, line);
                self.children_blocks(i, out);
            }
            "AXHeading" => {
                let level = info.value.as_deref().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| (1..=6).contains(n)).unwrap_or(2);
                let mut text = self.inline_text(i);
                if text.is_empty() {
                    text = label_of(info);
                }
                if let Some(id) = self.id(i).filter(|_| !element_actions(info).is_empty() && info.actions.iter().any(|a| a == "AXPress")) {
                    text = format!("[{id}] {text}");
                }
                self.push(out, i, format!("{} {text}", "#".repeat(level)));
            }
            "AXStaticText" => self.push(out, i, own_text(info)),
            "AXList" | "AXOutline" => {
                let items: Vec<usize> = self.children[i].iter().copied().filter(|&k| !self.hidden(k)).collect();
                for k in items {
                    let item = self.info(k);
                    if matches!(item.role.as_str(), "AXGroup" | "AXRow" | "AXStaticText") && self.children[k].iter().all(|&c| self.hidden(c) || self.is_inline(c)) {
                        let text = self.inline_text(k);
                        let text = if text.is_empty() { own_text(item) } else { text };
                        // An option of a web dropdown's list is pressed to choose it: it keeps its id.
                        let line = match self.id(k).filter(|_| item.actions.iter().any(|a| a == "AXPress")) {
                            Some(id) => format!("- [{id}] option {}{}", quote(&truncate(&text, 120)), if item.selected { " (selected)" } else { "" }),
                            None => format!("- {text}"),
                        };
                        self.push(out, k, line);
                    } else {
                        self.block(k, out);
                    }
                }
            }
            "AXTable" => {
                for &row in &self.children[i] {
                    if self.hidden(row) || self.info(row).role != "AXRow" {
                        continue;
                    }
                    let cells: Vec<String> = self.children[row].iter().filter(|&&c| !self.hidden(c)).map(|&c| self.inline_text(c)).collect();
                    if cells.iter().any(|c| !c.is_empty()) {
                        self.push(out, row, format!("| {} |", cells.join(" | ")));
                    }
                }
            }
            _ if is_math(info) => self.push(out, i, self.math(i)),
            "AXImage" => self.push(out, i, self.control(i)),
            _ if is_media(info) => {
                self.push(out, i, self.control(i));
                self.children_blocks(i, out);
            }
            "AXGroup" | "AXSplitGroup" | "AXLayoutArea" | "AXLayoutItem" | "AXScrollArea" | "AXToolbar" | "AXTabGroup" | "AXWindow" | "AXSheet" | "AXUnknown" | "AXBrowser" | "AXSplitter" => {
                // Live regions and dialogs say what they are; layout says nothing.
                let lead = match info.subrole.as_str() {
                    "AXApplicationStatus" => Some("status:"),
                    "AXApplicationAlert" | "AXApplicationAlertDialog" => Some("alert:"),
                    "AXApplicationDialog" | "AXDialog" | "AXSystemDialog" => Some("dialog:"),
                    _ if role == "AXSheet" => Some("sheet:"),
                    _ => None,
                };
                let clickable = self.id(i).is_some() && info.actions.iter().any(|a| a == "AXPress") && role == "AXGroup";
                if clickable {
                    // A clickable card: one line for the control, its words in it.
                    let text = self.inline_text(i);
                    let label = if label_of(info).is_empty() { truncate(&text, 160) } else { label_of(info) };
                    let id = self.id(i).unwrap_or_default();
                    self.push(out, i, format!("[{id}] clickable {}", quote(&label)));
                    if !self.children[i].iter().all(|&k| self.hidden(k) || self.is_inline(k)) {
                        self.children_blocks(i, out);
                    }
                    return;
                }
                if let Some(lead) = lead {
                    let text = self.inline_text(i);
                    let label = label_of(info);
                    let words = match (label.is_empty(), text.is_empty()) {
                        (false, true) => label,
                        (true, false) => text,
                        (false, false) if text.contains(&label) => text,
                        (false, false) => format!("{label}: {text}"),
                        (true, true) => String::new(),
                    };
                    if !words.is_empty() {
                        self.push(out, i, format!("{lead} {words}"));
                    }
                    if !self.children[i].iter().all(|&k| self.hidden(k) || self.is_inline(k)) {
                        self.children_blocks(i, out);
                    }
                    return;
                }
                if role == "AXGroup" && !self.children[i].is_empty() && self.children[i].iter().all(|&k| self.hidden(k) || self.is_inline(k)) {
                    self.push(out, i, self.inline_text(i));
                    return;
                }
                if self.children[i].is_empty() {
                    if self.id(i).is_some() {
                        self.push(out, i, self.control(i));
                    } else {
                        let words = label_of(info);
                        if !words.is_empty() && role == "AXGroup" {
                            self.push(out, i, words);
                        }
                    }
                    return;
                }
                self.children_blocks(i, out);
            }
            _ => {
                // Controls and anything else that can be acted on.
                if self.id(i).is_some() || !label_of(info).is_empty() || info.value.is_some() {
                    self.push(out, i, self.control(i));
                }
                // Text fields, buttons, and links keep their own words; containers go on.
                if !matches!(
                    role,
                    "AXTextField"
                        | "AXTextArea"
                        | "AXComboBox"
                        | "AXButton"
                        | "AXLink"
                        | "AXCheckBox"
                        | "AXRadioButton"
                        | "AXPopUpButton"
                        | "AXMenuButton"
                        | "AXSlider"
                        | "AXIncrementor"
                        | "AXStepper"
                        | "AXMenuItem"
                        | "AXCell"
                        | "AXDisclosureTriangle"
                ) {
                    self.children_blocks(i, out);
                } else if matches!(role, "AXPopUpButton" | "AXMenuButton" | "AXComboBox") {
                    // Its menu or list, while it is open: the options it offers, to choose by id.
                    for &k in &self.children[i] {
                        if matches!(self.info(k).role.as_str(), "AXMenu" | "AXList") && !self.hidden(k) {
                            self.block(k, out);
                        }
                    }
                } else if role == "AXCell" || role == "AXLink" {
                    // Their words are in the label already.
                }
            }
        }
    }

    fn children_blocks(&self, i: usize, out: &mut Vec<Line>) {
        // Runs of inline siblings read as one line; everything else on its own.
        let mut run: Vec<usize> = Vec::new();
        let flush = |run: &mut Vec<usize>, out: &mut Vec<Line>| {
            if run.is_empty() {
                return;
            }
            let mut pieces = Vec::new();
            for &k in run.iter() {
                self.inline(k, &mut pieces);
            }
            let text = tidy(&join_pieces(&pieces));
            if !text.is_empty() {
                let visible = run.iter().any(|&k| self.visible(k));
                out.push(Line { text: truncate(&text, PARAGRAPH_CHARS), visible });
            }
            run.clear();
        };
        for &k in &self.children[i] {
            if self.hidden(k) {
                continue;
            }
            if self.is_inline(k) {
                run.push(k);
            } else {
                flush(&mut run, out);
                self.block(k, out);
            }
        }
        flush(&mut run, out);
    }
}

/// Operators that read better with a space on each side.
fn is_spaced_operator(op: &str) -> bool {
    matches!(op.trim(), "+" | "-" | "\u{2212}" | "=" | "<" | ">" | "\u{2264}" | "\u{2265}" | "\u{2260}" | "\u{00D7}" | "\u{00F7}" | "\u{00B7}" | "\u{00B1}" | "\u{2248}" | "\u{2192}" | "\u{2208}")
}

/// A fraction's part in parentheses unless it is a single name or number.
fn grouped(part: &str) -> String {
    let simple = !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '.');
    if simple { part.to_string() } else { format!("({part})") }
}

/// An exponent or index: bare when it is one token, else in parentheses.
fn script(part: &str) -> String {
    let simple = !part.is_empty() && (part.chars().all(|c| c.is_ascii_digit()) || part.chars().count() == 1);
    if simple { part.to_string() } else { format!("({part})") }
}

/// Joins sentence pieces: text keeps its own spacing; controls and math get a space where they touch words.
fn join_pieces(pieces: &[String]) -> String {
    let mut out = String::new();
    for piece in pieces {
        if piece.is_empty() {
            continue;
        }
        let needs_space = !out.is_empty()
            && !out.ends_with(char::is_whitespace)
            && !piece.starts_with(char::is_whitespace)
            && !piece.starts_with(['.', ',', ':', ';', '!', '?', ')'])
            && !out.ends_with('(')
            && (out.ends_with(|c: char| c.is_alphanumeric() || c == ')' || c == '"') && piece.starts_with(|c: char| c.is_alphanumeric() || c == '[' || c == '(' || c == '√' || c == '"'));
        if needs_space {
            out.push(' ');
        }
        out.push_str(piece);
    }
    out
}

/// The outline of a walked window, within `options.max_chars`.
pub fn read(nodes: &[SightNode], window: Option<Frame>, options: SightOptions) -> (Vec<Line>, Option<String>) {
    let tree = Tree::new(nodes, window);
    let mut lines = Vec::new();
    for &root in &tree.roots {
        tree.block(root, &mut lines);
    }
    // A heading line repeated by its region's label, or a paragraph read twice.
    lines.dedup_by(|b, a| a.text == b.text);
    fit(lines, options.max_chars)
}

/// Keeps the visible lines and as many around them as fit; says what was left out.
fn fit(lines: Vec<Line>, max_chars: usize) -> (Vec<Line>, Option<String>) {
    let total: usize = lines.iter().map(|l| l.text.len() + 1).sum();
    if total <= max_chars || lines.is_empty() {
        return (lines, None);
    }
    let first = lines.iter().position(|l| l.visible).unwrap_or(0);
    let last = lines.iter().rposition(|l| l.visible).unwrap_or(first);
    let mut start = first;
    let mut end = first; // exclusive
    let mut used = 0usize;
    // The visible part first, from the top, as far as it fits.
    while end <= last && used + lines[end].text.len() + 1 <= max_chars {
        used += lines[end].text.len() + 1;
        end += 1;
    }
    // Then alternate below and above while there is room.
    loop {
        let mut grew = false;
        if end < lines.len() && used + lines[end].text.len() + 1 <= max_chars {
            used += lines[end].text.len() + 1;
            end += 1;
            grew = true;
        }
        if start > 0 && used + lines[start - 1].text.len() + 1 <= max_chars {
            start -= 1;
            used += lines[start].text.len() + 1;
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let above = start;
    let below = lines.len() - end;
    let mut notes = Vec::new();
    if above > 0 {
        notes.push(format!("{above} line{} above", if above == 1 { "" } else { "s" }));
    }
    if below > 0 {
        notes.push(format!("{below} line{} below", if below == 1 { "" } else { "s" }));
    }
    let note = format!("Not shown: {}. Scroll, use find, or read again with more: true.", notes.join(" and "));
    (lines.into_iter().skip(start).take(end - start).collect(), Some(note))
}

/// What changed between two readings of the same window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// Lines in both.
    pub kept: usize,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// So much changed that the whole new reading says more than the difference.
    pub fn is_big(&self) -> bool {
        let changed = self.added.len() + self.removed.len();
        changed > 8 && changed * 2 > self.kept + changed
    }
}

/// Line-by-line difference: a longest common subsequence for ordinary
/// sizes, and a multiset comparison when both readings are very long.
pub fn changes(before: &[Line], after: &[Line]) -> Changes {
    let a: Vec<&str> = before.iter().map(|l| l.text.as_str()).collect();
    let b: Vec<&str> = after.iter().map(|l| l.text.as_str()).collect();
    if a.len().saturating_mul(b.len()) > 1_500_000 {
        let mut pool: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        for line in &a {
            *pool.entry(line).or_default() += 1;
        }
        let mut out = Changes::default();
        for line in &b {
            match pool.get_mut(line) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    out.kept += 1;
                }
                _ => out.added.push((*line).to_string()),
            }
        }
        for line in &a {
            if let Some(n) = pool.get_mut(line)
                && *n > 0
            {
                *n -= 1;
                out.removed.push((*line).to_string());
            }
        }
        return out;
    }
    let (n, m) = (a.len(), b.len());
    let mut table = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if a[i] == b[j] { table[i + 1][j + 1] + 1 } else { table[i + 1][j].max(table[i][j + 1]) };
        }
    }
    let mut out = Changes::default();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            out.kept += 1;
            i += 1;
            j += 1;
        } else if table[i + 1][j] >= table[i][j + 1] {
            out.removed.push(a[i].to_string());
            i += 1;
        } else {
            out.added.push(b[j].to_string());
            j += 1;
        }
    }
    out.removed.extend(a[i..].iter().map(|s| s.to_string()));
    out.added.extend(b[j..].iter().map(|s| s.to_string()));
    out
}

/// The difference in words for the model, at most `max_lines` lines of it.
pub fn describe(changes: &Changes, max_lines: usize) -> String {
    if changes.is_empty() {
        return "Nothing on screen changed.".into();
    }
    let mut out = vec!["What changed on screen:".to_string()];
    let total = changes.added.len() + changes.removed.len();
    for line in changes.added.iter().map(|l| format!("+ {l}")).chain(changes.removed.iter().map(|l| format!("- {l}"))).take(max_lines) {
        out.push(line);
    }
    if total > max_lines {
        out.push(format!("(and {} more changed lines; read the screen to see everything)", total - max_lines));
    }
    out.join("\n")
}

/// Lines as one block of text.
pub fn text(lines: &[Line]) -> String {
    lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node: role, subrole, value, frame, with an id when given.
    fn n(depth: usize, role: &str, subrole: &str, value: &str, id: Option<&str>) -> SightNode {
        SightNode {
            id: id.map(str::to_string),
            depth,
            info: Info {
                role: role.into(),
                subrole: subrole.into(),
                value: (!value.is_empty()).then(|| value.to_string()),
                frame: Some([100.0, 100.0 + depth as f64, 50.0, 20.0]),
                enabled: true,
                ..Info::default()
            },
        }
    }

    fn titled(mut node: SightNode, title: &str) -> SightNode {
        node.info.title = title.into();
        node
    }

    fn acting(mut node: SightNode) -> SightNode {
        node.info.actions = vec!["AXPress".into()];
        node
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    const WINDOW: Option<Frame> = Some([0.0, 0.0, 1200.0, 900.0]);

    /// The practice page's first problem, as Safari exposed it (tests/pages/practice.html).
    fn problem_one() -> Vec<SightNode> {
        vec![
            n(0, "AXWebArea", "", "", Some("e1-1")),
            n(1, "AXHeading", "", "1", None),
            n(2, "AXStaticText", "", "Practice set: Equations and graphs", None),
            n(1, "AXGroup", "", "", None),
            n(2, "AXStaticText", "", "Problem 1 of 6. Score: 0 of 6.", None),
            titled(n(1, "AXGroup", "AXLandmarkRegion", "", None), "Problem 1"),
            n(2, "AXHeading", "", "2", None),
            n(3, "AXStaticText", "", "Problem 1", None),
            n(2, "AXGroup", "", "", None),
            n(3, "AXStaticText", "", "Solve for ", None),
            n(3, "AXGroup", "AXDocumentMath", "", None),
            n(4, "AXGroup", "AXMathIdentifier", "", None),
            n(5, "AXStaticText", "", "x", None),
            n(3, "AXStaticText", "", ": ", None),
            n(3, "AXGroup", "AXDocumentMath", "", None),
            n(4, "AXGroup", "AXMathNumber", "", None),
            n(5, "AXStaticText", "", "3", None),
            n(4, "AXGroup", "AXMathIdentifier", "", None),
            n(5, "AXStaticText", "", "x", None),
            n(4, "AXGroup", "AXMathOperator", "", None),
            n(5, "AXStaticText", "", "+", None),
            n(4, "AXGroup", "AXMathNumber", "", None),
            n(5, "AXStaticText", "", "5", None),
            n(4, "AXGroup", "AXMathOperator", "", None),
            n(5, "AXStaticText", "", "=", None),
            n(4, "AXGroup", "AXMathNumber", "", None),
            n(5, "AXStaticText", "", "20", None),
            n(2, "AXStaticText", "", "Answer", None),
            {
                let mut field = titled(acting(n(2, "AXTextArea", "", "", Some("e1-7"))), "Answer");
                field.info.frame = Some([494.0, 441.0, 2.0, 2.0]);
                field
            },
            titled(acting(n(2, "AXButton", "", "", Some("e1-8"))), "Submit answer"),
            n(2, "AXGroup", "AXEmptyGroup", "", None),
        ]
    }

    #[test]
    fn reads_a_web_problem_as_text_with_math_written_out() {
        let (lines, note) = read(&problem_one(), WINDOW, SightOptions::default());
        assert_eq!(note, None);
        assert_eq!(
            texts(&lines),
            vec![
                "page",
                "# Practice set: Equations and graphs",
                "Problem 1 of 6. Score: 0 of 6.",
                "## Problem 1",
                "Solve for x: 3x + 5 = 20",
                "Answer",
                "[e1-7] text area \"Answer\" (empty)",
                "[e1-8] button \"Submit answer\"",
            ]
        );
    }

    #[test]
    fn writes_fractions_powers_and_roots() {
        let mut nodes = vec![
            n(0, "AXGroup", "", "", None),
            n(1, "AXStaticText", "", "Evaluate ", None),
            n(1, "AXGroup", "AXDocumentMath", "", None),
            n(2, "AXGroup", "AXMathSubscriptSuperscript", "", None),
            n(3, "AXGroup", "AXMathNumber", "", None),
            n(4, "AXStaticText", "", "2", None),
            n(3, "AXGroup", "AXMathNumber", "", None),
            n(4, "AXStaticText", "", "3", None),
            n(2, "AXGroup", "AXMathOperator", "", None),
            n(3, "AXStaticText", "", "+", None),
            n(2, "AXGroup", "AXMathSquareRoot", "", None),
            n(3, "AXGroup", "AXMathNumber", "", None),
            n(4, "AXStaticText", "", "16", None),
            n(2, "AXGroup", "AXMathOperator", "", None),
            n(3, "AXStaticText", "", "+", None),
            n(2, "AXGroup", "AXMathFraction", "", None),
            n(3, "AXGroup", "AXMathRow", "", None),
            n(4, "AXGroup", "AXMathIdentifier", "", None),
            n(5, "AXStaticText", "", "x", None),
            n(4, "AXGroup", "AXMathOperator", "", None),
            n(5, "AXStaticText", "", "+", None),
            n(4, "AXGroup", "AXMathNumber", "", None),
            n(5, "AXStaticText", "", "1", None),
            n(3, "AXGroup", "AXMathNumber", "", None),
            n(4, "AXStaticText", "", "4", None),
        ];
        let (lines, _) = read(&nodes, WINDOW, SightOptions::default());
        assert_eq!(texts(&lines), vec!["Evaluate 2^3 + √(16) + (x + 1)/4"]);

        // With the platform's slots, a subscript is a subscript.
        nodes = vec![
            n(0, "AXGroup", "AXDocumentMath", "", None),
            n(1, "AXGroup", "AXMathSubscriptSuperscript", "", None),
            n(2, "AXGroup", "AXMathIdentifier", "", None),
            n(3, "AXStaticText", "", "a", None),
            n(2, "AXGroup", "AXMathNumber", "", None),
            n(3, "AXStaticText", "", "1", None),
        ];
        nodes[2].info.slot = "base";
        nodes[4].info.slot = "sub";
        let (lines, _) = read(&nodes, WINDOW, SightOptions::default());
        assert_eq!(texts(&lines), vec!["a_1"]);
    }

    #[test]
    fn marks_pictures_media_status_and_states() {
        let mut graph = titled(n(1, "AXImage", "", "", Some("e2-3")), "");
        graph.info.description = "Coordinate graph".into();
        let mut video = n(1, "AXGroup", "AXVideo", "", Some("e2-4"));
        video.info.description = "Lecture".into();
        let mut tab = titled(acting(n(1, "AXRadioButton", "AXTabButton", "1", Some("e2-5"))), "DeltaMath Student Application");
        tab.info.selected = true;
        let off = {
            let mut b = titled(acting(n(1, "AXButton", "", "", Some("e2-6"))), "Next");
            b.info.enabled = false;
            b
        };
        let nodes = vec![n(0, "AXGroup", "", "", None), graph, video, tab, off, n(1, "AXGroup", "AXApplicationStatus", "", None), n(2, "AXStaticText", "", "Correct!", None), {
            let mut f = titled(acting(n(1, "AXTextField", "AXSecureTextField", "", Some("e2-7"))), "Password");
            f.info.value = None;
            f
        }];
        let (lines, _) = read(&nodes, WINDOW, SightOptions::default());
        assert_eq!(
            texts(&lines),
            vec![
                "[e2-3] image \"Coordinate graph\"",
                "[e2-4] video \"Lecture\"",
                "[e2-5] tab \"DeltaMath Student Application\" (selected)",
                "[e2-6] button \"Next\" (off)",
                "status: Correct!",
                "[e2-7] password field \"Password\" (secret: Flow never reads or types here)",
            ]
        );
    }

    #[test]
    fn leaves_out_skip_links_parked_off_to_the_side() {
        let mut skip = titled(acting(n(1, "AXLink", "", "", Some("e1-2"))), "Skip to content");
        skip.info.frame = Some([-9983.0, 139.0, 116.0, 36.0]);
        let nodes = vec![n(0, "AXGroup", "", "", None), skip, n(1, "AXStaticText", "", "Welcome", None)];
        let (lines, _) = read(&nodes, WINDOW, SightOptions::default());
        assert_eq!(texts(&lines), vec!["Welcome"]);
    }

    #[test]
    fn long_pages_keep_what_is_visible_and_count_the_rest() {
        let mut nodes = vec![n(0, "AXGroup", "AXLandmarkMain", "", None)];
        for i in 0..200 {
            let mut t = n(1, "AXHeading", "", "3", None);
            t.info.frame = Some([10.0, i as f64 * 40.0, 300.0, 30.0]);
            nodes.push(t);
            let mut s = n(2, "AXStaticText", "", &format!("Section {i}"), None);
            s.info.frame = Some([10.0, i as f64 * 40.0, 300.0, 30.0]);
            nodes.push(s);
        }
        let (lines, note) = read(&nodes, Some([0.0, 2000.0, 1200.0, 800.0]), SightOptions { max_chars: 600 });
        let text = text(&lines);
        assert!(text.contains("### Section 50"), "the visible part is kept: {text}");
        assert!(text.len() <= 600);
        let note = note.unwrap();
        assert!(note.contains("above") && note.contains("below"), "{note}");
    }

    #[test]
    fn changes_name_only_what_changed() {
        let line = |t: &str| Line { text: t.into(), visible: true };
        let before = vec![line("## Problem 2"), line("Simplify 6/8"), line("[e1-7] text area \"Answer\" (empty)"), line("[e1-8] button \"Submit answer\"")];
        let after = vec![
            line("## Problem 2"),
            line("Simplify 6/8"),
            line("[e1-7] text area \"Answer: start fraction 3 over 4 end fraction\" (empty)"),
            line("[e1-9] button \"Next problem\""),
            line("status: Correct!"),
        ];
        let c = changes(&before, &after);
        assert_eq!(c.kept, 2);
        assert_eq!(c.added.len(), 3);
        assert_eq!(c.removed, vec!["[e1-7] text area \"Answer\" (empty)".to_string(), "[e1-8] button \"Submit answer\"".to_string()]);
        assert!(!c.is_big());
        let said = describe(&c, 10);
        assert!(said.starts_with("What changed on screen:\n+ "), "{said}");
        assert!(said.contains("+ status: Correct!") && said.contains("- [e1-8] button \"Submit answer\""));
        assert_eq!(describe(&changes(&before, &before), 10), "Nothing on screen changed.");

        let many: Vec<Line> = (0..30).map(|i| line(&format!("new {i}"))).collect();
        assert!(changes(&before, &many).is_big());
    }
}
