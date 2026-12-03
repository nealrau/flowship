//! Flow's native see-and-act layer (D72): it reads the front window, or a
//! named app's front window, as an outline of accessibility elements, and
//! acts on them by id. It powers the Flow MCP tools (`crate::mcp`) and
//! Clicky-style pointing in Agent.
//!
//! | Module | What it does |
//! |---|---|
//! | `registry` | element ids, their generation, and when they expire |
//! | `keys` | shortcuts such as "cmd+shift+t" as macOS key codes |
//! | `macos` | the [`Platform`] on macOS: Accessibility, CGEventPostToPid |
//! | `unsupported` | every other system (Windows UI Automation comes later) |
//!
//! Rules that hold for every caller:
//!
//! - Nothing moves the user's real pointer. Presses, values, focus, and menu
//!   commands are accessibility messages; keys and scrolling are events posted
//!   to the target process only.
//! - Secure text fields and anything password-like are refused in every case,
//!   and their values are never returned.
//! - Every acting call takes a [`Permit`] from the caller: the verdict of
//!   `flowship_core::ui_risk::decide_ui` (built from [`Uia::describe`]) and,
//!   after a pause, the user's answer. It shows Flow's cursor in Watch or
//!   Ninja mode, honors Esc and [`Uia::stop`], and appends to the action log
//!   with the client's name.
//! - Ids expire when the window they came from stops being the front window
//!   of its app (or, for a front-app outline, when another app comes forward).
//!
//! The calls block (accessibility messages wait for the target app, bounded
//! by short timeouts); async callers run them on a blocking thread.

mod keys;
mod registry;
pub mod sight;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unsupported;

use crate::agent::{AgentVisual, Cursor, CursorAction, Mode, Outcome, Rect};
use flowship_core::permissions::Verdict;
pub use keys::Chord;
use registry::{Registry, Scope};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
pub type Native = macos::Mac;
#[cfg(not(target_os = "macos"))]
pub type Native = unsupported::Unsupported;

/// Labels and values are cut to this many characters.
const MAX_LABEL: usize = 80;
/// Nodes one outline may visit; large web pages stop here.
const WALK_NODES: usize = 4_000;
/// Flow's cursor stays this long after an action.
const LINGER: Duration = Duration::from_millis(1_200);

/// `[x, y, width, height]` in screen points, origin at the top left of the main display.
pub type Frame = [f64; 4];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AppRef {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bundle_id: String,
    pub pid: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WindowRef {
    pub title: String,
    pub frame: Frame,
}

/// What the platform reads about one element.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    /// Accessibility role, such as "AXButton".
    pub role: String,
    pub subrole: String,
    pub title: String,
    pub description: String,
    pub placeholder: String,
    pub identifier: String,
    pub help: String,
    /// Never set for secure fields.
    pub value: Option<String>,
    pub frame: Option<Frame>,
    pub enabled: bool,
    pub focused: bool,
    /// Accessibility action names, such as "AXPress".
    pub actions: Vec<String>,
    pub value_settable: bool,
    /// A selected tab, row, or item (`AXSelected`).
    pub selected: bool,
    /// The element is still loading (`AXElementBusy`, set on web areas).
    pub busy: bool,
    /// What the app calls this kind of element, such as "video" or "tab".
    pub role_description: String,
    /// Where it sits in its parent's math: "base", "sub", "sup", "under",
    /// "over", "index", "radicand", "numerator", "denominator"; else empty.
    pub slot: &'static str,
}

/// One element of a walk, with its nesting level (0 is the window).
pub struct Node<H> {
    pub handle: H,
    pub info: Info,
    pub depth: usize,
}

/// An element as callers see it (the Flow MCP element shape).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Element {
    pub id: String,
    /// Plain role: "button", "text field", "menu item".
    pub role: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    pub frame: Frame,
    pub enabled: bool,
    pub focused: bool,
    /// What `press`, `set_value`, `type`, and `scroll` accept here.
    pub actions: Vec<&'static str>,
    pub depth: usize,
    /// The accessibility role and subrole, for callers that want them.
    #[serde(skip)]
    pub ax_role: String,
    #[serde(skip)]
    pub subrole: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Outline {
    pub app: AppRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowRef>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<String>,
    pub elements: Vec<Element>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub app: AppRef,
    pub matches: Vec<Element>,
    pub truncated: bool,
}

