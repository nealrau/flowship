//! The platform layer: everything that differs between macOS and Windows.
//!
//! The rest of the app talks only to the functions and types in this file.
//! Each operating system provides the same functions in its own module
//! (`macos.rs`, `windows.rs`); the right one is selected at compile time.
//! Timing logic (hold vs tap, double-tap, hands-free) lives in `dictation.rs`,
//! not here: this layer only reports raw key events and performs actions.

use serde::{Deserialize, Serialize};
use std::sync::mpsc::Sender;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(target_os = "windows")]
pub(crate) mod windows;
#[cfg(target_os = "windows")]
use windows as imp;

/* ------------------------------------------------------------------ keys */

/// The key the user holds to talk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Trigger {
    /// macOS: the fn or Globe key (Apple keyboards).
    Fn,
    RightOption,
    RightCommand,
    F19,
    /// Windows default: hold Ctrl and Win together.
    CtrlWin,
}

/// Raw key events from the system-wide listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEvent {
    TriggerDown,
    TriggerUp,
    /// Space pressed while the trigger is held (hands-free latch).
    SpaceWithTrigger,
    /// The primary modifier (Control on macOS, Alt on Windows) pressed while
    /// the trigger is held, or already held when it went down. Agent mode by
    /// default (`flowship_core::bindings::modifier_function`). Passes through.
    CommandWithTrigger,
    /// The secondary modifier (Option on macOS; Windows reports none yet)
    /// pressed while the trigger is held, or already held when it went down.
    /// Voice edits by default. Passes through. Not reported while Right
    /// Option is the trigger.
    OptionWithTrigger,
    /// Esc, delivered only while `set_capture_escape(true)` (it is swallowed then).
    Escape,
    /// Any other key while the trigger is held: an accidental chord, usually a cancel.
    OtherWithTrigger,
    /// Tab (allow) or Esc (deny) answered the approval queue's front request,
    /// named by its ticket (`set_answer_front`). The key was swallowed.
    /// macOS only for now.
    Answer {
        ticket: u64,
        allow: bool,
    },
    /// Tab opened the question Flow asks the person (`agent::ask`), named by
    /// its ticket; it waits behind every approval. The key was swallowed.
    /// macOS only for now.
    OpenQuestion {
        ticket: u64,
    },
    /// A key registered with `set_bound_keys` pressed while the trigger is
    /// held, by its identity: a letter `a`-`z` or a digit `0`-`9`, the one
    /// that key types on the user's keyboard layout (S35; a layout without
    /// Latin letters gives the US position's). The key itself is swallowed
    /// (idea 1).
    BoundWithTrigger(char),
    /// The listener stopped working (permission revoked, tap disabled); the app should tell the user.
    ListenerLost,
}

/// Starts the system-wide key listener on its own thread and sends events to `tx`.
/// Returns an error if the needed permission is missing.
pub fn start_key_listener(trigger: Trigger, tx: Sender<KeyEvent>) -> Result<(), PlatformError> {
    imp::start_key_listener(trigger, tx)
}

