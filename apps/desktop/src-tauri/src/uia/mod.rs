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
//! | `windows` (module `win`) | the [`Platform`] on Windows: UI Automation, SendInput, window messages (idea 9) |
//! | `unsupported` | every other system |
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
//!   Ghost mode, honors Esc and [`Uia::stop`], and appends to the action log
//!   with the client's name.
//! - Ghost mode (the run's own mode, `Uia::in_mode`, else the setting) never
//!   brings an app or a window forward, and every action goes to a target
//!   the run named (decision L25). An action on an element goes to that
//!   element by an accessibility message. Keys, a menu command, and text
//!   without an element go only to the element this run made its own in that
//!   app: one it focused with a Focus step or typed into by naming it
//!   (`Uia::own`). With none, Flow presses, types, and chooses nothing and
//!   says what to do next; it never falls back on what has the focus or on
//!   what is in front, and it does not wait for that to change.
//! - When an action would take the keyboard in the app the user is using
//!   (typing, keys, moving the focus, opening a menu), Flow waits for them
//!   (`ghost_gate`): it goes on when they switch apps, stop typing and
//!   clicking for a few seconds, or press "Use it now"; after
//!   `GhostTiming::give_up` it says so plainly. "Use it now" ends that wait
//!   and nothing else. Flow's keys stop the moment the user types in that app
//!   again, so their typing is never mixed with Flow's.
//! - Ids expire when the window they came from stops being the front window
//!   of its app (or, for a front-app outline, when another app comes forward).
//!
//! The calls block (accessibility messages wait for the target app, bounded
//! by short timeouts); async callers run them on a blocking thread.

mod keys;
pub mod locate;
/// The modifier flags a held key adds to Flow's own events (a shift-click, a command-click).
pub mod keys_flags {
    pub use super::keys::{COMMAND, CONTROL, OPTION, SHIFT};
}
pub mod perceive;
pub mod pointer;
mod registry;
pub mod sight;
pub mod typing;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod unsupported;
/// Windows: UI Automation (idea 9). Named `win` so it never shadows the `windows` crate.
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod win;

/// Lets go of any mouse button or modifier Flow holds at the system's level, from any thread (`crate::emergency`):
/// nothing of Flow's stays pressed on the person's Mac.
pub fn let_go_of_input() {
    #[cfg(target_os = "macos")]
    macos::let_go_of_input();
}

use crate::agent::{ActionKind, AgentVisual, Cursor, CursorAction, Mode, Outcome, Rect};
use flowship_core::permissions::Verdict;
pub use keys::Chord;
use registry::{Registry, Scope};
use serde::Serialize;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[cfg(target_os = "macos")]
pub type Native = macos::Mac;
#[cfg(target_os = "windows")]
pub type Native = win::Win;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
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
    /// How long since the user last pressed a key and last clicked (hardware
    /// input only; pointer moves and scrolling do not count). None when the
    /// system cannot tell.
    fn input_idle(&self) -> Option<InputIdle> {
        None
    }
    /// The window an element is in, when the system can tell.
    /// Every window the app has open now, or None when this system cannot
    /// list them. Ghost mode uses it to tell a window the run opened from one
    /// that was already there (decision L36): with None nothing is claimed.
    fn windows(&self, _app: &AppRef) -> Option<Vec<Self::Handle>> {
        None
    }
    fn window_of(&self, _element: &Self::Handle) -> Option<Self::Handle> {
        None
    }
    /// A menu item's keyboard shortcut, as "cmd+v" or "cmd+shift+z", when it
    /// has one and the system can tell. It says what a command is in every
    /// language (`menu_edits`).
    fn menu_shortcut(&self, _item: &Self::Handle) -> Option<String> {
        None
    }
    /// The element directly above this one, when the system can tell. Only
    /// used to see a combo box's or a search field's own text box as the
    /// field itself (`Uia::is_on`), never to accept a focus somewhere inside
    /// a container.
    fn parent(&self, _element: &Self::Handle) -> Option<Self::Handle> {
        None
    }
    /// The element is part of a web page (a browser's, or a web view's).
    fn in_web(&self, _element: &Self::Handle) -> bool {
        false
    }
    /// Types `text` to the app as key presses, one character at a time with a
    /// person's rhythm (`typing::pauses`), into whatever has the keyboard focus
    /// there; `typing::MOVE_RIGHT` presses the Right arrow. Stops when `stopped`.
    fn type_keys(&self, _pid: i32, _text: &str, _stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        Err(UiaError::NotPossible("Flow cannot type key by key on this system yet.".into()))
    }
    /// The element at a screen point, with its app: of app `pid` when given (what that app has
    /// there, even under another window), else whatever is on top. None when the system cannot
    /// tell, or when a FlowShip window covers the spot.
    fn element_at(&self, _x: f64, _y: f64, _pid: Option<i32>) -> Option<(Self::Handle, Info, AppRef)> {
        None
    }
    /// Posts one pointer event to app `pid` only: the person's pointer never moves (Flow acts with
    /// its own cursor). `None` is refused.
    fn pointer(&self, _event: &pointer::PointerEvent, _pid: Option<i32>) -> Result<(), UiaError> {
        Err(UiaError::NotPossible("Flow cannot use its own pointer on this system yet.".into()))
    }
    /// Where the real pointer is, in screen points.
    fn pointer_location(&self) -> Option<(f64, f64)> {
        None
    }
    /// Runs pointer events inside the web page of browser `app` with the page's own script, for a
    /// page that takes no events sent to the app (a canvas in Safari): the page's front tab, its web
    /// area at `area` (screen points) when known. Says whether the page changed.
    fn web_pointer(&self, _app: &AppRef, _area: Option<Frame>, _events: &[pointer::PointerEvent]) -> Result<PageResult, UiaError> {
        Err(UiaError::NotPossible("Flow cannot run a page's own script in this browser.".into()))
    }
    /// The real pointer for a moment (Watch mode only, `pointer::brief_events`): from where the
    /// person left it to the spot, the events at the system's input level tagged as FlowShip's, and
    /// back. When the person moves it meanwhile, Flow lets go at once and leaves it with them.
    fn real_pointer(&self, _events: &[pointer::PointerEvent], _stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        Err(UiaError::NotPossible("Flow cannot use the pointer on this system.".into()))
    }
    /// How long the person's pointer has been still. None when the system cannot tell.
    fn pointer_still(&self) -> Option<Duration> {
        None
    }
    /// The person asked the system to reduce motion: Flow's real pointer jumps instead of gliding.
    fn reduce_motion(&self) -> bool {
        false
    }
    /// Selects a row of a table, an outline or a source list (a sidebar) the system's way: the
    /// row's own selected state, else its table's selected rows. Rows select; they do not press.
    fn select(&self, _row: &Self::Handle) -> Result<(), UiaError> {
        Err(UiaError::NotPossible("Flow cannot select rows this way on this system.".into()))
    }
    /// Modifier keys (`keys::COMMAND`, `keys::SHIFT`, ...) held for the pointer events Flow posts
    /// next, for a shift-click or a command-click; 0 lets them go. Only Flow's own events carry
    /// them: nothing is pressed on the person's keyboard.
    fn hold_modifiers(&self, _flags: u64) {}
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UiaError {
    /// Systems without the layer yet (see `unsupported`).
    #[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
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
    /// Typing or keys stopped part way (the user came back, or Stop), or
    /// Flow cannot tell what went in. The first text is for the model and may
    /// say what the field says now; the second is for the action log, which
    /// is saved and shown in the app, and never holds the field's text.
    #[error("{0}")]
    Interrupted(String, String),
    /// The text did not all go in, or Flow cannot tell, and the user did
    /// nothing: the same two texts as `Interrupted`.
    #[error("{0}")]
    Unclear(String, String),
    /// Ghost mode pressed, typed, and chose nothing, because the run has no
    /// element of its own to send it to, or that element is gone (decision
    /// L25). The first text is for the model and says what to do next; the
    /// second is for the action log.
    #[error("{0}")]
    NoTarget(String, String),
    /// Ghost mode: the user kept working in this app while Flow waited, so keys would land in their work.
    #[error(
        "You were using {0} the whole time Flow waited, so Flow did not type there. In Ghost mode Flow never types into the app you are using. Switch to another app, or press Use it now on Flow's sign at the top of the screen."
    )]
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
            UiaError::NoApp(_) | UiaError::UnknownId(_) | UiaError::NotFound(_) | UiaError::NoTarget(..) => "not_found",
            UiaError::Stale => "stale_element",
            UiaError::Refused(_) | UiaError::Blocked(_) => "blocked",
            UiaError::NeedsApproval(_) => "denied",
            UiaError::Stopped => "stopped",
            UiaError::UserBusy(_) | UiaError::Interrupted(..) => "user_busy",
            UiaError::Failed(_) | UiaError::Unclear(..) => "internal_error",
        }
    }

    /// Interrupted, with the same text for the model and the action log (it holds no field text).
    fn interrupted(text: String) -> UiaError {
        UiaError::Interrupted(text.clone(), text)
    }

    /// What the action log keeps: never what a field says.
    pub fn logged(&self) -> String {
        match self {
            UiaError::Interrupted(_, logged) | UiaError::Unclear(_, logged) | UiaError::NoTarget(_, logged) => logged.clone(),
            other => other.to_string(),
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
    /// `action`: press, show_menu, increment, decrement, confirm, cancel, pick,
    /// raise, or focus (the same as a Focus step). A plain press on a field
    /// that takes text focuses it, as a click does.
    Press {
        element: String,
        action: String,
    },
    SetValue {
        element: String,
        value: String,
    },
    /// Moves the keyboard focus to an element and makes it the run's own in
    /// its app. Callers reach it as a press with the action "focus".
    #[allow(dead_code)]
    Focus {
        element: String,
    },
    /// Into `element` after focusing it. Without one: into the focused element
    /// of the front app in Watch mode, and into the run's own element in the
    /// front app in Ghost mode.
    Type {
        text: String,
        element: Option<String>,
    },
    Key {
        keys: String,
        repeat: u32,
        app: Option<String>,
    },
    Menu {
        path: Vec<String>,
        app: Option<String>,
    },
    Scroll {
        direction: Direction,
        element: Option<String>,
        amount: u32,
    },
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
/// secure: t.secure, in_sidebar: t.in_sidebar }` from it.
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
    /// For a menu command that acts on a window: the title of the window it
    /// will act on (the app's main window), so the question can name it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub window: String,
    /// Ghost mode (decision L37): the field this action would write to holds
    /// text Flow did not put there, so the person is asked first. The caller
    /// asks through the approval queue and, on Allow, calls
    /// `Uia::person_allowed` before `Uia::act`.
    #[serde(skip)]
    pub person: Option<FieldQuestion>,
    /// The target is an item of a sidebar (`sidebar_item`): in System Settings it only opens a pane.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub in_sidebar: bool,
}

/// A list that is a sidebar: a source list, or an outline, list or table the app names a sidebar
/// (System Settings' is an outline described "Sidebar", id `com.apple.settings.sidebar.collectionView`).
pub fn is_sidebar(info: &Info) -> bool {
    matches!(info.role.as_str(), "AXOutline" | "AXList" | "AXTable")
        && (info.subrole == "AXSourceList" || [&info.description, &info.identifier, &info.title].iter().any(|s| s.to_lowercase().contains("sidebar")))
}

/// " in the window \"Reply to Ada\"", for the question about a menu command
/// that acts on a window (decision L36); empty for every other action.
pub fn in_window(target: &UiTarget) -> String {
    if target.window.trim().is_empty() { String::new() } else { format!(" in the window \"{}\"", truncate(&target.window, 80)) }
}

/// What Flow would do to a field that holds text it did not write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Would {
    Type,
    Replace,
    Keys,
    Focus,
    Edit,
}

/// Decision L37: a named field that holds text Flow did not put there is the
/// person's until the person says otherwise. This is the question for them.
/// `holds` is what the field says. It is for the person's card: Flow's
/// question and its refusals never quote it to a model. (This is not a
/// promise that a model never sees the text. Reading the screen sends the
/// text of every field that is not secret to the model, in every mode: that
/// is how Flow reads. What L37 protects is the text being changed.)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldQuestion {
    pub app: String,
    /// The title of the window the field is in.
    pub window: String,
    /// The field's label, as "\"Message\"" or "the text area".
    pub field: String,
    /// What the field says, when it can be read.
    pub holds: Option<String>,
    pub would: Would,
}

impl FieldQuestion {
    /// Why the person is asked, with nothing of the field's text: for a model,
    /// a log, or any place that is not the person's own card.
    pub const REASON: &'static str = "This field already holds text that Flow did not write, so only you can allow this.";

    /// What a model hears when the person allowed it, before the action's own result.
    pub const ALLOWED: &'static str = "The person was asked, because the field already held text Flow did not write, and allowed it.";

    /// The card's title: "Let Flow type into \"Message\" in Slack?"
    pub fn title(&self) -> String {
        let what = match self.would {
            Would::Type => "type into",
            Would::Replace => "replace the text of",
            Would::Keys => "press keys in",
            Would::Focus => "put the keyboard in",
            Would::Edit => "run an editing command in",
        };
        format!("Let Flow {what} {} in {}?", self.field, self.app)
    }

    /// How much of the field's text the card shows.
    pub const SHOWN: usize = 80;

    /// What stands on the card for text that looks like a credential
    /// (`ui_risk::holds_credential`: a key someone pasted into a chat box).
    pub const HIDDEN: &'static str = "[not shown: it looks like a key or a password]";

    /// The card's detail, for the person only, in a task of Flow's own.
    pub fn detail(&self) -> String {
        self.detail_for("Flow's model")
    }

    /// The card's detail, for the person only: the window, that the field
    /// already holds text, the start of the text (never a credential), what
    /// Flow would do to it, and who will read the text after an Allow
    /// (`reader`: Flow's model, or the other agent by its name).
    pub fn detail_for(&self, reader: &str) -> String {
        let place = if self.window.trim().is_empty() { "This field".to_string() } else { format!("This field, in the window \"{}\",", truncate(&self.window, 80)) };
        let holds = match &self.holds {
            // It held text when the run first saw it and is empty at the moment.
            Some(text) if text.trim().is_empty() => "held text that Flow did not write when Flow first saw it in this task. It is empty now.".to_string(),
            Some(text) if flowship_core::ui_risk::holds_credential(text) => format!("already holds text that Flow did not write: {}.", Self::HIDDEN),
            Some(text) => format!("already holds text that Flow did not write: \"{}\".", truncate(text, Self::SHOWN)),
            None => "already holds something that Flow did not write and cannot read.".to_string(),
        };
        let then = match self.would {
            Would::Type => "Flow's text would be added to it.",
            Would::Replace => "Flow's text would replace it.",
            Would::Keys => "Flow's keys would act on it.",
            Would::Focus => "Flow would put the keyboard there and press keys in it.",
            Would::Edit => "The command would change it.",
        };
        // After an Allow the run works in the field and reads it back like any field it types into.
        let reads = if self.holds.as_deref().is_some_and(|t| !t.trim().is_empty()) { format!(" If you allow, {reader} will read this text.") } else { String::new() };
        format!("{place} {holds} {then}{reads}")
    }

    /// What a model hears when the person said no or did not answer.
    pub fn not_allowed(&self) -> String {
        format!(
            "{} in {} already holds text that Flow did not write. The person was asked and did not allow Flow to use it, so Flow did nothing. Do not try it again; use another field or stop.",
            capital(&self.field),
            self.app
        )
    }

    /// The same for a place a person reads.
    pub fn not_allowed_logged(&self) -> String {
        format!("Did nothing with {} in {}: it already holds text Flow did not write, and you did not allow it.", self.field, self.app)
    }

    /// The action was run without asking the person first.
    fn unasked(&self) -> UiaError {
        UiaError::NoTarget(
            format!("{} in {} already holds text that Flow did not write. The person has to allow this first, and they were not asked, so Flow did nothing.", capital(&self.field), self.app),
            format!("Did nothing with {} in {}: it already holds text Flow did not write, and you were not asked.", self.field, self.app),
        )
    }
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
    /// Watch or Ghost, as set now.
    pub mode: Arc<dyn Fn() -> Mode + Send + Sync>,
    pub log: LogHook,
    /// Says a caption when spoken replies are on; true when it will be spoken.
    pub say: Arc<dyn Fn(&str) -> bool + Send + Sync>,
    /// Esc belongs to these actions while true.
    pub escape: Arc<dyn Fn(bool) + Send + Sync>,
    /// Ghost mode waits for the user to leave this app (Some), or stopped
    /// waiting (None), for the run with this key, giving up after the duration.
    pub wait: Arc<dyn Fn(Option<&AppRef>, &str, Duration) + Send + Sync>,
    /// A small grey picture of app `pid`'s window over `area` (screen points), to tell whether a
    /// pointer action changed what is there. None when Flow cannot look (no Screen Recording).
    pub peek: PeekHook,
    /// Settings, Flow, Abilities: "Let Flow use the pointer for a moment when an app needs it".
    pub real_pointer: Arc<dyn Fn() -> bool + Send + Sync>,
    /// One line for the person on the notch and the Agent screen, in the run with this key.
    pub notice: NoticeHook,
}