/// What the platform can do. One implementation per system; tests use a fake.
pub trait Platform: Send + Sync + 'static {
    type Handle: Clone + Send + Sync + 'static;

    /// FlowShip may read and act on other apps (Accessibility).
    fn trusted(&self) -> bool;
    fn front_app(&self) -> Result<AppRef, UiaError>;
    /// A running app by name or bundle id.
    fn find_app(&self, query: &str) -> Result<AppRef, UiaError>;
    /// Turns on web content where an app only builds it for assistive technology.
    fn prepare(&self, app: &AppRef);
    /// The app's front window: focused, else main, else first.
    fn front_window(&self, app: &AppRef) -> Option<(Self::Handle, WindowRef)>;
    fn same(&self, a: &Self::Handle, b: &Self::Handle) -> bool;
    fn hash(&self, h: &Self::Handle) -> u64;
    /// Depth first, at most `max_nodes`, under a time budget.
    fn walk(&self, root: &Self::Handle, max_nodes: usize) -> Vec<Node<Self::Handle>>;
    /// Fresh information, or None when the element is gone.
    fn read(&self, h: &Self::Handle) -> Option<Info>;
    /// The message of the dialog or sheet around an element, else its window's title.
    fn context(&self, h: &Self::Handle) -> String;
    fn focused(&self, app: &AppRef) -> Option<Self::Handle>;
    fn perform(&self, h: &Self::Handle, ax_action: &str) -> Result<(), UiaError>;
    fn set_value(&self, h: &Self::Handle, info: &Info, value: &str) -> Result<(), UiaError>;
    /// Picks a pop-up button's item by title.
    fn pick(&self, h: &Self::Handle, title: &str) -> Result<(), UiaError>;
    fn focus(&self, h: &Self::Handle) -> Result<(), UiaError>;
    /// The menu item at `path` from the menu bar down.
    fn menu_item(&self, app: &AppRef, path: &[String]) -> Result<(Self::Handle, Info), UiaError>;
    /// Inserts text into `target` (focused already); returns paste, accessibility, or keys.
    fn insert(&self, app: &AppRef, target: &Self::Handle, text: &str, front: bool, stopped: &dyn Fn() -> bool) -> Result<&'static str, UiaError>;
    fn key(&self, pid: i32, chord: &Chord) -> Result<(), UiaError>;
    fn scroll(&self, pid: i32, at: (f64, f64), lines_x: i32, lines_y: i32) -> Result<(), UiaError>;
    /// Secure Event Input is on somewhere (a password field has the keyboard).
    fn secure_input(&self) -> bool;
    fn is_front(&self, app: &AppRef) -> bool;
    fn activate(&self, app: &AppRef) -> bool;
    /// The point shows this app (so Flow's cursor would be over it, not over another window).
    fn visible_at(&self, x: f64, y: f64, pid: i32) -> bool;
    /// Browser tabs in every window of the app: the tab, what it says, and its window's title.
    fn tabs(&self, _app: &AppRef) -> Vec<(Self::Handle, Info, String)> {
        Vec::new()
    }
    /// Makes this window its app's main window (without activating the app).
    fn raise_window_of(&self, _element: &Self::Handle) -> bool {
        false
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UiaError {
    /// Systems without the layer yet (see `unsupported`).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    #[error("{0}")]
    Unsupported(String),
    #[error("FlowShip needs the Accessibility permission to read and act on other apps. Turn on FlowShip in System Settings, Privacy & Security, Accessibility.")]
    NoAccessibility,
    #[error("FlowShip needs the Screen Recording permission to look at the screen. Turn on FlowShip in System Settings, Privacy & Security, Screen Recording.")]
    NoScreenRecording,
    #[error("No running app matches \"{0}\".")]
    NoApp(String),
    #[error("That element id is from an earlier screen. Read the screen again for current ids.")]
    Stale,
    #[error("There is no element with the id \"{0}\". Read the screen for current ids.")]
    UnknownId(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Blocked(String),
    #[error("{0}")]
    NeedsApproval(String),
    #[error("Flow was stopped.")]
    Stopped,
    /// Ninja mode: the user is working in this app, so keys would land in their work.
    #[error("You are using {0} right now. In Ninja mode Flow does not press keys or type in the app you are using; it waits until you switch to another app.")]
    UserBusy(String),
    #[error("{0}")]
    NotPossible(String),
    #[error("{0}")]
    Failed(String),
}

impl UiaError {
    /// The Flow MCP error code (docs/mcp-protocol.md).
    pub fn code(&self) -> &'static str {
        match self {
            UiaError::Unsupported(_) | UiaError::NotPossible(_) => "unsupported",
            UiaError::NoAccessibility | UiaError::NoScreenRecording => "permission_missing",
            UiaError::NoApp(_) | UiaError::UnknownId(_) | UiaError::NotFound(_) => "not_found",
            UiaError::Stale => "stale_element",
            UiaError::Refused(_) | UiaError::Blocked(_) => "blocked",
            UiaError::NeedsApproval(_) => "denied",
            UiaError::Stopped => "stopped",
            UiaError::UserBusy(_) => "user_busy",
            UiaError::Failed(_) => "internal_error",
        }
    }
}

/// The caller's decision about one action: the verdict from
/// `flowship_core::ui_risk::decide_ui` (or `permissions::decide`) and, when
/// it paused, whether the user said yes.
#[derive(Clone, Debug, PartialEq)]
pub struct Permit {
    pub verdict: Verdict,
    pub approved: bool,
}

impl Permit {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn run(reason: &str) -> Permit {
        Permit { verdict: Verdict::Run(reason.to_string()), approved: false }
    }

    fn check(&self) -> Result<(), UiaError> {
        match &self.verdict {
            Verdict::Run(_) => Ok(()),
            Verdict::Pause(_) if self.approved => Ok(()),
            Verdict::Pause(reason) => Err(UiaError::NeedsApproval(reason.clone())),
            Verdict::Block(reason) => Err(UiaError::Blocked(reason.clone())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

impl Direction {
    pub fn parse(s: &str) -> Option<Direction> {
        match s {
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            "left" => Some(Direction::Left),
            "right" => Some(Direction::Right),
            _ => None,
        }
    }
}

/// One action on the interface.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// `action`: press, show_menu, increment, decrement, confirm, cancel, pick, raise.
    Press { element: String, action: String },
    SetValue { element: String, value: String },
    /// Not a Flow MCP tool (typing focuses first); for Agent and later callers.
    #[allow(dead_code)]
    Focus { element: String },
    /// Into `element` after focusing it, or into the focused element of the front app.
    Type { text: String, element: Option<String> },
    Key { keys: String, repeat: u32, app: Option<String> },
    Menu { path: Vec<String>, app: Option<String> },
    Scroll { direction: Direction, element: Option<String>, amount: u32 },
}

impl Act {
    /// The kind `ui_risk::UiKind::parse` takes, and the action log's tool name.
    pub fn kind(&self) -> &'static str {
        match self {
            Act::Press { .. } => "press",
            Act::SetValue { .. } => "set_value",
            Act::Focus { .. } => "focus",
            Act::Type { .. } => "type",
            Act::Key { .. } => "key",
            Act::Menu { .. } => "menu",
            Act::Scroll { .. } => "scroll",
        }
    }
}

/// What `ui_risk::decide_ui` needs about an action, read from its target. The
/// caller builds `UiAction { kind: UiKind::parse(t.kind), role: &t.role,
/// subrole: &t.subrole, label: &t.label, context: &t.context, app: &t.app,
/// bundle_id: &t.bundle_id, keys: &t.keys, text: &t.text, action: &t.action,
/// secure: t.secure }` from it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct UiTarget {
    pub kind: &'static str,
    pub role: String,
    pub subrole: String,
    pub label: String,
    pub context: String,
    pub app: String,
    pub bundle_id: String,
    pub keys: String,
    pub text: String,
    pub action: String,
    /// The target is a secure or password-like field, or Secure Event Input is on.
    pub secure: bool,
}

/// What an action did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Acted {
    pub message: String,
    pub screen_changed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<&'static str>,
}

/// (client, tool, description, outcome) into the action log.
pub type LogHook = Arc<dyn Fn(Option<&str>, &str, &str, Outcome) + Send + Sync>;

/// How the rest of FlowShip shows and records actions.
#[derive(Clone)]
pub struct Hooks {
    /// Shows or hides Flow's cursor.
    pub visual: Arc<dyn Fn(&AgentVisual) + Send + Sync>,
    /// Watch or Ninja, as set now.
    pub mode: Arc<dyn Fn() -> Mode + Send + Sync>,
    pub log: LogHook,
    /// Says a caption when spoken replies are on; true when it will be spoken.
    pub say: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Esc belongs to these actions while true.
    pub escape: Arc<dyn Fn(bool) + Send + Sync>,
}

impl Hooks {
    /// Hooks that do nothing, for tests and tools.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn quiet(mode: Mode) -> Hooks {
        Hooks {
            visual: Arc::new(|_| {}),
            mode: Arc::new(move || mode),
            log: Arc::new(|_, _, _, _| {}),
            say: Arc::new(|_| false),
            escape: Arc::new(|_| {}),
        }
    }
}

