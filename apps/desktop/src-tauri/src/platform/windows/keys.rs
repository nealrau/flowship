//! System-wide key listener for Windows (experimental, untested on hardware).
//!
//! A `WH_KEYBOARD_LL` hook installed on a dedicated thread ("flowship-key-hook")
//! that runs its own message loop. The hook procedure feeds a pure state
//! machine ([`WinKeyMachine`], unit tested) and sends [`KeyEvent`]s on the
//! channel; it returns 1 to swallow a key. Injected events (`LLKHF_INJECTED`,
//! which includes FlowShip's own `SendInput`) are passed on untouched.
//!
//! Triggers on Windows:
//!
//! | Trigger | Keys |
//! |---|---|
//! | `CtrlWin` (default), `Fn` | Ctrl and Win held together; up when either is released |
//! | `RightOption` | Right Alt (`VK_RMENU`) |
//! | `RightCommand` | Right Ctrl (`VK_RCONTROL`) |
//! | `F19` | `VK_F19` (swallowed) |
//!
//! While the trigger is held: Space reports `SpaceWithTrigger` (swallowed),
//! Alt reports `CommandWithTrigger`, a bound second key (`set_bound_keys`)
//! reports `BoundWithTrigger` with its letter or digit and is swallowed with
//! its key-up (`keymap`), any other non-modifier key reports
//! `OtherWithTrigger`. Esc is swallowed and reported while capture is on.
//! When a trigger involving Win or Alt goes down, an unassigned key (0xE8) is
//! injected so releasing Win does not open Start and releasing Alt does not
//! focus the menu bar (the AutoHotkey "menu mask key" technique).
//!
//! The state machine (`chords.rs`) is standard library only, so its tests run
//! on the Mac too. A trigger key-up the hook never saw (another low-level hook
//! or the secure desktop took it) cannot leave the trigger held: the next key
//! re-reads the trigger's real state, and a session change (lock, switch,
//! Remote Desktop) closes any open press. The hook thread gets the session
//! changes through a message-only window registered with
//! `WTSRegisterSessionNotification`.
//!
//! Windows removes a low-level hook silently if its procedure is too slow;
//! this one does no I/O and no allocation beyond the channel send.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::System::Threading::GetCurrentThreadId;
use ::windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HWND_MESSAGE, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    RegisterClassW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WINDOW_EX_STYLE, WINDOW_STYLE, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_USER,
    WM_WTSSESSION_CHANGE, WNDCLASSW,
};
use ::windows::core::PCWSTR;

use super::super::{KeyEvent, PlatformError, Trigger};
pub(crate) use super::chords::vk;
use super::chords::{Chord, ChordMachine, HookTrigger};
use super::keymap::bound_mask;

// Session change notifications for the hook thread's window; the `windows` crate features enabled for the
// app do not include wtsapi32.
#[link(name = "wtsapi32")]
unsafe extern "system" {
    fn WTSRegisterSessionNotification(hwnd: *mut std::ffi::c_void, flags: u32) -> i32;
    fn WTSUnRegisterSessionNotification(hwnd: *mut std::ffi::c_void) -> i32;
}

/// `NOTIFY_FOR_THIS_SESSION`.
const NOTIFY_FOR_THIS_SESSION: u32 = 0;

static TRIGGER: AtomicU8 = AtomicU8::new(0);
static CAPTURE_ESCAPE: AtomicBool = AtomicBool::new(false);
/// Thread id of the running hook thread, 0 when none.
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Second keys bound to a function (idea 1), one bit per letter or digit
/// (`keymap::bound_mask`, the Mac's bits). Read by the hook on every key
/// without a lock.
static BOUND: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static HOOK_STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

struct HookState {
    tx: Sender<KeyEvent>,
    machine: ChordMachine,
}

/* ------------------------------------------------------------- public API */

