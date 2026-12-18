//! Check 9.2: the Windows parity table (idea 9).
//!
//! One row per function of the platform contract (`src/platform/mod.rs`),
//! per function of the see-and-act layer (`Platform` in `src/uia/mod.rs`),
//! and per product feature that is built per system. Each row names the file
//! and the function or marker that implements it on Windows.
//!
//! The test runs on any system (it reads the source; Windows code cannot run
//! on the build Mac) and fails when:
//! - a contract function or `Platform` method has no row (a new one was added
//!   to the contract without a Windows answer);
//! - a row is `Missing` ("not available on Windows");
//! - a `Done` row's file or function does not exist, or its body still answers
//!   "not supported" (`Unsupported(`, "unsupported", "not supported",
//!   `NotApplicable`, "not available", "for now", "not yet", `todo!`,
//!   `unimplemented!`, or `None` alone); comments do not count, line or block,
//!   and a function written only inside a comment does not exist;
//! - a `Done` row with an `=` marker finds it only in a comment (a
//!   commented-out line or a block comment);
//! - a `NotNeeded` row has no reason;
//! - a `NotYet` row (written but not connected, or not doing the work yet)
//!   does not say why and what it waits for;
//! - code built for Windows starts a process anywhere but `flowship_mcp::process`,
//!   the one place that gives it CREATE_NO_WINDOW (no console window over the
//!   person's work).
//!
//! `NotYet` rows are allowed in phase 1: they are the honest list of what is
//! open on Windows, and the owner reads them as such.
//!
//! Passing means every function has a Windows implementation that type-checks
//! (check 9.1); it does not mean it works. Everything Windows is "not verified
//! on hardware" until the windows-latest CI job and the hands-on list in
//! docs/flow-upgrade/owner-steps-windows.md have run.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Status {
    /// Implemented for Windows in `file`, in function `symbol` (or at `symbol`, a marker in the file).
    Done,
    /// Windows has no such thing; the reason says why (and what the user sees instead).
    NotNeeded(&'static str),
    /// Written but not connected, or not doing the work yet: why, and what it waits for.
    NotYet(&'static str),
    /// Not available on Windows yet.
    Missing,
}

#[derive(Clone, Copy, Debug)]
struct Row {
    /// Contract function, `Platform` method, or feature name.
    name: &'static str,
    /// Path under `apps/desktop/src-tauri` (or the repository root when it starts with `/`).
    file: &'static str,
    /// The function (`fn <symbol>` must exist) or, with a leading `=`, a text marker.
    symbol: &'static str,
    status: Status,
}

const fn done(name: &'static str, file: &'static str, symbol: &'static str) -> Row {
    Row { name, file, symbol, status: Status::Done }
}

const fn not_needed(name: &'static str, reason: &'static str) -> Row {
    Row { name, file: "", symbol: "", status: Status::NotNeeded(reason) }
}

const fn not_yet(name: &'static str, reason: &'static str) -> Row {
    Row { name, file: "", symbol: "", status: Status::NotYet(reason) }
}

#[allow(dead_code)]
const fn missing(name: &'static str) -> Row {
    Row { name, file: "", symbol: "", status: Status::Missing }
}

/// Every `pub fn` of `src/platform/mod.rs`.
const PLATFORM: &[Row] = &[
    done("start_key_listener", "src/platform/windows/keys.rs", "start_key_listener"),
    not_needed("accessibility_checks", "Windows has no Accessibility grant: the key hook and UI Automation need no permission, so there is nothing to log while waiting for one."),
    done("set_trigger", "src/platform/windows/keys.rs", "set_trigger"),
    done("set_capture_escape", "src/platform/windows/keys.rs", "set_capture_escape"),
    not_yet(
        "set_answer_front",
        "Tab and Esc answering the approval queue's top card is built on the Mac key tap only; on Windows the queue is answered by clicking its buttons. It waits for the WH_KEYBOARD_LL hook (windows/keys.rs, chords.rs) to read the front request and swallow Tab and Esc after the same guard (flowship_core::answer_keys).",
    ),
    not_yet(
        "set_answer_typing",
        "Goes with set_answer_front: while dictation records or the person types to Flow, Tab and Esc stay theirs. It waits for the same WH_KEYBOARD_LL hook work as keyboard answers on Windows.",
    ),
    not_yet(
        "set_emergency",
        "The emergency stop's taps are counted on the Mac key tap only; on Windows the stop is in the tray menu, and Settings says so. It waits for the WH_KEYBOARD_LL hook (windows/keys.rs) to feed flowship_core::emergency::Recognizer, which is platform-neutral.",
    ),
    not_yet("key_listener_running", "It says yes on Windows without asking the hook. Only the emergency stop's page reads it, after set_emergency is built there; it waits for that."),
    not_yet(
        "watch_system",
        "Nothing watches for an app that limits the computer on Windows (Assigned Access, a lockdown browser), so Flow does not pause for one. It waits for a documented way to tell, and for the Mac access page's Windows counterpart.",
    ),
    not_needed("secure_input", "Secure Event Input is a Mac feature; Windows has no mode in which an app hides typing from a low-level keyboard hook in the same session."),
    not_yet(
        "session_state",
        "On Windows it answers from user_present (locked or not) and takes the session for active; another user's session on the console waits for the Mac access page's Windows counterpart.",
    ),
    not_yet("signed", "How the app in front is signed is asked only during a controlled session, which Windows does not recognize yet (watch_system). It waits for that, then for WinVerifyTrust."),
    not_needed("proxy_for", "On Windows the HTTP client reads the system's HTTP and HTTPS proxy itself (reqwest's system-proxy, src/net.rs)."),
    done("clock_ms", "src/platform/mod.rs", "clock_ms"),
    done("capture_context", "src/platform/windows/context.rs", "capture_context"),
    done("read_focused_text", "src/platform/windows/context.rs", "read_focused_text"),
    done("frontmost_app", "src/platform/windows/context.rs", "frontmost_app"),
    done("default_browser", "src/platform/windows/system.rs", "default_browser"),
    done("insert_text", "src/platform/windows/insert.rs", "insert_text"),
    done("insert_text_only", "src/platform/windows/insert.rs", "insert_text_only"),
    done("replace_selection", "src/platform/windows/insert.rs", "replace_selection"),
    done("copy_to_clipboard", "src/platform/windows/insert.rs", "copy_to_clipboard"),
    not_yet(
        "take_out_text",
        "Undo of text Flow wrote by itself (Obvious mode, agent/write.rs), which writes on the Mac only: on Windows it answers no and the app's own Undo is the way. It waits for that writing on Windows, through the ValuePattern.",
    ),
    done("permission_state", "src/platform/windows/system.rs", "permission_state"),
    done("request_permission", "src/platform/windows/system.rs", "request_permission"),
    not_needed("globe_key_action", "PC keyboards have no Globe key; the default talk key is Ctrl + Win, which Windows does not use alone."),
    not_needed("fix_globe_key", "PC keyboards have no Globe key, so there is no Globe setting to change."),
    done("open_settings_pane", "src/platform/windows/system.rs", "open_settings_pane"),
    done("make_overlay", "src/platform/windows/overlay.rs", "make_overlay"),
    done("show_overlay", "src/platform/windows/overlay.rs", "show_overlay"),
    done("hide_overlay", "src/platform/windows/overlay.rs", "hide_overlay"),
    not_needed("haptic_taps", "The tap shapes are plain data, the same on every system; only playing them is per system (haptic)."),
    not_yet(
        "bring_back",
        "Bringing the person's app back to the front after a Watch task is built on macOS (NSRunningApplication activate). On Windows it waits for SetForegroundWindow with the foreground lock rules in platform/windows.rs and a hands-on test.",
    ),
    not_needed("on_main", "Windows has no AppKit main-thread rule, so the call runs inline there; nothing to build."),
    not_needed("clip_overlay", "PC displays have no camera notch and Windows keeps the agent overlay's own banner (Step 10), so there is no idle notch window to clip; the call does nothing there."),
    not_needed("haptic", "Windows precision touchpads have no haptic feedback API for apps; the notch's taps are a Mac Force Touch trackpad feature, and the call does nothing on Windows."),
    not_needed("main_screen_notch", "PC displays have no camera notch; the indicator sits at the top centre of the work area instead (indicator_position)."),
    done("set_overlay_interactive", "src/platform/windows/overlay.rs", "set_overlay_interactive"),
    not_yet(
        "window_list",
        "The window list for `flowship --layers`, a check that every overlay is above other apps. It reads the macOS window server; waits for Step 10 (Windows), which can walk the z-order with EnumWindows and read WS_EX_TOPMOST.",
    ),
    not_yet(
        "front_app",
        "The app in front, with its pid, for `flowship --layers`; frontmost_app already covers Flow's own use. Waits for Step 10 (Windows), which can use GetForegroundWindow and GetWindowThreadProcessId.",
    ),
    not_yet(
        "main_display",
        "The main display's bounds, so `flowship --layers` can name each FlowShip surface by where it sits. Waits for Step 10 (Windows), which can use the primary monitor's rectangle (MonitorFromPoint at 0,0).",
    ),
    not_yet(
        "main_display_hz",
        "The main display's refresh rate, printed by `flowship --fade-test` beside the frame timing of the Agent-mode fade, which is timed on the notch surface (macOS only). Waits for Step 10 (Windows), which can read dmDisplayFrequency from EnumDisplaySettings.",
    ),
    not_yet(
        "notch_screen",
        "The notch surface (notch.rs) is made on macOS only; on Windows the overlay keeps its banner and Ghost mode's indicator at the top centre. Waits for Step 10 (Windows): the work area's top centre as the surface's screen (indicator_position).",
    ),
    not_yet(
        "watch_notch_pointer",
        "Reports the pointer's moves near the notch surface, so it opens on hover and takes clicks only on its shape. The surface is macOS only; waits for Step 10 (Windows), which can use a low-level mouse hook (WH_MOUSE_LL) like the companion.",
    ),
    // The notch window's click-through: the same Windows call as set_overlay_interactive.
    done("set_notch_interactive", "src/platform/windows/overlay.rs", "set_overlay_interactive"),
    not_yet(
        "watch_pointer_moves",
        "Moves the pointer companion with the pointer; the companion is macOS only for now, so this waits for Step 10 (Windows), which can use a low-level mouse hook (WH_MOUSE_LL) while the companion shows.",
    ),
    not_yet(
        "watch_user_input",
        "Pauses Flow in Watch mode while the person moves the mouse, clicks, scrolls or types (converse.rs), only while a Watch task runs; on Windows it answers false and Flow does not pause for input. Waits for Step 10 (Windows), which can use low-level mouse and keyboard hooks (WH_MOUSE_LL, WH_KEYBOARD_LL) that skip FlowShip's own injected input (LLMHF_INJECTED with its tag).",
    ),
    not_yet(
        "watch_notch_clicks",
        "Closes the notch's panel on a mouse-down away from its shape, while the panel is open or its field has the keyboard. The surface is macOS only; waits for Step 10 (Windows), which can use a low-level mouse hook (WH_MOUSE_LL) for button-down messages while the panel is open.",
    ),
    not_yet(
        "watch_person_keys",
        "Hears the person's own key presses (Esc or any other), without taking them, while Flow's drawings are on screen, so typing or Esc clears them. Screen tasks, and so drawings, are macOS only for now; waits for Step 10 (Windows), which can use a low-level keyboard hook (WH_KEYBOARD_LL) that passes every key on and skips FlowShip's own injected input.",
    ),
    not_yet(
        "watch_person_clicks",
        "Hears the person's own mouse-downs, without taking them, while Flow's drawings are on screen, so a click anywhere but a drawing's close button clears them. Drawings are macOS only for now; waits for Step 10 (Windows), which can use a low-level mouse hook (WH_MOUSE_LL) that skips FlowShip's own injected input.",
    ),
    not_yet(
        "watch_drawings_pointer",
        "Reports the pointer's moves while Flow's drawings are on screen, so a drawing's close button shows when the pointer comes near and the overlay takes the click only on it. Drawings are macOS only for now; waits for Step 10 (Windows), which can use a low-level mouse hook (WH_MOUSE_LL).",
    ),
    not_yet(
        "on_notch_resign_key",
        "Ends typing in the notch's field when its panel stops being the key window. The surface is macOS only; waits for Step 10 (Windows), which can watch WM_KILLFOCUS or EVENT_SYSTEM_FOREGROUND for the surface's window.",
    ),
    not_yet(
        "on_person_away",
        "Closes the notch's panel when another app comes forward, the desktop changes or the session locks; the surface is macOS only, so this waits for Step 10 (Windows), which can use SetWinEventHook(EVENT_SYSTEM_FOREGROUND) and WTSRegisterSessionNotification.",
    ),
    not_yet("on_screens_changed", "Display changes for the notch surface, which is macOS only; waits for Step 10 (Windows), which can listen for WM_DISPLAYCHANGE."),
    // Moves and sizes in one step on macOS; elsewhere set_position and set_size, the calls every other window uses.
    done("place_overlay", "src/platform/mod.rs", "place_overlay"),
    not_yet(
        "set_overlay_typing",
        "Tell Flow's note box on the overlay needs the overlay to take the keyboard without becoming the foreground window; on Windows set_overlay_typing answers false for now, and Tell Flow brings up the Agent screen's note box instead. Waits for a no-activate overlay that can take key input (WS_EX_NOACTIVATE with a focused child), tested on Windows hardware.",
    ),
    not_needed("give_back_overlay_typing", "On Windows the overlay never takes the keyboard (set_overlay_typing answers false and Tell Flow uses the Agent screen), so there is nothing to give back."),
    // The bubble's click-through: the same Windows call as set_overlay_interactive.
    done("set_bubble_interactive", "src/platform/windows/overlay.rs", "set_overlay_interactive"),
    not_needed(
        "overlay_takes_clicks",
        "macOS reads this flag to tell whether its overlay answers a hit test; on Windows WindowFromPoint already skips the overlay while it lets clicks through, so visible_at needs no flag.",
    ),
    done("pointer_location", "src/platform/windows/overlay.rs", "pointer_location"),
    done("bubble_position", "src/platform/windows/overlay.rs", "bubble_position"),
    done("user_present", "src/platform/windows/presence.rs", "user_present"),
    done("user_presence_known", "src/platform/windows/presence.rs", "user_presence_known"),
    not_needed(
        "refresh_key_layout",
        "A macOS key event carries only the key's position, so the Mac reads its layout table again. Windows translates every key with the layout of the app that has the focus before the key hook sees it, so a bound key's letter (keymap::identity) already follows a layout switch from the next key; there is no table to read again.",
    ),
    // set_bound_keys takes letters and digits only. That is the shell's contract, not a narrowing: platform/mod.rs
    // says "The second keys that start a function with the trigger (letters and digits, lowercase).", and
    // flowship_core::bindings::Chord::With, the settings editor (chordFor, /^[a-z0-9]$/) and the Mac (key_bit)
    // allow nothing else. Part A's name-based API (F-keys, named keys) is gone with it.
    done("set_bound_keys", "src/platform/windows/keys.rs", "set_bound_keys"),
];

/// Every method of the see-and-act `Platform` trait (`src/uia/mod.rs`).
const SEE_AND_ACT: &[Row] = &[
    not_yet(
        "select",
        "Selecting a row in a list, table or sidebar is built on macOS Accessibility (AXSelected / AXSelectedRows). On Windows it waits for UI Automation's SelectionItemPattern.Select in uia/windows.rs and a hands-on test with File Explorer and Settings.",
    ),
    not_yet(
        "hold_modifiers",
        "Holding Shift, Command, Option or Control on Flow's own clicks is built on the Mac's per-app events. On Windows it waits for per-window modifier flags on the posted mouse messages in uia/windows.rs and a hands-on test.",
    ),
    done("trusted", "src/uia/windows.rs", "trusted"),
    done("front_app", "src/uia/windows.rs", "front_app"),
    done("find_app", "src/uia/windows.rs", "find_app"),
    not_needed("prepare", "Chromium and Electron build their UI Automation tree for any client that asks; Windows has no switch like macOS's AXEnhancedUserInterface to turn on first."),
    done("front_window", "src/uia/windows.rs", "front_window"),
    done("same", "src/uia/windows.rs", "same"),
    done("hash", "src/uia/windows.rs", "hash"),
    done("walk", "src/uia/windows.rs", "walk"),
    done("read", "src/uia/windows.rs", "read"),
    done("context", "src/uia/windows.rs", "context"),
    done("focused", "src/uia/windows.rs", "focused"),
    done("perform", "src/uia/windows.rs", "perform"),
    done("set_value", "src/uia/windows.rs", "set_value"),
    done("pick", "src/uia/windows.rs", "pick"),
    done("focus", "src/uia/windows.rs", "focus"),
    done("menu_item", "src/uia/windows.rs", "menu_item"),
    done("insert", "src/uia/windows.rs", "insert"),
    done("key", "src/uia/windows.rs", "key"),
    done("scroll", "src/uia/windows.rs", "scroll"),
    done("secure_input", "src/uia/windows.rs", "secure_input"),
    done("is_front", "src/uia/windows.rs", "is_front"),
    done("activate", "src/uia/windows.rs", "activate"),
    done("visible_at", "src/uia/windows.rs", "visible_at"),
    done("tabs", "src/uia/windows.rs", "tabs"),
    done("raise_window_of", "src/uia/windows.rs", "raise_window_of"),
    done("parent", "src/uia/windows.rs", "parent"),
    not_yet(
        "in_web",
        "Choosing in a dropdown tells a web page's select and a page's own dropdown from an app's pop-up by it (choose_option). The default answers no, so on Windows every pop-up is chosen the way an app's is: opened, and its item pressed. It waits for an element's Chromium or WebView document ancestor to be looked for here.",
    ),
    not_yet(
        "type_keys",
        "Typing key by key with a person's rhythm, and math for an editor (type with math: true). The default says Flow cannot type key by key on this system yet, so math typing is refused on Windows with that message and other typing goes in as before; a web select is chosen by its opened list. It waits for SendInput of each character with its virtual key here.",
    ),
    not_yet(
        "menu_shortcut",
        "Ghost mode tells an editing menu command by its menu, its name and its shortcut (builder-ghost, decision L30). The default answers that there is none, so on Windows a command is told by its names only. It waits for the accelerator text of classic menu items (after the tab in the item's title) to be read here.",
    ),
    not_yet(
        "input_idle",
        "Ghost mode's idle pause (builder-ghost, idea 3). Windows gives one time for every kind of input (GetLastInputInfo), pointer moves and FlowShip's own keys included, so the default answers that it cannot tell, and Ghost mode on Windows goes on only when the user switches apps or presses Use it now. It waits for a low-level input hook that leaves FlowShip's own input out.",
    ),
    not_yet(
        "windows",
        "Ghost mode tells a window the run opened from one that was already open by the app's window list before and after File > New (builder-ghost, decision L36). The default answers that it cannot list them, so on Windows no window is taken as the run's own: a menu command that acts on a window is then refused unless the window holds a field the run typed into. It waits for the app's top-level windows to be returned here.",
    ),
    not_yet(
        "element_at",
        "Flow's own pointer (click_at, drag, scroll_at, hover) judges each point by the element under it. The default answers that it cannot tell, so on Windows every pointer action is refused before anything is asked, and Flow acts by element id as before. It waits for UI Automation's ElementFromPoint, limited to the target app's process, here.",
    ),
    not_yet(
        "pointer",
        "Flow's own cursor sends its clicks, drags and scrolls here, to the target app only: the person's pointer never moves. The default says Flow cannot use its own cursor on this system yet, and nothing reaches it on Windows because element_at refuses first. It waits for PostMessage of mouse messages to the target window, with FlowShip's own tag, here.",
    ),
    not_yet(
        "pointer_location",
        "Watch mode notices the person moving their own pointer while Flow's cursor is on its way, and then does not act. The default answers that it cannot tell, so that check is skipped; nothing reaches it on Windows yet because element_at refuses first. It waits for GetCursorPos here.",
    ),
    not_yet(
        "web_pointer",
        "A drawing in a web page that ignores events sent to the app gets the click from the page's own script (Safari's do JavaScript on the Mac). The default says Flow cannot run a page's script in this browser, so the next route is tried; nothing reaches it on Windows yet because element_at refuses first, and Chrome pages go through the FlowShip extension's browser tools on both systems. It waits for a WebView2 or Edge page's ExecuteScript here.",
    ),
    not_yet(
        "real_pointer",
        "The real pointer for a moment when an app ignores every other way (Watch mode only, the person's pointer still, and back at once). The default says Flow cannot use the pointer on this system, so Flow says plainly that nothing changed; nothing reaches it on Windows yet because element_at refuses first. It waits for SetCursorPos and SendInput of the press, tagged with FlowShip's dwExtraInfo, here.",
    ),
    not_yet(
        "pointer_still",
        "How long the person's pointer has been still, before Flow borrows it. The default answers that it cannot tell, so the real pointer is never used on Windows. It waits for a low-level mouse hook's last untagged move here.",
    ),
    not_yet(
        "reduce_motion",
        "Flow's cursor jumps instead of gliding when the person asked the system to reduce motion. The default answers no, so on Windows the cursor glides on the overlay as before, which honours the setting itself in the page. It waits for SPI_GETCLIENTAREAANIMATION to be read here.",
    ),
    not_yet(
        "window_of",
        "Ghost mode's check that an element is in the window in front of its app (builder-ghost, idea 3). The default answers that it cannot tell, so the check passes; on Windows `focus` already refuses anything outside the window in front. It waits for the element's top-level window to be returned here.",
    ),
];

/// Product features that are built per system.
const FEATURES: &[Row] = &[
    // The key hook's state machine moved to chords.rs (standard library only, tested on the Mac) in the B1 review.
    done("talk key and chords (hold, latch, command, Esc)", "src/platform/windows/chords.rs", "decide"),
    done("bound second keys: a key's letter or digit, swallowed only while the trigger is held", "src/platform/windows/keymap.rs", "bound_down"),
    done("bound second keys: the key hook reports KeyEvent::BoundWithTrigger", "src/platform/windows/keys.rs", "=Chord::Bound(key) => KeyEvent::BoundWithTrigger(key)"),
    done("bound second keys: swallowed with their key-up, also after the trigger is let go (pure, tested on the Mac)", "src/platform/windows/chords.rs", "=out.push(Chord::Bound(key))"),
    not_needed(
        "bound second keys: F-keys and named keys",
        "The contract is letters and digits (platform/mod.rs: \"The second keys that start a function with the trigger (letters and digits, lowercase).\"); flowship_core::bindings, the settings editor and the Mac accept nothing else, so Windows accepts the same set.",
    ),
    done("a trigger key-up the hook never saw (another hook, the secure desktop) closes the press at the next key", "src/platform/windows/chords.rs", "trigger_let_go"),
    done("a session change (lock, switch, Remote Desktop) closes an open trigger press", "src/platform/windows/keys.rs", "session_proc"),
    done("a key-down that reaches the app clears an old swallow of its key-up", "src/platform/windows/chords.rs", "=self.swallow_up[(code & 0xFF) as usize] = false"),
    done(
        "with Right Alt as the trigger, Settings says AltGr characters are not typed while a key is bound",
        "/apps/desktop/src/routes/main/trigger-bindings.tsx",
        "=altGrNote(windows, settings?.pushKey)",
    ),
    done("the wake word listener stops while the PC is locked, switched to another account, or its screen is off", "src/platform/windows/session.rs", "present"),
    done("the wake word stays off on a Windows older than 10, where the lock flag reads the other way round", "src/platform/windows/session.rs", "lock_flag_readable"),
    done("microphone capture", "src/speech.rs", "=mod win_capture"),
    done("on-device speech models (Parakeet, Whisper)", "src/speech.rs", "=cfg(all(target_os = \"windows\", feature = \"open-asr\"))"),
    done("page address in the field context (Smart mode)", "src/platform/windows/context.rs", "browser_address"),
    done("store apps named by the app, not ApplicationFrameHost", "src/platform/windows/context.rs", "real_app_pid"),
    done("text insertion with clipboard restore", "src/platform/windows/insert.rs", "paste"),
    done("permissions and the onboarding permission step", "src/platform/windows/system.rs", "microphone_from_consent"),
    done("speech bubble", "src/platform/windows/overlay.rs", "apply_styles"),
    not_yet("top-centre indicator position", "indicator_position is written and tested but has no caller: waits for builder-ghost's indicator window and a contract function for its position."),
    not_yet("right-edge approval queue position", "queue_position is written and tested but has no caller: waits for builder-ghost's queue window and a contract function for its position."),
    done("Flow MCP transport (per-user named pipe, app side)", "src/mcp/pipe.rs", "listen"),
    done("Flow MCP transport (per-user named pipe, bridge side)", "/crates/flowship-mcp/src/winpipe.rs", "connect"),
    done("see and act on other apps (UI Automation)", "src/uia/windows.rs", "=impl Platform for Win"),
    not_yet(
        "look: window capture with on-device text recognition",
        "Written and connected (platform/windows/look.rs) behind the same shared step as the Mac (uia::Uia::look: the same element resolution, and a password box is drawn by its app as dots, so text recognition reads no secret; reading values goes through the same password rules, IsPassword being AXSecureTextField, W12). It runs only after the user's yes, asked through the approval queue, which still answers no: waits for builder-ghost's queue (idea 4, part B2).",
    ),
    done("interface sounds", "src/platform/windows/playback.rs", "play_named"),
    done("Flow's spoken replies (Phonon voice playback with pace)", "src/platform/windows/playback.rs", "voice_chunk"),
    done("the Swift helper's requests (sounds, voice, look, microphone)", "src/engine.rs", "native"),
    done("front window frame for Flow's cursor", "src/platform/windows/context.rs", "front_window_frame"),
    done("Flow's cursor, ring and banner clicks on the main monitor at any scaling (physical pixels into the overlay's space)", "src/platform/windows/overlay.rs", "to_overlay_space"),
    done("every cursor and frame the see-and-act layer hands to the overlay goes through the conversion", "src/uia/windows.rs", "overlay_visual"),
    done("Flow's cursor and ring on a monitor other than the main one (one overlay per monitor)", "src/platform/windows/overlay.rs", "show_other_overlays"),
    done("each monitor's overlay gets the picture in its own pixels", "src/platform/windows/overlay.rs", "emit_for"),
    done("another monitor's overlay keeps only its own pictures and has no banner", "/apps/desktop/src/components/agent-overlay.tsx", "=meantFor(visual, OWN_SCREEN)"),
    not_yet(
        "Ghost mode: typing into a named field of a background app",
        "Typing by element id asks the field to take the focus first, and on Windows that would bring the app forward, so Ghost mode refuses it; Ghost covers typing only into the focused classic edit control of a background app (no element named). Skipping the focus for a classic, non-password edit control needs a change to the shared typing step in uia/mod.rs, which builder-ghost's Ghost mode work rewrites. Waits for: builder-ghost's Ghost typing (idea 3) to merge, then that change and a hands-on test.",
    ),
    not_yet(
        "keeping the user's no for contacts and browser history across restarts",
        "Built and tested (platform/windows/answers.rs, consent.rs): a no stops rescans for the rest of the run, and a kept no lasts until People or Sites is turned on again. But the contract's approvals::ask cannot tell the user's no from a withdrawn request or the stub, so today every no lasts one run. Waits for: builder-ghost's Answer.by_user in the approvals contract (consent::ask_user is the one place to use it).",
    ),
    done("the account's full name", "src/platform/windows/context.rs", "own_full_name"),
    done("installed apps for what Flow knows", "src/platform/windows/known.rs", "app_roots"),
    not_yet(
        "browser history for what Flow knows",
        "Written and connected (known.rs, knowledge/scan.rs: the browsers' own history files under %LOCALAPPDATA% and %APPDATA%), but Windows has no prompt of its own for them, so FlowShip reads them only after the user's yes through the approval queue, which still answers no: waits for builder-ghost's queue (idea 4, part B2).",
    ),
    not_yet(
        "contact names for what Flow knows",
        "Written and connected (known.rs, knowledge/contacts.rs: the Windows Contacts folder's .contact files, the only contacts a desktop app can read without an app package), but read only after the user's yes through the approval queue, which still answers no: waits for builder-ghost's queue (idea 4, part B2).",
    ),
    done("asking first on Windows (contacts, history, look)", "src/platform/windows/consent.rs", "ask_once"),
    done("voice worker sidecar found and started (Phonon voices)", "src/voice/phonon.rs", "worker_binary"),
    done("Flow MCP bridge sidecar found for client setup", "src/mcp/mod.rs", "server_path"),
    done("Flow MCP client setup on Windows (Claude Code and Codex): the home folder from USERPROFILE, the same file names under it", "/crates/flowship-mcp/src/install.rs", "home_from"),
    done("Flow MCP client setup on Windows: claude.exe or claude.cmd found on PATH with PATHEXT", "/crates/flowship-mcp/src/install.rs", "find_in"),
    done(
        "Flow MCP client setup on Windows: the person's own install folders first, PATH folders only inside the profile or the program folders",
        "/crates/flowship-mcp/src/install.rs",
        "windows_search_dirs",
    ),
    done("Flow MCP client setup on Windows: a batch file gets only arguments that reach it unchanged", "/crates/flowship-mcp/src/install.rs", "batch_safe"),
    not_yet(
        "Flow MCP client setup on Windows: Claude Desktop",
        "Refused on Windows with the lines to add by hand (install::Env::cannot_set_up): the documentation in this repository gives Claude Desktop's config folder for macOS only (docs/mcp.md, docs/research/notes/plugin-submission-anthropic.md), so FlowShip does not guess where Windows keeps claude_desktop_config.json and writes nothing. Waits for: Claude Desktop's own documentation of its Windows config folder (look it up), then the owner step \"MCP setup on Windows\" on a PC.",
    ),
    not_yet(
        "language model worker (dictation polish, Flow's on-device model)",
        "Built for Windows with llama.cpp on the processor (flowship-llm's windows-cpu feature, build.rs) and shipped, but FlowShip does not start it on Windows (llm::RUNS_HERE), polish stays off there, and the screens say the model does not run yet. It has never been compiled: the windows-latest CI job is its first build (tests/windows_llm_worker.rs). Waits for: that job, then the owner step \"Flow's language model worker\" in docs/flow-upgrade/owner-steps-windows.md (run the shipped worker with Qwen3 1.7B and time a polish), then turning it on for Windows.",
    ),
    done("language model worker: a Windows build that starts llama.cpp (first proved by the CI job)", "tests/windows_llm_worker.rs", "windows_llm_worker_starts_llama_cpp_and_answers"),
    done("the Windows workers need no Visual C++ runtime on the PC", "build.rs", "=crt-static"),
    done("sidecars built for Windows targets", "build.rs", "=target_os_is_windows"),
    not_yet(
        "installer (NSIS, per user) and updater artifacts",
        "Configured in tauri.conf.json and tauri.windows.conf.json (check 9.3; only the NSIS installer on Windows, the signed installer as the updater artifact), never built: waits for the release job on windows-latest, an owner step.",
    ),
    done("updates: the signed installer from the manifest's nsis entry, judged with the same rules and keys", "src/updater.rs", "run_windows_installer"),
    done("updates: the verified installer is held unchanged and started per user, passive, then FlowShip starts again", "src/updater/windows.rs", "start"),
    done("updates: a helper another app runs (the Flow MCP bridge) does not block the install", "src/updater/windows.rs", "set_helpers_aside"),
    done("updates: Reload to update says what Windows does, and Dev and Stable switch as on the Mac", "/apps/desktop/src/routes/main/update-dialog.tsx", "=reloadWords(onWindows(), brand.name)"),
    not_yet(
        "updates: going back by itself when the new version does not start",
        "The NSIS installer replaces FlowShip in place and keeps no copy, and the Mac's watchdog swaps app bundles, which Windows does not have. The Reload dialog says so before Reload. Waits for: a Windows rollback design (keep the old install folder beside the new one and a watchdog that puts it back), which needs a Windows PC to build and test, and the owner's hands-on update test first.",
    ),
    done("account: Google sign-in in the system browser and the answer on 127.0.0.1", "src/account.rs", "wait_for_callback"),
    done("account and keys: the vault's one item, a file in %LOCALAPPDATA% protected for the current user (W24)", "src/vault.rs", "=read_sealed(&windows_file()?)"),
    done("the vault file: the container's format and a one-step write, with no size cap", "src/platform/windows/sealed.rs", "unseal"),
    done("the vault file is protected with DPAPI for the current user only, without a prompt", "src/platform/windows/dpapi.rs", "protect"),
    done("keys an earlier build kept one per provider in Credential Manager move into the vault by the Mac's rules", "src/vault.rs", "credential_manager_key"),
    done("Premium requests and the pacing waits", "src/code/premium.rs", "post"),
    done("screen tasks: the prompt names the PC, UI Automation and Ctrl+Z on Windows", "src/agent/task.rs", "system_prompt_for"),
    done("screen tasks: FlowShip's own window is recognised in front by its program's path", "src/agent/task.rs", "flowship_in_front"),
    not_yet(
        "Ghost mode: opening an app minimized instead of refusing",
        "Opening an app in Ghost mode on Windows is refused until the owner step \"minimized open on a PC\" passes: `start /MIN` is only a request (an app that already runs usually brings its window forward, and Store apps ignore it), so Ghost mode refuses open.app and Flow MCP's open of an app with one sentence that says to switch to Watch mode. Waits for: the owner step \"minimized open on a PC\" in docs/flow-upgrade/owner-steps-windows.md; only if nothing comes forward is the refusal lifted.",
    ),
    done("Ghost mode: a task never opens a page, Settings or an app over the person's work (refused with the way out)", "src/agent/tools.rs", "ghost_open_refusal"),
    done("no program FlowShip starts opens a console window (CREATE_NO_WINDOW)", "/crates/flowship-mcp/src/process.rs", "console_flags"),
    not_yet(
        "Ghost mode: opening a web page or Settings minimized instead of refusing",
        "On Windows the browser or Settings comes to the front when asked to open a page, and the person's next words would go into it, so Ghost mode refuses open.url, browser.open_tab, handoff.install, open.settings and Flow MCP's open of a page or Settings with one sentence that says to switch to Watch mode. Waits for: the owner step \"Ghost mode on Windows\" that tries opening a page minimized (Start-Process -WindowStyle Minimized) in Edge and Chrome while typing elsewhere; only if nothing comes forward is the refusal lifted.",
    ),
    not_yet(
        "browser tools (Chrome extension) in Ghost mode",
        "The extension's own open makes a background tab (chrome.tabs.create with active false) and never focuses Chrome, the same script on both systems, so in a running Chrome that path needs nothing per system, and the Windows connection is now written (rows below). With no Chrome window open, the extension makes one with focused false, which Windows may still bring forward. Waits for: the owner step \"Chrome extension on Windows\" (both cases, typing in Notepad meanwhile).",
    ),
    done("Chrome native messaging host registered per user: the HKCU key names the manifest in %LOCALAPPDATA%\\FlowShip", "src/mcp/chrome_pipe.rs", "register"),
    done("Chrome host's registry key and manifest location (pure, tested on the Mac)", "src/platform/windows/nmhost.rs", "registry_key"),
    done("Chrome connection over the per-user named pipe, app side (DACL for the user, no remote clients, same user)", "src/mcp/chrome_pipe.rs", "listen"),
    done("Chrome connection over the per-user named pipe, host side (FlowShip's own process, this user, at least its rights)", "/crates/flowship-mcp/src/chrome.rs", "connect_pipe"),
    done("the Chrome pipe lets in only FlowShip's own host, started by Chrome", "src/mcp/chrome_pipe.rs", "is_chrome_host"),
    done("a Chrome host is let in only where a peer check exists, and only when it passes", "src/mcp/browser.rs", "let_host_in"),
    done("device setup: memory, processor name and cores, system version", "src/platform/windows/hardware.rs", "machine"),
    done("device setup: graphics adapters and the memory of a graphics card", "src/platform/windows/hardware.rs", "adapters"),
    done("device setup: plugged in or on battery", "src/platform/windows/hardware.rs", "power"),
    done("device setup: free space where the models are kept", "src/platform/windows/hardware.rs", "free_disk_gb"),
    done("device setup and Performance: the language model is said not to run and is never offered", "src/device.rs", "shown_figures"),
    done("an app run as administrator is refused in plain words", "src/platform/windows/rights.rs", "blocked_by_elevation"),
    done("the move out of the roaming folder never puts a log next to another database", "src/paths.rs", "core_to_move"),
    not_needed("Apple speech and file transcription", "Apple speech exists only on macOS; FlowShip's default on every system is an open on-device model (D74), which Windows runs."),
    not_needed(
        "the Swift engine sidecar",
        "Its jobs are done in process on Windows: microphone (cpal), sounds and voice (cpal output), look and text recognition (PrintWindow and Windows.Media.Ocr).",
    ),
    not_needed("Globe key setting in onboarding", "PC keyboards have no Globe key."),
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(file: &str) -> Option<String> {
    let path = match file.strip_prefix('/') {
        Some(from_repo) => root().join("../../..").join(from_repo),
        None => root().join(file),
    };
    std::fs::read_to_string(&path).ok()
}

/// The text of `fn name`'s body (from the `fn` to its closing brace), if any. Call it on code
/// (`without_comments`), so a function written only inside a comment is not found.
fn body_of<'a>(source: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("fn {name}");
    let mut from = 0;
    while let Some(at) = source[from..].find(&needle) {
        let start = from + at;
        let after = source[start + needle.len()..].chars().next();
        from = start + needle.len();
        if !matches!(after, Some('(') | Some('<')) {
            continue;
        }
        let open = start + source[start..].find('{')?;
        // A declaration ending in ';' before any '{' has no body (a trait item).
        if source[start..open].contains(';') {
            continue;
        }
        let mut depth = 0usize;
        for (i, c) in source[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&source[start..=open + i]);
                    }
                }
                _ => {}
            }
        }
        return None;
    }
    None
}