/// What macOS's two Accessibility checks say (`AXIsProcessTrusted`, and
/// whether a key tap can be made), for the log while FlowShip waits for the
/// grant (D96). None on other systems.
pub fn accessibility_checks() -> Option<(bool, bool)> {
    #[cfg(target_os = "macos")]
    {
        Some(imp::accessibility_checks())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The user is at the computer: the screen is unlocked and awake, and they
/// are not switched out to another account. The always-on wake word
/// listener runs only then (idea 1). Windows: the session's lock and
/// connection state, and the console display (`platform/windows/presence.rs`).
pub fn user_present() -> bool {
    imp::user_present()
}

/// This system can tell whether the user is at the computer (`user_present`
/// means something). Where it cannot, the always-on wake word listener
/// cannot be turned on (idea 1, L13). macOS and Windows: true.
pub fn user_presence_known() -> bool {
    imp::user_presence_known()
}

/// The letter or digit a key types on the user's keyboard layout, for
/// bindings by the character the user sees (idea 1). Refreshed when the
/// bound keys are set. macOS only: a Windows key already arrives translated
/// with the focused app's layout, so there is nothing to refresh there.
pub fn refresh_key_layout() {
    imp::refresh_key_layout()
}

/// Changes the trigger key without restarting the app.
pub fn set_trigger(trigger: Trigger) {
    imp::set_trigger(trigger)
}

/// The second keys that start a function with the trigger (letters and
/// digits, lowercase). While the trigger is held, these are reported as
/// `KeyEvent::BoundWithTrigger` and swallowed; any other key passes through
/// as before (`OtherWithTrigger`).
pub fn set_bound_keys(keys: &[char]) {
    imp::set_bound_keys(keys)
}

/// The emergency stop's key and count (`flowship_core::emergency`). The key
/// listener counts its taps without taking them from the app in front and
/// calls `crate::emergency::from_key`. macOS only for now: elsewhere the stop
/// is in the menu bar menu (docs/platform.md).
pub fn set_emergency(shortcut: flowship_core::emergency::Shortcut) {
    #[cfg(target_os = "macos")]
    imp::set_emergency(shortcut);
    #[cfg(not(target_os = "macos"))]
    let _ = shortcut;
}

/// The emergency stop's shortcut is built for this system.
pub const EMERGENCY_KEYS: bool = cfg!(target_os = "macos");

/// The key listener sees the keyboard right now (it has its permission and runs).
pub fn key_listener_running() -> bool {
    #[cfg(target_os = "macos")]
    {
        imp::key_listener_running()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// While true, Esc is consumed (not passed to the front app) and reported as `KeyEvent::Escape`.
pub fn set_capture_escape(on: bool) {
    imp::set_capture_escape(on)
}

/// The approval queue's front request, for Tab and Esc answers
/// (`flowship_core::answer_keys`), or None when nothing waits or the setting
/// is off. On macOS the key listener reads it on each key press; elsewhere
/// keyboard answers are not built yet and this does nothing.
pub fn set_answer_front(front: Option<flowship_core::answer_keys::Front>) {
    #[cfg(target_os = "macos")]
    imp::set_answer_front(front);
    #[cfg(not(target_os = "macos"))]
    let _ = front;
}

/// The person is talking to Flow or typing to it (dictation records, the
/// note box or the notch's field has the keyboard): Tab and Esc are theirs.
pub fn set_answer_typing(on: bool) {
    #[cfg(target_os = "macos")]
    imp::set_answer_typing(on);
    #[cfg(not(target_os = "macos"))]
    let _ = on;
}

/// Milliseconds on one steady clock shared by the key listener and the app
/// (from the first call), for the answer keys' guard.
pub fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

/* -------------------------------------------------------------- context */

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// macOS bundle identifier, or the Windows executable path.
    pub id: String,
    pub name: String,
}

/// What FlowShip can see about the place the text will go. Read on demand,
/// held in memory only for one dictation, never stored or sent anywhere.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldContext {
    pub app: AppInfo,
    pub window_title: String,
    /// Page address when the front app is a browser and the address is readable.
    pub url: Option<String>,
    /// An editable text element has keyboard focus.
    pub editable: bool,
    /// The focused element is a password field or Secure Event Input is on. Never read or type.
    pub secure: bool,
    /// Up to `max_chars` before and after the insertion point.
    pub before_cursor: String,
    pub after_cursor: String,
    pub selection: Option<String>,
    /// Visible text around the field (recipients, chat names, nearby lines) for Smart mode names.
    pub nearby_text: String,
}

/// Captures the focused field's context. Never fails: unknown parts stay empty.
pub fn capture_context(max_chars: usize) -> FieldContext {
    imp::capture_context(max_chars)
}

/// The text currently in the focused field (for learning corrections). None if unreadable or secure.
pub fn read_focused_text() -> Option<String> {
    imp::read_focused_text()
}

pub fn frontmost_app() -> AppInfo {
    imp::frontmost_app()
}

pub fn default_browser() -> Option<AppInfo> {
    imp::default_browser()
}

/* -------------------------------------------------------------- insertion */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InsertMethod {
    Paste,
    Accessibility,
    Typing,
    /// No editable field: the text is on the clipboard and the user is told.
    Clipboard,
}

/// Inserts `text` at the cursor of the focused field, or puts it on the clipboard
/// when there is no editable field. Refuses secure fields.
///
/// Paste method contract: the previous clipboard is saved, the text is written
/// marked as transient/concealed for clipboard managers, a synthetic paste is
/// sent, and the previous clipboard is restored only after the target app has
/// had time to read it (about 1 s) and only if the clipboard still holds our text.
pub fn insert_text(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    if ctx.secure {
        return Err(PlatformError::SecureField);
    }
    imp::insert_text(text, ctx)
}

/// Inserts `text` at the cursor of the focused field for Flow's own typing
/// (the see-and-act layer, `crate::uia`). Like `insert_text`, with one
/// difference: the user's clipboard always comes back. The paste is not done
/// at all when the clipboard cannot be saved whole first, and when a paste
/// cannot be done the text is never left on the clipboard: the call fails
/// and the clipboard is as it was. Dictation keeps `insert_text`, which
/// leaves the text there on purpose and tells the user.
pub fn insert_text_only(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    if ctx.secure {
        return Err(PlatformError::SecureField);
    }
    imp::insert_text_only(text, ctx)
}

/// Replaces the current selection (voice edits). Falls back to paste.
pub fn replace_selection(text: &str, ctx: &FieldContext) -> Result<InsertMethod, PlatformError> {
    if ctx.secure {
        return Err(PlatformError::SecureField);
    }
    imp::replace_selection(text, ctx)
}

/// Writes text to the clipboard (normal, not transient) for "copy last transcript".
pub fn copy_to_clipboard(text: &str) -> Result<(), PlatformError> {
    imp::copy_to_clipboard(text)
}

/* ------------------------------------------------------------ permissions */

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PermissionState {
    Granted,
    Denied,
    NotDetermined,
    Restricted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionKind {
    Microphone,
    Accessibility,
    InputMonitoring,
    Automation,
    /// Flow's look at a window (macOS Screen Recording). Asked in the setup's
    /// permission pass, never first in the middle of a task.
    ScreenRecording,
    /// Names from Contacts, for "What Flow knows" (asked only when the user turned that on).
    Contacts,
    /// Safari's history, for "What Flow knows". macOS has no prompt for it: only the Settings switch.
    FullDiskAccess,
}

/// Accessibility, Input Monitoring, Screen Recording, Contacts and Full Disk
/// Access are checked here. Microphone is checked by the speech engine
/// (macOS) or the OS audio stack (Windows); Automation is checked when used.
/// Windows has none of the macOS-only ones and reports them granted.
pub fn permission_state(kind: PermissionKind) -> PermissionState {
    imp::permission_state(kind)
}

/// Shows the system prompt where one exists (Accessibility shows a dialog pointing to Settings).
pub fn request_permission(kind: PermissionKind) -> PermissionState {
    imp::request_permission(kind)
}

/* ------------------------------------------------- what the system allows */

/// What the app in front and the system say now (`watch_system`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SystemFacts {
    pub front: flowship_core::restricted::FrontApp,
    /// Where the app in front is on the disk, for how it is signed.
    pub path: Option<String>,
    pub presentation: flowship_core::restricted::Presentation,
    /// What made FlowShip look.
    pub why: &'static str,
}

/// Calls `heard` each time the app in front, its presentation, the Space, the session or the screens may have
/// changed, and once now. It must return at once. macOS only; nothing is watched elsewhere.
pub fn watch_system(heard: Box<dyn Fn(SystemFacts) + Send + Sync>) {
    #[cfg(target_os = "macos")]
    imp::watch_system(heard);
    #[cfg(not(target_os = "macos"))]
    drop(heard);
}

/// A password field somewhere keeps the keyboard to itself, and the app that does when the system names it.
pub fn secure_input() -> (bool, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        imp::secure_input()
    }
    #[cfg(not(target_os = "macos"))]
    {
        (false, None)
    }
}

/// This login session is the one on the screen, and the screen is locked: (active, locked).
pub fn session_state() -> (bool, bool) {
    #[cfg(target_os = "macos")]
    {
        imp::session_state()
    }
    #[cfg(not(target_os = "macos"))]
    {
        (true, !user_present())
    }
}

/// How the app at `path` is signed, as the system's own check says. Slow: never on the main thread.
pub fn signed(path: &std::path::Path) -> flowship_core::restricted::Signed {
    #[cfg(target_os = "macos")]
    {
        imp::signed(path)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = path;
        flowship_core::restricted::Signed::Unknown
    }
}

/// The proxy the system's settings give for `url`, as a proxy address ("http://host:port", "socks5h://host:port");
/// None for a direct connection. May run the network's PAC file, for at most a moment. macOS only.
pub fn proxy_for(url: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        imp::proxy_for(url)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        None
    }
}

