//! macOS implementation of the platform layer.
//!
//! | Submodule | What it does |
//! |---|---|
//! | `keys` | CGEventTap key listener on its own CFRunLoop thread |
//! | `context` | frontmost app, focused field, text around the caret (Accessibility) |
//! | `ax` | owned wrapper over the Accessibility C API with a time budget |
//! | `insert` | paste with clipboard save/restore, AX insertion, plain copy |
//! | `system` | permissions, Globe key preference, System Settings links |
//! | `overlay` | NSPanel bubble via tauri-nspanel, bubble position |
//! | `notch` | the notch surface's screen, frame, and pointer crossings (NSTrackingArea) |
//! | `main_thread` | hops to the main thread for AppKit and TIS calls |
//! | `ffi` | raw C declarations (CoreGraphics, Carbon, CoreServices, IOKit) |
//!
//! Every function is safe to call from any thread and never panics; work that
//! needs the main thread is dispatched there with a timeout. See
//! `docs/platform.md` for behavior details and what is untested.

mod ax;
mod context;
mod ffi;
mod insert;
mod keys;
mod main_thread;
mod notch;
mod overlay;
mod system;

pub(super) use context::{capture_context, default_browser, frontmost_app, read_focused_text};
pub(super) use insert::{copy_to_clipboard, insert_text, insert_text_only, replace_selection};
pub(super) use keys::{accessibility_checks, refresh_key_layout, set_bound_keys, set_capture_escape, set_trigger, start_key_listener};
pub(super) use notch::{notch_screen, on_person_away, on_screens_changed, place_overlay, track_pointer, watch_moves};
pub(super) use overlay::{bubble_position, hide_overlay, main_screen_notch, make_overlay, pointer_location, set_overlay_interactive, set_overlay_typing, show_overlay};
pub(super) use system::{fix_globe_key, globe_key_action, open_settings_pane, permission_state, request_permission};
pub(super) use system::{user_presence_known, user_present};