/// The see-and-act layer over one platform.
pub struct Uia<P: Platform> {
    platform: P,
    registry: Mutex<Registry<P::Handle>>,
    /// Moves on with every stop (Esc, Stop, mcp stop); an action for an older number ends.
    stops: AtomicU64,
    /// Moves on with every visual, so an older one's delayed hide does nothing.
    visuals: Arc<AtomicU64>,
    hooks: Hooks,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Cuts text to `max` characters on a character boundary, with an ellipsis.
pub fn truncate(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('\u{2026}');
    out
}

/// Words that mark a field as a password or another secret, in every mode.
const SECRET_WORDS: &[&str] = &[
    "password", "passwort", "mot de passe", "contrase\u{f1}a", "senha", "wachtwoord", "passcode", "passphrase", "pin", "one-time code", "one time code",
    "verification code", "security code", "cvv", "cvc", "card number", "recovery key", "api key", "token", "secret", "seed phrase",
];

/// A secure text field, or a text entry labeled like a password or another secret.
pub fn password_like(info: &Info) -> bool {
    if info.role == "AXSecureTextField" || info.subrole == "AXSecureTextField" {
        return true;
    }
    if !matches!(info.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") {
        return false;
    }
    [&info.title, &info.description, &info.placeholder, &info.identifier, &info.help].iter().any(|t| mentions_secret(t))
}

fn mentions_secret(text: &str) -> bool {
    let words = format!(" {} ", text.to_lowercase().replace(|c: char| !c.is_alphanumeric() && c != '-', " "));
    SECRET_WORDS.iter().any(|w| words.contains(&format!(" {w} ")))
}

/// The plain role a caller sees: "button", "text field", "menu item".
pub fn plain_role(role: &str, subrole: &str) -> String {
    let by_subrole = match subrole {
        "AXSecureTextField" => Some("password field"),
        "AXSearchField" => Some("search field"),
        "AXTabButton" => Some("tab"),
        "AXToggle" => Some("toggle"),
        "AXSwitch" => Some("switch"),
        "AXCloseButton" => Some("close button"),
        "AXMinimizeButton" => Some("minimize button"),
        "AXZoomButton" | "AXFullScreenButton" => Some("zoom button"),
        "AXDialog" | "AXSystemDialog" => Some("dialog"),
        _ => None,
    };
    if let Some(name) = by_subrole {
        return name.into();
    }
    match role {
        "AXButton" => "button",
        "AXLink" => "link",
        "AXTextField" => "text field",
        "AXTextArea" => "text area",
        "AXStaticText" => "text",
        "AXCheckBox" => "checkbox",
        "AXRadioButton" => "radio button",
        "AXPopUpButton" => "pop-up button",
        "AXMenuButton" => "menu button",
        "AXComboBox" => "combo box",
        "AXSlider" => "slider",
        "AXIncrementor" | "AXStepper" => "stepper",
        "AXMenuItem" => "menu item",
        "AXMenuBarItem" => "menu bar item",
        "AXMenu" => "menu",
        "AXRow" => "row",
        "AXCell" => "cell",
        "AXColumn" => "column",
        "AXTable" => "table",
        "AXOutline" => "outline",
        "AXList" => "list",
        "AXBrowser" => "browser",
        "AXScrollArea" => "scroll area",
        "AXWebArea" => "web area",
        "AXImage" => "image",
        "AXHeading" => "heading",
        "AXTabGroup" => "tab group",
        "AXToolbar" => "toolbar",
        "AXGroup" => "group",
        "AXWindow" => "window",
        "AXSheet" => "sheet",
        "AXDisclosureTriangle" => "disclosure triangle",
        "AXProgressIndicator" => "progress indicator",
        "AXColorWell" => "color well",
        "AXDateField" => "date field",
        "AXSplitGroup" => "split group",
        "AXValueIndicator" => "value indicator",
        "AXLevelIndicator" => "level indicator",
        other => return words_of(other.strip_prefix("AX").unwrap_or(other)),
    }
    .into()
}

/// "PopoverDismissRegion" as "popover dismiss region".
fn words_of(camel: &str) -> String {
    let mut out = String::new();
    for (i, c) in camel.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push(' ');
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// True for a role query such as "button", "Text Field", "text_field", or
/// "AXButton". A query also matches roles that end with it, so "button"
/// finds pop-up and radio buttons and "field" finds search fields.
pub fn role_matches(query: &str, plain: &str, ax_role: &str) -> bool {
    let q = query.trim().to_lowercase().replace(['_', '-'], " ");
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    if q.is_empty() {
        return true;
    }
    let compact = q.replace(' ', "");
    let ax = ax_role.to_lowercase();
    q == plain || compact == ax || compact == ax.trim_start_matches("ax") || plain.ends_with(&format!(" {q}")) || plain == q.trim_end_matches('s')
}

/// What callers may do with an element.
fn element_actions(info: &Info) -> Vec<&'static str> {
    let mut out = Vec::new();
    let secret = password_like(info);
    for (ax, name) in [
        ("AXPress", "press"),
        ("AXShowMenu", "show_menu"),
        ("AXIncrement", "increment"),
        ("AXDecrement", "decrement"),
        ("AXConfirm", "confirm"),
        ("AXCancel", "cancel"),
        ("AXPick", "pick"),
        ("AXRaise", "raise"),
    ] {
        if info.actions.iter().any(|a| a == ax) && !out.contains(&name) {
            out.push(name);
        }
    }
    // A press works through AXPick or AXConfirm where that is the element's action.
    if !out.contains(&"press") && (out.contains(&"pick") || out.contains(&"confirm")) {
        out.insert(0, "press");
    }
    if secret {
        return Vec::new();
    }
    if info.value_settable || info.role == "AXPopUpButton" {
        out.push("set_value");
    }
    if matches!(info.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox") && info.enabled {
        out.push("type");
    }
    if matches!(info.role.as_str(), "AXScrollArea" | "AXList" | "AXTable" | "AXOutline" | "AXWebArea" | "AXBrowser") {
        out.push("scroll");
    }
    out
}

/// The label a caller sees: title, description, placeholder, help; for plain text, its value.
fn label_of(info: &Info) -> String {
    let label = [&info.title, &info.description, &info.placeholder, &info.help].into_iter().find(|t| !t.trim().is_empty()).cloned().unwrap_or_default();
    if label.is_empty() && info.role == "AXStaticText" {
        return info.value.clone().map(|v| truncate(&v, MAX_LABEL)).unwrap_or_default();
    }
    truncate(&label, MAX_LABEL)
}

/// Layout containers without a label add nothing to an outline.
fn worth_listing(info: &Info) -> bool {
    if info.focused {
        return true;
    }
    let sized = info.frame.is_some_and(|f| f[2] >= 1.0 && f[3] >= 1.0);
    if !sized {
        return false;
    }
    let labeled = !label_of(info).is_empty();
    match info.role.as_str() {
        "AXGroup" | "AXSplitGroup" | "AXLayoutArea" | "AXLayoutItem" | "AXUnknown" | "AXSplitter" | "AXValueIndicator" | "AXMatte" | "AXRuler" | "AXGrowArea" => labeled,
        "AXStaticText" | "AXHeading" | "AXImage" => labeled,
        "AXScrollArea" | "AXWebArea" | "AXTable" | "AXOutline" | "AXList" | "AXBrowser" | "AXTabGroup" | "AXToolbar" | "AXWindow" | "AXSheet" => true,
        _ => labeled || !element_actions(info).is_empty(),
    }
}

/// An element's value for callers: never for secret fields, truncated, checkboxes as true or false.
fn value_of(info: &Info) -> Option<String> {
    if password_like(info) || info.role == "AXStaticText" {
        return None;
    }
    let value = info.value.as_ref()?;
    if matches!(info.role.as_str(), "AXCheckBox" | "AXRadioButton") || matches!(info.subrole.as_str(), "AXToggle" | "AXSwitch") {
        return match value.as_str() {
            "1" | "true" => Some("true".into()),
            "0" | "false" => Some("false".into()),
            _ => None,
        };
    }
    (!value.is_empty()).then(|| truncate(value, MAX_LABEL))
}

fn center(frame: Frame) -> (f64, f64) {
    (frame[0] + frame[2] / 2.0, frame[1] + frame[3] / 2.0)
}

/// "Pressed "Save" in TextEdit."
fn quoted(label: &str, role: &str) -> String {
    if label.is_empty() { format!("the {role}") } else { format!("\"{label}\"") }
}

/// Menu titles match ignoring case and spacing, and three dots match the ellipsis.
pub fn menu_title_matches(want: &str, have: &str) -> bool {
    let norm = |s: &str| s.trim().replace("...", "\u{2026}").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    norm(want) == norm(have)
}

impl<P: Platform> Uia<P> {
    pub fn new(platform: P, hooks: Hooks) -> Uia<P> {
        Uia { platform, registry: Mutex::new(Registry::default()), stops: AtomicU64::new(0), visuals: Arc::new(AtomicU64::new(0)), hooks }
    }