pub(crate) fn start_key_listener(trigger: Trigger, tx: Sender<KeyEvent>) -> Result<(), PlatformError> {
    set_trigger(trigger);
    stop_hook_thread();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, PlatformError>>();
    thread::Builder::new().name("flowship-key-hook".into()).spawn(move || hook_thread(tx, ready_tx)).map_err(|e| PlatformError::Other(format!("could not start the key listener thread: {e}")))?;
    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(thread_id)) => {
            HOOK_THREAD_ID.store(thread_id, Ordering::SeqCst);
            Ok(())
        }
        Ok(Err(error)) => Err(error),
        Err(_) => Err(PlatformError::Other("the key listener did not start in time".into())),
    }
}

pub(crate) fn set_trigger(trigger: Trigger) {
    TRIGGER.store(encode_trigger(trigger), Ordering::Relaxed);
}

pub(crate) fn set_capture_escape(on: bool) {
    CAPTURE_ESCAPE.store(on, Ordering::Relaxed);
}

/// The second keys that start a function with the trigger (letters and
/// digits, lowercase; the platform contract's `set_bound_keys`). While the
/// trigger is held a bound key is reported as `KeyEvent::BoundWithTrigger`
/// with its letter or digit and swallowed with its key-up; any other key
/// passes through as before (`OtherWithTrigger`). Takes effect from the next
/// key; the running hook reads the mask on every key.
pub(crate) fn set_bound_keys(keys: &[char]) {
    BOUND.store(bound_mask(keys), Ordering::Relaxed);
}

/// The Mac reads its layout table again here, because a macOS key event
/// carries the key's position only. A Windows key already carries the layout:
/// Windows translates each key with the layout of the app that has the focus
/// before the low-level hook sees it (`keymap`), so a layout switch is in
/// effect from the next key and there is no table to read again.
pub(crate) fn refresh_key_layout() {}

fn current_trigger() -> Trigger {
    decode_trigger(TRIGGER.load(Ordering::Relaxed))
}

fn encode_trigger(trigger: Trigger) -> u8 {
    match trigger {
        Trigger::Fn => 0,
        Trigger::RightOption => 1,
        Trigger::RightCommand => 2,
        Trigger::F19 => 3,
        Trigger::CtrlWin => 4,
    }
}

fn decode_trigger(value: u8) -> Trigger {
    match value {
        1 => Trigger::RightOption,
        2 => Trigger::RightCommand,
        3 => Trigger::F19,
        4 => Trigger::CtrlWin,
        _ => Trigger::Fn,
    }
}

/* ------------------------------------------- the platform's names for the machine */

/// How the trigger is pressed on Windows: Ctrl and Win together, or one key.
pub(crate) fn win_trigger(trigger: Trigger) -> HookTrigger {
    match trigger {
        Trigger::Fn | Trigger::CtrlWin => HookTrigger::CtrlWin,
        Trigger::RightOption => HookTrigger::Key(vk::RMENU),
        Trigger::RightCommand => HookTrigger::Key(vk::RCONTROL),
        Trigger::F19 => HookTrigger::Key(vk::F19),
    }
}

/// The platform's event for what the machine reported.
fn key_event(chord: Chord) -> KeyEvent {
    match chord {
        Chord::TriggerDown => KeyEvent::TriggerDown,
        Chord::TriggerUp => KeyEvent::TriggerUp,
        Chord::SpaceWithTrigger => KeyEvent::SpaceWithTrigger,
        Chord::CommandWithTrigger => KeyEvent::CommandWithTrigger,
        Chord::Escape => KeyEvent::Escape,
        Chord::OtherWithTrigger => KeyEvent::OtherWithTrigger,
        Chord::Bound(key) => KeyEvent::BoundWithTrigger(key),
    }
}

/* ---------------------------------------------------------- hook plumbing */