/// (run key, line) to the person (`Hooks::notice`).
pub type NoticeHook = Arc<dyn Fn(&str, &str) + Send + Sync>;

/// (pid, area in screen points) to the grey pixels there, row by row.
pub type PeekHook = Arc<dyn Fn(i32, Frame) -> Option<Vec<u8>> + Send + Sync>;

/// What a page made of a pointer action that its own script ran (`Platform::web_pointer`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageResult {
    /// The page changed: its pictures (canvases), its text or its title.
    Changed,
    /// The events went in and the page looks the same.
    Unchanged,
    /// The browser does not let apps run scripts in its pages (Safari: Allow JavaScript from Apple Events is off).
    ScriptsOff,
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
            wait: Arc::new(|_, _, _| {}),
            peek: Arc::new(|_, _| None),
            real_pointer: Arc::new(|| true),
            notice: Arc::new(|_, _| {}),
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
    /// "Use it now": the run (by key) may use this app (by pid) while the user is in it, until then.
    granted: Mutex<Vec<(String, i32, Instant)>>,
    /// What Ghost mode waits for right now: (wait, run key, app pid). Several runs may wait at once.
    waits: Mutex<Vec<(u64, String, i32)>>,
    next_wait: AtomicU64,
    timing: Mutex<GhostTiming>,
    /// The last typing that landed only in part, so a retry types only the rest.
    partial: Mutex<Option<Partial>>,
    /// Ghost mode: the element each run made its own in each app (decision
    /// L25): the one it focused with a Focus step or typed into by naming it.
    /// Keys, menu commands, and text without an element go there and nowhere else.
    own: Mutex<Vec<Own<P::Handle>>>,
    /// Ghost mode (decision L37): fields that held text Flow did not write
    /// and that the person allowed this run to use, by run and app.
    allowed: Mutex<Vec<Own<P::Handle>>>,
    /// Ghost mode: what each run wrote into each field, so a field that
    /// holds only that needs no question.
    wrote: Mutex<Vec<Wrote<P::Handle>>>,
    /// Where Flow's own cursor is going, and since when (pointer tools glide from there).
    sprite: Mutex<Option<(flowship_core::motion::Move, Instant)>>,
    /// Ghost mode: windows a run opened itself (File > New Window), by run
    /// and app. A menu command that acts on a window runs only in one of
    /// these, or in the window that holds the run's own element (decision L36).
    opened: Mutex<Vec<Own<P::Handle>>>,
    /// Ghost mode: text fields that held text the first time a run saw them
    /// (in a reading of the window, or when an action was described), by run
    /// and app. Such a field is the person's for that run's whole task, also
    /// while it is empty for a moment (decision L37, as the ninth review
    /// corrected it). The newest `FIRST_SIGHT_MOST` are kept.
    held_first: Mutex<Vec<Own<P::Handle>>>,
    /// The fields a run has seen at all, by the same key: what a run sees
    /// after that is not a first sight.
    seen_fields: Mutex<Vec<Own<P::Handle>>>,
    /// The run keys calls came in under, so a test can follow a caller from
    /// its connection to this layer.
    #[cfg(test)]
    seen_runs: Mutex<Vec<String>>,
}

/// What one run wrote into one field.
struct Wrote<H> {
    run: String,
    pid: i32,
    handle: H,
    /// Every text the run typed or set there, in order, letters and digits only.
    written: String,
    /// What the field said after the run's last action in it.
    last: String,
    at: Instant,
}

/// Letters and digits in lower case: a field may change case, spacing, and
/// punctuation as text is typed (a phone mask, smart quotes).
fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// One run's own element in one app.
struct Own<H> {
    /// The run's key: a task's plan id, or an MCP client's session.
    run: String,
    pid: i32,
    handle: H,
    /// When the run last used it.
    at: Instant,
}

/// A retry types only the rest of a part this long after it landed.
const PARTIAL_FOR: Duration = Duration::from_secs(120);
/// A run's own element is forgotten this long after the run last used it
/// (longer than an approval may wait, so a step that paused still finds it).
const OWN_FOR: Duration = Duration::from_secs(600);
/// A combo box or a search field holds its own text box at most this many
/// levels down; the app reports the focus on that box.
const INNER_BOX_LEVELS: usize = 2;
/// After a command that opens a window, Flow looks this long for the new one.
const NEW_WINDOW: Duration = Duration::from_millis(1_000);

/// How many first sights of text fields are kept per kind (the newest).
const FIRST_SIGHT_MOST: usize = 1_000;
/// After Flow moves the keyboard focus it looks for up to this long that the
/// focus is really there, before any key or text goes out (a web page moves
/// its focus a moment after it is asked to).
const FOCUS_LANDING: Duration = Duration::from_millis(400);

/// Typing that landed only in part: the field (by hash), the texts,
/// what the field said after, and the rest still to type. In memory only.
#[derive(Clone, Debug)]
struct Partial {
    field: u64,
    /// The texts a retry may repeat: the whole text, and what that try typed.
    texts: Vec<String>,
    after: String,
    rest: String,
    at: Instant,
}

/// How Ghost mode waits for the user (`Uia::ghost_gate`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostTiming {
    /// No typing or clicking this long: the user has stopped, Flow goes on.
    pub idle: Duration,
    /// The user typed this recently in a text field of that app: they are
    /// writing, so a pause is not a reason to go on (only an app switch or Use it now).
    pub writing: Duration,
    /// How often Flow looks again while it waits.
    pub poll: Duration,
    /// Flow stops waiting and says so after this long.
    pub give_up: Duration,
    /// "Use it now" lasts this long for its app and run.
    pub granted_for: Duration,
    /// After Flow pastes, it reads the field again for up to this long
    /// before it says what went in: the paste returns before the app takes it.
    pub landing: Duration,
}

impl Default for GhostTiming {
    fn default() -> GhostTiming {
        GhostTiming {
            idle: Duration::from_secs(4),
            writing: Duration::from_secs(30),
            poll: Duration::from_millis(200),
            give_up: Duration::from_secs(120),
            granted_for: Duration::from_secs(120),
            landing: LANDING,
        }
    }
}

/// Ghost mode: what the model hears when it asks to raise a window.
const GHOST_NO_RAISE: &str = "In Ghost mode Flow does not bring a window forward. Use Watch mode for this step.";
/// Ghost mode: what the model hears when a scroll names no element.
const SCROLL_UNNAMED: &str = "Flow did not scroll: in Ghost mode it never scrolls the window in front, because you are using it. Scroll again with the id of the element to scroll.";

/// How long Flow reads a field again after it pasted, before it says what went in.
pub const LANDING: Duration = Duration::from_millis(300);
/// How often it reads the field in that time.
const LANDING_POLL: Duration = Duration::from_millis(20);

/// How long since the user last pressed a key, and last clicked (hardware input only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputIdle {
    pub keys: Duration,
    pub clicks: Duration,
    /// FlowShip's own posted events (its paste, its keys) are left out. When
    /// false the times may include them, so input after Flow acted does not
    /// prove the user came back.
    pub flow_excluded: bool,
}

impl InputIdle {
    /// Since the last key or click, whichever came later.
    pub fn any(self) -> Duration {
        self.keys.min(self.clicks)
    }
}

/// The run an action belongs to: the mode it started in, its own stop (the
/// task's Stop), and a key that ties "Use it now" to it.
#[derive(Clone, Debug, Default)]
pub struct RunCtx {
    pub mode: Option<Mode>,
    pub key: String,
    pub stop: Option<Arc<AtomicBool>>,
}

impl RunCtx {
    pub fn new(mode: Mode, key: &str, stop: Arc<AtomicBool>) -> RunCtx {
        RunCtx { mode: Some(mode), key: key.to_string(), stop: Some(stop) }
    }

    /// A caller outside any task (an MCP client's session): the mode follows
    /// the setting, and `key` keeps its own elements and its "Use it now"
    /// apart from every other caller's.
    pub fn caller(key: &str) -> RunCtx {
        RunCtx { mode: None, key: key.to_string(), stop: None }
    }

    fn stopped(&self) -> bool {
        self.stop.as_ref().is_some_and(|s| s.load(Ordering::SeqCst))
    }
}

/// Why the keyboard focus is not on an element Flow asked it onto.
enum NoFocus {
    /// The system or the app would not move it, and says why.
    Refused(UiaError),
    /// It said yes, and the focus was not seen there afterwards.
    NotSeen,
}

/// What Ghost mode sends to the run's own element (decision L25).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Directed {
    Keys,
    Text,
    Menu,
}

impl Directed {
    /// "Flow pressed no keys", for the model.
    fn nothing(self) -> &'static str {
        match self {
            Directed::Keys => "Flow pressed no keys",
            Directed::Text => "Flow typed nothing",
            Directed::Menu => "Flow chose nothing from the menu",
        }
    }

    /// "Pressed no keys", for the action log.
    fn logged(self) -> &'static str {
        match self {
            Directed::Keys => "Pressed no keys",
            Directed::Text => "Typed nothing",
            Directed::Menu => "Chose nothing from the menu",
        }
    }

    /// The run has no element of its own in the app. Nothing is pressed,
    /// typed, or chosen, and nothing waits: the last sentence says what the
    /// model does next.
    fn no_own(self, app: &str) -> UiaError {
        let (said, logged) = match self {
            Directed::Keys => (
                format!(
                    "Flow pressed no keys in {app}: this run has not focused or typed into a text field there by its id, and in Ghost mode keys never go to whatever has the focus. For a shortcut such as cmd+s, choose the command from the menu by its name; to press keys in a text field, focus it first (press it by its id with the action \"focus\"); or use Watch mode for this step."
                ),
                format!("Pressed no keys in {app}: Flow has not chosen a field there."),
            ),
            Directed::Text => (
                format!(
                    "Flow typed nothing in {app}: no field was named, and in Ghost mode text never goes to whatever has the focus. Type again with the id of the text field, or set its value by id, or use Watch mode for this step."
                ),
                format!("Typed nothing in {app}: no field was named."),
            ),
            Directed::Menu => (
                format!(
                    "Flow chose nothing from the menu in {app}: this command edits what has the keyboard focus, and in Ghost mode it goes only to a text field this run focused or typed into by its id. Focus the text field first (press it by its id with the action \"focus\"), or set the field's value by id, or use Watch mode for this step."
                ),
                format!("Chose nothing from the menu in {app}: Flow has not chosen a field there."),
            ),
        };
        UiaError::NoTarget(said, logged)
    }

    /// The run's own element is gone, or would not take the keyboard focus:
    /// nothing is pressed, typed, or chosen, and the element is forgotten.
    fn gone(self, app: &str) -> UiaError {
        UiaError::NoTarget(
            format!("The field Flow chose in {app} is no longer there, so {}. Read the window again, then focus the field you want, or use Watch mode for this step.", self.nothing()),
            format!("{} in {app}: the field Flow chose is no longer there.", self.logged()),
        )
    }
}

/// Watches, while Flow types in Ghost mode, for the user typing or clicking
/// in that same app again; Flow's keys stop at once so the two never mix.
struct GhostWatch {
    /// The app, while Ghost mode watches it.
    app: Option<AppRef>,
    since: Instant,
}

/// Whether the user came back while Flow worked in their app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CameBack {
    No,
    /// The user typed or clicked there (Flow's own events are left out).
    User,
    /// Something typed or clicked, but it may have been Flow's own paste.
    Unsure,
}

impl GhostWatch {
    fn came_back<P: Platform>(&self, uia: &Uia<P>) -> CameBack {
        let Some(app) = &self.app else { return CameBack::No };
        if !uia.platform.is_front(app) {
            return CameBack::No;
        }
        match uia.platform.input_idle() {
            Some(idle) if idle.any() < self.since.elapsed() => {
                if idle.flow_excluded {
                    CameBack::User
                } else {
                    CameBack::Unsure
                }
            }
            _ => CameBack::No,
        }
    }

    /// Flow's keys stop at any input there, even input that may be its own:
    /// the two must never mix.
    fn user_came_back<P: Platform>(&self, uia: &Uia<P>) -> bool {
        self.came_back(uia) != CameBack::No
    }
}

thread_local! {
    /// The run this thread acts for (`Uia::in_run`).
    static RUN: RefCell<RunCtx> = RefCell::new(RunCtx::default());
}

/// Puts the thread's run back when an `in_run` call ends.
struct RunReset(RunCtx);

impl Drop for RunReset {
    fn drop(&mut self) {
        let previous = std::mem::take(&mut self.0);
        RUN.with(|r| *r.borrow_mut() = previous);
    }
}

fn run() -> RunCtx {
    RUN.with(|r| r.borrow().clone())
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn mode_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Watch => "watch",
        Mode::Ghost => "ghost",
    }
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Watch => "Watch",
        Mode::Ghost => "Ghost",
    }
}

fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Done => "done",
        Outcome::Denied => "not done",
        _ => "failed",
    }
}

/// What a field shows after Flow typed `text` into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
    /// The whole text is there (once more than before).
    All,
    /// Something changed, but not the whole text: what the field says now.
    Part(String),
    /// The field did not change.
    Nothing,
    /// The field cannot be read.
    Unknown,
}

/// Compares a field before and after typing, by the whole text (a field that
/// shows only its start, or only its end, is a part).
pub(crate) fn typed_state(before: Option<&str>, after: Option<&str>, text: &str) -> Typed {
    // Math typed into an editor reads back as the editor writes it, never as the keys typed.
    if typing::has_moves(text) {
        return Typed::Unknown;
    }
    let Some(after) = after else { return Typed::Unknown };
    let before = before.unwrap_or_default();
    let wanted = text.trim();
    if wanted.is_empty() {
        return Typed::All;
    }
    if after.matches(wanted).count() > before.matches(wanted).count() {
        return Typed::All;
    }
    if after == before {
        return Typed::Nothing;
    }
    Typed::Part(truncate(after, 200))
}

/// What is left of `text` after part of it went into a field: the field
/// only gained characters (nothing removed or replaced) and they are the
/// start of `text`. None when that is not plainly so.
pub(crate) fn rest_after_part(before: &str, after: &str, text: &str) -> Option<String> {
    let (b, a): (Vec<char>, Vec<char>) = (before.chars().collect(), after.chars().collect());
    let prefix = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
    let room = b.len().min(a.len()) - prefix;
    let suffix = b.iter().rev().zip(a.iter().rev()).take(room).take_while(|(x, y)| x == y).count();
    if prefix + suffix != b.len() {
        return None;
    }
    let added: String = a[prefix..a.len() - suffix].iter().collect();
    if added.is_empty() {
        return None;
    }
    let rest = text.strip_prefix(added.as_str())?;
    (!rest.is_empty()).then(|| rest.to_string())
}