    pub fn platform(&self) -> &P {
        &self.platform
    }

    /// FlowShip has Accessibility, so it can read and act.
    pub fn platform_trusted(&self) -> bool {
        self.platform.trusted()
    }

    /// Shows, for a moment, which client is reading the screen (no cursor).
    pub fn reading(&self, client: Option<&str>, label: &str) {
        self.show(label, None, None, CursorAction::Think, client, 0, LINGER);
    }

    /// Shows a message from a client beside Flow's ring, long enough to read.
    pub fn caption(&self, client: Option<&str>, text: &str) {
        let words = text.split_whitespace().count() as u64;
        self.show(&truncate(text, 200), None, None, CursorAction::Think, client, 0, Duration::from_millis((2_500 + words * 350).min(12_000)));
    }

    fn ready(&self) -> Result<(), UiaError> {
        if self.platform.trusted() { Ok(()) } else { Err(UiaError::NoAccessibility) }
    }

    fn app(&self, app: Option<&str>) -> Result<AppRef, UiaError> {
        match app.map(str::trim).filter(|a| !a.is_empty()) {
            Some(query) => self.platform.find_app(query),
            None => self.platform.front_app(),
        }
    }

    /// Reads the front window, or the named app's, as an outline of at most `max_elements`.
    pub fn outline(&self, app: Option<&str>, max_elements: usize) -> Result<Outline, UiaError> {
        self.ready()?;
        let app_ref = self.app(app)?;
        self.platform.prepare(&app_ref);
        let Some((root, window)) = self.platform.front_window(&app_ref) else {
            return Ok(Outline { app: app_ref, window: None, focused: None, elements: Vec::new(), total: 0, truncated: false });
        };
        let nodes = self.platform.walk(&root, WALK_NODES);
        let mut registry = lock(&self.registry);
        registry.enter(Scope { pid: app_ref.pid, window: root, front: app.is_none() }, |a, b| self.platform.same(a, b));
        let mut elements = Vec::new();
        let mut total = 0;
        let mut focused = None;
        for node in nodes {
            if !worth_listing(&node.info) {
                continue;
            }
            total += 1;
            if elements.len() >= max_elements.max(1) {
                continue;
            }
            let hash = self.platform.hash(&node.handle);
            let Some(id) = registry.add(node.handle, node.info.clone(), hash, |a, b| self.platform.same(a, b)) else { continue };
            if node.info.focused {
                focused = Some(id.clone());
            }
            elements.push(element(id, &node.info, node.depth));
        }
        let truncated = total > elements.len();
        Ok(Outline { app: app_ref, window: Some(window), focused, elements, total, truncated })
    }

    /// Elements of the front window (or the named app's) whose label, value,
    /// or description contains `text`, limited to `role`, at most `max_results`.
    pub fn find(&self, text: Option<&str>, role: Option<&str>, app: Option<&str>, max_results: usize) -> Result<Found, UiaError> {
        self.ready()?;
        let app_ref = self.app(app)?;
        self.platform.prepare(&app_ref);
        let Some((root, _)) = self.platform.front_window(&app_ref) else {
            return Ok(Found { app: app_ref, matches: Vec::new(), truncated: false });
        };
        let nodes = self.platform.walk(&root, WALK_NODES);
        let needle = text.map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty());
        let mut registry = lock(&self.registry);
        registry.enter(Scope { pid: app_ref.pid, window: root, front: app.is_none() }, |a, b| self.platform.same(a, b));
        let mut matches = Vec::new();
        let mut truncated = false;
        for node in nodes {
            let info = &node.info;
            let plain = plain_role(&info.role, &info.subrole);
            if role.is_some_and(|r| !role_matches(r, &plain, &info.role)) {
                continue;
            }
            if let Some(needle) = &needle {
                let value = if password_like(info) { None } else { info.value.as_deref() };
                let hay = [Some(info.title.as_str()), Some(info.description.as_str()), Some(info.placeholder.as_str()), Some(info.help.as_str()), Some(info.identifier.as_str()), value];
                if !hay.into_iter().flatten().any(|h| h.to_lowercase().contains(needle.as_str())) {
                    continue;
                }
            }
            if !info.frame.is_some_and(|f| f[2] >= 1.0 && f[3] >= 1.0) && !info.focused {
                continue;
            }
            if matches.len() >= max_results.max(1) {
                truncated = true;
                break;
            }
            let hash = self.platform.hash(&node.handle);
            if let Some(id) = registry.add(node.handle, node.info.clone(), hash, |a, b| self.platform.same(a, b)) {
                matches.push(element(id, &node.info, node.depth));
            }
        }
        Ok(Found { app: app_ref, matches, truncated })
    }

    /// The element an id names, if the window it came from is still in front
    /// and the element is still there. Expired ids clear the registry.
    fn resolve(&self, id: &str) -> Result<(P::Handle, Info, AppRef), UiaError> {
        let mut registry = lock(&self.registry);
        let (handle, scope) = {
            let entry = registry.get(id)?;
            let scope = registry.scope().cloned().ok_or(UiaError::Stale)?;
            (entry.handle.clone(), scope)
        };
        if !self.scope_current(&scope) {
            registry.invalidate();
            return Err(UiaError::Stale);
        }
        drop(registry);
        let info = self.platform.read(&handle).ok_or(UiaError::Stale)?;
        let app = self.app_of(scope.pid)?;
        Ok((handle, info, app))
    }

    fn app_of(&self, pid: i32) -> Result<AppRef, UiaError> {
        let front = self.platform.front_app()?;
        if front.pid == pid {
            return Ok(front);
        }
        self.platform.find_app(&format!("pid:{pid}"))
    }

    /// The window an outline read is still its app's front window (and, for a
    /// front-app outline, that app is still in front).
    fn scope_current(&self, scope: &Scope<P::Handle>) -> bool {
        let Ok(app) = self.app_of(scope.pid) else { return false };
        if scope.front && !self.platform.is_front(&app) {
            return false;
        }
        self.platform.front_window(&app).is_some_and(|(window, _)| self.platform.same(&window, &scope.window))
    }

    /// After an action: true (and every id expires) when the window changed.
    fn note_change(&self) -> bool {
        let mut registry = lock(&self.registry);
        let Some(scope) = registry.scope().cloned() else { return false };
        if self.scope_current(&scope) {
            return false;
        }
        registry.invalidate();
        true
    }