/// The `pub fn` names of a file, outside its tests.
fn pub_fns(source: &str) -> Vec<String> {
    let code = source.split("#[cfg(test)]").next().unwrap_or(source);
    code.lines().filter_map(|l| l.trim_start().strip_prefix("pub fn ").map(|r| r.split(['(', '<']).next().unwrap_or("").to_string())).collect()
}

/// The method names of `pub trait Platform` in the see-and-act layer.
fn trait_fns(source: &str) -> Vec<String> {
    let start = source.find("pub trait Platform").expect("the Platform trait");
    let body = &source[start..];
    let end = body.find("\n}\n").expect("end of the Platform trait");
    body[..end].lines().filter_map(|l| l.trim_start().strip_prefix("fn ").map(|r| r.split(['(', '<']).next().unwrap_or("").to_string())).collect()
}

fn problems(rows: &[Row]) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows {
        match row.status {
            Status::Missing => out.push(format!("{}: not available on Windows", row.name)),
            Status::NotNeeded(reason) if reason.trim().len() < 20 => out.push(format!("{}: says not needed without a reason", row.name)),
            Status::NotNeeded(_) => {}
            Status::NotYet(reason) if reason.trim().len() < 40 || !(reason.contains("waits for") || reason.contains("Waits for")) => {
                out.push(format!("{}: says not yet without why and what it waits for", row.name))
            }
            Status::NotYet(_) => {}
            Status::Done => match read(row.file) {
                None => out.push(format!("{}: {} does not exist", row.name, row.file)),
                Some(source) => out.extend(done_problem(row, &source)),
            },
        }
    }
    out
}