/// What the Globe/fn key does in macOS Keyboard settings. Windows returns `NotApplicable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GlobeKeyAction {
    DoNothing,
    Emoji,
    InputSource,
    Dictation,
    Unknown,
    NotApplicable,
}

pub fn globe_key_action() -> GlobeKeyAction {
    imp::globe_key_action()
}

/// Sets "Press Globe key to" to Do Nothing for this user and returns what the
/// setting reads afterwards. Changes a system setting: only on the person's
/// request. Windows has no Globe key (`NotApplicable`).
pub fn fix_globe_key() -> Result<GlobeKeyAction, PlatformError> {
    imp::fix_globe_key()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SettingsPane {
    Microphone,
    Accessibility,
    InputMonitoring,
    Automation,
    Keyboard,
    SpeechAndDictation,
    ScreenRecording,
    Contacts,
    FullDiskAccess,
}

/// Opens the system settings page for a pane (System Settings deep link on macOS, ms-settings: on Windows).
pub fn open_settings_pane(pane: SettingsPane) -> Result<(), PlatformError> {
    imp::open_settings_pane(pane)
}

/* ---------------------------------------------------------------- overlay */

/// Turns a Tauri window into a floating overlay that never takes focus:
/// non-activating, above full-screen apps, on every Space/virtual desktop,
/// click-through except where `interactive` is true.
pub fn make_overlay(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    imp::make_overlay(window, interactive)
}

/// Shows the overlay without activating FlowShip or stealing keyboard focus.
pub fn show_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    imp::show_overlay(window)
}

