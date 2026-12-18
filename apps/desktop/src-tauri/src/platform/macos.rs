//! macOS implementation of the platform layer.
//!
//! | Submodule | What it does |
//! |---|---|
//! | `keys` | CGEventTap key listener on its own CFRunLoop thread |
//! | `context` | frontmost app, focused field, text around the caret (Accessibility) |
//! | `ax` | owned wrapper over the Accessibility C API with a time budget |
//! | `insert` | paste with clipboard save/restore, AX insertion, plain copy |
//! | `system` | permissions, Globe key preference, System Settings links |
//! | `overlay` | the overlay layer every surface gets (NSPanel via tauri-nspanel), bubble position |
//! | `layers` | the window server's list of windows, front to back (`flowship --layers`) |
//! | `notch` | the notch surface's screen, frame, and the pointer's moves (NSEvent monitors) |
//! | `session` | what the app in front and the system allow now, and how an app is signed |
//! | `proxy` | the proxy the system would use for an address, PAC files included |
//! | `main_thread` | hops to the main thread for AppKit and TIS calls |
//! | `ffi` | raw C declarations (CoreGraphics, Carbon, CoreServices, IOKit) |
//!
//! Every function is safe to call from any thread and never panics; work that
//! needs the main thread is dispatched there with a timeout. See
//! `docs/platform.md` for behavior details and what is untested.

mod ax;
mod context;
mod escape_watch;
mod ffi;
mod fixed_space;
mod hands;
mod haptics;
mod insert;
mod keys;
mod layers;
mod main_thread;
pub(super) use main_thread::run_on_main;
mod notch;
mod overlay;
mod proxy;
mod session;
mod system;

pub(super) use context::{capture_context, default_browser, frontmost_app, read_focused_text};
pub(super) use escape_watch::watch_keys;
pub(super) use hands::watch_user_input;
pub(super) use haptics::play as play_haptic;
pub(super) use insert::{copy_to_clipboard, insert_text, insert_text_only, replace_selection};
pub(super) use keys::{
    accessibility_checks, listening as key_listener_running, refresh_key_layout, set_answer_front, set_answer_typing, set_bound_keys, set_capture_escape, set_emergency, set_trigger,
    start_key_listener,
};
pub(super) use layers::{bring_back, front_app, main_display, window_list};
pub(super) use notch::{clip_overlay, main_screen_hz, notch_screen, on_person_away, on_screens_changed, place_overlay, watch_clicks, watch_moves, watch_person_clicks};
pub(super) use overlay::OVERLAY_LEVEL;
pub(super) use overlay::{
    bubble_position, give_back_typing, hide_overlay, main_screen_notch, make_overlay, on_resign_key, pointer_location, set_overlay_interactive, set_overlay_typing, show_overlay,
};
pub(super) use proxy::proxy_for;
pub(super) use session::{secure_input, session_state, signed, watch_system};
pub(super) use system::{fix_globe_key, globe_key_action, open_settings_pane, permission_state, request_permission};
pub(super) use system::{user_presence_known, user_present};