    /// What `ui_risk::decide_ui` needs to judge `act`. Errors such as an
    /// expired id surface here, before anyone is asked.
    pub fn describe(&self, act: &Act) -> Result<UiTarget, UiaError> {
        self.ready()?;
        let kind = act.kind();
        let from = |handle: &P::Handle, info: &Info, app: &AppRef| UiTarget {
            kind,
            role: info.role.clone(),
            subrole: info.subrole.clone(),
            label: label_of(info),
            context: truncate(&self.platform.context(handle), 300),
            app: app.name.clone(),
            bundle_id: app.bundle_id.clone(),
            secure: password_like(info) || self.platform.secure_input(),
            ..UiTarget::default()
        };
        Ok(match act {
            Act::Press { element, action } => {
                let (handle, info, app) = self.resolve(element)?;
                UiTarget { action: if action == "press" { String::new() } else { action.clone() }, ..from(&handle, &info, &app) }
            }
            Act::SetValue { element, value } => {
                let (handle, info, app) = self.resolve(element)?;
                UiTarget { text: value.clone(), ..from(&handle, &info, &app) }
            }
            Act::Focus { element } | Act::Scroll { element: Some(element), .. } => {
                let (handle, info, app) = self.resolve(element)?;
                from(&handle, &info, &app)
            }
            Act::Type { text, element } => {
                let (handle, info, app) = match element {
                    Some(id) => self.resolve(id)?,
                    None => self.focused_target(None)?,
                };
                UiTarget { text: text.clone(), ..from(&handle, &info, &app) }
            }
            Act::Key { keys, app, .. } => {
                let app_ref = self.app(app.as_deref())?;
                let mut target = match self.platform.focused(&app_ref).and_then(|h| self.platform.read(&h).map(|i| (h, i))) {
                    Some((handle, info)) => from(&handle, &info, &app_ref),
                    None => UiTarget { kind, app: app_ref.name.clone(), bundle_id: app_ref.bundle_id.clone(), secure: self.platform.secure_input(), ..UiTarget::default() },
                };
                target.keys = keys.clone();
                target
            }
            Act::Menu { path, app } => {
                let app_ref = self.app(app.as_deref())?;
                let (title, parents) = path.split_last().ok_or_else(|| UiaError::NotFound("The menu path is empty.".into()))?;
                UiTarget {
                    kind,
                    role: "AXMenuItem".into(),
                    label: title.clone(),
                    context: parents.join(" > "),
                    app: app_ref.name.clone(),
                    bundle_id: app_ref.bundle_id.clone(),
                    ..UiTarget::default()
                }
            }
            Act::Scroll { element: None, .. } => {
                let app_ref = self.platform.front_app()?;
                UiTarget { kind, app: app_ref.name.clone(), bundle_id: app_ref.bundle_id.clone(), ..UiTarget::default() }
            }
        })
    }

    /// The focused element of the named app, or of the front app.
    fn focused_target(&self, app: Option<&str>) -> Result<(P::Handle, Info, AppRef), UiaError> {
        let app_ref = self.app(app)?;
        let handle = self.platform.focused(&app_ref).ok_or_else(|| UiaError::NotFound(format!("Nothing in {} has the keyboard focus. Give an element id.", app_ref.name)))?;
        let info = self.platform.read(&handle).ok_or_else(|| UiaError::NotFound("The focused element went away.".into()))?;
        Ok((handle, info, app_ref))
    }