pub fn hide_overlay(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    imp::hide_overlay(window)
}

/// The window level every overlay sits at on a Mac (kCGOverlayWindowLevel):
/// above full-screen apps, the Dock, the menu bar and other apps' pop-up
/// panels, below the screen saver and the lock screen. See
/// platform/macos/overlay.rs.
#[cfg(target_os = "macos")]
pub const OVERLAY_LEVEL: i64 = imp::OVERLAY_LEVEL;

/// One window in the window server's list (`flowship --layers`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowRow {
    pub number: u32,
    pub owner: String,
    pub pid: i32,
    /// The window level.
    pub layer: i64,
    pub alpha: f64,
    pub on_screen: bool,
    /// Points from the main display's top-left.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// The window server's windows, front to back: on screen in the current
/// Spaces only, or every window (hidden ones too). Empty off a Mac.
pub fn window_list(on_screen_only: bool) -> Vec<WindowRow> {
    #[cfg(target_os = "macos")]
    {
        imp::window_list(on_screen_only)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_screen_only;
        Vec::new()
    }
}

/// Brings the app `pid` forward again, as it left its own windows and focus (after a Watch task, the app the
/// person was in). False where it cannot.
pub fn bring_back(pid: i32) -> bool {
    #[cfg(target_os = "macos")]
    {
        imp::bring_back(pid)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        false
    }
}

/// The app in front: its name and pid.
pub fn front_app() -> Option<(String, i32)> {
    #[cfg(target_os = "macos")]
    {
        imp::front_app()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The main display's bounds (x, y, width, height), in points.
pub fn main_display() -> Option<(f64, f64, f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        Some(imp::main_display())
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The camera housing at the top of a built-in display, in points from the
/// main display's top-left: where it starts, how wide, and how tall.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Notch {
    pub x: f64,
    pub width: f64,
    pub height: f64,
}

/* --------------------------------------------------------------- haptics */

/// One tap on a Force Touch trackpad: NSHapticFeedbackPattern's generic,
/// alignment and level-change patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HapticTap {
    Generic,
    Alignment,
    Level,
}

/// What the notch makes you feel. Each moment has its own shape, so they
/// tell apart by feel alone (owner: "Make it feel dynamic").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Haptic {
    /// The pointer lands on the notch: one crisp tick.
    HoverOn,
    /// The pointer leaves it: one soft tick.
    HoverOff,
    /// Flow starts listening: one firm tap.
    Listening,
    /// Flow finished and its answer shows: a rising double tap.
    Done,
    /// Flow stopped or could not finish: two soft taps, then a firm one.
    Stopped,
    /// The person allowed a request: two quick crisp ticks.
    Allowed,
    /// Flow asks the person a question: a firm tap, then a crisp tick.
    Question,
}