/// An element the user can type text into.
fn takes_text(info: &Info) -> bool {
    matches!(info.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField") || info.subrole == "AXSearchField"
}

/// The Edit menu's name in the languages macOS and Windows ship in most.
const EDIT_MENUS: &[&str] = &[
    "edit",
    "bearbeiten",
    "\u{e9}dition",
    "edici\u{f3}n",
    "modifica",
    "editar",
    "bewerken",
    "redigera",
    "rediger",
    "muokkaa",
    "\u{7de8}\u{96c6}",
    "\u{7f16}\u{8f91}",
    "\u{7de8}\u{8f2f}",
    "\u{d3b8}\u{c9d1}",
    "\u{43f}\u{440}\u{430}\u{432}\u{43a}\u{430}",
];
/// The menu whose commands format the selection.
const FORMAT_MENUS: &[&str] = &["format", "formato", "formaat"];
/// Commands that act on the selection or the caret, wherever they are in the menus.
const EDITING_COMMANDS: &[&str] =
    &["cut", "copy", "paste", "delete", "clear", "select all", "deselect all", "undo", "redo", "find", "replace", "find and replace", "bold", "italic", "underline", "strikethrough"];

/// Decision L30: a menu command that edits what has the keyboard focus (the
/// Edit menu, the Format menu, and any command that cuts, copies, pastes,
/// deletes, selects all, undoes, redoes, finds and replaces, or formats the
/// selection) follows Ghost mode's own-element rule. It is known by the name
/// of its menu, by its own name, and, in any language, by the shortcut every
/// app gives it (Cmd+X, C, V, A, Z). Every other command (File, View, Window,
/// the app's own menus) is not one.
pub(crate) fn menu_edits(path: &[String], shortcut: &str) -> bool {
    let plain = plain_title;
    let top = path.first().map(|t| plain(t)).unwrap_or_default();
    if EDIT_MENUS.contains(&top.as_str()) || FORMAT_MENUS.contains(&top.as_str()) {
        return true;
    }
    let command = path.last().map(|t| plain(t)).unwrap_or_default();
    if EDITING_COMMANDS.iter().any(|w| command == *w || command.starts_with(&format!("{w} "))) {
        return true;
    }
    let keys: Vec<&str> = shortcut.split('+').map(str::trim).collect();
    keys.contains(&"cmd") && !keys.contains(&"ctrl") && keys.last().is_some_and(|k| matches!(*k, "x" | "c" | "v" | "a" | "z"))
}

/// The File menu's name in the languages macOS and Windows ship in most.
const FILE_MENUS: &[&str] = &["file", "datei", "ablage", "fichier", "archivo", "arquivo", "ficheiro", "archief", "arkiv"];
/// The Help menu's name.
const HELP_MENUS: &[&str] = &["help", "hilfe", "aide", "ayuda", "aiuto", "ajuda"];
/// The File menu's commands that open something new and touch no window that is already there.
const FILE_APP_WIDE: &[&str] = &["new window", "new document", "new"];
/// Of those, the ones whose job is to open a window: the window they open is the run's.
const FILE_OPENS: &[&str] = &["new window", "new document", "new"];

/// "Export..." as "export".
fn plain_title(title: &str) -> String {
    title.trim().trim_end_matches("...").trim_end_matches('\u{2026}').trim().to_lowercase()
}

/// A menu command that brings something forward and takes the keyboard, also
/// in an app that is not in front: every item of the Help menu (it opens the
/// Help app, or puts the caret in the menu's search box) and File > Open (the
/// panel to pick a file). Ghost mode refuses these, whatever window is in
/// front; Watch mode is the way out.
pub(crate) fn menu_comes_forward(path: &[String]) -> bool {
    let Some(top) = path.first().map(|t| plain_title(t)) else { return false };
    if HELP_MENUS.contains(&top.as_str()) {
        return path.len() >= 2;
    }
    path.len() == 2 && FILE_MENUS.contains(&top.as_str()) && path.last().is_some_and(|t| plain_title(t) == "open")
}

/// Decision L36: the menu commands that act on the app as a whole and on no
/// window, document or selection of the user's. A short list, by menu
/// position and standard name; anything not on it is taken to act on the
/// app's main window:
/// - the application menu (the one named like the app): About, and Settings or Preferences;
/// - the File menu: New Window, New Document, and New.
///
/// Quit, Hide, Close, Save, Print, Export, the View menu, and the whole
/// Window menu (its standard items act on a window or bring windows forward)
/// are not on it. The Help menu and File > Open were on it until round 10:
/// they bring the Help app or a file panel forward (`menu_comes_forward`).
pub(crate) fn menu_app_wide(app: &str, path: &[String]) -> bool {
    let Some(top) = path.first().map(|t| plain_title(t)) else { return false };
    let command = path.last().map(|t| plain_title(t)).unwrap_or_default();
    if path.len() != 2 {
        return false;
    }
    if top == app.trim().to_lowercase() {
        return command.starts_with("about ") || matches!(command.as_str(), "settings" | "preferences");
    }
    FILE_MENUS.contains(&top.as_str()) && FILE_APP_WIDE.contains(&command.as_str())
}

/// The command opens a window of its own (File > New Window, New Document, New).
fn menu_opens_window(path: &[String]) -> bool {
    path.len() == 2 && path.first().is_some_and(|t| FILE_MENUS.contains(&plain_title(t).as_str())) && path.last().is_some_and(|t| FILE_OPENS.contains(&plain_title(t).as_str()))
}

/// A combo box or a search field: its own text box, a level or two down,
/// takes the keyboard focus for it.
fn has_inner_box(info: &Info) -> bool {
    matches!(info.role.as_str(), "AXComboBox" | "AXSearchField") || info.subrole == "AXSearchField"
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
    "password",
    "passwort",
    "mot de passe",
    "contrase\u{f1}a",
    "senha",
    "wachtwoord",
    "passcode",
    "passphrase",
    "pin",
    "one-time code",
    "one time code",
    "verification code",
    "security code",
    "cvv",
    "cvc",
    "card number",
    "recovery key",
    "api key",
    "token",
    "secret",
    "seed phrase",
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

/// The element has a press of its own (AXPress, or AXPick or AXConfirm where that is how it is pressed).
fn has_press(info: &Info) -> bool {
    info.actions.iter().any(|a| matches!(a.as_str(), "AXPress" | "AXPick" | "AXConfirm"))
}

/// A row of a table, an outline or a source list.
fn is_row(info: &Info) -> bool {
    info.role == "AXRow" || info.subrole == "AXOutlineRow" || info.subrole == "AXTableRow"
}

/// A row, a cell, or an outline item: what selects when clicked.
fn row_like(info: &Info) -> bool {
    is_row(info) || info.role == "AXCell"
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

/// "the text area" as "The text area", to start a sentence.
pub(crate) fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|first| first.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
}

/// Menu titles match ignoring case and spacing, and three dots match the ellipsis.
/// What kind of dropdown an element is, which decides how Flow chooses in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dropdown {
    /// A pop-up button or a menu button of an app: its menu opens inside it.
    Native,
    /// A web page's `<select>`: a pop-up button that shows its value. Pressing
    /// one opens a menu the browser draws itself, out of Accessibility's reach,
    /// and holds the browser until it closes; it is chosen by type-ahead instead.
    WebSelect,
    /// A dropdown a web page builds itself (a button that opens a list, a
    /// combo box): pressing it shows its options, and an option is pressed.
    WebCustom,
}

/// The dropdown `info` is, or None for any other control.
pub(crate) fn dropdown_kind(info: &Info, web: bool) -> Option<Dropdown> {
    match info.role.as_str() {
        "AXPopUpButton" | "AXMenuButton" if !web => Some(Dropdown::Native),
        "AXPopUpButton" if info.value.as_deref().is_some_and(|v| !v.trim().is_empty()) => Some(Dropdown::WebSelect),
        "AXPopUpButton" | "AXMenuButton" | "AXComboBox" if web => Some(Dropdown::WebCustom),
        _ => None,
    }
}

/// The options a dropdown shows: each element, its words, and whether a list or menu holds it.
type Seen<H> = Vec<(H, String, bool)>;
/// The option found: its element and its words.
type Picked<H> = Option<(H, String)>;

/// Roles a web page's dropdown options take.
const OPTION_ROLES: &[&str] = &["AXStaticText", "AXMenuItem", "AXCell", "AXRow", "AXRadioButton", "AXButton", "AXCheckBox", "AXLink", "AXGroup", "AXMenuButton"];
/// Containers of a dropdown's options.
const OPTION_LISTS: &[&str] = &["AXList", "AXMenu", "AXOutline", "AXTable", "AXListBox"];

/// The options a web page shows in a walked window: (node index, words, inside a list or menu).
/// An option can be pressed and has words; `skip` is the dropdown itself, whose own words are not an option.
pub(crate) fn option_candidates(nodes: &[(usize, &Info)], skip: Option<usize>) -> Vec<(usize, String, bool)> {
    let mut lists: Vec<usize> = Vec::new(); // depths of the list containers around the current node
    let mut out = Vec::new();
    let mut skip_depth: Option<usize> = None;
    for (i, (depth, info)) in nodes.iter().enumerate() {
        lists.retain(|d| d < depth);
        if skip_depth.is_some_and(|d| *depth <= d) {
            skip_depth = None;
        }
        if Some(i) == skip {
            skip_depth = Some(*depth);
            continue;
        }
        if OPTION_LISTS.contains(&info.role.as_str()) {
            lists.push(*depth);
            continue;
        }
        if skip_depth.is_some() || !OPTION_ROLES.contains(&info.role.as_str()) || !info.enabled {
            continue;
        }
        if !info.actions.iter().any(|a| a == "AXPress" || a == "AXPick") || info.frame.is_some_and(|f| f[2] < 1.0 || f[3] < 1.0) {
            continue;
        }
        let words = [&info.title, &info.description].into_iter().chain(info.value.as_ref()).find(|t| !t.trim().is_empty()).cloned().unwrap_or_default();
        if words.trim().is_empty() || words.chars().count() > 200 {
            continue;
        }
        out.push((i, words.trim().to_string(), !lists.is_empty()));
    }
    out
}

pub fn menu_title_matches(want: &str, have: &str) -> bool {
    let norm = |s: &str| s.trim().replace("...", "\u{2026}").to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    norm(want) == norm(have)
}

impl<P: Platform> Uia<P> {
    pub fn new(platform: P, hooks: Hooks) -> Uia<P> {
        Uia {
            platform,
            registry: Mutex::new(Registry::default()),
            stops: AtomicU64::new(0),
            visuals: Arc::new(AtomicU64::new(0)),
            hooks,
            granted: Mutex::new(Vec::new()),
            waits: Mutex::new(Vec::new()),
            next_wait: AtomicU64::new(1),
            timing: Mutex::new(GhostTiming::default()),
            partial: Mutex::new(None),
            own: Mutex::new(Vec::new()),
            allowed: Mutex::new(Vec::new()),
            wrote: Mutex::new(Vec::new()),
            sprite: Mutex::new(None),
            held_first: Mutex::new(Vec::new()),
            seen_fields: Mutex::new(Vec::new()),
            opened: Mutex::new(Vec::new()),
            #[cfg(test)]
            seen_runs: Mutex::new(Vec::new()),
        }
    }

    pub fn platform(&self) -> &P {
        &self.platform
    }

    /// The mode this action follows: the run's own (`in_run`), else the setting.
    pub fn mode(&self) -> Mode {
        run().mode.unwrap_or_else(|| (self.hooks.mode)())
    }

    /// Runs `f` on this thread for one run: in the mode it started with (not
    /// the setting at the moment), ended by its own Stop as well as by Esc.
    pub fn in_run<T>(&self, ctx: RunCtx, f: impl FnOnce() -> T) -> T {
        #[cfg(test)]
        lock(&self.seen_runs).push(ctx.key.clone());
        let _reset = RunReset(RUN.with(|r| std::mem::replace(&mut *r.borrow_mut(), ctx)));
        f()
    }

    /// `in_run` with only a mode.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn in_mode<T>(&self, mode: Mode, f: impl FnOnce() -> T) -> T {
        self.in_run(RunCtx { mode: Some(mode), ..RunCtx::default() }, f)
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn set_ghost_timing(&self, timing: GhostTiming) {
        *lock(&self.timing) = timing;
    }

    /// "Use it now" on the indicator: the run with this key may use the app it
    /// waits for, although the user is in it, for a little while. Other runs
    /// and other agents still wait. False when that run waits for nothing.
    pub fn use_app_now(&self, run_key: &str) -> bool {
        let pids: Vec<i32> = lock(&self.waits).iter().filter(|(_, key, _)| key == run_key).map(|(_, _, pid)| *pid).collect();
        if pids.is_empty() {
            return false;
        }
        let mut granted = lock(&self.granted);
        granted.retain(|(key, pid, _)| !(key == run_key && pids.contains(pid)));
        granted.extend(pids.into_iter().map(|pid| (run_key.to_string(), pid, Instant::now())));
        true
    }

    /// Ghost mode waits for the user right now (for the updater: do not relaunch).
    pub fn is_waiting(&self) -> bool {
        !lock(&self.waits).is_empty()
    }

    /// The name and bundle id of the app with this pid, for Ghost mode's indicator.
    fn app_tag(&self, pid: i32) -> (Option<String>, Option<String>) {
        if pid <= 0 {
            return (None, None);
        }
        match self.platform.find_app(&format!("pid:{pid}")) {
            Ok(a) => (Some(a.name).filter(|n| !n.is_empty()), Some(a.bundle_id).filter(|b| !b.is_empty())),
            Err(_) => (None, None),
        }
    }

    /// This thread's run may use the app now ("Use it now").
    fn granted(&self, pid: i32) -> bool {
        let timing = *lock(&self.timing);
        let key = run().key;
        lock(&self.granted).iter().any(|(k, p, at)| *k == key && *p == pid && at.elapsed() < timing.granted_for)
    }

    /// The user is writing in the app: they typed in the last `writing`
    /// seconds and the app's focused element takes text.
    fn writing_in(&self, app: &AppRef, idle: InputIdle, timing: &GhostTiming) -> bool {
        idle.keys < timing.writing && self.platform.focused(app).and_then(|h| self.platform.read(&h)).is_some_and(|i| takes_text(&i))
    }

    /// Ghost mode: before Flow takes the keyboard in the app the user is
    /// using (typing, keys, moving the focus, opening a menu), wait until they
    /// switch apps, press "Use it now", or stop typing and clicking for
    /// `GhostTiming::idle` (only while they are reading, never while they are
    /// writing there). Nothing comes forward while Flow waits, and the
    /// indicator says what it waits for. Every stop (Esc, the run's own Stop,
    /// mcp stop) ends the wait at once; after `give_up` the action fails with
    /// a plain `UserBusy`. Returns a watcher that sees the user start typing
    /// or clicking in that app again.
    ///
    /// The wait only decides when Flow may take the keyboard. Where keys and
    /// text go is decided before it (decision L25): to the element the action
    /// names or to the run's own element, never to what has the focus. An
    /// action with neither is refused before it gets here, so nothing waits
    /// for a moment at which it would land in the user's own field.
    fn ghost_gate(&self, app: &AppRef, stopped: &dyn Fn() -> bool) -> Result<GhostWatch, UiaError> {
        if self.mode() != Mode::Ghost {
            return Ok(GhostWatch { app: None, since: Instant::now() });
        }
        let watch = |since| GhostWatch { app: Some(app.clone()), since };
        if !self.platform.is_front(app) || self.granted(app.pid) {
            return Ok(watch(Instant::now()));
        }
        let timing = *lock(&self.timing);
        let run_key = run().key;
        let ctx = run();
        let wait_id = self.next_wait.fetch_add(1, Ordering::SeqCst);
        log::info!("uia: ghost mode waits for the user to leave {}", app.name);
        lock(&self.waits).push((wait_id, run_key.clone(), app.pid));
        (self.hooks.wait)(Some(app), &run_key, timing.give_up);
        // The indicator shows while Flow waits, naming the app (no cursor, nothing comes forward).
        (self.hooks.visual)(&AgentVisual {
            active: true,
            mode: Mode::Ghost,
            label: Some(format!("Waiting for you to leave {}", app.name)),
            app: Some(app.name.clone()),
            app_id: Some(app.bundle_id.clone()).filter(|b| !b.is_empty()),
            ..AgentVisual::off(Mode::Ghost)
        });
        let started = Instant::now();
        let result = loop {
            if stopped() || ctx.stopped() {
                break Err(UiaError::Stopped);
            }
            if !self.platform.is_front(app) {
                break Ok("the user switched apps");
            }
            if self.granted(app.pid) {
                break Ok("the user said to use it now");
            }
            if let Some(idle) = self.platform.input_idle()
                && idle.any() >= timing.idle
                && !self.writing_in(app, idle, &timing)
            {
                break Ok("the user stopped typing and clicking");
            }
            if started.elapsed() >= timing.give_up {
                break Err(UiaError::UserBusy(app.name.clone()));
            }
            std::thread::sleep(timing.poll);
        };
        lock(&self.waits).retain(|(id, _, _)| *id != wait_id);
        (self.hooks.wait)(None, &run_key, Duration::ZERO);
        match result {
            Ok(why) => {
                log::info!("uia: ghost mode goes on in {} ({why}, after {} ms)", app.name, started.elapsed().as_millis());
                // The watcher stays on even after "Use it now": the user's keys and Flow's never mix.
                Ok(watch(Instant::now()))
            }
            Err(e) => {
                if e == UiaError::Stopped {
                    (self.hooks.visual)(&AgentVisual::off(Mode::Ghost));
                }
                log::info!("uia: ghost mode stopped waiting for {} ({})", app.name, e.code());
                Err(e)
            }
        }
    }

    /// Types `text` into the field that has the focus, then says what really
    /// went in. In Ghost mode in the user's front window the field is read
    /// back every time, for up to `GhostTiming::landing`: Flow's paste returns
    /// before the app takes it. "Nothing" is said only when a field that can
    /// be read did not change in that time; when it cannot be read, Flow says
    /// it cannot tell. Only input that is surely the user's is blamed on them.
    #[allow(clippy::too_many_arguments)]
    fn type_into(
        &self,
        handle: &P::Handle,
        info: &Info,
        app: &AppRef,
        text: &str,
        ghost_front: bool,
        watcher: &GhostWatch,
        stopped: &dyn Fn() -> bool,
        client: Option<&str>,
    ) -> Result<Acted, UiaError> {
        self.bring_forward(app);
        self.point_at(info, &format!("Typing into {}", quoted(&label_of(info), "field")), CursorAction::Click, ActionKind::Type, client, app.pid);
        if stopped() {
            return Err(UiaError::Stopped);
        }
        let before = self.platform.read(handle).and_then(|i| i.value).or(info.value.clone());
        let field = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
        // A retry after part of the same text landed types only the rest.
        let rest = self.rest_to_type(handle, text, before.as_deref());
        let typing = rest.as_deref().unwrap_or(text);
        let front = self.platform.is_front(app);
        let interrupted = || stopped() || watcher.user_came_back(self);
        // Math for an editor goes out as keys, the arrows included, on every system that can.
        let method = if typing::has_moves(typing) { self.platform.type_keys(app.pid, typing, &interrupted).map(|()| "keys") } else { self.platform.insert(app, handle, typing, front, &interrupted) };
        let count = typing::typed_len(typing);
        let plural = if count == 1 { "" } else { "s" };
        let typed = match rest {
            Some(_) => format!("Typed the rest of the text ({count} character{plural}) into {field} in {}; the first part was already there.", app.name),
            None => format!("Typed {count} character{plural} into {field} in {}.", app.name),
        };
        let was_stopped = stopped();
        if !(ghost_front || was_stopped || method.is_err() || watcher.came_back(self) != CameBack::No) {
            return Ok(self.done(typed, method.ok()));
        }
        let (state, after) = self.landed(handle, before.as_deref(), typing);
        let came_back = watcher.came_back(self);
        let cut = was_stopped || came_back == CameBack::User;
        let lead = if was_stopped {
            "Flow was stopped while it typed. ".to_string()
        } else if came_back == CameBack::User {
            format!("You started using {} while Flow typed, so Flow stopped typing. ", app.name)
        } else if method.is_err() {
            "Typing did not finish. ".to_string()
        } else {
            String::new()
        };
        let fail = |said: String, logged: String| if cut { UiaError::Interrupted(said, logged) } else { UiaError::Unclear(said, logged) };
        match state {
            Typed::All if !was_stopped => Ok(self.done(typed, method.ok())),
            Typed::All => Err(UiaError::interrupted(format!("Flow was stopped while it typed, but all of the text was already in {field}."))),
            Typed::Part(now) => {
                if let Some(after) = &after {
                    self.remember_part(handle, &[text, typing], typing, before.as_deref(), after);
                }
                // "Part" only when the field plainly gained the start of the text
                // (the rule a retry uses). A field that changed the text as it was
                // typed (an input mask, forced capitals) reads differently: Flow
                // says what it sees and never guesses what is missing.
                let part = after.as_deref().is_some_and(|after| rest_after_part(before.as_deref().unwrap_or_default(), after, typing).is_some());
                // What the field says goes to the model only, never to the action log.
                if part {
                    Err(fail(format!("{lead}Part of the text is in {field}; it now says \"{now}\". Read it before typing more."), format!("{lead}Part of the text is in {field}.")))
                } else {
                    let differs = format!("{lead}The text in {field} now reads differently from what Flow typed.");
                    Err(fail(format!("{differs} It says \"{now}\". Read it before typing again."), differs))
                }
            }
            Typed::Nothing => match method {
                Err(e) if was_stopped || came_back != CameBack::User => Err(e),
                _ if cut => Err(UiaError::interrupted(format!("{lead}Nothing was typed into {field}."))),
                _ => Err(UiaError::Unclear(format!("Nothing was typed into {field}: it did not change after Flow typed. Read it before typing again."), format!("Nothing was typed into {field}."))),
            },
            Typed::Unknown if !cut && method.is_ok() => {
                Ok(self.done(format!("{typed} Flow cannot read {field}, so it cannot tell whether the text went in; read it before typing again."), method.ok()))
            }
            Typed::Unknown => {
                let said = format!("{lead}Flow cannot read {field}, so it cannot tell whether the text went in. Read it before typing again.");
                Err(fail(said.clone(), said))
            }
        }
    }

    /// Presses keys in the app, stopping at once on a stop or when the user comes back.
    ///
    /// `own` (Ghost mode): the run's own element, which has the focus when
    /// this starts. Every key goes there and nowhere else, so the keys stop
    /// when one of them moved the focus on: after Tab, whose job that is, and
    /// whenever the app says another element has the focus now.
    #[allow(clippy::too_many_arguments)]
    fn press_keys(
        &self,
        app_ref: &AppRef,
        keys: &str,
        chords: &[Chord],
        repeat: u32,
        focused: Option<&Info>,
        own: Option<&(P::Handle, Info)>,
        watcher: &GhostWatch,
        stopped: &dyn Fn() -> bool,
        client: Option<&str>,
    ) -> Result<Acted, UiaError> {
        self.bring_forward(app_ref);
        let at = focused.and_then(|i| i.frame).map(center);
        self.show(&format!("Pressing {keys}"), at, focused.and_then(|i| i.frame), CursorAction::Click, ActionKind::Keys, client, app_ref.pid, LINGER);
        let total = repeat.clamp(1, 50) as usize * chords.len();
        let mut sent = 0;
        // The last key pressed was Tab: the next one would go to another field.
        let mut left_field = false;
        let cut_short = |why: &str, sent: usize| {
            if sent == 0 {
                UiaError::interrupted(format!("{why}, so Flow pressed no keys."))
            } else {
                UiaError::interrupted(format!("{why}, so Flow stopped after {sent} of {total} key presses. Read the screen before going on."))
            }
        };
        for _ in 0..repeat.clamp(1, 50) {
            for chord in chords {
                if stopped() {
                    // A stopped run ends; nothing more is pressed.
                    return Err(UiaError::Stopped);
                }
                match watcher.came_back(self) {
                    CameBack::No => {}
                    CameBack::User => return Err(cut_short(&format!("You started using {} while Flow pressed keys", app_ref.name), sent)),
                    CameBack::Unsure => return Err(cut_short(&format!("Something typed or clicked in {} while Flow pressed keys", app_ref.name), sent)),
                }
                if let Some(own) = own
                    && sent > 0
                    && (left_field || self.platform.focused(app_ref).is_some_and(|f| !self.is_on(&f, &own.0, &own.1)))
                {
                    log::info!("uia: the focus left the run's own element in {} after {sent} of {total} keys; no more keys", app_ref.name);
                    return Err(UiaError::NoTarget(
                        format!(
                            "Flow pressed {sent} of {total} keys in {} and then stopped: the keyboard focus left the field this run chose, and in Ghost mode keys never go to whatever has the focus. Focus the text field you want next by its id and press the rest there, or use Watch mode for this step.",
                            app_ref.name
                        ),
                        format!("Pressed {sent} of {total} keys in {}, then stopped: the focus left the field Flow chose.", app_ref.name),
                    ));
                }
                self.platform.key(app_ref.pid, chord)?;
                sent += 1;
                left_field = chord.leaves_field();
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        let times = if repeat > 1 { format!(" {repeat} times") } else { String::new() };
        Ok(self.done(format!("Pressed {keys}{times} in {}.", app_ref.name), None))
    }

    /// Reads the field until the text is there, for up to `GhostTiming::landing`.
    fn landed(&self, handle: &P::Handle, before: Option<&str>, text: &str) -> (Typed, Option<String>) {
        let landing = lock(&self.timing).landing;
        let started = Instant::now();
        loop {
            let now = self.platform.read(handle).and_then(|i| i.value);
            let state = typed_state(before, now.as_deref(), text);
            if state == Typed::All || started.elapsed() >= landing {
                return (state, now);
            }
            std::thread::sleep(LANDING_POLL.min(landing));
        }
    }

    /// Part of a typing landed: a retry of the same text into the same field,
    /// while it still says the same, types only the rest.
    fn remember_part(&self, handle: &P::Handle, texts: &[&str], typing: &str, before: Option<&str>, after: &str) {
        let rest = rest_after_part(before.unwrap_or_default(), after, typing);
        *lock(&self.partial) = rest.map(|rest| Partial { field: self.platform.hash(handle), texts: texts.iter().map(|t| t.to_string()).collect(), after: after.to_string(), rest, at: Instant::now() });
    }

    /// The rest to type when this is a retry after part of `text` landed (once).
    fn rest_to_type(&self, handle: &P::Handle, text: &str, before: Option<&str>) -> Option<String> {
        let part = lock(&self.partial).take()?;
        let same = part.field == self.platform.hash(handle) && part.texts.iter().any(|t| t == text) && before == Some(part.after.as_str()) && part.at.elapsed() < PARTIAL_FOR;
        same.then_some(part.rest)
    }

    /// Ghost mode: Flow moved the focus in the user's front window to type or
    /// press keys; it puts the focus back where the user had it, unless they
    /// moved it since.
    fn give_focus_back(&self, app: &AppRef, flows: &P::Handle, info: &Info, users: &P::Handle) {
        let still_flows = self.platform.focused(app).is_some_and(|h| self.is_on(&h, flows, info));
        if !still_flows {
            return;
        }
        if let Err(e) = self.platform.focus(users) {
            log::info!("uia: could not give the focus back in {} ({})", app.name, e.code());
        }
    }

    /// Makes `handle` this run's own element in the app (decision L25): the
    /// run focused it with a Focus step or typed into it by naming it. It
    /// takes the place of the one the run had there before.
    fn make_own(&self, app: &AppRef, handle: &P::Handle) {
        let run = run().key;
        let mut own = lock(&self.own);
        own.retain(|o| !(o.run == run && o.pid == app.pid) && o.at.elapsed() < OWN_FOR);
        own.push(Own { run, pid: app.pid, handle: handle.clone(), at: Instant::now() });
    }

    /// This run's own element in the app, if it has one. Kept per run and per
    /// app: another run, another MCP client, and another session of the same
    /// client have their own or none.
    fn own(&self, app: &AppRef) -> Option<P::Handle> {
        let run = run().key;
        let mut own = lock(&self.own);
        own.retain(|o| o.at.elapsed() < OWN_FOR);
        let found = own.iter_mut().find(|o| o.run == run && o.pid == app.pid)?;
        found.at = Instant::now();
        Some(found.handle.clone())
    }

    /// Forgets this run's own element in the app: it is gone, or it would not
    /// take the keyboard focus.
    fn forget_own(&self, app: &AppRef) {
        let run = run().key;
        lock(&self.own).retain(|o| !(o.run == run && o.pid == app.pid));
    }

    /// Forgets everything kept for the runs whose key starts with `prefix`:
    /// their own elements and their "Use it now". For an MCP client's session
    /// when it disconnects.
    pub fn forget_runs(&self, prefix: &str) {
        lock(&self.own).retain(|o| !o.run.starts_with(prefix));
        lock(&self.allowed).retain(|t| !t.run.starts_with(prefix));
        lock(&self.wrote).retain(|t| !t.run.starts_with(prefix));
        lock(&self.opened).retain(|w| !w.run.starts_with(prefix));
        lock(&self.held_first).retain(|w| !w.run.starts_with(prefix));
        lock(&self.seen_fields).retain(|w| !w.run.starts_with(prefix));
        lock(&self.granted).retain(|(key, _, _)| !key.starts_with(prefix));
    }

    /// Forgets what is kept for the run with exactly this key: a task's screen work ended.
    pub fn forget_run(&self, key: &str) {
        lock(&self.own).retain(|o| o.run != key);
        lock(&self.allowed).retain(|t| t.run != key);
        lock(&self.wrote).retain(|t| t.run != key);
        lock(&self.opened).retain(|w| w.run != key);
        lock(&self.held_first).retain(|w| w.run != key);
        lock(&self.seen_fields).retain(|w| w.run != key);
        lock(&self.granted).retain(|(k, _, _)| k != key);
    }

    /// A Ghost run holds an element of its own in some app right now: it is
    /// in the middle of typing or pressing keys there. For the updater: an
    /// install by itself waits.
    pub fn holds_elements(&self) -> bool {
        let mut own = lock(&self.own);
        own.retain(|o| o.at.elapsed() < OWN_FOR);
        !own.is_empty()
    }

    /// Something is kept for a run whose key starts with `prefix`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn remembers_runs(&self, prefix: &str) -> bool {
        lock(&self.own).iter().any(|o| o.run.starts_with(prefix)) || lock(&self.granted).iter().any(|(key, _, _)| key.starts_with(prefix))
    }

    /// The run keys calls came in under, in order.
    #[cfg(test)]
    pub fn runs_seen(&self) -> Vec<String> {
        lock(&self.seen_runs).clone()
    }

    /// Lets a test stand in for "Use it now" pressed for a run that waited.
    #[cfg(test)]
    pub fn grant_for_test(&self, run_key: &str, pid: i32) {
        lock(&self.granted).push((run_key.to_string(), pid, Instant::now()));
    }

    /// `focused` is `handle` itself. Only for a combo box or a search field
    /// it may also be the field's own text box, at most `INNER_BOX_LEVELS`
    /// down. Never "somewhere inside": a window, a web area, and a scroll
    /// area hold the user's own field too, and their focus there says
    /// nothing about Flow's (the sixth review's finding).
    fn is_on(&self, focused: &P::Handle, handle: &P::Handle, info: &Info) -> bool {
        if self.platform.same(focused, handle) {
            return true;
        }
        if !has_inner_box(info) {
            return false;
        }
        let mut current = focused.clone();
        for _ in 0..INNER_BOX_LEVELS {
            match self.platform.parent(&current) {
                Some(parent) if self.platform.same(&parent, handle) => return true,
                Some(parent) => current = parent,
                None => return false,
            }
        }
        false
    }

    /// The app's keyboard focus is seen on `handle`: the app says its focused
    /// element is this one (`is_on`), or, when the app names none, the
    /// element itself says it has the focus. Anything else, an app that says
    /// nothing included, is not seen, and Flow sends nothing.
    fn holds_focus(&self, app: &AppRef, handle: &P::Handle, info: &Info) -> bool {
        match self.platform.focused(app) {
            Some(focused) => self.is_on(&focused, handle, info),
            None => self.platform.read(handle).is_some_and(|i| i.focused),
        }
    }

    /// Ghost mode: only a field that takes text may become the run's own,
    /// from a Focus step or from typing by id. A window, a web area, a list,
    /// or a button is refused at once, with the way out.
    fn ghost_text_field(&self, info: &Info, app: &AppRef) -> Result<(), UiaError> {
        if self.mode() != Mode::Ghost || takes_text(info) {
            return Ok(());
        }
        let what = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
        log::info!("uia: ghost mode refused to make a {} the run's own in {}", plain_role(&info.role, &info.subrole), app.name);
        Err(UiaError::NoTarget(
            format!(
                "In Ghost mode Flow sends keys and text only into a field that takes text, and {what} in {} is not one, so Flow did nothing. Name the text field itself by its id; for a command, choose it from the menu by its name; or use Watch mode for this step.",
                app.name
            ),
            format!("Did nothing with {what} in {}: it is not a field that takes text.", app.name),
        ))
    }

    /// Decision L37, Ghost mode: a field that holds text Flow did not put
    /// there is the person's until the person says otherwise. Typing into
    /// it, setting its value, focusing it, or sending keys or an editing
    /// command into it needs their own Allow first, in every permission mode;
    /// nothing a model does or repeats stands in for it. Returns the question
    /// for the person, or None when there is nothing of theirs to protect:
    /// the field is empty, it holds only what this run wrote, or the person
    /// already allowed this run to use it. Whether the field has the focus
    /// does not matter.
    fn persons_field(&self, app: &AppRef, handle: &P::Handle, info: &Info, would: Would) -> Option<FieldQuestion> {
        if self.mode() != Mode::Ghost || !takes_text(info) {
            return None;
        }
        let run = run().key;
        if lock(&self.allowed).iter().any(|a| a.run == run && a.pid == app.pid && self.platform.same(&a.handle, handle)) {
            return None;
        }
        // Where the field is does not decide: a window the run opened itself can show a draft the app
        // restored (the ninth review). What decides is what the field held when the run first saw it,
        // and what it holds now.
        let holds = self.platform.read(handle).and_then(|i| i.value);
        let held_first = self.first_sight(app.pid, handle, holds.as_deref());
        if let Some(value) = &holds {
            if value.trim().is_empty() && !held_first {
                // Empty the first time this run saw it, and empty now: nothing of the person's is there.
                return None;
            }
            let ours = lock(&self.wrote).iter().any(|w| w.run == run && w.pid == app.pid && self.platform.same(&w.handle, handle) && (w.last == *value || w.written.contains(&letters(value))));
            if ours {
                return None;
            }
        }
        let window = self.platform.window_of(handle).and_then(|w| self.platform.read(&w)).map(|w| w.title).filter(|t| !t.trim().is_empty());
        let window = window.or_else(|| self.platform.front_window(app).map(|(_, w)| w.title)).unwrap_or_default();
        Some(FieldQuestion { app: app.name.clone(), window, field: quoted(&label_of(info), &plain_role(&info.role, &info.subrole)), holds, would })
    }

    /// Records what a text field held the first time this run sees it, and
    /// says whether it held text then. `value` is what it holds now; None
    /// (it cannot be read) counts as holding something.
    fn first_sight(&self, pid: i32, handle: &P::Handle, value: Option<&str>) -> bool {
        let run = run().key;
        let same = |o: &Own<P::Handle>| o.run == run && o.pid == pid && self.platform.same(&o.handle, handle);
        let mut held = lock(&self.held_first);
        if held.iter().any(same) {
            return true;
        }
        let mut seen = lock(&self.seen_fields);
        if seen.iter().any(same) {
            return false;
        }
        let entry = || Own { run: run.clone(), pid, handle: handle.clone(), at: Instant::now() };
        seen.push(entry());
        let extra = seen.len().saturating_sub(FIRST_SIGHT_MOST);
        seen.drain(..extra);
        let holds = value.is_none_or(|v| !v.trim().is_empty());
        if holds {
            held.push(entry());
            let extra = held.len().saturating_sub(FIRST_SIGHT_MOST);
            held.drain(..extra);
        }
        holds
    }

    /// A reading of a window is a first sight of its text fields (Ghost mode).
    fn saw_in_reading(&self, pid: i32, handle: &P::Handle, info: &Info) {
        if self.mode() == Mode::Ghost && takes_text(info) && !password_like(info) {
            self.first_sight(pid, handle, info.value.as_deref());
        }
    }

    /// The window is one this run opened itself (`claim_opened`).
    fn opened_by_run(&self, app: &AppRef, window: &P::Handle) -> bool {
        let run = run().key;
        let mut opened = lock(&self.opened);
        opened.retain(|w| w.at.elapsed() < OWN_FOR);
        opened.iter().any(|w| w.run == run && w.pid == app.pid && self.platform.same(&w.handle, window))
    }

    /// `persons_field` for an action that is about to run: without the
    /// person's Allow on record it does nothing.
    fn person_first(&self, app: &AppRef, handle: &P::Handle, info: &Info, would: Would) -> Result<(), UiaError> {
        match self.persons_field(app, handle, info, would) {
            Some(question) => {
                log::info!("uia: a field in {} holds text Flow did not write and the person was not asked; nothing done", app.name);
                Err(question.unasked())
            }
            None => Ok(()),
        }
    }

    /// The person allowed the action `describe` asked about (`UiTarget.person`):
    /// its field is this run's to use for the rest of the task.
    pub fn person_allowed(&self, act: &Act) -> Result<(), UiaError> {
        self.ready()?;
        let (handle, app) = match act {
            Act::Type { element: Some(id), .. } | Act::Focus { element: id } | Act::SetValue { element: id, .. } | Act::Press { element: id, .. } => {
                let (handle, _, app) = self.resolve(id)?;
                (handle, app)
            }
            Act::Type { element: None, .. } => {
                let app = self.platform.front_app()?;
                (self.own(&app).ok_or_else(|| Directed::Text.no_own(&app.name))?, app)
            }
            Act::Key { app, .. } | Act::Menu { app, .. } => {
                let app = self.app(app.as_deref())?;
                (self.own(&app).ok_or_else(|| Directed::Keys.no_own(&app.name))?, app)
            }
            Act::Scroll { .. } => return Ok(()),
        };
        let run = run().key;
        let mut allowed = lock(&self.allowed);
        allowed.retain(|a| a.at.elapsed() < OWN_FOR && !(a.run == run && a.pid == app.pid && self.platform.same(&a.handle, &handle)));
        allowed.push(Own { run, pid: app.pid, handle, at: Instant::now() });
        Ok(())
    }

    /// The run writes `text` into the field (typing, or a value that replaces what it said).
    fn writes(&self, app: &AppRef, handle: &P::Handle, text: &str, replaces: bool) {
        let run = run().key;
        let mut wrote = lock(&self.wrote);
        wrote.retain(|w| w.at.elapsed() < OWN_FOR);
        match wrote.iter_mut().find(|w| w.run == run && w.pid == app.pid && self.platform.same(&w.handle, handle)) {
            Some(w) => {
                if replaces {
                    w.written.clear();
                }
                w.written.push_str(&letters(text));
                w.at = Instant::now();
            }
            None => wrote.push(Wrote { run, pid: app.pid, handle: handle.clone(), written: letters(text), last: String::new(), at: Instant::now() }),
        }
    }

    /// After the run's action in a field: what the field says now is the run's doing.
    fn wrote_there(&self, app: &AppRef, handle: &P::Handle) {
        let Some(value) = self.platform.read(handle).and_then(|i| i.value) else { return };
        let run = run().key;
        let mut wrote = lock(&self.wrote);
        match wrote.iter_mut().find(|w| w.run == run && w.pid == app.pid && self.platform.same(&w.handle, handle)) {
            Some(w) => {
                w.last = value;
                w.at = Instant::now();
            }
            None => wrote.push(Wrote { run, pid: app.pid, handle: handle.clone(), written: String::new(), last: value, at: Instant::now() }),
        }
    }

    /// Ghost mode: puts the app's keyboard focus on `handle` and checks that
    /// it is really there before any key or text goes out. An app may say yes
    /// to the focus and leave it where it was; Flow's keys and paste would
    /// then land in the field that kept it, which may be the user's own.
    fn take_focus(&self, app: &AppRef, handle: &P::Handle, info: &Info) -> Result<(), NoFocus> {
        if self.holds_focus(app, handle, info) {
            return Ok(());
        }
        self.platform.focus(handle).map_err(NoFocus::Refused)?;
        let started = Instant::now();
        loop {
            if self.holds_focus(app, handle, info) {
                return Ok(());
            }
            if started.elapsed() >= FOCUS_LANDING {
                return Err(NoFocus::NotSeen);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// `take_focus` for an element a step names (typing by id, a Focus step):
    /// the system's own reason, or that the focus was not seen there.
    fn take_named_focus(&self, app: &AppRef, handle: &P::Handle, info: &Info) -> Result<(), UiaError> {
        self.take_focus(app, handle, info).map_err(|e| match e {
            NoFocus::Refused(e) => e,
            NoFocus::NotSeen => {
                let field = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
                UiaError::NotPossible(format!(
                    "{} in {} did not take the keyboard focus, so Flow typed and pressed nothing. Set its value by id instead, or use Watch mode for this step.",
                    capital(&field),
                    app.name
                ))
            }
        })
    }

    /// `take_focus` for the run's own element: when it fails, nothing is
    /// sent, the element is forgotten, and this one step fails. The system's
    /// own plain reason is kept (Windows will not focus in an app that is not
    /// in front); otherwise the model hears that the field is gone.
    fn take_own_focus(&self, app: &AppRef, handle: &P::Handle, info: &Info, what: Directed) -> Result<(), UiaError> {
        self.take_focus(app, handle, info).map_err(|e| {
            self.forget_own(app);
            match e {
                NoFocus::Refused(e @ UiaError::NotPossible(_)) => e,
                NoFocus::Refused(e) => {
                    log::info!("uia: the run's own element in {} is gone, code {}; nothing sent", app.name, e.code());
                    what.gone(&app.name)
                }
                NoFocus::NotSeen => {
                    log::info!("uia: the run's own element in {} did not take the focus; nothing sent", app.name);
                    what.gone(&app.name)
                }
            }
        })
    }

    /// Ghost mode (decision L25): the run's own element in the app, for keys,
    /// a menu command, or text without an element. With none the action is
    /// refused at once, with what to do next. Watch mode: None, the action
    /// goes where the focus is, with the user watching.
    fn own_target(&self, app: &AppRef, what: Directed) -> Result<Option<(P::Handle, Info)>, UiaError> {
        if self.mode() != Mode::Ghost {
            return Ok(None);
        }
        let Some(handle) = self.own(app) else {
            log::info!("uia: ghost mode refused {what:?} in {}: no element of the run's own", app.name);
            return Err(what.no_own(&app.name));
        };
        match self.platform.read(&handle) {
            Some(info) => Ok(Some((handle, info))),
            None => {
                log::info!("uia: the run's own element in {} is gone; nothing sent", app.name);
                self.forget_own(app);
                Err(what.gone(&app.name))
            }
        }
    }

    /// Decision L36: a menu command that is neither an editing command nor
    /// app-wide acts on the app's main window, or on what is selected in it
    /// (Send, Close, Move to Trash). In Ghost mode it runs only when that
    /// window holds the run's own element or is a window the run opened
    /// itself. Returns the window's title for the question; otherwise the
    /// refusal, in every permission mode.
    fn own_window(&self, app: &AppRef, path: &[String]) -> Result<String, UiaError> {
        let shown = path.join(" > ");
        let refuse = |title: &str| {
            log::info!("uia: ghost mode refused a menu command in {}: its main window is not the run's own", app.name);
            let named = if title.trim().is_empty() { String::new() } else { format!(" (\"{}\")", truncate(title, 80)) };
            UiaError::NoTarget(
                format!(
                    "Flow chose nothing from the menu in {}: {shown} acts on the window in front there{named}, and this run did not open that window or type into it. In Ghost mode such a command runs only in a window of the run's own. Press the window's own button by its id instead, or use Watch mode for this step.",
                    app.name
                ),
                format!("Chose nothing from the menu in {}: the window in front there is not one Flow opened or typed into.", app.name),
            )
        };
        let Some((front, window)) = self.platform.front_window(app) else { return Err(refuse("")) };
        let opened = self.opened_by_run(app, &front);
        let holds_own = self.own(app).and_then(|own| self.platform.window_of(&own)).is_some_and(|w| self.platform.same(&w, &front));
        if opened || holds_own { Ok(window.title) } else { Err(refuse(&window.title)) }
    }

    /// Ghost mode's refusal of a menu command that brings something forward
    /// (`menu_comes_forward`), in every permission mode.
    fn comes_forward(app: &AppRef, path: &[String]) -> UiaError {
        let shown = path.join(" > ");
        log::info!("uia: ghost mode refused a menu command in {}: it would bring a window or a panel forward", app.name);
        UiaError::NoTarget(
            format!(
                "Flow chose nothing from the menu in {}: {shown} opens a window or a panel that comes forward and takes the keyboard. In Ghost mode nothing comes forward. Use Watch mode for this step.",
                app.name
            ),
            format!("Chose nothing from the menu in {}: {shown} would bring a window or a panel forward.", app.name),
        )
    }

    /// After a command that opens a window (File > New Window): a window
    /// that was not in the app's window list before the command (`before`)
    /// and is in it after is the run's own. A window that was already open is
    /// never claimed, also when it is in front now: the person may have
    /// clicked it in that moment. When the list could not be read before the
    /// command, nothing is claimed.
    fn claim_opened(&self, app: &AppRef, before: Option<&[P::Handle]>) {
        let Some(before) = before else { return };
        let started = Instant::now();
        loop {
            let new: Vec<P::Handle> = self.platform.windows(app).unwrap_or_default().into_iter().filter(|w| !before.iter().any(|b| self.platform.same(b, w))).collect();
            if !new.is_empty() {
                let run = run().key;
                let mut opened = lock(&self.opened);
                opened.retain(|w| w.at.elapsed() < OWN_FOR);
                opened.extend(new.into_iter().map(|handle| Own { run: run.clone(), pid: app.pid, handle, at: Instant::now() }));
                return;
            }
            if started.elapsed() >= NEW_WINDOW {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Ghost mode: runs `send` with the app's keyboard focus on the run's own
    /// element. In the app the user is using it waits for them first, and
    /// gives the caret back after. When the element will not take the focus,
    /// nothing is sent, it is forgotten, and this one step fails.
    fn with_own_focus<T>(&self, app: &AppRef, own: &(P::Handle, Info), what: Directed, stopped: &dyn Fn() -> bool, send: impl FnOnce(&GhostWatch) -> Result<T, UiaError>) -> Result<T, UiaError> {
        let (handle, info) = own;
        // The run's own field may hold text Flow did not write by now (the
        // person wrote in it since): only with their Allow (L37).
        let would = if what == Directed::Menu { Would::Edit } else { Would::Keys };
        self.person_first(app, handle, info, would)?;
        let watcher = self.ghost_gate(app, stopped)?;
        // Read again after the wait: the person had the app meanwhile and may have written in this field.
        self.person_first(app, handle, info, would)?;
        self.ghost_same_window(app, handle)?;
        if stopped() {
            return Err(UiaError::Stopped);
        }
        // Where the user's caret is, to give it back (only in the app they are in).
        let users = if self.platform.is_front(app) { self.platform.focused(app).filter(|h| !self.is_on(h, handle, info)) } else { None };
        self.take_own_focus(app, handle, info, what)?;
        let sent = send(&watcher);
        // What the field says after the run's keys or command is the run's doing.
        self.wrote_there(app, handle);
        if let Some(users) = users {
            self.give_focus_back(app, handle, info, &users);
        }
        sent
    }

    /// Ghost mode never brings a window forward: in the app the user is in,
    /// Flow only touches its front window (focusing another window could raise it).
    fn ghost_same_window(&self, app: &AppRef, handle: &P::Handle) -> Result<(), UiaError> {
        if self.mode() != Mode::Ghost || !self.platform.is_front(app) {
            return Ok(());
        }
        let (Some(window), Some((front, _))) = (self.platform.window_of(handle), self.platform.front_window(app)) else { return Ok(()) };
        if self.platform.same(&window, &front) {
            Ok(())
        } else {
            Err(UiaError::NotPossible(format!("That field is in a {} window you are not looking at. In Ghost mode Flow does not bring a window forward; use Watch mode for this step.", app.name)))
        }
    }

    /// FlowShip has Accessibility, so it can read and act.
    pub fn platform_trusted(&self) -> bool {
        self.platform.trusted()
    }

    /// Shows, for a moment, which client is reading the screen (no cursor).
    pub fn reading(&self, client: Option<&str>, label: &str) {
        self.show(label, None, None, CursorAction::Think, ActionKind::Read, client, 0, LINGER);
    }

    /// Shows a message from a client beside Flow's ring, long enough to read.
    pub fn caption(&self, client: Option<&str>, text: &str) {
        let words = text.split_whitespace().count() as u64;
        self.show(&truncate(text, 200), None, None, CursorAction::Think, ActionKind::Think, client, 0, Duration::from_millis((2_500 + words * 350).min(12_000)));
    }

    fn ready(&self) -> Result<(), UiaError> {
        // An app holds this Mac in a controlled session: Flow reads nothing and acts nowhere.
        if let Some(line) = crate::restricted::refusal() {
            return Err(UiaError::Blocked(line));
        }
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
            self.saw_in_reading(app_ref.pid, &node.handle, &node.info);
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
            self.saw_in_reading(app_ref.pid, &node.handle, &node.info);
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

    /// The element is an item of a sidebar: within five levels up (button, cell, row) sits a list
    /// that `is_sidebar`. Only the nearest list counts, so a pane's own list is never a sidebar.
    pub fn sidebar_item(&self, handle: &P::Handle) -> bool {
        let mut current = self.platform.parent(handle);
        for _ in 0..5 {
            let Some(up) = current else { return false };
            if let Some(info) = self.platform.read(&up)
                && matches!(info.role.as_str(), "AXOutline" | "AXList" | "AXTable")
            {
                return is_sidebar(&info);
            }
            current = self.platform.parent(&up);
        }
        false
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
            in_sidebar: self.sidebar_item(handle),
            ..UiTarget::default()
        };
        Ok(match act {
            Act::Press { element, action } => {
                let (handle, info, app) = self.resolve(element)?;
                if !password_like(&info) && (action == "focus" || (matches!(action.as_str(), "press" | "") && takes_text(&info))) {
                    // A Focus step: Ghost mode's refusals come here, before anyone is asked.
                    self.ghost_text_field(&info, &app)?;
                    return Ok(UiTarget {
                        action: if action == "press" { String::new() } else { action.clone() },
                        person: self.persons_field(&app, &handle, &info, Would::Focus),
                        ..from(&handle, &info, &app)
                    });
                }
                let person = if takes_text(&info) && matches!(action.as_str(), "confirm" | "cancel") { self.persons_field(&app, &handle, &info, Would::Keys) } else { None };
                // Selecting or opening a row is judged as pressing it.
                let judged = if matches!(action.as_str(), "press" | "select" | "open") { String::new() } else { action.clone() };
                UiTarget { action: judged, person, ..from(&handle, &info, &app) }
            }
            Act::SetValue { element, value } => {
                let (handle, info, app) = self.resolve(element)?;
                // Choosing in a dropdown replaces no one's words: what it shows is the option chosen before.
                let dropdown = dropdown_kind(&info, self.platform.in_web(&handle)).is_some();
                let person = if password_like(&info) || dropdown { None } else { self.persons_field(&app, &handle, &info, Would::Replace) };
                UiTarget { text: value.clone(), person, ..from(&handle, &info, &app) }
            }
            Act::Focus { element } => {
                let (handle, info, app) = self.resolve(element)?;
                let mut person = None;
                if !password_like(&info) {
                    self.ghost_text_field(&info, &app)?;
                    person = self.persons_field(&app, &handle, &info, Would::Focus);
                }
                UiTarget { person, ..from(&handle, &info, &app) }
            }
            Act::Scroll { element: Some(element), .. } => {
                let (handle, info, app) = self.resolve(element)?;
                from(&handle, &info, &app)
            }
            Act::Type { text, element } => {
                let (handle, info, app) = match element {
                    Some(id) => {
                        let (handle, info, app) = self.resolve(id)?;
                        if !password_like(&info) {
                            self.ghost_text_field(&info, &app)?;
                        }
                        (handle, info, app)
                    }
                    // Ghost mode: the text would go to the run's own element, so
                    // that is what is judged; with none it is refused here,
                    // before anyone is asked.
                    None if self.mode() == Mode::Ghost => {
                        let app = self.platform.front_app()?;
                        let (handle, info) = self.own_target(&app, Directed::Text)?.ok_or_else(|| Directed::Text.no_own(&app.name))?;
                        (handle, info, app)
                    }
                    None => self.focused_target(None)?,
                };
                let person = if password_like(&info) { None } else { self.persons_field(&app, &handle, &info, Would::Type) };
                UiTarget { text: text.clone(), person, ..from(&handle, &info, &app) }
            }
            Act::Key { keys, app, .. } => {
                let app_ref = self.app(app.as_deref())?;
                // Ghost mode: the keys would go to the run's own element (see `Act::Type`).
                let own = self.own_target(&app_ref, Directed::Keys)?;
                let person = own.as_ref().and_then(|(handle, info)| self.persons_field(&app_ref, handle, info, Would::Keys));
                let goes_to = match own {
                    Some(own) => Some(own),
                    None => self.platform.focused(&app_ref).and_then(|h| self.platform.read(&h).map(|i| (h, i))),
                };
                let mut target = match goes_to {
                    Some((handle, info)) => from(&handle, &info, &app_ref),
                    None => UiTarget { kind, app: app_ref.name.clone(), bundle_id: app_ref.bundle_id.clone(), secure: self.platform.secure_input(), ..UiTarget::default() },
                };
                target.keys = keys.clone();
                target.person = person;
                target
            }
            Act::Menu { path, app } => {
                let app_ref = self.app(app.as_deref())?;
                // Ghost mode's refusals come here, before anyone is asked: an
                // editing command needs the run's own element (L25, L30), and a
                // command that acts on a window needs a window of the run's own
                // (L36). The question then names that window.
                let mut window = String::new();
                let mut person = None;
                if self.mode() == Mode::Ghost {
                    if menu_comes_forward(path) {
                        return Err(Self::comes_forward(&app_ref, path));
                    }
                    if menu_edits(path, "") || self.platform.menu_item(&app_ref, path).ok().and_then(|(item, _)| self.platform.menu_shortcut(&item)).is_some_and(|keys| menu_edits(path, &keys)) {
                        if let Some((handle, info)) = self.own_target(&app_ref, Directed::Menu)? {
                            person = self.persons_field(&app_ref, &handle, &info, Would::Edit);
                        }
                    } else if !menu_app_wide(&app_ref.name, path) {
                        window = self.own_window(&app_ref, path)?;
                    }
                }
                let (title, parents) = path.split_last().ok_or_else(|| UiaError::NotFound("The menu path is empty.".into()))?;
                UiTarget {
                    kind,
                    role: "AXMenuItem".into(),
                    label: title.clone(),
                    context: parents.join(" > "),
                    app: app_ref.name.clone(),
                    bundle_id: app_ref.bundle_id.clone(),
                    window,
                    person,
                    ..UiTarget::default()
                }
            }
            Act::Scroll { element: None, .. } => {
                if self.mode() == Mode::Ghost {
                    return Err(UiaError::NotFound(SCROLL_UNNAMED.into()));
                }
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
        (self.hooks.visual)(&AgentVisual::off(self.mode()));
        (self.hooks.escape)(false);
    }

    /// Shows Flow's cursor at `at` for a moment, labeled for the client. In
    /// Ghost mode it shows only where the target app can be seen.
    #[allow(clippy::too_many_arguments)]
    fn show(&self, label: &str, at: Option<(f64, f64)>, target: Option<Frame>, action: CursorAction, kind: ActionKind, client: Option<&str>, pid: i32, linger: Duration) {
        self.show_moving(label, at, target, action, kind, client, pid, linger, None);
    }

    /// `show`, with the plan of a real pointer move the sprite follows in lockstep.
    /// `kind` says which action it is, for its own animation on the overlay.
    #[allow(clippy::too_many_arguments)]
    fn show_moving(
        &self,
        label: &str,
        at: Option<(f64, f64)>,
        target: Option<Frame>,
        action: CursorAction,
        kind: ActionKind,
        client: Option<&str>,
        pid: i32,
        linger: Duration,
        glide: Option<crate::agent::Glide>,
    ) {
        let mode = self.mode();
        // An action by id moves Flow's cursor too: the next pointer move starts from there.
        if glide.is_none()
            && let Some(spot) = at
        {
            *lock(&self.sprite) = Some((flowship_core::motion::Move { from: spot, to: spot, ms: 0.0, v0: (0.0, 0.0) }, Instant::now()));
        }
        let visible = at.is_none_or(|(x, y)| mode == Mode::Watch || self.platform.visible_at(x, y, pid));
        let (app_name, app_id) = self.app_tag(pid);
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
            cursor: at.filter(|_| visible).map(|(x, y)| Cursor { x, y, action, kind: Some(kind), glide }),
            target: target.filter(|_| visible).map(|f| Rect { x: f[0], y: f[1], width: f[2], height: f[3] }),
            client: client.map(str::to_string),
            app: app_name.clone(),
            app_id: app_id.clone(),
        });
        // The hide follows the run's mode, not the setting at that moment.
        let (visual, escape, mode, visuals) = (self.hooks.visual.clone(), self.hooks.escape.clone(), self.mode(), self.visuals.clone());
        std::thread::spawn(move || {
            std::thread::sleep(linger);
            if visuals.load(Ordering::SeqCst) == generation {
                visual(&AgentVisual::off(mode));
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
            Err(e) => (Outcome::Failed, format!("Did not work: {}", e.logged())),
        };
        // Which mode the action ran in, so a report can be diagnosed.
        let mode = self.mode();
        log::info!("uia: {tool} in {} mode: {}", mode_word(mode), outcome_word(outcome));
        (self.hooks.log)(client, &tool, &format!("{description} ({} mode)", mode_name(mode)), outcome);
        result
    }

    fn act_inner(&self, act: &Act, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        let stop = self.stops.load(Ordering::SeqCst);
        // Esc and mcp stop (`stops`), and the run's own Stop (the indicator's, the Agent screen's).
        let ctx = run();
        let stopped = || self.stops.load(Ordering::SeqCst) != stop || ctx.stopped();
        if stopped() {
            return Err(UiaError::Stopped);
        }
        match act {
            Act::Press { element, action } => {
                let (handle, info, app) = self.resolve(element)?;
                refuse_secret(&info, "press")?;
                // The action "focus" is a Focus step. So is a plain press on a
                // field that takes text: a click there puts the caret in it. It
                // is never the field's AXConfirm, which is the Return key by
                // another name and would send what is in the field.
                if action == "focus" || (matches!(action.as_str(), "press" | "") && takes_text(&info)) {
                    return self.focus_step(&handle, &info, &app, permit, &stopped, client);
                }
                // Rows and cells of tables, outlines and sidebars select; they have no press. A plain
                // press on one selects it (never show_menu), and "open" opens it as a double click does.
                let plain = matches!(action.as_str(), "press" | "");
                if action == "select" || action == "open" || (plain && self.press_selects(&handle, &info)) {
                    permit.check()?;
                    return self.select_step(&handle, &info, &app, action == "open", &stopped, client);
                }
                // Something with no press of its own (a picture, a label, a custom control): a click
                // at its centre with Flow's own cursor, to that app only, as a person would click it.
                if plain && !has_press(&info) && info.frame.is_some() {
                    permit.check()?;
                    return self.click_centre(&info, &app, &stopped, client);
                }
                permit.check()?;
                let ax = self.press_action(&info, action)?;
                if !info.enabled {
                    return Err(UiaError::NotPossible(format!("{} is turned off right now.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)))));
                }
                if self.mode() == Mode::Ghost {
                    self.ghost_press(&handle, &info, &app, ax, &stopped)?;
                }
                self.bring_forward(&app);
                self.point_at(&info, &format!("Pressing {}", quoted(&label_of(&info), "control")), CursorAction::Click, ActionKind::Click, client, app.pid);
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
                if let Some(kind) = dropdown_kind(&info, self.platform.in_web(&handle)) {
                    permit.check()?;
                    return self.choose(&handle, &info, &app, kind, value, &stopped, client);
                }
                // Setting the value replaces what the field says: when it holds
                // text Flow did not write, only with the person's Allow (L37).
                self.person_first(&app, &handle, &info, Would::Replace)?;
                permit.check()?;
                let picks = info.role == "AXPopUpButton" && !info.value_settable;
                if info.focused || picks {
                    // The field the user may be typing in right now; and a pop-up
                    // opens its menu to pick, which takes the keyboard while it is open.
                    self.ghost_gate(&app, &stopped)?;
                    // Read again after the wait: what the field holds now.
                    self.person_first(&app, &handle, &info, Would::Replace)?;
                }
                self.ghost_same_window(&app, &handle)?;
                if !info.enabled {
                    return Err(UiaError::NotPossible("That control is turned off right now.".into()));
                }
                self.bring_forward(&app);
                self.point_at(&info, &format!("Setting {}", quoted(&label_of(&info), "value")), CursorAction::Click, ActionKind::Type, client, app.pid);
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                if picks {
                    self.platform.pick(&handle, value)?;
                } else if info.value_settable {
                    self.platform.set_value(&handle, &info, value)?;
                    if self.mode() == Mode::Ghost && takes_text(&info) {
                        self.writes(&app, &handle, value, true);
                        self.wrote_there(&app, &handle);
                    }
                } else {
                    return Err(UiaError::NotPossible(format!("{} does not take a value.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)))));
                }
                Ok(self.done(format!("Set the value of {} in {}.", quoted(&label_of(&info), &plain_role(&info.role, &info.subrole)), app.name), None))
            }
            Act::Focus { element } => {
                let (handle, info, app) = self.resolve(element)?;
                refuse_secret(&info, "focus")?;
                self.focus_step(&handle, &info, &app, permit, &stopped, client)
            }
            Act::Type { text, element } => {
                let ghost = self.mode() == Mode::Ghost;
                let (handle, info, app) = match element {
                    Some(id) => self.resolve(id)?,
                    // Ghost mode: text without an element goes to the run's own
                    // element in the front app, never to what has the focus there.
                    None if ghost => {
                        let app = self.platform.front_app()?;
                        let (handle, info) = self.own_target(&app, Directed::Text)?.ok_or_else(|| Directed::Text.no_own(&app.name))?;
                        (handle, info, app)
                    }
                    None => self.focused_target(None)?,
                };
                refuse_secret(&info, "type into")?;
                if self.platform.secure_input() {
                    return Err(UiaError::Refused("A password field has the keyboard right now, so Flow will not type.".into()));
                }
                if element.is_some() {
                    // Only a field that takes text may become the run's own.
                    self.ghost_text_field(&info, &app)?;
                }
                // A field that holds text Flow did not write: only with the person's Allow (L37).
                self.person_first(&app, &handle, &info, Would::Type)?;
                permit.check()?;
                // In the app the user is using, taking the caret waits for them.
                let watcher = self.ghost_gate(&app, &stopped)?;
                // Read again after the wait: what the field holds now.
                self.person_first(&app, &handle, &info, Would::Type)?;
                self.ghost_same_window(&app, &handle)?;
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                // Ghost mode in the user's front window: where their caret was, to give it back.
                let ghost_front = ghost && self.platform.is_front(&app);
                let users = if ghost_front { self.platform.focused(&app).filter(|h| !self.is_on(h, &handle, &info)) } else { None };
                // Watch mode brings the app forward first: on Windows a field can
                // take the focus only in the app in front (idea 9).
                self.bring_forward(&app);
                if ghost {
                    // The text goes out only once the focus is really on this
                    // element; a paste or a key would otherwise land in the field
                    // that kept the focus.
                    match element {
                        Some(_) => self.take_named_focus(&app, &handle, &info)?,
                        None => self.take_own_focus(&app, &handle, &info, Directed::Text)?,
                    }
                    // The run typed into it by naming it: it is the run's own in this app.
                    self.make_own(&app, &handle);
                    self.writes(&app, &handle, text, false);
                } else if element.is_some() {
                    self.platform.focus(&handle)?;
                }
                let typed = self.type_into(&handle, &info, &app, text, ghost_front, &watcher, &stopped, client);
                if ghost {
                    self.wrote_there(&app, &handle);
                }
                if let Some(users) = users {
                    self.give_focus_back(&app, &handle, &info, &users);
                }
                typed
            }
            Act::Key { keys, repeat, app } => {
                let chords = keys::parse_all(keys).map_err(UiaError::NotPossible)?;
                let app_ref = self.app(app.as_deref())?;
                // Ghost mode: the keys go to the run's own element in that app
                // and nowhere else. With none, nothing is pressed and nothing
                // waits: a wait is what once let a late Return send the user's draft.
                let own = self.own_target(&app_ref, Directed::Keys)?;
                let focused = match &own {
                    Some((_, info)) => Some(info.clone()),
                    None => self.platform.focused(&app_ref).and_then(|h| self.platform.read(&h)),
                };
                let into_secret = focused.as_ref().is_some_and(password_like) || self.platform.secure_input();
                if into_secret && chords.iter().any(|c| !c.moves_focus()) {
                    return Err(UiaError::Refused("A password field has the keyboard, so Flow will not press keys there.".into()));
                }
                permit.check()?;
                match &own {
                    Some(own) => self
                        .with_own_focus(&app_ref, own, Directed::Keys, &stopped, |watcher| self.press_keys(&app_ref, keys, &chords, *repeat, focused.as_ref(), Some(own), watcher, &stopped, client)),
                    None => {
                        let watcher = self.ghost_gate(&app_ref, &stopped)?;
                        self.press_keys(&app_ref, keys, &chords, *repeat, focused.as_ref(), None, &watcher, &stopped, client)
                    }
                }
            }
            Act::Menu { path, app } => {
                let app_ref = self.app(app.as_deref())?;
                let ghost = self.mode() == Mode::Ghost;
                if ghost && menu_comes_forward(path) {
                    return Err(Self::comes_forward(&app_ref, path));
                }
                // Ghost mode (decisions L25 and L30): a command that edits what
                // has the keyboard focus in its app (the Edit menu, Paste, Delete,
                // Select All) is chosen only with the focus on the run's own
                // element, like a key. It is told by its names first, so it is
                // refused before the menu bar is even read.
                let mut edits = ghost && menu_edits(path, "");
                let mut own = if edits { self.own_target(&app_ref, Directed::Menu)? } else { None };
                let (handle, info) = self.platform.menu_item(&app_ref, path)?;
                if ghost && !edits && menu_edits(path, &self.platform.menu_shortcut(&handle).unwrap_or_default()) {
                    // Told by the shortcut every app gives it, in any language.
                    edits = true;
                    own = self.own_target(&app_ref, Directed::Menu)?;
                }
                // Any other command that is not app-wide acts on the app's main
                // window (Send, Close, Move to Trash): only in a window of the
                // run's own, in every permission mode (decision L36).
                let app_wide = menu_app_wide(&app_ref.name, path);
                if ghost && !edits && !app_wide {
                    self.own_window(&app_ref, path)?;
                }
                permit.check()?;
                let shown = path.join(" > ");
                if !info.enabled {
                    return Err(UiaError::NotPossible(format!("{shown} is not available right now.")));
                }
                let choose = || {
                    self.bring_forward(&app_ref);
                    self.show(&format!("Choosing {shown}"), None, None, CursorAction::Click, ActionKind::Choose, client, app_ref.pid, LINGER);
                    if stopped() {
                        return Err(UiaError::Stopped);
                    }
                    self.platform.perform(&handle, "AXPress")?;
                    Ok(self.done(format!("Chose {shown} in {}.", app_ref.name), None))
                };
                match &own {
                    Some(own) => self.with_own_focus(&app_ref, own, Directed::Menu, &stopped, |_| choose()),
                    // An app-wide command, and a command in a window of the run's
                    // own, run by their name, by a message to the menu item: no
                    // focus is asked for and nothing comes forward. In the app the
                    // user is using they wait for them, like taking the keyboard.
                    None if ghost && !edits => {
                        self.ghost_gate(&app_ref, &stopped)?;
                        if !app_wide {
                            // Read again after the wait, right before the command is chosen: the person
                            // had the app meanwhile and may have brought their own window to its front.
                            self.own_window(&app_ref, path)?;
                        }
                        let opens = app_wide && menu_opens_window(path);
                        let before = if opens { self.platform.windows(&app_ref) } else { None };
                        let chosen = choose()?;
                        if opens {
                            // A window that was not there before the command is the run's own.
                            self.claim_opened(&app_ref, before.as_deref());
                        }
                        Ok(chosen)
                    }
                    None => choose(),
                }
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
                        // Ghost mode never acts on what is in front: that is the
                        // window the user is reading.
                        if self.mode() == Mode::Ghost {
                            return Err(UiaError::NotFound(SCROLL_UNNAMED.into()));
                        }
                        let app = self.platform.front_app()?;
                        let (window, win) = self.platform.front_window(&app).ok_or_else(|| UiaError::NotFound(format!("{} has no open window.", app.name)))?;
                        let area = self
                            .platform
                            .walk(&window, WALK_NODES)
                            .into_iter()
                            .filter(|n| n.info.role == "AXScrollArea")
                            .filter_map(|n| n.info.frame)
                            .max_by(|a, b| (a[2] * a[3]).total_cmp(&(b[2] * b[3])));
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
                self.show(&format!("Scrolling {label}"), Some(at), Some(frame), CursorAction::Point, ActionKind::of_scroll(dx, dy), client, app.pid, LINGER);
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

    /// Chooses the option `want` in a dropdown, in one step: Flow opens it,
    /// finds the option by its words, picks it, and checks that it took.
    /// - An app's pop-up or menu button: its menu opens inside it, and the item is pressed.
    /// - A web `<select>`: it takes the keyboard focus and the option's words are
    ///   typed to it (type-ahead), because pressing it opens a menu the browser
    ///   draws itself, which Accessibility cannot reach and which holds the browser.
    /// - A web page's own dropdown: pressed to open, then its option is pressed;
    ///   a combo box that filters as you type gets the words when nothing shows.
    ///
    /// Opening a menu or typing to it takes the keyboard in that app, so in
    /// Ghost mode it waits for the user like typing does (`ghost_gate`).
    #[allow(clippy::too_many_arguments)]
    fn choose(&self, handle: &P::Handle, info: &Info, app: &AppRef, kind: Dropdown, want: &str, stopped: &dyn Fn() -> bool, client: Option<&str>) -> Result<Acted, UiaError> {
        let what = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
        if want.trim().is_empty() {
            return Err(UiaError::NotPossible(format!("Name the option to choose in {what}.")));
        }
        if !info.enabled {
            return Err(UiaError::NotPossible(format!("{what} is turned off right now.")));
        }
        self.ghost_gate(app, stopped)?;
        self.ghost_same_window(app, handle)?;
        self.bring_forward(app);
        self.point_at(info, &format!("Choosing \"{}\" in {what}", truncate(want, 60)), CursorAction::Click, ActionKind::Choose, client, app.pid);
        if stopped() {
            return Err(UiaError::Stopped);
        }
        let shows = |h: &P::Handle| self.platform.read(h).map(|i| i.value.clone().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| label_of(&i))).unwrap_or_default();
        match kind {
            Dropdown::Native => {
                self.platform.pick(handle, want)?;
                // A pop-up shows the item chosen; a menu button runs it and shows nothing new.
                let now = self.platform.read(handle).and_then(|i| i.value).filter(|v| !v.trim().is_empty());
                let tail = now.map(|now| format!(" It now shows \"{}\".", truncate(&now, 120))).unwrap_or_default();
                Ok(self.done(format!("Chose \"{}\" in {what} in {}.{tail}", truncate(want, 120), app.name), None))
            }
            Dropdown::WebSelect => {
                // Some browsers list a select's options inside it: press the one named.
                let listed: Vec<(P::Handle, String)> = self
                    .platform
                    .walk(handle, 600)
                    .into_iter()
                    .filter(|n| n.info.role == "AXMenuItem" && n.info.actions.iter().any(|a| a == "AXPress"))
                    .map(|n| {
                        let words = if n.info.title.trim().is_empty() { n.info.value.clone().unwrap_or_default() } else { n.info.title.clone() };
                        (n.handle, words)
                    })
                    .collect();
                let names: Vec<&str> = listed.iter().map(|(_, w)| w.as_str()).collect();
                if let Some(i) = typing::pick_option(&names, want) {
                    self.platform.perform(&listed[i].0, "AXPress")?;
                } else if !listed.is_empty() {
                    return Err(UiaError::NotFound(format!("{what} has no option \"{want}\". Its options include: {}.", typing::some_options(&names, 20))));
                } else {
                    self.platform.focus(handle)?;
                    std::thread::sleep(Duration::from_millis(80));
                    self.platform.type_keys(app.pid, want.trim(), stopped)?;
                }
                // The page reacts as it does to a person's choice; read what it shows now.
                let mut now = shows(handle);
                for _ in 0..8 {
                    if typing::pick_option(&[now.as_str()], want).is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                    now = shows(handle);
                }
                if typing::pick_option(&[now.as_str()], want).is_none() {
                    return Err(UiaError::NotFound(format!(
                        "Flow typed \"{}\" to {what} in {} to choose it, but it shows \"{}\". The option may be worded differently: read the screen, or click the pop-up to see its options.",
                        truncate(want, 120),
                        app.name,
                        truncate(&now, 120)
                    )));
                }
                Ok(self.done(format!("Chose \"{}\" in {what} in {}.", truncate(&now, 120), app.name), None))
            }
            Dropdown::WebCustom => {
                let window = self.platform.window_of(handle).ok_or_else(|| UiaError::NotFound(format!("Flow could not find the window of {what}.")))?;
                let options_now = || -> Seen<P::Handle> {
                    let nodes = self.platform.walk(&window, WALK_NODES);
                    let skip = nodes.iter().position(|n| self.platform.same(&n.handle, handle));
                    let flat: Vec<(usize, &Info)> = nodes.iter().map(|n| (n.depth, &n.info)).collect();
                    option_candidates(&flat, skip).into_iter().map(|(i, words, listed)| (nodes[i].handle.clone(), words, listed)).collect()
                };
                let before: Vec<u64> = options_now().iter().map(|(h, _, _)| self.platform.hash(h)).collect();
                // The option among those a list holds, else among those that came with opening it.
                let find = |seen: &[(P::Handle, String, bool)]| -> Picked<P::Handle> {
                    let listed: Vec<&(P::Handle, String, bool)> = seen.iter().filter(|o| o.2).collect();
                    let names: Vec<&str> = listed.iter().map(|o| o.1.as_str()).collect();
                    if let Some(i) = typing::pick_option(&names, want) {
                        return Some((listed[i].0.clone(), listed[i].1.clone()));
                    }
                    let fresh: Vec<&(P::Handle, String, bool)> = seen.iter().filter(|o| !before.contains(&self.platform.hash(&o.0))).collect();
                    let names: Vec<&str> = fresh.iter().map(|o| o.1.as_str()).collect();
                    typing::pick_option(&names, want).map(|i| (fresh[i].0.clone(), fresh[i].1.clone()))
                };
                let wait_for = |rounds: usize| -> (Picked<P::Handle>, Seen<P::Handle>) {
                    let mut seen = Vec::new();
                    for _ in 0..rounds {
                        if stopped() {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(120));
                        seen = options_now();
                        if let Some(found) = find(&seen) {
                            return (Some(found), seen);
                        }
                    }
                    (None, seen)
                };
                let opener = ["AXPress", "AXShowMenu"].into_iter().find(|a| info.actions.iter().any(|x| x == a));
                if let Some(opener) = opener {
                    self.platform.perform(handle, opener)?;
                }
                let (mut found, mut seen) = wait_for(12);
                if found.is_none() && takes_text(info) && !stopped() {
                    // A combo box that filters its list as you type.
                    self.platform.focus(handle)?;
                    std::thread::sleep(Duration::from_millis(60));
                    self.platform.type_keys(app.pid, want.trim(), stopped)?;
                    (found, seen) = wait_for(10);
                }
                if stopped() {
                    return Err(UiaError::Stopped);
                }
                let Some((option, words)) = found else {
                    let shown: Vec<&str> = seen.iter().filter(|o| o.2 || !before.contains(&self.platform.hash(&o.0))).map(|o| o.1.as_str()).collect();
                    let said = if shown.is_empty() {
                        format!("Flow opened {what} in {}, but no option named \"{want}\" showed up. Read the screen to see what it shows now.", app.name)
                    } else {
                        format!("{what} in {} shows no option \"{want}\". It shows: {}.", app.name, typing::some_options(&shown, 20))
                    };
                    return Err(UiaError::NotFound(said));
                };
                let press = self.platform.read(&option).and_then(|o| ["AXPress", "AXPick"].into_iter().find(|a| o.actions.iter().any(|x| x == a)));
                self.platform.perform(&option, press.unwrap_or("AXPress"))?;
                std::thread::sleep(Duration::from_millis(200));
                let now = shows(handle);
                let tail = if now.is_empty() { String::new() } else { format!(" It now shows \"{}\".", truncate(&now, 120)) };
                Ok(self.done(format!("Chose \"{}\" in {what} in {}.{tail}", truncate(&words, 120), app.name), None))
            }
        }
    }

    /// A Focus step: moves the keyboard focus to the element and, in Ghost
    /// mode, makes it the run's own in its app (decision L25). In the app the
    /// user is using, taking the caret waits for them.
    fn focus_step(&self, handle: &P::Handle, info: &Info, app: &AppRef, permit: &Permit, stopped: &dyn Fn() -> bool, client: Option<&str>) -> Result<Acted, UiaError> {
        // Only a field that takes text may become the run's own; one that holds
        // text Flow did not write, only with the person's Allow (L37).
        self.ghost_text_field(info, app)?;
        self.person_first(app, handle, info, Would::Focus)?;
        permit.check()?;
        // Moving the keyboard focus in the app the user is typing in would take their caret.
        self.ghost_gate(app, stopped)?;
        // Read again after the wait: what the field holds now.
        self.person_first(app, handle, info, Would::Focus)?;
        self.ghost_same_window(app, handle)?;
        self.bring_forward(app);
        self.point_at(info, &format!("Focusing {}", quoted(&label_of(info), "control")), CursorAction::Click, ActionKind::Click, client, app.pid);
        if stopped() {
            return Err(UiaError::Stopped);
        }
        if self.mode() == Mode::Ghost {
            // Only an element that really took the focus becomes the run's own.
            self.take_named_focus(app, handle, info)?;
            self.make_own(app, handle);
        } else {
            self.platform.focus(handle)?;
        }
        Ok(self.done(format!("Focused {} in {}.", quoted(&label_of(info), &plain_role(&info.role, &info.subrole)), app.name), None))
    }

    /// Ghost mode's rules for a press (decision L25). A press goes to the
    /// element it names by an accessibility message and carries no keys.
    /// Three kinds are more than that:
    /// - raise would bring a window forward: never in Ghost mode;
    /// - confirm and cancel on a field that takes text are the Return and Esc
    ///   keys by another name: only into the run's own element;
    /// - a press that opens a menu takes the keyboard while the menu is open:
    ///   in the app the user is using it waits for them, like a Focus step.
    fn ghost_press(&self, handle: &P::Handle, info: &Info, app: &AppRef, ax: &str, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        if ax == "AXRaise" {
            return Err(UiaError::NotPossible(GHOST_NO_RAISE.into()));
        }
        let field = takes_text(info);
        if field && matches!(ax, "AXConfirm" | "AXCancel") && !self.own(app).is_some_and(|own| self.platform.same(&own, handle)) {
            let what = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
            let did = if ax == "AXConfirm" { "confirm" } else { "cancel" };
            return Err(UiaError::NoTarget(
                format!(
                    "Flow did not {did} {what} in {}: that sends the Return or Esc key into the field, and in Ghost mode keys go only into a field this run focused or typed into by its id. Focus it first (press it by its id with the action \"focus\"), or use Watch mode for this step.",
                    app.name
                ),
                format!("Did not {did} {what} in {}: Flow has not chosen that field.", app.name),
            ));
        }
        if field && matches!(ax, "AXConfirm" | "AXCancel") {
            // The run's own field, and Return or Esc into it: not when it holds text Flow did not write (L37).
            self.person_first(app, handle, info, Would::Keys)?;
        }
        if field || ax == "AXShowMenu" || matches!(info.role.as_str(), "AXPopUpButton" | "AXMenuButton") {
            self.ghost_gate(app, stopped)?;
            if field && matches!(ax, "AXConfirm" | "AXCancel") {
                // Read again after the wait: what the field holds now.
                self.person_first(app, handle, info, Would::Keys)?;
            }
            self.ghost_same_window(app, handle)?;
        }
        Ok(())
    }

    /// A plain press on this element selects: a row, a cell or an outline item, or a label or
    /// picture inside a row, when it has no press of its own.
    fn press_selects(&self, handle: &P::Handle, info: &Info) -> bool {
        if has_press(info) {
            return false;
        }
        row_like(info) || (matches!(info.role.as_str(), "AXStaticText" | "AXImage" | "AXGroup" | "AXTextField") && !info.value_settable && self.row_of(handle, info).is_some())
    }

    /// The row an element is in: itself, or the first row above it (a cell, or the text in a cell).
    fn row_of(&self, handle: &P::Handle, info: &Info) -> Option<(P::Handle, Info)> {
        if is_row(info) {
            return Some((handle.clone(), info.clone()));
        }
        let mut current = handle.clone();
        for _ in 0..4 {
            current = self.platform.parent(&current)?;
            let up = self.platform.read(&current)?;
            if is_row(&up) {
                return Some((current, up));
            }
            if matches!(up.role.as_str(), "AXTable" | "AXOutline" | "AXList" | "AXWindow" | "AXScrollArea") {
                return None;
            }
        }
        None
    }

    /// Selects a row (or the row a cell or its text is in), and opens it when `open`: the row's
    /// selected state, else its table's selected rows, else a click at its centre with Flow's own
    /// cursor (to that app only); opening is AXOpen, else a double click there. Checks that it took.
    fn select_step(&self, handle: &P::Handle, info: &Info, app: &AppRef, open: bool, stopped: &dyn Fn() -> bool, client: Option<&str>) -> Result<Acted, UiaError> {
        let what = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
        if !info.enabled {
            return Err(UiaError::NotPossible(format!("{what} is turned off right now.")));
        }
        let (row, row_info) = self.row_of(handle, info).unwrap_or_else(|| (handle.clone(), info.clone()));
        if self.mode() == Mode::Ghost {
            // Selecting changes what the window shows: like a pop-up, it waits while the user works there.
            self.ghost_gate(app, stopped)?;
            self.ghost_same_window(app, handle)?;
        }
        self.bring_forward(app);
        let shown = if row_info.frame.is_some() { &row_info } else { info };
        self.point_at(shown, &format!("{} {what}", if open { "Opening" } else { "Selecting" }), CursorAction::Click, if open { ActionKind::DoubleClick } else { ActionKind::Click }, client, app.pid);
        if stopped() {
            return Err(UiaError::Stopped);
        }
        let at = row_info.frame.or(info.frame).map(center);
        let mut clicked = false;
        if !row_info.selected {
            let took = self.platform.select(&row).is_ok() && self.platform.read(&row).is_some_and(|i| i.selected);
            if !took {
                let at = at.ok_or_else(|| UiaError::NotPossible(format!("Flow could not select {what}, and it has no place on screen to click.")))?;
                self.click_events(at, 1, app.pid, stopped)?;
                clicked = true;
            }
        }
        if open {
            let has = |i: &Info| i.actions.iter().any(|a| a == "AXOpen");
            if has(info) {
                self.platform.perform(handle, "AXOpen")?;
            } else if has(&row_info) {
                self.platform.perform(&row, "AXOpen")?;
            } else {
                let at = at.ok_or_else(|| UiaError::NotPossible(format!("Flow could not open {what}: it has no place on screen to double-click.")))?;
                self.click_events(at, 2, app.pid, stopped)?;
            }
            return Ok(self.done(format!("Opened {what} in {}.", app.name), None));
        }
        let message = match self.platform.read(&row).map(|i| i.selected) {
            Some(true) if row_info.selected => format!("{what} was already selected in {}.", app.name),
            Some(true) => format!("Selected {what} in {}.", app.name),
            Some(false) => format!("Clicked {what} in {}, but it does not show as selected; read the screen to see what it shows.", app.name),
            None => format!("Clicked {what} in {}.", app.name),
        };
        Ok(self.done(message, clicked.then_some("pointer")))
    }

    /// A click at an element's centre with Flow's own cursor, for what has no press of its own.
    fn click_centre(&self, info: &Info, app: &AppRef, stopped: &dyn Fn() -> bool, client: Option<&str>) -> Result<Acted, UiaError> {
        let what = quoted(&label_of(info), &plain_role(&info.role, &info.subrole));
        if !info.enabled {
            return Err(UiaError::NotPossible(format!("{what} is turned off right now.")));
        }
        let at = info.frame.map(center).ok_or_else(|| UiaError::NotPossible(format!("{what} has no place on screen to click.")))?;
        if self.mode() == Mode::Ghost {
            self.ghost_gate(app, stopped)?;
        }
        self.bring_forward(app);
        self.point_at(info, &format!("Clicking {what}"), CursorAction::Click, ActionKind::Click, client, app.pid);
        if stopped() {
            return Err(UiaError::Stopped);
        }
        self.click_events(at, 1, app.pid, stopped)?;
        Ok(self.done(format!("Clicked {what} in {}.", app.name), Some("pointer")))
    }

    /// Posts a click (`count` 2 for a double click) at `at` to app `pid` only: Flow's own events.
    fn click_events(&self, at: (f64, f64), count: u8, pid: i32, stopped: &dyn Fn() -> bool) -> Result<(), UiaError> {
        for event in pointer::events(&pointer::PointerAct::Click { at, button: pointer::Button::Left, count }) {
            if stopped() {
                return Err(UiaError::Stopped);
            }
            self.platform.pointer(&event, Some(pid))?;
            std::thread::sleep(event.pause_after());
        }
        Ok(())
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
        if self.mode() == Mode::Watch && !self.platform.is_front(app) {
            self.platform.activate(app);
        }
    }

    fn point_at(&self, info: &Info, label: &str, action: CursorAction, kind: ActionKind, client: Option<&str>, pid: i32) {
        self.show(label, info.frame.map(center), info.frame, action, kind, client, pid, LINGER);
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
        let (app_name, app_id) = self.app_tag(pid);
        let spot_visible = mode_pid == -1 || self.mode() == Mode::Watch || self.platform.visible_at(spot.0, spot.1, pid);
        let generation = self.visuals.fetch_add(1, Ordering::SeqCst) + 1;
        (self.hooks.escape)(true);
        (self.hooks.visual)(&AgentVisual {
            active: true,
            mode: self.mode(),
            label: Some(match client {
                Some(c) => format!("{c} is using Flow: {label}"),
                None => label.clone(),
            }),
            cursor: spot_visible.then_some(Cursor { x: spot.0, y: spot.1, action: CursorAction::Point, kind: Some(ActionKind::Hover), glide: None }),
            target: frame.filter(|_| spot_visible).map(|f| Rect { x: f[0], y: f[1], width: f[2], height: f[3] }),
            client: client.map(str::to_string),
            app: app_name.clone(),
            app_id: app_id.clone(),
        });
        // The hide follows the run's mode, not the setting at that moment.
        let (visual, escape, mode, visuals) = (self.hooks.visual.clone(), self.hooks.escape.clone(), self.mode(), self.visuals.clone());
        std::thread::spawn(move || {
            std::thread::sleep(linger);
            if visuals.load(Ordering::SeqCst) == generation {
                visual(&AgentVisual::off(mode));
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
    /// An element's current role, value and frame by id (set_slider reads the value it reached).
    pub fn element_info(&self, id: &str) -> Result<Info, UiaError> {
        self.ready()?;
        Ok(self.resolve(id)?.1)
    }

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
    /// Where each element with an id is, in screen points (for the compact state's places).
    pub places: std::collections::HashMap<String, Frame>,
    /// How much of the window the accessibility tree describes (whether a picture adds something).
    pub coverage: perceive::Coverage,
}

impl Sight {
    /// The header line: which app and window, and whether it still loads.
    fn header(&self) -> String {
        let mut out = match &self.window {
            Some(w) if !w.title.is_empty() => format!("{} window \"{}\"", self.app.name, w.title),
            Some(_) => format!("{} window", self.app.name),
            None => format!("{} has no open window.", self.app.name),
        };
        if self.busy {
            out.push_str(" (still loading)");
        }
        out
    }

    /// The compact screen state for a model (`perceive`): short roles, places in the window
    /// picture, and at most `budget_tokens` (estimated) of text, filled by priority.
    pub fn render_compact(&self, budget_tokens: usize) -> String {
        let state = perceive::State {
            header: self.header(),
            lines: &self.lines,
            places: &self.places,
            window: self.window.as_ref().map(|w| w.frame),
            focused: self.focused.as_deref(),
            // Places only where a picture goes along: the text alone leaves the model blind there.
            with_places: self.coverage.poor(),
        };
        let mut out = perceive::render(&state, budget_tokens * 4);
        if let Some(note) = &self.note {
            out.push('\n');
            out.push_str(note);
        }
        out
    }

    /// The window picture's view (the coordinates of the pointer tools), when there is a window.
    pub fn view(&self) -> Option<perceive::View> {
        self.window.as_ref().map(|w| perceive::View::of_window(w.frame, perceive::LONG_EDGE))
    }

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
            return Ok(Sight { app: app_ref, window: None, lines: Vec::new(), note: None, busy: false, focused: None, places: Default::default(), coverage: Default::default() });
        };
        let nodes = self.platform.walk(&root, WALK_NODES);
        let mut registry = lock(&self.registry);
        registry.enter(Scope { pid: app_ref.pid, window: root, front: app.is_none() }, |a, b| self.platform.same(a, b));
        let mut seen = Vec::with_capacity(nodes.len());
        let mut focused = None;
        let mut busy = false;
        let mut places = std::collections::HashMap::new();
        for node in nodes {
            busy |= node.info.role == "AXWebArea" && node.info.busy;
            let id = if sight::wants_id(&node.info) {
                let hash = self.platform.hash(&node.handle);
                self.saw_in_reading(app_ref.pid, &node.handle, &node.info);
                registry.add(node.handle, node.info.clone(), hash, |a, b| self.platform.same(a, b))
            } else {
                None
            };
            if node.info.focused && id.is_some() {
                focused = id.clone();
            }
            if let (Some(id), Some(frame)) = (&id, node.info.frame) {
                places.insert(id.clone(), frame);
            }
            seen.push(sight::SightNode { id, info: node.info, depth: node.depth });
        }
        drop(registry);
        let coverage = perceive::coverage(&seen, Some(window.frame));
        let (lines, note) = sight::read(&seen, Some(window.frame), options);
        Ok(Sight { app: app_ref, window: Some(window), lines, note, busy, focused, places, coverage })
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
    /// and makes its window the app's main window. In Ghost mode it will not
    /// switch the tab in front of the user while they are using the app.
    pub fn show_tab(&self, app: &str, query: &str, permit: &Permit, client: Option<&str>) -> Result<Acted, UiaError> {
        self.ready()?;
        // Esc and mcp stop from here on, and the run's own Stop: a stopped run shows no tab.
        let stop = self.stops.load(Ordering::SeqCst);
        let ctx = run();
        let stopped = || self.stops.load(Ordering::SeqCst) != stop || ctx.stopped();
        if stopped() {
            return Err(UiaError::Stopped);
        }
        let app_ref = self.platform.find_app(app)?;
        let tabs = self.platform.tabs(&app_ref);
        let titles: Vec<String> = tabs.iter().map(|(_, info, _)| info.title.clone()).collect();
        let index = pick_tab(&titles, query).ok_or_else(|| UiaError::NotFound(format!("No tab in {} has \"{query}\" in its title.", app_ref.name)))?;
        let (handle, info, _) = &tabs[index];
        permit.check()?;
        let ghost = self.mode() == Mode::Ghost;
        let already = info.selected || info.value.as_deref() == Some("1");
        if !already {
            // Switching the tab in front of the user waits for them, like typing.
            self.ghost_gate(&app_ref, &stopped)?;
            // Read again after the wait: the tab is still there and still the one that was asked for.
            let still = self.platform.tabs(&app_ref).iter().any(|(tab, now, _)| self.platform.same(tab, handle) && now.title == info.title);
            if !still {
                return Err(UiaError::NotFound(format!("The tabs of {} changed while Flow waited for you, so Flow switched nothing. List the tabs again.", app_ref.name)));
            }
        }
        if stopped() {
            return Err(UiaError::Stopped);
        }
        self.bring_forward(&app_ref);
        if !already {
            self.platform.perform(handle, "AXPress")?;
        }
        // Ghost mode never brings a window forward.
        if !ghost {
            self.platform.raise_window_of(handle);
        }
        let message = format!("Showing the tab \"{}\" in {}.", truncate(&info.title, 120), app_ref.name);
        (self.hooks.log)(client, "ui.tab", &message, Outcome::Done);
        Ok(self.done(message, None))
    }
}

/* ------------------------------------------------------------ opening an app */

/// What opening an app by name would meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// FlowShip itself: Flow never opens its own app.
    Own,
    /// The app runs and has a window: it is brought up, never started again.
    Running(AppRef),
    /// Not running, or running with no window: the system opens it.
    No,
}

/// What opening `name` would meet on this system. Where running apps cannot
/// be asked (not macOS), FlowShip's own name is still refused.
pub fn opening(name: &str) -> Opening {
    #[cfg(target_os = "macos")]
    return macos::opening(name);
    #[cfg(not(target_os = "macos"))]
    {
        let (wanted, own) = (name.trim().to_lowercase(), crate::brand::app_name().to_lowercase());
        if wanted == own || wanted == format!("{own}.exe") { Opening::Own } else { Opening::No }
    }
}

/// Brings a running app forward without opening it again.
pub fn bring_up(app: &AppRef) -> bool {
    #[cfg(target_os = "macos")]
    return macos::bring_up(app);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        false
    }
}

/// What Flow says instead of opening its own app.
pub fn own_app_refusal() -> String {
    let (app, flow) = (crate::brand::app_name(), crate::brand::assistant_name());
    format!("{app} is already open, and {flow} does not open {app} or work in its windows. Do not try this again: go on with the request in the app it is about, or say what stopped you.")
}

/* ------------------------------------------------------------ app wiring */

/// Whether Screen Recording is granted, asking the helper through `request`.
/// It is asked in the setup's permission pass (idea 2), never first in the
/// middle of a task: this only checks, and a missing grant is reported with
/// where to turn it on.
pub async fn screen_ready<F, Fut>(request: F) -> bool
where
    F: Fn(&str) -> Fut,
    Fut: std::future::Future<Output = Option<serde_json::Value>>,
{
    request("screen.permission").await.and_then(|v| v.get("granted").and_then(serde_json::Value::as_bool)).unwrap_or(false)
}

/// Managed state: the layer over this system, with FlowShip's cursor, log,
/// voice, and Esc wired in.
pub struct UiaState {
    uia: Arc<Uia<Native>>,
    app: AppHandle,
}

/// The grey pixels of app `pid`'s window over `area` (screen points), small, through the helper's
/// `screen.look` (`Hooks::peek`); called on the layer's own thread, never in an async task. None when
/// Flow cannot look (no Screen Recording) or the picture does not come within a second and a half.
fn peek_window(app: &AppHandle, pid: i32, area: Frame) -> Option<Vec<u8>> {
    let state = app.try_state::<UiaState>()?;
    let look = state.look_with(Some(format!("pid:{pid}")), None, Some(area), false, 128, serde_json::json!({ "gray": true, "grayMaxEdge": 96 }));
    let result = tauri::async_runtime::block_on(async { tokio::time::timeout(Duration::from_millis(1500), look).await }).ok()?.ok()?;
    let gray = result.get("gray")?;
    flowship_core::update::base64_decode(gray.get("data")?.as_str()?)
}

impl UiaState {
    pub fn new(app: AppHandle) -> UiaState {
        let (visual_app, mode_app, log_app, say_app, wait_app) = (app.clone(), app.clone(), app.clone(), app.clone(), app.clone());
        let hooks = Hooks {
            visual: Arc::new(move |visual: &AgentVisual| {
                // Windows: this layer's physical pixels into the overlay's own space (idea 9).
                #[cfg(target_os = "windows")]
                let visual = &win::overlay_visual(visual);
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
            wait: Arc::new(move |waiting: Option<&AppRef>, run_key: &str, give_up: Duration| {
                // The Ghost indicator says Flow waits for this app, with "Use it now" (bridge/areas/ghost.ts GhostWait).
                let until = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| (d + give_up).as_millis() as u64).unwrap_or(0);
                let payload = match waiting {
                    Some(a) => serde_json::json!({ "active": true, "planId": run_key, "app": a.name, "appId": a.bundle_id, "until": until }),
                    None => serde_json::json!({ "active": false, "planId": run_key }),
                };
                use tauri::Emitter;
                let _ = wait_app.emit("ghost-wait", payload);
            }),
            peek: {
                let app = app.clone();
                Arc::new(move |pid: i32, area: Frame| peek_window(&app, pid, area))
            },
            real_pointer: {
                let app = app.clone();
                Arc::new(move || app.try_state::<crate::state::AppState>().is_none_or(|s| s.settings.get().abilities.real_pointer))
            },
            notice: {
                let app = app.clone();
                Arc::new(move |run_key: &str, line: &str| crate::agent::task::say_line(&app, run_key, line))
            },
        };
        UiaState { uia: Arc::new(Uia::new(Native::default(), hooks)), app }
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
            Some(state) => {
                state.engine.request("screen.permission", serde_json::json!({}), Duration::from_secs(3)).await.ok().and_then(|v| v.get("granted").and_then(serde_json::Value::as_bool)).unwrap_or(false)
            }
            None => false,
        };
        (accessibility, screen)
    }

    /// A capture of the front window (or the named app's, or one element) with
    /// on-device text recognition, through the Swift helper. Reports Screen
    /// Recording missing instead of asking for it mid-task.
    pub async fn look(&self, app: Option<String>, element: Option<String>, ocr: bool) -> Result<serde_json::Value, UiaError> {
        self.look_sized(app, element, ocr, 1568).await
    }

    /// `look` with the picture at most `max_edge` pixels on its long side (a screen task asks for
    /// the window picture's size, so its pixels are the pointer tools' coordinates).
    pub async fn look_sized(&self, app: Option<String>, element: Option<String>, ocr: bool, max_edge: u32) -> Result<serde_json::Value, UiaError> {
        self.look_with(app, element, None, ocr, max_edge, serde_json::json!({})).await
    }

    /// `look_sized` of `area` (screen points) when given, else of the element or the window, with
    /// more of the engine's options in `extra` (`gray`, `ocrLevel`, `grid`: Flow's zoom and locate).
    pub async fn look_with(&self, app: Option<String>, element: Option<String>, area: Option<Frame>, ocr: bool, max_edge: u32, extra: serde_json::Value) -> Result<serde_json::Value, UiaError> {
        let uia = self.uia.clone();
        let (app_ref, window, region) =
            tauri::async_runtime::spawn_blocking(move || uia.capture_target(app.as_deref(), element.as_deref())).await.map_err(|_| UiaError::Failed("Reading the window failed.".into()))??;
        let state = self.app.try_state::<crate::state::AppState>().ok_or_else(|| UiaError::Failed("The app is still starting.".into()))?;
        // Windows asks nothing before an app captures a window, so FlowShip asks once itself (idea 9).
        #[cfg(target_os = "windows")]
        {
            use crate::platform::windows::consent::{Consent, ask_once};
            if !ask_once(&self.app, Consent::Screen).await {
                return Err(UiaError::Refused(Consent::Screen.not_allowed().into()));
            }
        }
        let engine = state.engine.clone();
        let ok = screen_ready(|method: &str| {
            let engine = engine.clone();
            let method = method.to_string();
            async move { engine.request(&method, serde_json::json!({}), Duration::from_secs(3)).await.ok() }
        })
        .await;
        if !ok {
            return Err(UiaError::NoScreenRecording);
        }
        let region = area.or(region);
        let mut params = serde_json::json!({ "pid": app_ref.pid, "frame": window.frame, "region": region, "ocr": ocr, "maxEdge": max_edge.max(64) });
        if let (Some(p), Some(more)) = (params.as_object_mut(), extra.as_object()) {
            p.extend(more.clone());
        }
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
