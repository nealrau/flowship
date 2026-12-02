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
//! Alt reports `CommandWithTrigger`, any other non-modifier key reports
//! `OtherWithTrigger`. Esc is swallowed and reported while capture is on.
//! When a trigger involving Win or Alt goes down, an unassigned key (0xE8) is
//! injected so releasing Win does not open Start and releasing Alt does not
//! focus the menu bar (the AutoHotkey "menu mask key" technique).
//!
//! Windows removes a low-level hook silently if its procedure is too slow;
//! this one does no I/O and no allocation beyond the channel send.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use ::windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use ::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use ::windows::Win32::System::Threading::GetCurrentThreadId;
use ::windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_USER,
};

use super::super::{KeyEvent, PlatformError, Trigger};

/// Windows virtual-key codes.
pub(crate) mod vk {
    pub const SHIFT: u32 = 0x10;
    pub const CONTROL: u32 = 0x11;
    pub const MENU: u32 = 0x12;
    pub const ESCAPE: u32 = 0x1B;
    pub const SPACE: u32 = 0x20;
    pub const V: u32 = 0x56;
    pub const LWIN: u32 = 0x5B;
    pub const RWIN: u32 = 0x5C;
    pub const F19: u32 = 0x82;
    pub const LSHIFT: u32 = 0xA0;
    pub const RSHIFT: u32 = 0xA1;
    pub const LCONTROL: u32 = 0xA2;
    pub const RCONTROL: u32 = 0xA3;
    pub const LMENU: u32 = 0xA4;
    pub const RMENU: u32 = 0xA5;
    /// Unassigned; injected to stop Start or the menu bar from opening.
    pub const MASK_KEY: u32 = 0xE8;
}

static TRIGGER: AtomicU8 = AtomicU8::new(0);
static CAPTURE_ESCAPE: AtomicBool = AtomicBool::new(false);
/// Thread id of the running hook thread, 0 when none.
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static HOOK_STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

struct HookState {
    tx: Sender<KeyEvent>,
    machine: WinKeyMachine,
}

/* ------------------------------------------------------------- public API */

pub(crate) fn start_key_listener(
    trigger: Trigger,
    tx: Sender<KeyEvent>,
) -> Result<(), PlatformError> {
    set_trigger(trigger);
    stop_hook_thread();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, PlatformError>>();
    thread::Builder::new()
        .name("flowship-key-hook".into())
        .spawn(move || hook_thread(tx, ready_tx))
        .map_err(|e| {
            PlatformError::Other(format!("could not start the key listener thread: {e}"))
        })?;
    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(thread_id)) => {
            HOOK_THREAD_ID.store(thread_id, Ordering::SeqCst);
            Ok(())
        }
        Ok(Err(error)) => Err(error),
        Err(_) => Err(PlatformError::Other(
            "the key listener did not start in time".into(),
        )),
    }
}

pub(crate) fn set_trigger(trigger: Trigger) {
    TRIGGER.store(encode_trigger(trigger), Ordering::Relaxed);
}

pub(crate) fn set_capture_escape(on: bool) {
    CAPTURE_ESCAPE.store(on, Ordering::Relaxed);
}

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

/* ------------------------------------------------------ pure key handling */

/// How a trigger is pressed on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WinTrigger {
    /// Ctrl and Win held together.
    CtrlWin,
    /// One key, by virtual-key code.
    Key(u32),
}

pub(crate) fn win_trigger(trigger: Trigger) -> WinTrigger {
    match trigger {
        Trigger::Fn | Trigger::CtrlWin => WinTrigger::CtrlWin,
        Trigger::RightOption => WinTrigger::Key(vk::RMENU),
        Trigger::RightCommand => WinTrigger::Key(vk::RCONTROL),
        Trigger::F19 => WinTrigger::Key(vk::F19),
    }
}

fn is_ctrl(code: u32) -> bool {
    matches!(code, vk::CONTROL | vk::LCONTROL | vk::RCONTROL)
}

fn is_win(code: u32) -> bool {
    matches!(code, vk::LWIN | vk::RWIN)
}

fn is_alt(code: u32) -> bool {
    matches!(code, vk::MENU | vk::LMENU | vk::RMENU)
}