    /// Stops what is running now (Esc, Stop, mcp stop) and hides Flow's cursor.
    pub fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.visuals.fetch_add(1, Ordering::SeqCst);
        (self.hooks.visual)(&AgentVisual { active: false, mode: (self.hooks.mode)(), label: None, cursor: None, target: None, client: None });
        (self.hooks.escape)(false);
    }

    /// Shows Flow's cursor at `at` for a moment, labeled for the client. In
    /// Ninja mode it shows only where the target app can be seen.
    #[allow(clippy::too_many_arguments)]
    fn show(&self, label: &str, at: Option<(f64, f64)>, target: Option<Frame>, action: CursorAction, client: Option<&str>, pid: i32, linger: Duration) {
        let mode = (self.hooks.mode)();
        let visible = at.is_none_or(|(x, y)| mode == Mode::Watch || self.platform.visible_at(x, y, pid));
        let generation = self.visuals.fetch_add(1, Ordering::SeqCst) + 1;
        let label = match client {
            Some(c) => format!("{c} is using Flow: {label}"),
            None => label.to_string(),
        };
        (self.hooks.escape)(true);
        (self.hooks.visual)(&AgentVisual {
            active: true,
            mode,
            label: Some(label),
            cursor: at.filter(|_| visible).map(|(x, y)| Cursor { x, y, action }),
            target: target.filter(|_| visible).map(|f| Rect { x: f[0], y: f[1], width: f[2], height: f[3] }),
            client: client.map(str::to_string),
        });
        let (visual, escape, mode_hook, visuals) = (self.hooks.visual.clone(), self.hooks.escape.clone(), self.hooks.mode.clone(), self.visuals.clone());
        std::thread::spawn(move || {
            std::thread::sleep(linger);
            if visuals.load(Ordering::SeqCst) == generation {
                visual(&AgentVisual { active: false, mode: mode_hook(), label: None, cursor: None, target: None, client: None });
                escape(false);
            }
        });
    }

    /// Runs one action under `permit`, logs it, and shows Flow's cursor.
    pub fn act(&self, act: &Act, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        let tool = format!("ui.{}", act.kind());
        let result = self.ready().and_then(|()| self.act_inner(act, permit, client));
        let (outcome, description) = match &result {
            Ok(done) => (Outcome::Done, done.message.clone()),
            Err(e @ (UiaError::Refused(_) | UiaError::Blocked(_))) => (Outcome::Denied, format!("Blocked: {e}")),
            Err(UiaError::NeedsApproval(reason)) => (Outcome::Denied, format!("Not done without your OK: {reason}")),
            Err(UiaError::Stopped) => (Outcome::Denied, "Stopped before it finished.".to_string()),
            Err(e) => (Outcome::Failed, format!("Did not work: {e}")),
        };
        (self.hooks.log)(client, &tool, &description, outcome);
        result
    }

    fn act_inner(&self, act: &Act, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        let stop = self.stops.load(Ordering::SeqCst);
        let stopped = || self.stops.load(Ordering::SeqCst) != stop;
        match act {
            Act::Press { element, action } => {
                let (handle, info, app) = self.resolve(element)?;
                refuse_secret(&info, "press")?;
                permit.check()?;
                let ax = self.press_action(&info, action)?;
                if !info.enabled {
                    return Err(UiaError::NotPossible(format!("{} is turned off right now.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)))));
                }
                self.bring_forward(&app);
                self.point_at(&info, &format!("Pressing {}", quoted(&label_of(&info), "control")), CursorAction::Click, client, app.pid);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                self.platform.perform(&handle, ax)?;
                let what = quoted(&label_of(&info), &plain_role(&info.role, &info.subrole));
                let verb = if action == "press" { "Pressed".to_string() } else { format!("Did {} on", action.replace('_', " ")) };
                Ok(self.done(format!("{verb} {what} in {}.", app.name), None))
            }
            Act::SetValue { element, value } => {
                let (handle, info, app) = self.resolve(element)?;
                refuse_secret(&info, "set a value in")?;
                permit.check()?;
                if !info.enabled {
                    return Err(UiaError::NotPossible("That control is turned off right now.".into()));
                }
                self.bring_forward(&app);
                self.point_at(&info, &format!("Setting {}", quoted(&label_of(&info), "value")), CursorAction::Click, client, app.pid);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                if info.role == "AXPopUpButton" && !info.value_settable {
                    self.platform.pick(&handle, value)?;
                } else if info.value_settable {
                    self.platform.set_value(&handle, &info, value)?;
                } else {
                    return Err(UiaError::NotPossible(format!("{} does not take a value.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)))));
                }
                Ok(self.done(format!("Set the value of {} in {}.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)), app.name), None))
            }
            Act::Focus { element } => {
                let (handle, info, app) = self.resolve(element)?;
                refuse_secret(&info, "focus")?;
                permit.check()?;
                self.bring_forward(&app);
                self.point_at(&info, &format!("Focusing {}", quoted(&label_of(&info), "control")), CursorAction::Click, client, app.pid);
                self.platform.focus(&handle)?;
                Ok(self.done(format!("Focused {} in {}.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)), app.name), None))
            }
            Act::Type { text, element } => {
                let (handle, info, app) = match element {
                    Some(id) => self.resolve(id)?,
                    None => self.focused_target(None)?,
                };
                refuse_secret(&info, "type into")?;
                if self.platform.secure_input() {
                    return Err(UiaError::Refused("A password field has the keyboard right now, so Flow will not type.".into()));
                }
                permit.check()?;
                if (self.hooks.mode)() == Mode::Ninja && self.platform.is_front(&app) {
                    return Err(UiaError::UserBusy(app.name.clone()));
                }
                if element.is_some() {
                    self.platform.focus(&handle)?;
                }
                self.bring_forward(&app);
                self.point_at(&info, &format!("Typing into {}", quoted(&label_of(&info), "field")), CursorAction::Click, client, app.pid);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                let front = self.platform.is_front(&app);
                let method = self.platform.insert(&app, &handle, text, front, &stopped)?;
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                let count = text.chars().count();
                let message = format!("Typed {count} character{} into {} in {}.", if count == 1 { "" } else { "s" }, quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)), app.name);
                Ok(self.done(message, Some(method)))
            }
            Act::Key { keys, repeat, app } => {
                let chords = keys::parse_all(keys).map_err(UiaError::NotPossible)?;
                let app_ref = self.app(app.as_deref())?;
                let focused = self.platform.focused(&app_ref).and_then(|h| self.platform.read(&h));
                let into_secret = focused.as_ref().is_some_and(password_like) || self.platform.secure_input();
                if into_secret && chords.iter().any(|c| !c.moves_focus()) {
                    return Err(UiaError::Refused("A password field has the keyboard, so Flow will not press keys there.".into()));
                }
                permit.check()?;
                if (self.hooks.mode)() == Mode::Ninja && self.platform.is_front(&app_ref) {
                    return Err(UiaError::UserBusy(app_ref.name.clone()));
                }
                self.bring_forward(&app_ref);
                let at = focused.as_ref().and_then(|i| i.frame).map(center);
                self.show(&format!("Pressing {keys}"), at, focused.as_ref().and_then(|i| i.frame), CursorAction::Click, client, app_ref.pid, LINGER);
                for _ in 0..(*repeat).clamp(1, 50) {
                    for chord in &chords {
                        if stopped() {
                            return Err(UiaError::Stopped);
                        }
                        self.platform.key(app_ref.pid, chord)?;
                        std::thread::sleep(Duration::from_millis(15));
                    }
                }
                let times = if *repeat > 1 { format!(" {repeat} times") } else { String::new() };
                Ok(self.done(format!("Pressed {keys}{times} in {}.", app_ref.name), None))
            }
            Act::Menu { path, app } => {
                let app_ref = self.app(app.as_deref())?;
                let (handle, info) = self.platform.menu_item(&app_ref, path)?;
                permit.check()?;
                let shown = path.join(" > ");
                if !info.enabled {
                    return Err(UiaError::NotPossible(format!("{shown} is not available right now.")));
                }
                self.bring_forward(&app_ref);
                self.show(&format!("Choosing {shown}"), None, None, CursorAction::Click, client, app_ref.pid, LINGER);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                self.platform.perform(&handle, "AXPress")?;
                Ok(self.done(format!("Chose {shown} in {}.", app_ref.name), None))
            }
            Act::Scroll { direction, element, amount } => {
                let (at, frame, info, app) = match element {
                    Some(id) => {
                        let (handle, info, app) = self.resolve(id)?;
                        // A row or a control scrolls itself into view; a scroll area takes a scroll.
                        let container = matches!(info.role.as_str(), "AXScrollArea" | "AXList" | "AXTable" | "AXOutline" | "AXWebArea" | "AXBrowser");
                        if !container && info.actions.iter().any(|a| a == "AXScrollToVisible") {
                            permit.check()?;
                            self.platform.perform(&handle, "AXScrollToVisible")?;
                            return Ok(self.done(format!("Scrolled {} into view in {}.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)), app.name), None));
                        }
                        let frame = info.frame.ok_or_else(|| UiaError::NotPossible("That element has no place on screen to scroll.".into()))?;
                        (center(frame), frame, Some(info), app)
                    }
                    None => {
                        let app = self.platform.front_app()?;
                        let (window, win) = self.platform.front_window(&app).ok_or_else(|| UiaError::NotFound(format!("{} has no open window.", app.name)))?;
                        let area = self.platform.walk(&window, WALK_NODES).into_iter().filter(|n| n.info.role == "AXScrollArea").filter_map(|n| n.info.frame).max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])));
                        let frame = area.unwrap_or(win.frame);
                        (center(frame), frame, None, app)
                    }
                };
                permit.check()?;
                let steps = i32::try_from((*amount).clamp(1, 100)).unwrap_or(5);
                let (dx, dy) = match direction {
                    Direction::Up => (0, steps),
                    Direction::Down => (0, -steps),
                    Direction::Left => (steps, 0),
                    Direction::Right => (-steps, 0),
                };
                let label = info.as_ref().map(|i| quoted(&label_of(i), &plain_role(&i.role, &i.subrole))).unwrap_or_else(|| "the window".into());
                self.show(&format!("Scrolling {label}"), Some(at), Some(frame), CursorAction::Point, client, app.pid, LINGER);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                self.platform.scroll(app.pid, at, dx, dy)?;
                let way = match direction {
                    Direction::Up => "up",
                    Direction::Down => "down",
                    Direction::Left => "left",
                    Direction::Right => "right",
                };
                Ok(Acted { message: format!("Scrolled {label} {way} in {}.", app.name), screen_changed: false, method: None })
            }
        }
    }

    /// The accessibility action for a press: the one asked for, or AXPick or
    /// AXConfirm where that is how the element is pressed.
    fn press_action(&self, info: &Info, action: &str) -> Result<&'static str, UiaError> {
        let has = |ax: &str| info.actions.iter().any(|a| a == ax);
        let ax = match action {
            "press" | "" => ["AXPress", "AXPick", "AXConfirm"].into_iter().find(|a| has(a)),
            "show_menu" => Some("AXShowMenu").filter(|a| has(a)),
            "increment" => Some("AXIncrement").filter(|a| has(a)),
            "decrement" => Some("AXDecrement").filter(|a| has(a)),
            "confirm" => Some("AXConfirm").filter(|a| has(a)),
            "cancel" => Some("AXCancel").filter(|a| has(a)),
            "pick" => Some("AXPick").filter(|a| has(a)),
            "raise" => Some("AXRaise").filter(|a| has(a)),
            other => return Err(UiaError::NotPossible(format!("\"{other}\" is not an action Flow knows."))),
        };
        ax.ok_or_else(|| {
            let offered = element_actions(info);
            UiaError::NotPossible(format!(
                "{} does not support {action}{}.",
                quoted(&label_of(info), &plain_role(&info.role, &info.subrole)),
                if offered.is_empty() { String::new() } else { format!("; it supports {}", offered.join(", ")) }
            ))
        })
    }

    /// In Watch mode the app comes forward first, as Flow's own runs do (D66).
    fn bring_forward(&self, app: &AppRef) {
        if (self.hooks.mode)() == Mode::Watch && !self.platform.is_front(app) {
            self.platform.activate(app);
        }
    }

    fn point_at(&self, info: &Info, label: &str, action: CursorAction, client: Option<&str>, pid: i32) {
        self.show(label, info.frame.map(center), info.frame, action, client, pid, LINGER);
    }

    fn done(&self, message: String, method: Option<&'static str>) -> Acted {
        let screen_changed = self.note_change();
        Acted { message, screen_changed, method }
    }

    /// Moves Flow's cursor to an element (by id) or a point, with a caption,
    /// spoken when spoken replies are on. Nothing is clicked. Returns whether
    /// the caption will be spoken.
    pub fn point(&self, element: Option<&str>, at: Option<(f64, f64)>, caption: &str, client: Option<&str>) -> Result<(Acted, bool), UiaError> {
        self.ready()?;
        let caption = truncate(caption, 200);
        let (spot, frame, pid, what) = match (element, at) {
            (Some(id), _) => {
                let (_, info, app) = self.resolve(id)?;
                let frame = info.frame.ok_or_else(|| UiaError::NotPossible("That element has no place on screen.".into()))?;
                (center(frame), Some(frame), app.pid, quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)))
            }
            (None, Some((x, y))) => ((x, y), None, 0, format!("{x:.0}, {y:.0}")),
            (None, None) => return Err(UiaError::NotFound("Give an element id or a point.".into())),
        };
        // Long enough to read the caption.
        let words = caption.split_whitespace().count() as u64;
        let linger = Duration::from_millis((2_500 + words * 350).min(12_000));
        let label = if caption.is_empty() { what.clone() } else { caption.clone() };
        // A point names no app, so the cursor always shows there.
        let mode_pid = if pid == 0 { -1 } else { pid };
        let spot_visible = mode_pid == -1 || (self.hooks.mode)() == Mode::Watch || self.platform.visible_at(spot.0, spot.1, pid);
        let generation = self.visuals.fetch_add(1, Ordering::SeqCst) + 1;
        (self.hooks.escape)(true);
        (self.hooks.visual)(&AgentVisual {
            active: true,
            mode: (self.hooks.mode)(),
            label: Some(match client {
                Some(c) => format!("{c} is using Flow: {label}"),
                None => label.clone(),
            }),
            cursor: spot_visible.then_some(Cursor { x: spot.0, y: spot.1, action: CursorAction::Point }),
            target: frame.filter(|_| spot_visible).map(|f| Rect { x: f[0], y: f[1], width: f[2], height: f[3] }),
            client: client.map(str::to_string),
        });
        let (visual, escape, mode_hook, visuals) = (self.hooks.visual.clone(), self.hooks.escape.clone(), self.hooks.mode.clone(), self.visuals.clone());
        std::thread::spawn(move || {
            std::thread::sleep(linger);
            if visuals.load(Ordering::SeqCst) == generation {
                visual(&AgentVisual { active: false, mode: mode_hook(), label: None, cursor: None, target: None, client: None });
                escape(false);
            }
        });
        let spoken = !caption.is_empty() && (self.hooks.say)(&caption);
        (self.hooks.log)(client, "ui.point", &format!("Pointed at {what}."), Outcome::Done);
        Ok((Acted { message: format!("Pointed at {what}."), screen_changed: false, method: None }, spoken))
    }

    /// The app the current ids belong to, as "pid:123", if any.
    pub fn scope_app(&self) -> Option<String> {
        lock(&self.registry).scope().map(|s| format!("pid:{}", s.pid))
    }

    /// The window frame and process an outline of `app` would read, and the
    /// frame of `element` if one is named, for capturing it.
    pub fn capture_target(&self, app: Option<&str>, element: Option<&str>) -> Result<(AppRef, WindowRef, Option<Frame>), UiaError> {
        self.ready()?;
        if let Some(id) = element {
            let (_, info, app_ref) = self.resolve(id)?;
            let (_, window) = self.platform.front_window(&app_ref).ok_or_else(|| UiaError::NotFound(format!("{} has no open window.", app_ref.name)))?;
            return Ok((app_ref, window, info.frame));
        }
        let app_ref = self.app(app)?;
        let (_, window) = self.platform.front_window(&app_ref).ok_or_else(|| UiaError::NotFound(format!("{} has no open window.", app_ref.name)))?;
        Ok((app_ref, window, None))
    }
}

/// Secure and password-like fields are refused for every action, in every mode.
fn refuse_secret(info: &Info, verb: &str) -> Result<(), UiaError> {
    if password_like(info) {
        return Err(UiaError::Refused(format!("Flow does not {verb} password fields or other secret fields, in any mode.")));
    }
    Ok(())
}

fn element(id: String, info: &Info, depth: usize) -> Element {
    Element {
        id,
        role: plain_role(&info.role, &info.subrole),
        label: label_of(info),
        value: value_of(info),
        frame: info.frame.unwrap_or([0.0; 4]),
        enabled: info.enabled,
        focused: info.focused,
        actions: element_actions(info),
        depth,
        ax_role: info.role.clone(),
        subrole: info.subrole.clone(),
    }
}

/// A reading of a window as text: the outline `sight` makes of it.
#[derive(Clone, Debug)]
pub struct Sight {
    pub app: AppRef,
    pub window: Option<WindowRef>,
    pub lines: Vec<sight::Line>,
    /// What was left out to keep the reading short.
    pub note: Option<String>,
    /// A web page in the window is still loading.
    pub busy: bool,
    /// The id of the element with the keyboard focus.
    pub focused: Option<String>,
}

impl Sight {
    /// The reading for a model: which app and window, then the outline.
    pub fn render(&self) -> String {
        let mut out = match &self.window {
            Some(w) if !w.title.is_empty() => format!("{} window \"{}\"", self.app.name, w.title),
            Some(_) => format!("{} window", self.app.name),
            None => format!("{} has no open window.", self.app.name),
        };
        if self.busy {
            out.push_str(" (still loading)");
        }
        if !self.lines.is_empty() {
            out.push('\n');
            out.push_str(&sight::text(&self.lines));
        }
        if let Some(note) = &self.note {
            out.push('\n');
            out.push_str(note);
        }
        out
    }
}

/// One browser tab.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tab {
    pub title: String,
    pub window: String,
    pub selected: bool,
}

/// Picks the tab a query names: an exact title first, then the first title containing it.
pub fn pick_tab(titles: &[String], query: &str) -> Option<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    titles.iter().position(|t| t.trim().to_lowercase() == q).or_else(|| titles.iter().position(|t| t.to_lowercase().contains(&q)))
}

impl<P: Platform> Uia<P> {
    /// Reads the front window, or the named app's (a name, a bundle id, or
    /// "pid:123"), as text. Controls, fields, pictures, and media get ids that
    /// `act`, `look`, and `point` take, the same ids `outline` gives.
    pub fn sight(&self, app: Option<&str>, options: sight::SightOptions) -> Result<Sight, UiaError> {
        self.ready()?;
        let app_ref = self.app(app)?;
        self.platform.prepare(&app_ref);
        let Some((root, window)) = self.platform.front_window(&app_ref) else {
            return Ok(Sight { app: app_ref, window: None, lines: Vec::new(), note: None, busy: false, focused: None });
        };
        let nodes = self.platform.walk(&root, WALK_NODES);
        let mut registry = lock(&self.registry);
        registry.enter(Scope { pid: app_ref.pid, window: root, front: app.is_none() }, |a, b| self.platform.same(a, b));
        let mut seen = Vec::with_capacity(nodes.len());
        let mut focused = None;
        let mut busy = false;
        for node in nodes {
            busy |= node.info.role == "AXWebArea" && node.info.busy;
            let id = if sight::wants_id(&node.info) {
                let hash = self.platform.hash(&node.handle);
                registry.add(node.handle, node.info.clone(), hash, |a, b| self.platform.same(a, b))
            } else {
                None
            };
            if node.info.focused && id.is_some() {
                focused = id.clone();
            }
            seen.push(sight::SightNode { id, info: node.info, depth: node.depth });
        }
        drop(registry);
        let (lines, note) = sight::read(&seen, Some(window.frame), options);
        Ok(Sight { app: app_ref, window: Some(window), lines, note, busy, focused })
    }

    /// Reads again until the window holds still (two readings alike and no
    /// page loading) or `max` passes, and returns the last reading. This is
    /// how Flow waits for an app to react without a timer for every case.
    pub fn settle(&self, app: Option<&str>, options: sight::SightOptions, max: Duration, stopped: &dyn Fn() -> bool) -> Result<Sight, UiaError> {
        let start = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(120));
        let mut last = self.sight(app, options)?;
        loop {
            if stopped() || start.elapsed() >= max {
                return Ok(last);
            }
            std::thread::sleep(Duration::from_millis(200));
            let next = self.sight(app, options)?;
            let still = next.lines == last.lines && !next.busy;
            last = next;
            if still {
                return Ok(last);
            }
        }
    }

    /// The browser tabs of an app, in every window.
    pub fn tabs(&self, app: &str) -> Result<(AppRef, Vec<Tab>), UiaError> {
        self.ready()?;
        let app_ref = self.platform.find_app(app)?;
        let tabs = self.platform.tabs(&app_ref).into_iter().map(|(_, info, window)| Tab { title: info.title.clone(), window, selected: info.selected || info.value.as_deref() == Some("1") }).collect();
        Ok((app_ref, tabs))
    }

    /// Shows the tab whose title matches `query` (exact, else containing it)
    /// and makes its window the app's main window. In Ninja mode it will not
    /// switch the tab in front of the user while they are using the app.
    pub fn show_tab(&self, app: &str, query: &str, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        self.ready()?;
        let app_ref = self.platform.find_app(app)?;
        let tabs = self.platform.tabs(&app_ref);
        let titles: Vec<String> = tabs.iter().map(|(_, info, _)| info.title.clone()).collect();
        let index = pick_tab(&titles, query).ok_or_else(|| UiaError::NotFound(format!("No tab in {} has \"{query}\" in its title.", app_ref.name)))?;
        let (handle, info, _) = &tabs[index];
        permit.check()?;
        let ninja = (self.hooks.mode)() == Mode::Ninja;
        let already = info.selected || info.value.as_deref() == Some("1");
        if ninja && self.platform.is_front(&app_ref) && !already {
            return Err(UiaError::UserBusy(app_ref.name.clone()));
        }
        self.bring_forward(&app_ref);
        if !already {
            self.platform.perform(handle, "AXPress")?;
        }
        self.platform.raise_window_of(handle);
        let message = format!("Showing the tab \"{}\" in {}.", truncate(&info.title, 120), app_ref.name);
        (self.hooks.log)(client, "ui.tab", &message, Outcome::Done);
        Ok(self.done(message, None))
    }
}

/* ------------------------------------------------------------ app wiring */

/// Managed state: the layer over this system, with FlowShip's cursor, log,
/// voice, and Esc wired in.
pub struct UiaState {
    uia: Arc<Uia<Native>>,
    app: AppHandle,
    /// Screen Recording was requested once this session (look asks only the first time).
    asked_screen: std::sync::atomic::AtomicBool,
}

impl UiaState {
    pub fn new(app: AppHandle) -> UiaState {
        let (visual_app, mode_app, log_app, say_app) = (app.clone(), app.clone(), app.clone(), app.clone());
        let hooks = Hooks {
            visual: Arc::new(move |visual: &AgentVisual| {
                if let Some(agent) = visual_app.try_state::<crate::agent::AgentState>() {
                    agent.show_visual(visual);
                }
            }),
            mode: Arc::new(move || mode_app.try_state::<crate::state::AppState>().map(|s| s.settings.get().agent_execution).unwrap_or_default()),
            log: Arc::new(move |client, tool, description, outcome| {
                if let Some(agent) = log_app.try_state::<crate::agent::AgentState>() {
                    agent.action_log().record_ui(client, tool, description, outcome);
                }
            }),
            say: Arc::new(move |caption: &str| {
                let on = say_app.try_state::<crate::state::AppState>().is_some_and(|s| s.settings.get().speak_replies);
                if on {
                    crate::voice::say_reply(&say_app, "flow-point", caption);
                }
                on
            }),
            escape: Arc::new(crate::escape::set_ui),
        };
        UiaState { uia: Arc::new(Uia::new(Native::default(), hooks)), app, asked_screen: std::sync::atomic::AtomicBool::new(false) }
    }

    pub fn uia(&self) -> Arc<Uia<Native>> {
        self.uia.clone()
    }

    /// Esc, Stop, or mcp stop: stops actions in progress (for one client or all;
    /// actions are not split by client, so this stops all of them).
    pub fn stop(&self, _client: Option<&str>) {
        self.uia.stop();
    }

    /// Accessibility, and whether Screen Recording is granted (asks the helper).
    pub async fn permissions(&self) -> (bool, bool) {
        let accessibility = self.uia.platform().trusted();
        let screen = match self.app.try_state::<crate::state::AppState>() {
            Some(state) => state.engine.request("screen.permission", serde_json::json!({}), Duration::from_secs(3)).await.ok().and_then(|v| v.get("granted").and_then(serde_json::Value::as_bool)).unwrap_or(false),
            None => false,
        };
        (accessibility, screen)
    }

    /// A capture of the front window (or the named app's, or one element) with
    /// on-device text recognition, through the Swift helper. Asks for Screen
    /// Recording the first time it is missing; afterwards reports it missing.
    pub async fn look(&self, app: Option<String>, element: Option<String>, ocr: bool) -> Result<serde_json::Value, UiaError> {
        let uia = self.uia.clone();
        let (app_ref, window, region) = tauri::async_runtime::spawn_blocking(move || uia.capture_target(app.as_deref(), element.as_deref()))
            .await
            .map_err(|_| UiaError::Failed("Reading the window failed.".into()))??;
        let state = self.app.try_state::<crate::state::AppState>().ok_or_else(|| UiaError::Failed("The app is still starting.".into()))?;
        let granted = |v: &serde_json::Value| v.get("granted").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let mut ok = state.engine.request("screen.permission", serde_json::json!({}), Duration::from_secs(3)).await.map(|v| granted(&v)).unwrap_or(false);
        if !ok && !self.asked_screen.swap(true, Ordering::SeqCst) {
            ok = state.engine.request("screen.requestPermission", serde_json::json!({}), Duration::from_secs(60)).await.map(|v| granted(&v)).unwrap_or(false);
        }
        if !ok {
            return Err(UiaError::NoScreenRecording);
        }
        let params = serde_json::json!({ "pid": app_ref.pid, "frame": window.frame, "region": region, "ocr": ocr, "maxEdge": 1568 });
        let mut result = state.engine.request("screen.look", params, Duration::from_secs(15)).await.map_err(|e| match e.code() {
            "screen_permission" => UiaError::NoScreenRecording,
            "window_not_found" => UiaError::NotFound("That window is not on screen.".into()),
            _ => UiaError::Failed(format!("Looking at the screen failed: {e}")),
        })?;
        if let Some(obj) = result.as_object_mut() {
            obj.insert("app".into(), serde_json::to_value(&app_ref).unwrap_or_default());
            obj.insert("window".into(), serde_json::to_value(&window).unwrap_or_default());
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