fn stop_hook_thread() {
    let thread_id = HOOK_THREAD_ID.swap(0, Ordering::SeqCst);
    if thread_id != 0 {
        // SAFETY: posting WM_QUIT to a thread id; harmless if it already exited.
        let _ = unsafe { PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

fn physical_state(code: u32) -> Option<bool> {
    let code = i32::try_from(code).ok()?;
    // SAFETY: plain query; the high bit means "down right now".
    Some(unsafe { GetAsyncKeyState(code) } < 0)
}

fn hook_thread(tx: Sender<KeyEvent>, ready: mpsc::Sender<Result<u32, PlatformError>>) {
    // SAFETY: plain query.
    let thread_id = unsafe { GetCurrentThreadId() };
    let mut message = MSG::default();
    // Create this thread's message queue before anyone posts WM_QUIT to it.
    // SAFETY: `message` is a valid out buffer.
    let _ = unsafe { PeekMessageW(&mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };

    let mut machine = ChordMachine::new();
    machine.seed(&physical_state);
    HOOK_STATE.with(|state| *state.borrow_mut() = Some(HookState { tx: tx.clone(), machine }));

    // SAFETY: handle of our own executable; never freed.
    let module = unsafe { GetModuleHandleW(None) }.ok().map(|m| HINSTANCE(m.0));
    // SAFETY: `keyboard_hook` matches HOOKPROC and lives for the whole program.
    let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0) } {
        Ok(hook) => hook,
        Err(error) => {
            HOOK_STATE.with(|state| *state.borrow_mut() = None);
            let _ = ready.send(Err(PlatformError::Other(format!("could not install the keyboard hook: {error}"))));
            return;
        }
    };
    let _ = ready.send(Ok(thread_id));
    // Session changes (lock, switch, Remote Desktop) reach this thread through a message-only window.
    let session_window = session_window(module);

    loop {
        // SAFETY: standard message loop on this thread; `message` is valid.
        let result = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if result.0 == 0 || result.0 == -1 {
            break;
        }
        // SAFETY: dispatching a message this thread just received.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    if let Some(window) = session_window {
        // SAFETY: the window this thread made and registered; unregistered, then destroyed, once.
        unsafe {
            WTSUnRegisterSessionNotification(window.0);
            let _ = DestroyWindow(window);
        }
    }
    // SAFETY: removes the hook this thread installed.
    let _ = unsafe { UnhookWindowsHookEx(hook) };
    HOOK_STATE.with(|state| *state.borrow_mut() = None);
    // Not stopped on purpose (start_key_listener clears the id first): report it.
    if HOOK_THREAD_ID.load(Ordering::SeqCst) == thread_id {
        HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        let _ = tx.send(KeyEvent::ListenerLost);
    }
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points at a
        // KBDLLHOOKSTRUCT that is valid for the duration of this call.
        let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if !info.flags.contains(LLKHF_INJECTED) {
            let message = wparam.0 as u32;
            let is_down = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
            let is_up = message == WM_KEYUP || message == WM_SYSKEYUP;
            if (is_down || is_up) && catch_unwind(AssertUnwindSafe(|| on_key(info.vkCode, is_down))).unwrap_or(false) {
                return LRESULT(1);
            }
        }
    }
    // SAFETY: passing the event to the next hook is always valid.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Returns true when the key should be swallowed.
fn on_key(code: u32, is_down: bool) -> bool {
    HOOK_STATE.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(state) = guard.as_mut() else {
            return false;
        };
        state.machine.set_bound(BOUND.load(Ordering::Relaxed));
        let outcome = state.machine.handle(win_trigger(current_trigger()), CAPTURE_ESCAPE.load(Ordering::Relaxed), code, is_down, &physical_state);
        for event in outcome.events.into_iter().flatten() {
            let _ = state.tx.send(key_event(event));
        }
        if outcome.mask_menu {
            inject_mask_key();
        }
        outcome.swallow
    })
}

