//! Windows implementation of the platform layer (experimental).
//!
//! It is compiled and type-checked in CI on `windows-latest`, and its pure
//! helpers are unit tested, but it has not been run on Windows hardware.
//!
//! | Submodule | What it does |
//! |---|---|
//! | `keys` | `WH_KEYBOARD_LL` hook on its own message-loop thread |
//! | `context` | foreground app, UI Automation focused element, caret fallback |
//! | `insert` | clipboard save/restore with history exclusion, `SendInput` Ctrl+V |
//! | `system` | permissions, `ms-settings:` pages, default browser |
//! | `overlay` | extended window styles for the bubble, bubble position |
//! | `util` | UTF-16 strings and registry reads |
//!
//! Paths to the `windows` crate are written `::windows::...` so they can never
//! be confused with this module, which shares the name.

mod context;
mod insert;
mod keys;
mod overlay;
mod system;
mod util;

pub(super) use context::{capture_context, frontmost_app, read_focused_text};
pub(super) use insert::{copy_to_clipboard, insert_text, replace_selection};
pub(super) use keys::{set_capture_escape, set_trigger, start_key_listener};
pub(super) use overlay::{bubble_position, hide_overlay, make_overlay, set_overlay_interactive, show_overlay};

/// Windows displays have no notch.
pub(super) fn main_screen_notch() -> Option<super::Notch> {
    None
}

/// The overlay's buttons are not clickable on Windows yet; Esc stops Flow there.
pub(super) fn pointer_location() -> Option<(f64, f64)> {
    None
}
pub(super) use system::{
    default_browser, fix_globe_key, globe_key_action, open_settings_pane, permission_state, request_permission,
};
