//! Windows implementation of the platform layer (experimental).
//!
//! It is compiled and type-checked in CI on `windows-latest`, and its pure
//! helpers are unit tested, but it has not been run on Windows hardware.
//!
//! | Submodule | What it does |
//! |---|---|
//! | `keys` | `WH_KEYBOARD_LL` hook on its own message-loop thread, with bound second keys |
//! | `chords` | the key hook's state machine: the trigger, chords, Esc, bound keys, a lost trigger key-up, session changes (standard library only; tested on the Mac) |
//! | `keymap` | a key's letter or digit and whether a bound key is swallowed (standard library only; tested on the Mac) |
//! | `presence` | whether the person is at the PC: the session's lock and connection state, the console display |
//! | `session` | the pure part of `presence` (standard library only; tested on the Mac) |
//! | `dpapi` | the Windows data protection API for the vault's one file (W24) |
//! | `sealed` | the vault file's format and its one-step write (standard library only; included by `vault.rs`, tested on the Mac) |
//! | `nmhost` | where Chrome finds FlowShip's native messaging host, and who may start it (standard library only; tested on the Mac) |
//! | `context` | foreground app, UI Automation focused element, caret fallback |
//! | `insert` | clipboard save/restore with history exclusion, `SendInput` Ctrl+V |
//! | `system` | permissions, `ms-settings:` pages, default browser |
//! | `overlay` | extended window styles for the bubble, bubble position, physical pixels in the cursor overlay's space, one cursor overlay per monitor |
//! | `util` | UTF-16 strings, registry reads, base64 |
//! | `engine` | the Swift helper's requests answered in process (sounds, voice, look, microphone) |
//! | `dsp`, `geometry`, `base64`, `answers` | pure helpers (standard library only; their tests also run on the Mac in check 9.1) |
//! | `playback` | audio output for sounds and the streamed voice, with time stretch |
//! | `sounds` | the interface sounds, synthesized like the Swift engine's |
//! | `consent` | FlowShip's own question before contacts, browser history and look (Windows asks nothing); a yes is kept, the user's no until the source is turned on again |
//! | `known` | installed apps, browser history files and contact names for what Flow knows |
//! | `look` | one window captured and read with on-device text recognition |
//! | `hardware` | memory, processor, graphics adapters, power and free space for the device setup (W37) |
//! | `specs` | the pure part of `hardware` (standard library only; tested on the Mac in check 9.1) |
//! | `rights` | when Windows keeps FlowShip from an app run as administrator (standard library only; tested on the Mac) |
//!
//! Paths to the `windows` crate are written `::windows::...` so they can never
//! be confused with this module, which shares the name.

mod answers;
mod base64;
mod chords;
pub(crate) mod consent;
pub(crate) mod context;
/// Only the vault's real store uses it, and that store does not exist in test builds.
#[cfg(not(test))]
pub(crate) mod dpapi;
mod dsp;
pub(crate) mod engine;
pub(crate) mod geometry;
pub(crate) mod hardware;
pub(crate) mod insert;
mod keymap;
pub(crate) mod keys;
pub(crate) mod known;
mod look;
pub(crate) mod nmhost;
mod overlay;
mod playback;
mod presence;
pub(crate) mod rights;
mod session;
mod sounds;
mod specs;
mod system;
pub(crate) mod util;

pub(super) use context::{capture_context, frontmost_app, read_focused_text};
pub(crate) use context::{front_window_frame, own_full_name};
pub(super) use insert::{copy_to_clipboard, insert_text, insert_text_only, replace_selection, take_out_text};
pub(super) use keys::{refresh_key_layout, set_bound_keys, set_capture_escape, set_trigger, start_key_listener};
pub(crate) use overlay::to_overlay_space;
pub(super) use overlay::{bubble_position, hide_overlay, make_overlay, pointer_location, set_overlay_interactive, show_overlay};
pub(crate) use overlay::{convert_visual, emit_visual, hide_other_overlays, show_other_overlays};
#[allow(unused_imports)]
pub(crate) use overlay::{indicator_position, queue_position};
pub(super) use presence::{user_presence_known, user_present};

/// Windows displays have no notch.
pub(super) fn main_screen_notch() -> Option<super::Notch> {
    None
}
pub(super) use system::{default_browser, fix_globe_key, globe_key_action, open_settings_pane, permission_state, request_permission};
