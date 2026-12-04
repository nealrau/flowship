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
mod windows;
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
    /// The command-mode modifier (Control on macOS, Alt on Windows) pressed while the trigger is held.
    CommandWithTrigger,
    /// Esc, delivered only while `set_capture_escape(true)` (it is swallowed then).
    Escape,
    /// Any other key while the trigger is held: an accidental chord, usually a cancel.
    OtherWithTrigger,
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

/// Changes the trigger key without restarting the app.
pub fn set_trigger(trigger: Trigger) {
    imp::set_trigger(trigger)
}

/// While true, Esc is consumed (not passed to the front app) and reported as `KeyEvent::Escape`.
pub fn set_capture_escape(on: bool) {
    imp::set_capture_escape(on)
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
}

/// Accessibility and Input Monitoring are checked here. Microphone is checked by the
/// speech engine (macOS) or the OS audio stack (Windows); Automation is checked when used.
pub fn permission_state(kind: PermissionKind) -> PermissionState {
    imp::permission_state(kind)
}

/// Shows the system prompt where one exists (Accessibility shows a dialog pointing to Settings).
pub fn request_permission(kind: PermissionKind) -> PermissionState {
    imp::request_permission(kind)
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

/// The camera housing at the top of a built-in display, in points from the
/// main display's top-left: where it starts, how wide, and how tall.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
pub struct Notch {
    pub x: f64,
    pub width: f64,
    pub height: f64,
}

/// The main display's notch, when it has one.
pub fn main_screen_notch() -> Option<Notch> {
    imp::main_screen_notch()
}

static OVERLAY_TAKES_CLICKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets the overlay take clicks (over its buttons) or pass them all through.
pub fn set_overlay_interactive(window: &tauri::WebviewWindow, interactive: bool) -> Result<(), PlatformError> {
    OVERLAY_TAKES_CLICKS.store(interactive, std::sync::atomic::Ordering::SeqCst);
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
    #[error("not supported on this system: {0}")]
    Unsupported(&'static str),
    #[error("{0}")]
    Other(String),
}