/// A message-only window on the hook thread that Windows tells about session changes, or None when it cannot
/// be made (then only the next key's check of the trigger's real state remains).
fn session_window(module: Option<HINSTANCE>) -> Option<HWND> {
    let class: Vec<u16> = "FlowShipKeySession".encode_utf16().chain(std::iter::once(0)).collect();
    let wc = WNDCLASSW { lpfnWndProc: Some(session_proc), hInstance: module.unwrap_or_default(), lpszClassName: PCWSTR(class.as_ptr()), ..Default::default() };
    // SAFETY: a class with a valid window procedure and a NUL-terminated name (registering twice fails harmlessly).
    unsafe { RegisterClassW(&wc) };
    // SAFETY: a message-only window (no position, never shown) of the class above, on this thread.
    let window = unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), PCWSTR(class.as_ptr()), PCWSTR::null(), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, module, None) }.ok()?;
    // SAFETY: a window of this thread, for this session's notifications only.
    if unsafe { WTSRegisterSessionNotification(window.0, NOTIFY_FOR_THIS_SESSION) } == 0 {
        log::warn!("keys: session changes are not reported; a lost trigger key-up is caught at the next key only");
        // SAFETY: the window made above.
        let _ = unsafe { DestroyWindow(window) };
        return None;
    }
    Some(window)
}

/// The session changed (locked, unlocked, switched, Remote Desktop connected or disconnected): no key counts as
/// held any more, and an open trigger press is closed.
unsafe extern "system" fn session_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_WTSSESSION_CHANGE {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            HOOK_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut()
                    && let Some(state) = guard.as_mut()
                {
                    for event in state.machine.session_changed().events.into_iter().flatten() {
                        let _ = state.tx.send(key_event(event));
                    }
                }
            })
        }));
        return LRESULT(0);
    }
    // SAFETY: the default handling of every other message.
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}

/// Sends an unassigned key down/up off the hook thread (SendInput from inside
/// a low-level hook would re-enter it).
fn inject_mask_key() {
    let _ = thread::Builder::new().name("flowship-mask-key".into()).spawn(|| {
        let inputs = [key_input(vk::MASK_KEY, false), key_input(vk::MASK_KEY, true)];
        // SAFETY: a valid INPUT array and its element size.
        let _ = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    });
}

/// One keyboard `INPUT` for `SendInput`.
pub(crate) fn key_input(code: u32, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(code as u16), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // The machine's own tests (chords, Esc, bound keys, a lost trigger key-up, a session change) are in
    // chords.rs, where check 9.1 runs them on the Mac too.

    #[test]
    fn trigger_mapping() {
        assert_eq!(win_trigger(Trigger::Fn), HookTrigger::CtrlWin);
        assert_eq!(win_trigger(Trigger::CtrlWin), HookTrigger::CtrlWin);
        assert_eq!(win_trigger(Trigger::RightOption), HookTrigger::Key(0xA5));
        assert_eq!(win_trigger(Trigger::RightCommand), HookTrigger::Key(0xA3));
        assert_eq!(win_trigger(Trigger::F19), HookTrigger::Key(0x82));
        for t in [Trigger::Fn, Trigger::RightOption, Trigger::RightCommand, Trigger::F19, Trigger::CtrlWin] {
            assert_eq!(decode_trigger(encode_trigger(t)), t);
        }
    }

    #[test]
    fn every_chord_becomes_the_platforms_event() {
        assert_eq!(key_event(Chord::TriggerDown), KeyEvent::TriggerDown);
        assert_eq!(key_event(Chord::TriggerUp), KeyEvent::TriggerUp);
        assert_eq!(key_event(Chord::SpaceWithTrigger), KeyEvent::SpaceWithTrigger);
        assert_eq!(key_event(Chord::CommandWithTrigger), KeyEvent::CommandWithTrigger);
        assert_eq!(key_event(Chord::Escape), KeyEvent::Escape);
        assert_eq!(key_event(Chord::OtherWithTrigger), KeyEvent::OtherWithTrigger);
        assert_eq!(key_event(Chord::Bound('a')), KeyEvent::BoundWithTrigger('a'));
    }

    #[test]
    fn set_bound_keys_takes_the_contracts_letters_and_digits() {
        set_bound_keys(&['a', 'Q', '0', '/']);
        assert_eq!(BOUND.load(Ordering::Relaxed), bound_mask(&['a', 'q', '0']));
        set_bound_keys(&[]);
        assert_eq!(BOUND.load(Ordering::Relaxed), 0);
    }
}