/// Markers of code that answers "not supported" (matched without case).
const SAYS_NO: &[&str] = &["unsupported", "not supported", "notapplicable", "not available", "for now", "not yet", "todo!", "unimplemented!"];

/// `source` without its comments: line comments (`//`, `///`, `//!`) to the end of the line, and block
/// comments (`/* */`, nested, doc ones too). Strings, raw strings and character literals are kept as they
/// are, so a "//" or "/*" inside a string starts nothing and a refusal written in a string still counts.
/// Line breaks are kept, so the lines of what remains are the code's lines.
fn without_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    let at = |i: usize| chars.get(i).copied();
    while i < chars.len() {
        let c = chars[i];
        match (c, at(i + 1)) {
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                let mut depth = 0usize;
                while i < chars.len() {
                    match (chars[i], at(i + 1)) {
                        ('/', Some('*')) => {
                            depth += 1;
                            i += 2;
                        }
                        ('*', Some('/')) => {
                            depth -= 1;
                            i += 2;
                            if depth == 0 {
                                break;
                            }
                        }
                        ('\n', _) => {
                            out.push('\n');
                            i += 1;
                        }
                        _ => i += 1,
                    }
                }
            }
            ('r', Some('"' | '#')) if !at(i.wrapping_sub(1)).is_some_and(|p| p.is_alphanumeric() || p == '_') => {
                // A raw string: r"..." or r#"..."#, ending at the quote followed by as many hashes.
                let start = i;
                i += 1;
                let mut hashes = 0;
                while at(i) == Some('#') {
                    hashes += 1;
                    i += 1;
                }
                if at(i) != Some('"') {
                    out.extend(&chars[start..i]);
                    continue;
                }
                i += 1;
                while i < chars.len() && !(chars[i] == '"' && (0..hashes).all(|k| at(i + 1 + k) == Some('#'))) {
                    i += 1;
                }
                i = (i + 1 + hashes).min(chars.len());
                out.extend(&chars[start..i]);
            }
            ('"', _) => {
                let start = i;
                i += 1;
                while i < chars.len() && chars[i] != '"' {
                    i += if chars[i] == '\\' { 2 } else { 1 };
                }
                i = (i + 1).min(chars.len());
                out.extend(&chars[start..i]);
            }
            ('\'', _) => {
                // A character literal ('a', '\n', '\'', '"'), or a lifetime ('a), which has no closing quote.
                let end = if at(i + 1) == Some('\\') { (i + 3..chars.len().min(i + 13)).find(|&k| chars[k] == '\'') } else { (at(i + 2) == Some('\'')).then_some(i + 2) };
                let end = end.map_or(i + 1, |e| e + 1);
                out.extend(&chars[i..end]);
                i = end;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The lines of `source` that are code, not comments.
fn code_lines(source: &str) -> String {
    without_comments(source)
}

/// What is wrong with a `Done` row, given its file's text.
fn done_problem(row: &Row, source: &str) -> Option<String> {
    let source = &without_comments(source);
    // A marker only proves that a piece of text is there: never in a comment.
    if let Some(marker) = row.symbol.strip_prefix('=') {
        return (!code_lines(source).contains(marker)).then(|| format!("{}: {} has no \"{marker}\" outside comments", row.name, row.file));
    }
    let Some(body) = body_of(source, row.symbol) else { return Some(format!("{}: {} has no fn {}", row.name, row.file, row.symbol)) };
    let code = code_lines(body);
    let only_none = code.lines().filter(|l| !l.trim().is_empty()).count() <= 3 && code.contains("None");
    let lower = code.to_lowercase();
    let says_no = SAYS_NO.iter().any(|w| lower.contains(w));
    (says_no || (only_none && row.file.contains("windows"))).then(|| format!("{}: fn {} in {} still answers \"not supported\"", row.name, row.symbol, row.file))
}

#[test]
fn windows_parity_lists_every_platform_function() {
    let contract = std::fs::read_to_string(root().join("src/platform/mod.rs")).unwrap();
    let listed: Vec<&str> = PLATFORM.iter().map(|r| r.name).collect();
    let unlisted: Vec<String> = pub_fns(&contract).into_iter().filter(|f| !listed.contains(&f.as_str())).collect();
    assert!(unlisted.is_empty(), "platform functions with no Windows row: {unlisted:?}");
}

#[test]
fn windows_parity_lists_every_see_and_act_function() {
    let uia = std::fs::read_to_string(root().join("src/uia/mod.rs")).unwrap();
    let listed: Vec<&str> = SEE_AND_ACT.iter().map(|r| r.name).collect();
    let unlisted: Vec<String> = trait_fns(&uia).into_iter().filter(|f| !listed.contains(&f.as_str())).collect();
    assert!(unlisted.is_empty(), "see-and-act methods with no Windows row: {unlisted:?}");
}

#[test]
fn windows_parity_has_no_gaps() {
    let all: Vec<Row> = PLATFORM.iter().chain(SEE_AND_ACT).chain(FEATURES).copied().collect();
    let found = problems(&all);
    assert!(found.is_empty(), "Windows parity gaps ({}):\n{}", found.len(), found.join("\n"));
}

#[test]
fn windows_parity_reader_finds_bodies() {
    let source = "trait T { fn a(&self); }\nfn a() -> u8 { if true { 1 } else { 2 } }\nfn ab() {}\n";
    assert_eq!(body_of(source, "a"), Some("fn a() -> u8 { if true { 1 } else { 2 } }"));
    assert_eq!(body_of(source, "ab"), Some("fn ab() {}"));
    assert_eq!(body_of(source, "zz"), None);
    let rows = [missing("x"), not_needed("y", "short"), done("z", "Cargo.toml", "=[package]"), not_yet("w", "later"), not_yet("v", "Written, not called anywhere yet: waits for the queue window.")];
    assert_eq!(problems(&rows).len(), 3);
    assert!(Path::new(&root()).join("Cargo.toml").is_file());
}

#[test]
fn windows_parity_reader_catches_every_marker() {
    let row = done("feature", "src/platform/windows/x.rs", "f");
    let bodies = [
        "fn f() -> Result<(), PlatformError> {\n    Err(PlatformError::Unsupported(\"look\"))\n}\n",
        "fn f() -> GlobeAction {\n    GlobeAction::NotApplicable\n}\n",
        "fn f() -> Result<(), String> {\n    Err(\"That is not available on Windows.\".into())\n}\n",
        "fn f() -> bool {\n    log::info!(\"off for now\");\n    false\n}\n",
        "fn f() -> Result<(), String> {\n    Err(\"Not yet on this PC.\".into())\n}\n",
        "fn f() -> Result<(), String> {\n    Err(\"Looking is not supported on Windows.\".into())\n}\n",
        "fn f() -> Option<u8> {\n    None\n}\n",
    ];
    for body in bodies {
        assert!(done_problem(&row, body).is_some(), "not caught:\n{body}");
    }
    // A comment that mentions a marker is not code that answers no.
    let fine = "fn f() -> u8 {\n    // Was \"not supported\" before idea 9.\n    let a = 1;\n    let b = 2;\n    a + b\n}\n";
    assert_eq!(done_problem(&row, fine), None);
    // A body that is still to be written (W41).
    for body in [
        "fn f() -> u8 {\n    todo!()\n}\n",
        "fn f() -> u8 {\n    let _x = 1;\n    unimplemented!(\"look on Windows\")\n}\n",
        "fn f() -> u8 {\n    let a = 1;\n    let b = 2;\n    let c = 3;\n    if a > b { TODO!() } else { c }\n}\n",
    ] {
        assert!(done_problem(&row, body).is_some(), "not caught:\n{body}");
    }
    // A marker in a block comment is no answer either, nested or not.
    let in_block = "fn f() -> u8 {\n    /* Was \"not supported\".\n       /* todo!() */ still a comment */\n    let a = 1;\n    let b = 2;\n    a + b\n}\n";
    assert_eq!(done_problem(&row, in_block), None);
}

#[test]
fn windows_parity_block_comments_prove_nothing() {
    // A function written only inside a block comment does not exist.
    let row = done("feature", "src/platform/windows/x.rs", "f");
    let hidden = "/*\nfn f() -> u8 {\n    let a = 1;\n    let b = 2;\n    a + b\n}\n*/\nfn g() {}\n";
    assert!(done_problem(&row, hidden).is_some(), "a commented-out function proves nothing");
    let doc = "/** fn f() -> u8 { 1 } */\nfn g() {}\n";
    assert!(done_problem(&row, doc).is_some());
    // A marker only inside a block comment proves nothing; in code it does.
    let marker = done("feature", "src/platform/windows/x.rs", "=mod win_capture");
    assert!(done_problem(&marker, "/* mod win_capture; */\nfn other() {}\n").is_some());
    assert!(done_problem(&marker, "/*\n#[cfg(windows)]\nmod win_capture;\n*/\n").is_some());
    assert_eq!(done_problem(&marker, "/* the capture */ mod win_capture;\n"), None);
    // Strings keep their slashes and stars: a URL or a glob starts no comment, and a refusal in a string still counts.
    let url = "fn f() -> &'static str {\n    let a = \"https://example.com/*\";\n    let b = 'x';\n    let c: &'static str = a;\n    c\n}\n";
    assert_eq!(done_problem(&row, url), None);
    let said = "fn f() -> Result<(), String> {\n    let u = \"http://x\"; // a comment\n    Err(format!(\"{u} is not supported here\"))\n}\n";
    assert!(done_problem(&row, said).is_some());
    let raw = "fn f() -> u8 {\n    let a = r#\"/* \"not a comment\" */\"#;\n    let b = 2;\n    let c = 3;\n    a.len() as u8 + b + c\n}\n";
    assert_eq!(without_comments(raw), raw, "a raw string with comment marks is code");
    assert_eq!(done_problem(&row, raw), None);
    // Lifetimes and character literals do not swallow the code after them.
    assert_eq!(without_comments("fn a<'b>(x: &'b str) -> char { '/' } // c"), "fn a<'b>(x: &'b str) -> char { '/' } ");
    assert_eq!(without_comments("let q = '\\''; /* x */ let s = \"a\\\"b\"; // y\nz"), "let q = '\\'';  let s = \"a\\\"b\"; \nz");
}

#[test]
fn windows_parity_markers_ignore_commented_out_lines() {
    let row = done("feature", "src/platform/windows/x.rs", "=mod win_capture");
    assert_eq!(done_problem(&row, "#[cfg(windows)]\nmod win_capture;\n"), None);
    assert!(done_problem(&row, "// mod win_capture;\nfn other() {}\n").is_some(), "a commented-out line proves nothing");
    assert!(done_problem(&row, "    //mod win_capture { }\n").is_some());
}

/* ------------------------------------------------- no console window from a process start (fifth review) */

/// The one file that may build a process. FlowShip is a windowed program, so on Windows a console program it starts
/// without CREATE_NO_WINDOW gets a new, visible console window that takes the foreground (in Ghost mode, in front
/// of what the person is typing). `flowship_mcp::process` sets the flag on every start.
const PROCESS_HELPER: &str = "crates/flowship-mcp/src/process.rs";

/// The root files of everything built for a PC (from the repository root): the app and the programs it ships.
/// Build scripts, examples and test targets are not here: they never run inside the app on a PC.
const BUILT_FOR_WINDOWS: &[&str] = &[
    "apps/desktop/src-tauri/src/lib.rs",
    "apps/desktop/src-tauri/src/main.rs",
    "crates/flowship-core/src/lib.rs",
    "crates/flowship-mcp/src/lib.rs",
    "crates/flowship-mcp/src/main.rs",
    "crates/flowship-voice/src/main.rs",
    "crates/flowship-llm/src/lib.rs",
    "crates/flowship-llm/src/main.rs",
];

/// Code that builds a process, or sets how it starts, which only the helper may write.
const STARTS_A_PROCESS: &[&str] = &["Command::new(", ".creation_flags(", "CreateProcess"];

fn repo() -> PathBuf {
    root().join("../../..").canonicalize().expect("the repository folder")
}

/// What a `cfg(..)` predicate is in the Windows build of the app (not a test build): known true, known false, or
/// None when it depends on something this reader does not decide (a feature, `debug_assertions`).
fn cfg_on_windows(predicate: &str) -> Option<bool> {
    let p: String = predicate.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = |name: &str| p.strip_prefix(name).and_then(|r| r.strip_prefix('(')).and_then(|r| r.strip_suffix(')')).map(str::to_string);
    if let Some(list) = inner("all") {
        let parts: Vec<Option<bool>> = top_level(&list).iter().map(|p| cfg_on_windows(p)).collect();
        return if parts.contains(&Some(false)) {
            Some(false)
        } else if parts.iter().all(|v| *v == Some(true)) {
            Some(true)
        } else {
            None
        };
    }
    if let Some(list) = inner("any") {
        let parts: Vec<Option<bool>> = top_level(&list).iter().map(|p| cfg_on_windows(p)).collect();
        return if parts.contains(&Some(true)) {
            Some(true)
        } else if parts.iter().all(|v| *v == Some(false)) {
            Some(false)
        } else {
            None
        };
    }
    if let Some(one) = inner("not") {
        return cfg_on_windows(&one).map(|v| !v);
    }
    match p.as_str() {
        "windows" | "target_os=\"windows\"" | "target_family=\"windows\"" => Some(true),
        "unix" | "test" => Some(false),
        _ if p.starts_with("target_os=") || p.starts_with("target_family=") => Some(false),
        _ => None,
    }
}

/// The comma-separated parts of a cfg list, at its top level only.
fn top_level(list: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut depth = 0;
    for c in list.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut().expect("a part").push(c);
    }
    parts.into_iter().filter(|p| !p.is_empty()).collect()
}

/// `code` with the inside of every string and character literal blanked, byte for byte (line breaks kept), so a
/// brace, a `;` or a `#[` inside one starts nothing. Call it on code without comments.
fn blank_literals(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let blank = |out: &mut String, c: char| {
        if c == '\n' {
            out.push('\n');
        } else {
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
    };
    let mut out = String::with_capacity(code.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            'r' if matches!(at(i + 1), Some('"' | '#')) && !at(i.wrapping_sub(1)).is_some_and(|p| p.is_alphanumeric() || p == '_') => {
                let mut j = i + 1;
                while at(j) == Some('#') {
                    j += 1;
                }
                if at(j) != Some('"') {
                    out.push(c);
                    i += 1;
                    continue;
                }
                let hashes = j - i - 1;
                out.extend(&chars[i..=j]);
                j += 1;
                while j < chars.len() && !(chars[j] == '"' && (0..hashes).all(|k| at(j + 1 + k) == Some('#'))) {
                    blank(&mut out, chars[j]);
                    j += 1;
                }
                let end = (j + 1 + hashes).min(chars.len());
                out.extend(&chars[j.min(chars.len())..end]);
                i = end;
            }
            '"' => {
                out.push('"');
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '"' {
                    if chars[j] == '\\' && j + 1 < chars.len() {
                        blank(&mut out, chars[j]);
                        j += 1;
                    }
                    blank(&mut out, chars[j]);
                    j += 1;
                }
                if j < chars.len() {
                    out.push('"');
                }
                i = j + 1;
            }
            '\'' => {
                // A character literal, or a lifetime (no closing quote), read as `without_comments` reads them.
                let end = if at(i + 1) == Some('\\') { (i + 3..chars.len().min(i + 13)).find(|&k| chars[k] == '\'') } else { (at(i + 2) == Some('\'')).then_some(i + 2) };
                out.push('\'');
                match end {
                    Some(e) => {
                        for &inside in &chars[i + 1..e] {
                            blank(&mut out, inside);
                        }
                        out.push('\'');
                        i = e + 1;
                    }
                    None => i += 1,
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The index of the bracket that closes the one at `open`, in blanked code.
fn closing(shape: &[u8], open: usize) -> Option<usize> {
    let mut depth = 0i64;
    for (i, b) in shape.iter().enumerate().skip(open) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where the item or statement starting at `start` ends: after its `;` or its block, or at a `,` or the closing
/// bracket of what holds it (a field, an argument, a match arm). A comma ends only what is not an item or a `let`,
/// since generics and `where` clauses have commas outside any bracket.
fn item_end(shape: &str, start: usize) -> usize {
    let head = shape[start..].trim_start();
    let word: String = head.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    let item = matches!(word.as_str(), "pub" | "fn" | "impl" | "mod" | "struct" | "enum" | "trait" | "unsafe" | "async" | "const" | "static" | "type" | "use" | "extern" | "let" | "macro_rules");
    let mut depth = 0i64;
    for (i, b) in shape.bytes().enumerate().skip(start) {
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
            }
            b'}' => {
                if depth == 0 {
                    return i;
                }
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b';' if depth == 0 => return i + 1,
            b',' if depth == 0 && !item => return i + 1,
            _ => {}
        }
    }
    shape.len()
}

/// `code` (without comments) as the Windows build of the app compiles it: every item or statement under a
/// `#[cfg(..)]` that is false there (tests, macOS, unix) is blanked. Line breaks are kept, so the line numbers are
/// the source's. A runtime `cfg!()` branch is compiled on Windows, so it stays.
fn on_windows(code: &str) -> String {
    let shape = blank_literals(code);
    let mut out = code.as_bytes().to_vec();
    let mut from = 0;
    while let Some(first) = shape[from..].find("#[").map(|i| from + i) {
        // The attributes on one item, and whether any of them rules Windows out.
        let mut at = first;
        let mut off = false;
        loop {
            let Some(close) = closing(shape.as_bytes(), at + 1) else { return String::from_utf8(out).expect("text") };
            let attribute: String = code[at + 2..close].chars().filter(|c| !c.is_whitespace()).collect();
            if let Some(predicate) = attribute.strip_prefix("cfg(").and_then(|r| r.strip_suffix(')')) {
                off |= cfg_on_windows(predicate) == Some(false);
            }
            let after = close + 1;
            at = after + (shape[after..].len() - shape[after..].trim_start().len());
            if !shape[at..].starts_with("#[") {
                break;
            }
        }
        if off {
            let stop = item_end(&shape, at);
            for b in &mut out[first..stop] {
                if *b != b'\n' {
                    *b = b' ';
                }
            }
            from = stop;
        } else {
            from = at;
        }
    }
    String::from_utf8(out).expect("blanking keeps the text whole")
}

/// The file modules `code` declares (`mod name;`), each with the file its `#[path]` names, if any.
fn declared_modules(code: &str) -> Vec<(String, Option<String>)> {
    let shape = blank_literals(code);
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = shape[from..].find("mod ").map(|i| from + i) {
        from = at + 4;
        if shape[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = shape[from..].trim_start();
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if name.is_empty() || !rest[name.len()..].trim_start().starts_with(';') {
            continue;
        }
        let start = shape[..at].rfind([';', '}', '{']).map_or(0, |i| i + 1);
        let attributes: String = code[start..at].chars().filter(|c| !c.is_whitespace()).collect();
        let path = attributes.split("#[path=\"").nth(1).and_then(|r| r.split('"').next()).map(str::to_string);
        out.push((name, path));
    }
    out
}

/// Every source file built into what runs on a PC, as the Windows build sees it (`on_windows`), found by following
/// the `mod` declarations from `BUILT_FOR_WINDOWS`. A declaration under a cfg that rules Windows out is not followed.
/// Each entry is the path from the repository root and the code.
fn windows_sources() -> Vec<(String, String)> {
    let repo = repo();
    let mut todo: Vec<PathBuf> = BUILT_FOR_WINDOWS.iter().map(|r| repo.join(r)).collect();
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    while let Some(file) = todo.pop() {
        if seen.contains(&file) {
            continue;
        }
        seen.push(file.clone());
        let source = std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let code = on_windows(&without_comments(&source));
        let here = file.parent().expect("a folder").to_path_buf();
        let own = if matches!(file.file_name().and_then(|n| n.to_str()), Some("lib.rs" | "main.rs" | "mod.rs")) { here.clone() } else { here.join(file.file_stem().expect("a name")) };
        for (name, path) in declared_modules(&code) {
            let candidates = match path {
                Some(path) => vec![here.join(path)],
                None => vec![own.join(format!("{name}.rs")), own.join(&name).join("mod.rs")],
            };
            let child = candidates.iter().find(|p| p.is_file()).unwrap_or_else(|| panic!("{}: no file for mod {name} ({candidates:?})", file.display()));
            todo.push(child.clone());
        }
        let name = file.strip_prefix(&repo).expect("inside the repository").to_string_lossy().replace('\\', "/");
        out.push((name, code));
    }
    out
}

#[test]
fn windows_parity_no_process_starts_with_a_console_window() {
    let sources = windows_sources();
    let names: Vec<&str> = sources.iter().map(|(n, _)| n.as_str()).collect();
    // The reader follows the Windows build: these files are in it, and the macOS-only and test-only ones are not.
    for file in [
        "apps/desktop/src-tauri/src/agent/tools.rs",
        "apps/desktop/src-tauri/src/agent/files.rs",
        "apps/desktop/src-tauri/src/code/tools.rs",
        "apps/desktop/src-tauri/src/updater/windows.rs",
        "apps/desktop/src-tauri/src/uia/windows.rs",
        "apps/desktop/src-tauri/src/platform/windows/system.rs",
        "crates/flowship-mcp/src/install.rs",
        "crates/flowship-mcp/src/winpipe.rs",
    ] {
        assert!(names.contains(&file), "{file} is built for Windows, but the reader did not reach it");
    }
    for file in
        ["apps/desktop/src-tauri/src/updater/rollback.rs", "apps/desktop/src-tauri/src/platform/macos/system.rs", "apps/desktop/src-tauri/src/uia/macos.rs", "apps/desktop/src-tauri/src/mcp/tests.rs"]
    {
        assert!(!names.contains(&file), "{file} is not built for Windows");
    }
    let mut found = Vec::new();
    for (name, code) in &sources {
        if name == PROCESS_HELPER {
            continue;
        }
        for (n, line) in code.lines().enumerate() {
            if STARTS_A_PROCESS.iter().any(|what| line.contains(what)) {
                found.push(format!("{name}:{}: {}", n + 1, line.trim()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "processes started on Windows outside {PROCESS_HELPER}, so without CREATE_NO_WINDOW a console window can come over the person's work ({}):\n{}",
        found.len(),
        found.join("\n")
    );
    let helper = &sources.iter().find(|(n, _)| n == PROCESS_HELPER).unwrap_or_else(|| panic!("{PROCESS_HELPER} is built for Windows, but the reader did not reach it")).1;
    assert!(helper.contains("creation_flags(") && helper.contains("console_flags("), "the helper must set the flag it decides on Windows");
}

#[test]
fn windows_parity_process_reader_follows_the_windows_build() {
    assert_eq!(cfg_on_windows("test"), Some(false));
    assert_eq!(cfg_on_windows("all(test, unix)"), Some(false));
    assert_eq!(cfg_on_windows("target_os = \"macos\""), Some(false));
    assert_eq!(cfg_on_windows("not(target_os = \"macos\")"), Some(true));
    assert_eq!(cfg_on_windows("any(target_os = \"windows\", test)"), Some(true));
    assert_eq!(cfg_on_windows("all(not(test), windows)"), Some(true));
    assert_eq!(cfg_on_windows("not(any(target_os = \"macos\", target_os = \"windows\"))"), Some(false));
    assert_eq!(cfg_on_windows("feature = \"open-asr\""), None);
    assert_eq!(cfg_on_windows("not(feature = \"open-asr\")"), None);
    assert_eq!(cfg_on_windows("any(target_os = \"macos\", all(windows, feature = \"windows-cpu\"))"), None);
    let source = "use std::process::Command;\n\
                  #[cfg(test)]\n\
                  mod tests {\n    fn t() { let s = \"}\"; Command::new(\"sh\"); }\n}\n\
                  #[cfg(target_os = \"macos\")]\nfn mac() { Command::new(\"open\"); }\n\
                  #[cfg(all(test, unix))]\npub(crate) fn stand_in<A, B>() -> u8 { Command::new(\"/bin/sh\"); 1 }\n\
                  fn run(cmd: &mut Command) {\n    #[cfg(unix)]\n    cmd.process_group(0);\n    if cfg!(target_os = \"macos\") { Command::new(\"open\"); }\n}\n\
                  #[cfg(not(target_os = \"macos\"))]\nfn win() { Command::new(\"cmd\"); }\n\
                  #[cfg(feature = \"x\")]\nfn maybe() { let c = '{'; Command::new(\"x\"); }\n\
                  #[cfg(target_os = \"macos\")]\nmod macos;\n\
                  /// Windows.\n#[cfg(windows)]\n#[path = \"w.rs\"]\nmod win;\n\
                  mod both;\n";
    let kept = on_windows(&without_comments(source));
    assert_eq!(kept.lines().count(), source.lines().count(), "line numbers are kept");
    assert_eq!(kept.matches("Command::new(").count(), 3, "the runtime branch, the not-macOS function and the feature one stay:\n{kept}");
    assert!(!kept.contains("process_group") && !kept.contains("\"sh\"") && !kept.contains("/bin/sh") && !kept.contains("mod macos"), "{kept}");
    assert_eq!(declared_modules(&kept), vec![("win".to_string(), Some("w.rs".to_string())), ("both".to_string(), None)]);
}