/// The taps for a moment, each with its time in milliseconds from the first.
pub fn haptic_taps(haptic: Haptic) -> &'static [(HapticTap, u64)] {
    match haptic {
        Haptic::HoverOn => &[(HapticTap::Alignment, 0)],
        Haptic::HoverOff => &[(HapticTap::Generic, 0)],
        Haptic::Listening => &[(HapticTap::Level, 0)],
        Haptic::Done => &[(HapticTap::Alignment, 0), (HapticTap::Level, 90)],
        Haptic::Stopped => &[(HapticTap::Generic, 0), (HapticTap::Generic, 70), (HapticTap::Level, 160)],
        Haptic::Allowed => &[(HapticTap::Alignment, 0), (HapticTap::Alignment, 45)],
        Haptic::Question => &[(HapticTap::Level, 0), (HapticTap::Alignment, 80)],
    }
}

/// Plays a moment on the trackpad (macOS; nothing elsewhere, and nothing
/// unless a finger is on a Force Touch trackpad). Returns at once.
pub fn haptic(haptic: Haptic) {
    #[cfg(target_os = "macos")]
    imp::play_haptic(haptic_taps(haptic));
    #[cfg(not(target_os = "macos"))]
    let _ = haptic;
}

/// The main display's notch, when it has one.
pub fn main_screen_notch() -> Option<Notch> {
    imp::main_screen_notch()
}

/* ------------------------------------------------------- the notch surface */

/// The screen the notch surface sits on: the main display (the one with the
/// menu bar), its frame in points from the main display's top-left, its
/// camera housing when it has one, and how tall its menu bar is.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotchScreen {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// The camera housing, measured from the screen (NSScreen's safe area and auxiliary top areas).
    pub notch: Option<Notch>,
    /// The menu bar's height in points (the frame's top minus the visible frame's top).
    pub menu_bar: f64,
}