fn is_modifier(code: u32) -> bool {
    is_ctrl(code)
        || is_win(code)
        || is_alt(code)
        || matches!(code, vk::SHIFT | vk::LSHIFT | vk::RSHIFT)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct WinOutcome {
    pub swallow: bool,
    pub events: [Option<KeyEvent>; 3],
    /// Inject the mask key (a Win or Alt trigger just went down).
    pub mask_menu: bool,
}

impl WinOutcome {
    fn push(&mut self, event: KeyEvent) {
        if let Some(slot) = self.events.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(event);
        }
    }

    #[cfg(test)]
    fn reported(&self) -> Vec<KeyEvent> {
        self.events.iter().flatten().copied().collect()
    }
}

/// Trigger and chord tracking for the low-level hook. Pure: the caller passes
/// `physical`, which re-reads a key's real state (GetAsyncKeyState) so a
/// key-up the hook never saw (Win+L, UAC prompts) cannot leave a key stuck.
pub(crate) struct WinKeyMachine {
    down: [bool; 256],
    swallow_up: [bool; 256],
    held: Option<WinTrigger>,
}

impl WinKeyMachine {
    pub(crate) fn new() -> Self {
        Self {
            down: [false; 256],
            swallow_up: [false; 256],
            held: None,
        }
    }

    /// Seeds the state of keys already held when the hook starts.
    pub(crate) fn seed(&mut self, physical: &dyn Fn(u32) -> Option<bool>) {
        for code in [
            vk::LCONTROL,
            vk::RCONTROL,
            vk::LWIN,
            vk::RWIN,
            vk::LMENU,
            vk::RMENU,
        ] {
            if let Some(state) = physical(code) {
                self.down[code as usize] = state;
            }
        }
    }

    pub(crate) fn handle(
        &mut self,
        trigger: Trigger,
        capture_escape: bool,
        code: u32,
        is_down: bool,
        physical: &dyn Fn(u32) -> Option<bool>,
    ) -> WinOutcome {
        let mut out = WinOutcome::default();
        let index = (code & 0xFF) as usize;
        let repeat = is_down && self.down[index];
        self.down[index] = is_down;
        let wanted = win_trigger(trigger);

        if self.held.is_some_and(|held| held != wanted) {
            self.held = None;
            out.push(KeyEvent::TriggerUp);
        }

        if !is_down && self.swallow_up[index] {
            self.swallow_up[index] = false;
            out.swallow = true;
        }

        match wanted {
            WinTrigger::CtrlWin => {
                if is_ctrl(code) || is_win(code) {
                    // Refresh the other chord keys: their key-ups may have gone
                    // to the secure desktop.
                    for other in [vk::LCONTROL, vk::RCONTROL, vk::LWIN, vk::RWIN] {
                        if other != code
                            && let Some(state) = physical(other)
                        {
                            self.down[other as usize] = state;
                        }
                    }
                    let ctrl = self.down[vk::LCONTROL as usize]
                        || self.down[vk::RCONTROL as usize]
                        || self.down[vk::CONTROL as usize];
                    let win = self.down[vk::LWIN as usize] || self.down[vk::RWIN as usize];
                    if ctrl && win && self.held.is_none() {
                        self.held = Some(wanted);
                        out.push(KeyEvent::TriggerDown);
                        out.mask_menu = true;
                    } else if !(ctrl && win) && self.held.is_some() {
                        self.held = None;
                        out.push(KeyEvent::TriggerUp);
                    }
                    return out;
                }
            }
            WinTrigger::Key(trigger_code) => {
                if code == trigger_code {
                    let is_f19 = trigger_code == vk::F19;
                    if is_down && !repeat && self.held.is_none() {
                        self.held = Some(wanted);
                        out.push(KeyEvent::TriggerDown);
                        out.mask_menu = trigger_code == vk::RMENU;
                    } else if !is_down && self.held.is_some() {
                        self.held = None;
                        out.push(KeyEvent::TriggerUp);
                    }
                    if is_f19 {
                        out.swallow = true;
                        if is_down {
                            self.swallow_up[index] = true;
                        }
                    }
                    return out;
                }
            }
        }

        if !is_down {
            return out;
        }
        if code == vk::ESCAPE && capture_escape {
            out.swallow = true;
            self.swallow_up[index] = true;
            if !repeat {
                out.push(KeyEvent::Escape);
            }
            return out;
        }
        if self.held.is_none() {
            return out;
        }
        if code == vk::SPACE {
            out.swallow = true;
            self.swallow_up[index] = true;
            if !repeat {
                out.push(KeyEvent::SpaceWithTrigger);
            }
            return out;
        }
        if is_alt(code) {
            if !repeat {
                out.push(KeyEvent::CommandWithTrigger);
            }
            return out;
        }
        if !repeat && !is_modifier(code) {
            out.push(KeyEvent::OtherWithTrigger);
        }
        out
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

    let mut machine = WinKeyMachine::new();
    machine.seed(&physical_state);
    HOOK_STATE.with(|state| {
        *state.borrow_mut() = Some(HookState {
            tx: tx.clone(),
            machine,
        })
    });

    // SAFETY: handle of our own executable; never freed.
    let module = unsafe { GetModuleHandleW(None) }
        .ok()
        .map(|m| HINSTANCE(m.0));
    // SAFETY: `keyboard_hook` matches HOOKPROC and lives for the whole program.
    let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0) } {
        Ok(hook) => hook,
        Err(error) => {
            HOOK_STATE.with(|state| *state.borrow_mut() = None);
            let _ = ready.send(Err(PlatformError::Other(format!(
                "could not install the keyboard hook: {error}"
            ))));
            return;
        }
    };
    let _ = ready.send(Ok(thread_id));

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
            if (is_down || is_up)
                && catch_unwind(AssertUnwindSafe(|| on_key(info.vkCode, is_down))).unwrap_or(false)
            {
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
        let outcome = state.machine.handle(
            current_trigger(),
            CAPTURE_ESCAPE.load(Ordering::Relaxed),
            code,
            is_down,
            &physical_state,
        );
        for event in outcome.events.into_iter().flatten() {
            let _ = state.tx.send(event);
        }
        if outcome.mask_menu {
            inject_mask_key();
        }
        outcome.swallow
    })
}

/// Sends an unassigned key down/up off the hook thread (SendInput from inside
/// a low-level hook would re-enter it).
fn inject_mask_key() {
    let _ = thread::Builder::new()
        .name("flowship-mask-key".into())
        .spawn(|| {
            let inputs = [
                key_input(vk::MASK_KEY, false),
                key_input(vk::MASK_KEY, true),
            ];
            // SAFETY: a valid INPUT array and its element size.
            let _ = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
        });
}

/// One keyboard `INPUT` for `SendInput`.
pub(crate) fn key_input(code: u32, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code as u16),
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracked(_: u32) -> Option<bool> {
        None
    }

    fn press(m: &mut WinKeyMachine, t: Trigger, code: u32, down: bool) -> WinOutcome {
        m.handle(t, false, code, down, &tracked)
    }

    #[test]
    fn trigger_mapping() {
        assert_eq!(win_trigger(Trigger::Fn), WinTrigger::CtrlWin);
        assert_eq!(win_trigger(Trigger::CtrlWin), WinTrigger::CtrlWin);
        assert_eq!(win_trigger(Trigger::RightOption), WinTrigger::Key(0xA5));
        assert_eq!(win_trigger(Trigger::RightCommand), WinTrigger::Key(0xA3));
        assert_eq!(win_trigger(Trigger::F19), WinTrigger::Key(0x82));
        for t in [
            Trigger::Fn,
            Trigger::RightOption,
            Trigger::RightCommand,
            Trigger::F19,
            Trigger::CtrlWin,
        ] {
            assert_eq!(decode_trigger(encode_trigger(t)), t);
        }
    }

    #[test]
    fn ctrl_win_chord_down_and_up_once() {
        let mut m = WinKeyMachine::new();
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LCONTROL, true).reported(),
            vec![]
        );
        let o = press(&mut m, Trigger::CtrlWin, vk::LWIN, true);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        assert!(o.mask_menu);
        assert!(!o.swallow);
        // Auto-repeat of either key reports nothing.
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LWIN, true).reported(),
            vec![]
        );
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LCONTROL, true).reported(),
            vec![]
        );
        // Releasing either key ends the press.
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LCONTROL, false).reported(),
            vec![KeyEvent::TriggerUp]
        );
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LWIN, false).reported(),
            vec![]
        );
    }

    #[test]
    fn stale_win_key_is_refreshed() {
        let mut m = WinKeyMachine::new();
        // Win went down, but its key-up went to the lock screen.
        press(&mut m, Trigger::CtrlWin, vk::LWIN, true);
        let really_up = |code: u32| Some(code == vk::LCONTROL);
        let o = m.handle(Trigger::CtrlWin, false, vk::LCONTROL, true, &really_up);
        assert_eq!(o.reported(), vec![]);
    }

    #[test]
    fn space_and_alt_and_other_keys_while_held() {
        let mut m = WinKeyMachine::new();
        press(&mut m, Trigger::CtrlWin, vk::RCONTROL, true);
        press(&mut m, Trigger::CtrlWin, vk::RWIN, true);
        let o = press(&mut m, Trigger::CtrlWin, vk::SPACE, true);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::SpaceWithTrigger]);
        assert!(press(&mut m, Trigger::CtrlWin, vk::SPACE, true).swallow);
        assert!(press(&mut m, Trigger::CtrlWin, vk::SPACE, false).swallow);
        let o = press(&mut m, Trigger::CtrlWin, vk::LMENU, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::CommandWithTrigger]);
        let o = press(&mut m, Trigger::CtrlWin, vk::V, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::OtherWithTrigger]);
        // Shift is a modifier, not an accidental chord.
        assert_eq!(
            press(&mut m, Trigger::CtrlWin, vk::LSHIFT, true).reported(),
            vec![]
        );
    }

    #[test]
    fn space_without_trigger_passes() {
        let mut m = WinKeyMachine::new();
        let o = press(&mut m, Trigger::CtrlWin, vk::SPACE, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![]);
    }

    #[test]
    fn escape_capture() {
        let mut m = WinKeyMachine::new();
        assert!(!press(&mut m, Trigger::CtrlWin, vk::ESCAPE, true).swallow);
        press(&mut m, Trigger::CtrlWin, vk::ESCAPE, false);
        let o = m.handle(Trigger::CtrlWin, true, vk::ESCAPE, true, &tracked);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::Escape]);
        assert!(
            m.handle(Trigger::CtrlWin, false, vk::ESCAPE, false, &tracked)
                .swallow
        );
    }

    #[test]
    fn f19_and_right_alt_triggers() {
        let mut m = WinKeyMachine::new();
        let o = press(&mut m, Trigger::F19, vk::F19, true);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        assert!(!o.mask_menu);
        assert_eq!(
            press(&mut m, Trigger::F19, vk::F19, true).reported(),
            vec![]
        );
        let o = press(&mut m, Trigger::F19, vk::F19, false);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);

        let mut m = WinKeyMachine::new();
        let o = press(&mut m, Trigger::RightOption, vk::RMENU, true);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        assert!(o.mask_menu);
        assert!(!o.swallow);
        // Left Alt while Right Alt is the trigger is the command modifier.
        assert_eq!(
            press(&mut m, Trigger::RightOption, vk::LMENU, true).reported(),
            vec![KeyEvent::CommandWithTrigger]
        );
        assert_eq!(
            press(&mut m, Trigger::RightOption, vk::RMENU, false).reported(),
            vec![KeyEvent::TriggerUp]
        );
    }

    #[test]
    fn switching_trigger_mid_press_closes_it() {
        let mut m = WinKeyMachine::new();
        press(&mut m, Trigger::F19, vk::F19, true);
        let o = press(&mut m, Trigger::CtrlWin, 0x41, true);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);
    }

    #[test]
    fn seeding_picks_up_held_modifiers() {
        let mut m = WinKeyMachine::new();
        m.seed(&|code| Some(code == vk::LWIN));
        let o = press(&mut m, Trigger::CtrlWin, vk::LCONTROL, true);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
    }
}