/// The screen the notch surface sits on. None where there is no notch surface yet (Windows: Step 10).
pub fn notch_screen() -> Option<NotchScreen> {
    #[cfg(target_os = "macos")]
    {
        imp::notch_screen()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The main display's highest refresh rate, in frames a second (macOS; None elsewhere or when it cannot be read).
pub fn main_display_hz() -> Option<i64> {
    #[cfg(target_os = "macos")]
    {
        imp::main_screen_hz()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// Calls `callback` after a display is added, removed, or changes size or arrangement.
pub fn on_screens_changed(callback: Box<dyn Fn() + Send + Sync>) {
    #[cfg(target_os = "macos")]
    imp::on_screens_changed(callback);
    #[cfg(not(target_os = "macos"))]
    let _ = callback;
}

/// Calls `on_move(x, y)` with the pointer's position, in points from the
/// main display's top-left, each time it moves (over any app), until called
/// again with None. Nothing runs between moves or after it stops. Used by
/// Flow's pointer companion, only while it is on screen.
pub fn watch_pointer_moves(on_move: Option<Box<dyn Fn(f64, f64) + Send + Sync>>) {
    #[cfg(target_os = "macos")]
    imp::watch_moves("companion", on_move);
    #[cfg(not(target_os = "macos"))]
    let _ = on_move;
}

/// The same as `watch_pointer_moves`, for the notch surface: its own
/// monitors, so the companion stopping never stops the notch's. The notch
/// decides from each move whether the pointer is on its shape and whether
/// its window takes clicks there; nothing runs while the pointer is still.
pub fn watch_notch_pointer(on_move: Option<Box<dyn Fn(f64, f64) + Send + Sync>>) {
    #[cfg(target_os = "macos")]
    imp::watch_moves("notch", on_move);
    #[cfg(not(target_os = "macos"))]
    let _ = on_move;
}

/// What `watch_user_input` calls with each piece of the person's own input,
/// and where on screen it happened (points from the main display's top-left).
pub type InputHandler = Box<dyn Fn(flowship_core::converse::Input, Option<(f64, f64)>) + Send + Sync>;

/// Calls `on_input` with the person's own pointer moves (with where the
/// pointer is, in points), key presses, clicks and scrolls, whichever app is
/// in front, or stops when None. Events FlowShip posts itself are never
/// reported, and nothing says which key. Only while Flow drives the Mac in
/// Watch mode (`crate::converse`); nothing watches while Flow is idle. True
/// when a watch runs after the call (false where the system has none).
pub fn watch_user_input(on_input: Option<InputHandler>) -> bool {
    #[cfg(target_os = "macos")]
    return imp::watch_user_input(on_input);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = on_input;
        false
    }
}

/// Calls `on_key(is_escape)` for each key the person presses, whichever app
/// is in front, or stops when None. Keys FlowShip posts itself and held-key
/// repeats are never reported, and nothing says which key but Esc. It only
/// listens: the key still reaches the app in front. Flow's drawings use it
/// while they are on screen (agent/draw.rs), so typing or Esc clears them.
pub fn watch_person_keys(on_key: Option<Box<dyn Fn(bool) + Send + Sync>>) {
    #[cfg(target_os = "macos")]
    imp::watch_keys(on_key);
    #[cfg(not(target_os = "macos"))]
    let _ = on_key;
}

/// Calls `on_click` with the place of each mouse-down the person makes (never
/// one FlowShip posts), whichever app it lands on, or stops when None. It only
/// listens. Flow's drawings use it while they are on screen (agent/draw.rs).
pub fn watch_person_clicks(on_click: Option<ClickHandler>) {
    #[cfg(target_os = "macos")]
    imp::watch_person_clicks("drawings", on_click);
    #[cfg(not(target_os = "macos"))]
    let _ = on_click;
}

/// The same as `watch_pointer_moves`, for Flow's drawings (agent/draw.rs):
/// its own monitors, so the pointer coming near a drawing shows its close
/// button and over that button lets the overlay take the click.
pub fn watch_drawings_pointer(on_move: Option<Box<dyn Fn(f64, f64) + Send + Sync>>) {
    #[cfg(target_os = "macos")]
    imp::watch_moves("drawings", on_move);
    #[cfg(not(target_os = "macos"))]
    let _ = on_move;
}

/// What `watch_notch_clicks` calls with each mouse-down's place.
pub type ClickHandler = Box<dyn Fn(Option<(f64, f64)>) + Send + Sync>;

/// Calls `on_click` with the place of every mouse-down (left, right or
/// other button; None when it cannot be read), in points from the main
/// display's top-left, whichever app or window it lands on, FlowShip's own
/// included, or stops when None. The notch runs it only while its panel is
/// open or its field has the keyboard, to close it on a click away from its
/// shape. It only listens: every click goes on to where it landed.
pub fn watch_notch_clicks(on_click: Option<ClickHandler>) {
    #[cfg(target_os = "macos")]
    imp::watch_clicks("notch", on_click);
    #[cfg(not(target_os = "macos"))]
    let _ = on_click;
}

/// Calls `callback` each time the notch's window stops being the key window
/// (another window took the keyboard), for as long as the app runs.
pub fn on_notch_resign_key(window: &tauri::WebviewWindow, callback: Box<dyn Fn() + Send + Sync>) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        imp::on_resign_key(window, callback)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, callback);
        Ok(())
    }
}

/// Calls `callback` with a reason when the person has gone elsewhere: another
/// app came forward, another Space or desktop is showing, the screen slept, or
/// the session locked or was switched away.
pub fn on_person_away(callback: Box<dyn Fn(&'static str) + Send + Sync>) {
    #[cfg(target_os = "macos")]
    imp::on_person_away(callback);
    #[cfg(not(target_os = "macos"))]
    let _ = callback;
}

/// Moves and sizes an overlay window in one step (points from the main
/// display's top-left), so its page never sees the new size at the old place.
pub fn place_overlay(window: &tauri::WebviewWindow, x: f64, y: f64, width: f64, height: f64) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        imp::place_overlay(window, x, y, width, height)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window.set_position(tauri::LogicalPosition::new(x, y));
        window.set_size(tauri::LogicalSize::new(width, height)).map_err(|e| PlatformError::Other(format!("could not size the overlay: {e}")))
    }
}

/// Runs `f` on the main thread (inline when already there) and waits up to
/// `timeout` for its answer; None when the main thread did not answer. Where
/// there is no AppKit main-thread rule (Windows), runs inline.
pub fn on_main<T, F>(timeout: std::time::Duration, f: F) -> Option<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    #[cfg(target_os = "macos")]
    {
        imp::run_on_main(timeout, f)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = timeout;
        Some(f())
    }
}

/// Shows only `clip` of the notch window (at idle, the camera housing), or
/// all of `full` again (None), with its page kept at `full`'s size and place
/// on screen, so nothing it draws moves (`notch::set_clip`). A no-op where
/// the notch surface does not exist.
pub fn clip_overlay(window: &tauri::WebviewWindow, full: (f64, f64, f64, f64), clip: Option<(f64, f64, f64, f64)>) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        imp::clip_overlay(window, full, clip)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, full, clip);
        Ok(())
    }
}

/// Lets the agent overlay take the keyboard (the user is typing a note to
/// Flow in its banner) or gives the keyboard back to the app in front. FlowShip
/// never becomes the front app: the app Flow works in stays in front, so the
/// task is not interrupted. Returns false where the overlay cannot take typing
/// (the caller brings up the Agent screen instead).
pub fn set_overlay_typing(window: &tauri::WebviewWindow, on: bool) -> Result<bool, PlatformError> {
    #[cfg(target_os = "macos")]
    {
        imp::set_overlay_typing(window, on).map(|()| true)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, on);
        Ok(false)
    }
}

/// Gives the keyboard back from the overlay or the notch to the app in
/// front, and can never take it: the one call the notch's close and
/// click-away paths may make. Nothing to give back where overlays never
/// take the keyboard.
pub fn give_back_overlay_typing(window: &tauri::WebviewWindow) -> Result<(), PlatformError> {
    #[cfg(target_os = "macos")]
    {
        imp::give_back_typing(window)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        Ok(())
    }
}

static OVERLAY_TAKES_CLICKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets the overlay take clicks (over its buttons) or pass them all through.
pub fn set_overlay_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    OVERLAY_TAKES_CLICKS.store(interactive, std::sync::atomic::Ordering::SeqCst);
    imp::set_overlay_interactive(window, interactive)
}

/// Lets the notch window take clicks (the pointer is on its visible shape) or
/// pass them all through to the apps under it (everywhere else). The same
/// window call as `set_overlay_interactive`, without touching the agent
/// overlay's flag.
pub fn set_notch_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    imp::set_overlay_interactive(window, interactive)
}

/// Lets the speech bubble's panel take clicks or pass them all through (its
/// leave is decoration only). The same window call as `set_overlay_interactive`
/// on both systems, without touching the agent overlay's flag above.
pub fn set_bubble_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    imp::set_overlay_interactive(window, interactive)
}

/// True while the overlay takes clicks (the pointer is on its banner): then
/// it, not the app under it, answers what is at a point on screen.
pub fn overlay_takes_clicks() -> bool {
    OVERLAY_TAKES_CLICKS.load(std::sync::atomic::Ordering::SeqCst)
}

/// Where the pointer is, in points from the main display's top-left.
pub fn pointer_location() -> Option<(f64, f64)> {
    imp::pointer_location()
}

/// Bottom-centre position for the bubble on the screen that has the mouse pointer.
pub fn bubble_position(width: f64, height: f64) -> (f64, f64) {
    imp::bubble_position(width, height)
}

/* ------------------------------------------------------------------ errors */

#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("FlowShip needs the {0} permission for this")]
    MissingPermission(&'static str),
    #[error("that field is a password field, so FlowShip will not type into it")]
    SecureField,
    /// Made only by the Windows code now (the Mac has every function).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    #[error("not supported on this system: {0}")]
    Unsupported(&'static str),
    #[error("{0}")]
    Other(String),
}
