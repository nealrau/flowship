//! System-wide key listener for macOS.
//!
//! A `CGEventTap` at `kCGSessionEventTap`, inserted at the head and active
//! (`kCGEventTapOptionDefault`, so it can swallow events), watches KeyDown,
//! KeyUp and FlagsChanged. It runs on a dedicated thread ("flowship-key-tap")
//! with its own CFRunLoop. The callback reads three event fields, updates a
//! small state machine ([`KeyMachine`], pure and unit tested) and sends at most
//! four [`KeyEvent`]s on the channel. It never allocates beyond the channel
//! send and never blocks.
//!
//! Robustness:
//! - Events FlowShip posts itself carry [`SYNTHETIC_EVENT_TAG`] in
//!   `kCGEventSourceUserData` and pass through untouched.
//! - When macOS disables the tap (`kCGEventTapDisabledByTimeout` or
//!   `...ByUserInput`), the callback re-enables it and reconciles the trigger
//!   state with the current hardware modifier state.
//! - The emergency stop's taps (`flowship_core::emergency`) are counted here,
//!   before anything else looks at the key: the recognizer reads its settings
//!   from an atomic, takes no lock, swallows nothing, and hands what it saw to
//!   the `flowship-emergency` thread (`crate::emergency::from_key`). The tap
//!   also sees mouse buttons go down, only so a click starts that count over;
//!   each is handed on untouched.
//! - A 5 s watchdog timer on the same run loop re-checks that the tap is
//!   enabled and that Accessibility is still granted (by creating and
//!   discarding a probe tap, the only reliable revocation check). On failure it
//!   sends `ListenerLost` once and tears the tap down, so a revoked active tap
//!   can never wedge keyboard input.
//! - `AXIsProcessTrusted()` is never the only word on the grant (D96): it can
//!   stay false for a while after the user turns FlowShip on (a fresh install,
//!   a new Mac) and stay true after they turn it off, so whether a probe tap
//!   can be created decides, both to start and to give up.
//!
//! Trigger keys (HIToolbox virtual keycodes):
//!
//! | Trigger | Key | Down/up detection |
//! |---|---|---|
//! | `Fn` | fn/Globe, 63 | FlagsChanged, SecondaryFn flag 0x800000 |
//! | `RightOption` | 61 | FlagsChanged, device flag `NX_DEVICERALTKEYMASK` |
//! | `RightCommand` | 54 | FlagsChanged, device flag `NX_DEVICERCMDKEYMASK` |
//! | `F19` | 80 | KeyDown / KeyUp (swallowed) |
//! | `CtrlWin` | Windows only | treated as `Fn` on macOS |

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use core_foundation::base::{CFRelease, CFRetain, CFTypeRef, kCFAllocatorDefault};
use core_foundation::date::CFAbsoluteTimeGetCurrent;
use core_foundation::mach_port::{CFMachPortCreateRunLoopSource, CFMachPortInvalidate};
use core_foundation::runloop::{
    CFRunLoopAddSource, CFRunLoopAddTimer, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRemoveSource, CFRunLoopRunInMode, CFRunLoopStop, CFRunLoopTimerContext, CFRunLoopTimerCreate,
    CFRunLoopTimerInvalidate, CFRunLoopTimerRef, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};

use flowship_core::answer_keys::{Answer, Front, Held, Key, Taken};
use flowship_core::emergency::{Recognizer, Shortcut, StopKey, Stroke};

use super::super::{KeyEvent, PlatformError, Trigger};
use super::ffi::{self, CFMachPortRef, CGEventRef, CGEventTapProxy};

/// Value FlowShip writes into `kCGEventSourceUserData` of every event it posts
/// ("FLSHIP" in ASCII). The tap ignores events carrying it.
pub(crate) const SYNTHETIC_EVENT_TAG: i64 = 0x464C_5348_4950;

/// macOS virtual keycodes (HIToolbox `Events.h`).
pub(crate) mod keycode {
    pub const TAB: u16 = 0x30;
    pub const SPACE: u16 = 0x31;
    pub const ESCAPE: u16 = 0x35;
    pub const RIGHT_COMMAND: u16 = 0x36;
    pub const CONTROL: u16 = 0x3B;
    pub const OPTION: u16 = 0x3A;
    pub const RIGHT_OPTION: u16 = 0x3D;
    pub const RIGHT_CONTROL: u16 = 0x3E;
    pub const RIGHT_SHIFT: u16 = 0x3C;
    pub const FUNCTION: u16 = 0x3F;
    pub const F19: u16 = 0x50;
    /// Some keyboards report the Globe key's configured action as a key event
    /// with this code (one community report, see the research notes). It is
    /// swallowed while the trigger is `Fn` so it neither fires nor cancels.
    pub const GLOBE_ACTION: u16 = 0xB3;
}

const MOUSE_DOWNS: u64 = (1 << ffi::kCGEventLeftMouseDown) | (1 << ffi::kCGEventRightMouseDown) | (1 << ffi::kCGEventOtherMouseDown);
const TAP_EVENTS: u64 = (1 << ffi::kCGEventKeyDown) | (1 << ffi::kCGEventKeyUp) | (1 << ffi::kCGEventFlagsChanged) | MOUSE_DOWNS;
const WATCHDOG_SECONDS: f64 = 5.0;

static TRIGGER: AtomicU8 = AtomicU8::new(0);
/// Second keys bound to a function (idea 1), one bit per key: `a`-`z` are bits 0-25, `0`-`9` bits 26-35.
static BOUND: AtomicU64 = AtomicU64::new(0);
/// The emergency stop's key and count (`Shortcut::pack`); 0 is off.
static EMERGENCY: AtomicU32 = AtomicU32::new(0);
/// Key taps running now (an old one may still be going while a new one starts).
static TAPS_RUNNING: AtomicU32 = AtomicU32::new(0);
static CAPTURE_ESCAPE: AtomicBool = AtomicBool::new(false);
/// The approval queue's front request, for Tab and Esc answers (`set_answer_front`).
static ANSWER_FRONT: Mutex<Option<Front>> = Mutex::new(None);
/// The person talks or types to Flow: Tab and Esc are theirs (`set_answer_typing`).
static ANSWER_TYPING: AtomicBool = AtomicBool::new(false);
/// Held with Tab or Esc, these make a shortcut (Command-Tab, Shift-Tab, Option-Esc), never an answer.
const ANSWER_MODIFIERS: u64 = ffi::kCGEventFlagMaskCommand | ffi::kCGEventFlagMaskControl | ffi::kCGEventFlagMaskAlternate | ffi::kCGEventFlagMaskShift | ffi::kCGEventFlagMaskSecondaryFn;
static ACTIVE: Mutex<Option<ActiveTap>> = Mutex::new(None);

/* ------------------------------------------------------------- public API */

pub(crate) fn start_key_listener(trigger: Trigger, tx: Sender<KeyEvent>) -> Result<(), PlatformError> {
    set_trigger(trigger);
    // An active keyboard tap needs Accessibility. Checking first keeps callers
    // that retry until the grant arrives from spawning a thread each time.
    if !accessibility_ready() {
        return Err(PlatformError::MissingPermission("Accessibility"));
    }
    stop_active_tap();

    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = mpsc::channel::<Result<RunLoopHandle, PlatformError>>();
    let thread_stop = Arc::clone(&stop);
    thread::Builder::new()
        .name("flowship-key-tap".into())
        .spawn(move || run_tap_thread(tx, thread_stop, ready_tx))
        .map_err(|e| PlatformError::Other(format!("could not start the key listener thread: {e}")))?;

    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(Ok(run_loop)) => {
            *lock(&ACTIVE) = Some(ActiveTap { stop, run_loop });
            Ok(())
        }
        Ok(Err(error)) => Err(error),
        Err(_) => {
            stop.store(true, Ordering::Release);
            Err(PlatformError::Other("the key listener did not start in time".into()))
        }
    }
}

pub(crate) fn set_trigger(trigger: Trigger) {
    TRIGGER.store(encode_trigger(trigger), Ordering::Relaxed);
}

pub(crate) fn set_emergency(shortcut: Shortcut) {
    EMERGENCY.store(shortcut.pack(), Ordering::Relaxed);
}

/// The key listener sees the keyboard now.
pub(crate) fn listening() -> bool {
    TAPS_RUNNING.load(Ordering::SeqCst) > 0
}

pub(crate) fn set_bound_keys(keys: &[char]) {
    BOUND.store(bound_mask(keys), Ordering::Relaxed);
    refresh_key_layout();
}

/* ------------------------------------------- keys by the user's layout */

/// The letter or digit each keycode types on the user's layout (0: none).
static LAYOUT: [AtomicU8; 128] = [const { AtomicU8::new(0) }; 128];
static LAYOUT_READ: AtomicBool = AtomicBool::new(false);

/// Reads the current keyboard layout on the main thread (TIS must run
/// there) without waiting for it: the table is used from the next key on.
pub(crate) fn refresh_key_layout() {
    super::main_thread::spawn_on_main(|| {
        if let Some(table) = layout_table() {
            for (code, c) in table.iter().enumerate() {
                LAYOUT[code].store(*c, Ordering::Relaxed);
            }
            LAYOUT_READ.store(true, Ordering::Relaxed);
        }
    });
}

/// Main thread only. For each keycode, the lowercase letter or digit it
/// types; a digit row that needs Shift (AZERTY) gives its digit.
fn layout_table() -> Option<[u8; 128]> {
    use core_foundation::data::{CFDataGetBytePtr, CFDataRef};
    // SAFETY: main thread; returns a +1 source or NULL.
    let source = unsafe { ffi::TISCopyCurrentKeyboardLayoutInputSource() };
    if source.is_null() {
        return None;
    }
    // SAFETY: get rule: the CFData is owned by `source`, which outlives its use.
    let data = unsafe { ffi::TISGetInputSourceProperty(source, ffi::kTISPropertyUnicodeKeyLayoutData) } as CFDataRef;
    let mut table = [0u8; 128];
    let mut found = 0;
    if !data.is_null() {
        // SAFETY: `data` is a live CFData holding a UCKeyboardLayout.
        let layout = unsafe { CFDataGetBytePtr(data) }.cast::<c_void>();
        // SAFETY: plain query (main thread).
        let keyboard_type = u32::from(unsafe { ffi::LMGetKbdType() });
        for code in 0u16..128 {
            let plain = translate(layout, keyboard_type, code, 0).map(|c| c.to_ascii_lowercase());
            let shifted = translate(layout, keyboard_type, code, 2);
            let c = match (plain, shifted) {
                (Some(c), _) if c.is_ascii_lowercase() || c.is_ascii_digit() => Some(c),
                (_, Some(d)) if d.is_ascii_digit() => Some(d),
                _ => None,
            };
            if let Some(c) = c {
                table[code as usize] = c as u8;
                found += 1;
            }
        }
    }
    // SAFETY: releases the +1 input source copied above.
    unsafe { CFRelease(source as CFTypeRef) };
    (found >= 26).then_some(table)
}

fn translate(layout: *const c_void, keyboard_type: u32, code: u16, modifiers: u32) -> Option<char> {
    if layout.is_null() {
        return None;
    }
    let (mut dead, mut length, mut chars) = (0u32, 0usize, [0u16; 4]);
    // SAFETY: `layout` points at the live UCKeyboardLayout; the out pointers are valid and `chars.len()` bounds the write.
    let status =
        unsafe { ffi::UCKeyTranslate(layout, code, ffi::kUCKeyActionDown, modifiers, keyboard_type, ffi::kUCKeyTranslateNoDeadKeysMask, &mut dead, chars.len(), &mut length, chars.as_mut_ptr()) };
    if status != 0 || length != 1 {
        return None;
    }
    char::from_u32(u32::from(chars[0]))
}

/// The letter or digit a key types on the user's layout; the US position
/// until the layout was read.
pub(crate) fn current_identity(code: u16) -> Option<char> {
    if LAYOUT_READ.load(Ordering::Relaxed) {
        let c = LAYOUT.get(code as usize).map(|a| a.load(Ordering::Relaxed)).unwrap_or(0);
        return (c != 0).then_some(c as char);
    }
    key_identity(code)
}

/// The bit of a letter or digit in the bound-keys mask.
pub(crate) fn key_bit(key: char) -> Option<u64> {
    match key {
        'a'..='z' => Some(1 << (key as u64 - 'a' as u64)),
        '0'..='9' => Some(1 << (26 + key as u64 - '0' as u64)),
        _ => None,
    }
}

pub(crate) fn bound_mask(keys: &[char]) -> u64 {
    keys.iter().filter_map(|k| key_bit(k.to_ascii_lowercase())).fold(0, |m, b| m | b)
}

/// The letter or digit on a key, by its macOS virtual keycode (ANSI positions,
/// so "fn + A" is the key where A is on a US keyboard).
pub(crate) fn key_identity(code: u16) -> Option<char> {
    const KEYS: [(u16, char); 36] = [
        (0x00, 'a'),
        (0x0B, 'b'),
        (0x08, 'c'),
        (0x02, 'd'),
        (0x0E, 'e'),
        (0x03, 'f'),
        (0x05, 'g'),
        (0x04, 'h'),
        (0x22, 'i'),
        (0x26, 'j'),
        (0x28, 'k'),
        (0x25, 'l'),
        (0x2E, 'm'),
        (0x2D, 'n'),
        (0x1F, 'o'),
        (0x23, 'p'),
        (0x0C, 'q'),
        (0x0F, 'r'),
        (0x01, 's'),
        (0x11, 't'),
        (0x20, 'u'),
        (0x09, 'v'),
        (0x0D, 'w'),
        (0x07, 'x'),
        (0x10, 'y'),
        (0x06, 'z'),
        (0x1D, '0'),
        (0x12, '1'),
        (0x13, '2'),
        (0x14, '3'),
        (0x15, '4'),
        (0x17, '5'),
        (0x16, '6'),
        (0x1A, '7'),
        (0x1C, '8'),
        (0x19, '9'),
    ];
    KEYS.iter().find(|(c, _)| *c == code).map(|(_, k)| *k)
}

pub(crate) fn set_capture_escape(on: bool) {
    CAPTURE_ESCAPE.store(on, Ordering::Relaxed);
}

pub(crate) fn set_answer_front(front: Option<Front>) {
    *lock(&ANSWER_FRONT) = front;
}

pub(crate) fn set_answer_typing(on: bool) {
    ANSWER_TYPING.store(on, Ordering::Relaxed);
}

/// The front request as the tap reads it: never waits for the lock (a setter
/// holds it for a moment only); busy reads as nothing waiting, so the key passes.
fn answer_front() -> Option<Front> {
    match ANSWER_FRONT.try_lock() {
        Ok(front) => *front,
        Err(std::sync::TryLockError::Poisoned(p)) => *p.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// Tab and Esc while a request waits in the approval queue
/// (`flowship_core::answer_keys`). Some when the event is a Tab or Esc press
/// or release the answer keys take; None hands the event on to the trigger
/// machine (and so to Esc's other uses, then the app in front). Pure.
pub(crate) fn answer_key(held: &mut Held, front: Option<Front>, typing: bool, raw: RawKey, flags: u64, now_ms: u64) -> Option<Taken> {
    let key = |code: u16| match code {
        keycode::TAB => Key::Tab,
        keycode::ESCAPE => Key::Escape,
        _ => Key::Other,
    };
    match raw {
        RawKey::Down { code, repeat } if key(code) != Key::Other => {
            let taken = held.down(front, typing, key(code), flags & ANSWER_MODIFIERS != 0, repeat, now_ms);
            taken.swallow.then_some(taken)
        }
        RawKey::Up { code } if key(code) != Key::Other => held.up(key(code)).then_some(Taken { swallow: true, answer: None }),
        _ => None,
    }
}

/// The modifiers that make a press of the emergency key part of a shortcut. Caps Lock is not one: the stop works with it on.
const STOP_MODIFIERS: u64 = ANSWER_MODIFIERS;

/// What one keyboard event is for the emergency stop; None for a held key's
/// repeats, which say nothing new. `flags` are the event's. Pure.
pub(crate) fn stop_stroke(key: StopKey, raw: RawKey, flags: u64) -> Option<Stroke> {
    let (code, generic, left, right) = match key {
        StopKey::RightCommand => (keycode::RIGHT_COMMAND, ffi::kCGEventFlagMaskCommand, ffi::NX_DEVICELCMDKEYMASK, ffi::NX_DEVICERCMDKEYMASK),
        StopKey::RightOption => (keycode::RIGHT_OPTION, ffi::kCGEventFlagMaskAlternate, ffi::NX_DEVICELALTKEYMASK, ffi::NX_DEVICERALTKEYMASK),
        StopKey::RightControl => (keycode::RIGHT_CONTROL, ffi::kCGEventFlagMaskControl, ffi::NX_DEVICELCTLKEYMASK, ffi::NX_DEVICERCTLKEYMASK),
        StopKey::RightShift => (keycode::RIGHT_SHIFT, ffi::kCGEventFlagMaskShift, ffi::NX_DEVICELSHIFTKEYMASK, ffi::NX_DEVICERSHIFTKEYMASK),
        StopKey::Escape => {
            let alone = flags & STOP_MODIFIERS == 0;
            return match raw {
                RawKey::Down { repeat: true, .. } => None,
                RawKey::Down { code: keycode::ESCAPE, .. } => Some(Stroke::Down { alone }),
                RawKey::Up { code: keycode::ESCAPE } => Some(Stroke::Up { alone }),
                _ => Some(Stroke::Other),
            };
        }
    };
    match raw {
        RawKey::Down { repeat: true, .. } => None,
        RawKey::Flags { code: c, flags } if c == code => {
            let alone = flags & STOP_MODIFIERS & !generic == 0 && flags & left == 0;
            Some(if right_side_down(flags, generic, left, right) { Stroke::Down { alone } } else { Stroke::Up { alone } })
        }
        _ => Some(Stroke::Other),
    }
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/* ------------------------------------------------------ pure key handling */

/// The trigger as the macOS listener understands it: `CtrlWin` (the Windows
/// default) has no Mac equivalent and maps to `Fn`.
pub(crate) fn effective_trigger(trigger: Trigger) -> Trigger {
    match trigger {
        Trigger::CtrlWin => Trigger::Fn,
        other => other,
    }
}

/// The keycode that carries a trigger.
pub(crate) fn trigger_keycode(trigger: Trigger) -> u16 {
    match effective_trigger(trigger) {
        Trigger::Fn | Trigger::CtrlWin => keycode::FUNCTION,
        Trigger::RightOption => keycode::RIGHT_OPTION,
        Trigger::RightCommand => keycode::RIGHT_COMMAND,
        Trigger::F19 => keycode::F19,
    }
}

/// Whether a modifier trigger is down according to an event's flags.
/// `None` for `F19`, which is an ordinary key.
pub(crate) fn modifier_trigger_down(trigger: Trigger, flags: u64) -> Option<bool> {
    match effective_trigger(trigger) {
        Trigger::Fn | Trigger::CtrlWin => Some(flags & ffi::kCGEventFlagMaskSecondaryFn != 0),
        Trigger::RightOption => Some(right_side_down(flags, ffi::kCGEventFlagMaskAlternate, ffi::NX_DEVICELALTKEYMASK, ffi::NX_DEVICERALTKEYMASK)),
        Trigger::RightCommand => Some(right_side_down(flags, ffi::kCGEventFlagMaskCommand, ffi::NX_DEVICELCMDKEYMASK, ffi::NX_DEVICERCMDKEYMASK)),
        Trigger::F19 => None,
    }
}

/// Right-hand modifier test from the device-dependent flag bits. Events that
/// carry no device bits for this modifier at all fall back to the generic bit.
fn right_side_down(flags: u64, generic: u64, left: u64, right: u64) -> bool {
    if flags & right != 0 {
        return true;
    }
    if flags & generic == 0 {
        return false;
    }
    flags & (left | right) == 0
}

/// One keyboard event as the state machine sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RawKey {
    Down { code: u16, repeat: bool },
    Up { code: u16 },
    Flags { code: u16, flags: u64 },
}

/// What to do with one event: swallow it or pass it on, and what to report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub swallow: bool,
    pub events: [Option<KeyEvent>; 4],
}

impl Outcome {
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

/// Trigger and chord tracking. Pure: no system calls, so it is unit tested.
#[derive(Debug, Default)]
pub(crate) struct KeyMachine {
    /// The (effective) trigger currently held, if any.
    held: Option<Trigger>,
    control_down: bool,
    /// Option, for voice edits on fn + Option. Not watched while Right Option is the trigger.
    option_down: bool,
    swallow_space_up: bool,
    swallow_escape_up: bool,
    swallow_f19_up: bool,
    /// Bound second keys that went down with the trigger, by keycode: their key-ups are swallowed too.
    swallow_bound_up: u128,
}

impl KeyMachine {
    #[cfg(test)]
    pub(crate) fn handle(&mut self, trigger: Trigger, capture_escape: bool, raw: RawKey) -> Outcome {
        self.handle_with(trigger, capture_escape, 0, raw)
    }

    /// As `handle`, with the second keys bound to a function (`bound_mask`),
    /// keys read on the user's layout.
    pub(crate) fn handle_with(&mut self, trigger: Trigger, capture_escape: bool, bound: u64, raw: RawKey) -> Outcome {
        self.handle_keyed(trigger, capture_escape, bound, &current_identity, raw)
    }

    /// As `handle_with`, with the layout passed in (tests use other layouts).
    pub(crate) fn handle_keyed(&mut self, trigger: Trigger, capture_escape: bool, bound: u64, identity: &dyn Fn(u16) -> Option<char>, raw: RawKey) -> Outcome {
        let trigger = effective_trigger(trigger);
        let mut out = Outcome::default();
        // The trigger was changed while a press was open: close that press.
        if self.held.is_some_and(|held| held != trigger) {
            self.held = None;
            out.push(KeyEvent::TriggerUp);
        }
        match raw {
            RawKey::Flags { code, flags } => self.on_flags(trigger, code, flags, &mut out),
            RawKey::Down { code, repeat } => self.on_down(trigger, capture_escape, bound, identity, code, repeat, &mut out),
            RawKey::Up { code } => self.on_up(trigger, code, &mut out),
        }
        out
    }

    fn on_flags(&mut self, trigger: Trigger, code: u16, flags: u64, out: &mut Outcome) {
        let control_now = flags & ffi::kCGEventFlagMaskControl != 0;
        if code == keycode::CONTROL || code == keycode::RIGHT_CONTROL {
            if control_now && !self.control_down && self.held.is_some() {
                out.push(KeyEvent::CommandWithTrigger);
            }
            self.control_down = control_now;
            return;
        }
        self.control_down = control_now;
        // Option is watched like Control (it passes through), except when Right Option is the trigger.
        let watch_option = trigger != Trigger::RightOption;
        let option_now = watch_option && flags & ffi::kCGEventFlagMaskAlternate != 0;
        if watch_option && (code == keycode::OPTION || code == keycode::RIGHT_OPTION) {
            if option_now && !self.option_down && self.held.is_some() {
                out.push(KeyEvent::OptionWithTrigger);
            }
            self.option_down = option_now;
            return;
        }
        self.option_down = option_now;
        if code != trigger_keycode(trigger) {
            return;
        }
        let Some(down) = modifier_trigger_down(trigger, flags) else {
            return;
        };
        if down && self.held.is_none() {
            self.held = Some(trigger);
            out.push(KeyEvent::TriggerDown);
            if self.control_down {
                out.push(KeyEvent::CommandWithTrigger);
            }
            if self.option_down {
                out.push(KeyEvent::OptionWithTrigger);
            }
        } else if !down && self.held.is_some() {
            self.held = None;
            out.push(KeyEvent::TriggerUp);
        }
        // The bare fn/Globe flags change is swallowed so the Globe action (emoji
        // picker, input source switch) does not fire. Best effort: unproven on
        // every macOS version, which is why onboarding also asks for "Do Nothing".
        out.swallow = trigger == Trigger::Fn;
    }

    #[allow(clippy::too_many_arguments)]
    fn on_down(&mut self, trigger: Trigger, capture_escape: bool, bound: u64, identity: &dyn Fn(u16) -> Option<char>, code: u16, repeat: bool, out: &mut Outcome) {
        if trigger == Trigger::F19 && code == keycode::F19 {
            out.swallow = true;
            self.swallow_f19_up = true;
            if !repeat && self.held.is_none() {
                self.held = Some(trigger);
                out.push(KeyEvent::TriggerDown);
                if self.control_down {
                    out.push(KeyEvent::CommandWithTrigger);
                }
                if self.option_down {
                    out.push(KeyEvent::OptionWithTrigger);
                }
            }
            return;
        }
        if trigger == Trigger::Fn && code == keycode::GLOBE_ACTION {
            out.swallow = true;
            return;
        }
        if code == keycode::ESCAPE && capture_escape {
            out.swallow = true;
            self.swallow_escape_up = true;
            if !repeat {
                out.push(KeyEvent::Escape);
            }
            return;
        }
        if self.held.is_none() {
            return;
        }
        if code == keycode::SPACE {
            out.swallow = true;
            self.swallow_space_up = true;
            if !repeat {
                out.push(KeyEvent::SpaceWithTrigger);
            }
            return;
        }
        // A bound second key: reported by its identity and swallowed, so the
        // letter is not typed into the front app.
        if let Some(key) = identity(code).filter(|k| key_bit(*k).is_some_and(|b| bound & b != 0)) {
            out.swallow = true;
            if code < 128 {
                self.swallow_bound_up |= 1u128 << code;
            }
            if !repeat {
                out.push(KeyEvent::BoundWithTrigger(key));
            }
            return;
        }
        if !repeat {
            out.push(KeyEvent::OtherWithTrigger);
        }
    }

    fn on_up(&mut self, trigger: Trigger, code: u16, out: &mut Outcome) {
        if trigger == Trigger::F19 && code == keycode::F19 {
            out.swallow = self.swallow_f19_up || self.held.is_some();
            self.swallow_f19_up = false;
            if self.held.take().is_some() {
                out.push(KeyEvent::TriggerUp);
            }
            return;
        }
        if trigger == Trigger::Fn && code == keycode::GLOBE_ACTION {
            out.swallow = true;
            return;
        }
        if code == keycode::ESCAPE && self.swallow_escape_up {
            self.swallow_escape_up = false;
            out.swallow = true;
            return;
        }
        if code == keycode::SPACE && self.swallow_space_up {
            self.swallow_space_up = false;
            out.swallow = true;
        }
        if code < 128 && self.swallow_bound_up & (1u128 << code) != 0 {
            self.swallow_bound_up &= !(1u128 << code);
            out.swallow = true;
        }
    }

    /// Re-syncs with the hardware state after the tap was disabled and events
    /// may have been missed. Returns `TriggerUp` if the trigger was released
    /// in the meantime.
    pub(crate) fn reconcile(&mut self, trigger: Trigger, flags_now: u64, f19_down: bool) -> Option<KeyEvent> {
        let trigger = effective_trigger(trigger);
        self.control_down = flags_now & ffi::kCGEventFlagMaskControl != 0;
        self.option_down = trigger != Trigger::RightOption && flags_now & ffi::kCGEventFlagMaskAlternate != 0;
        self.swallow_space_up = false;
        self.swallow_escape_up = false;
        let held = self.held?;
        let still_down = held == trigger && modifier_trigger_down(trigger, flags_now).unwrap_or(f19_down);
        if still_down {
            return None;
        }
        self.held = None;
        self.swallow_f19_up = false;
        Some(KeyEvent::TriggerUp)
    }
}

/* ---------------------------------------------------------- tap plumbing */

/// A retained CFRunLoop of the tap thread, so other threads can stop it.
struct RunLoopHandle(CFRunLoopRef);

// SAFETY: CFRunLoop is a thread-safe CF object; other threads only call
// `CFRunLoopStop` and `CFRelease` on it, both documented as thread-safe.
unsafe impl Send for RunLoopHandle {}

impl Drop for RunLoopHandle {
    fn drop(&mut self) {
        // SAFETY: the handle holds one retain taken in `run_tap_thread`.
        unsafe { CFRelease(self.0 as CFTypeRef) };
    }
}

struct ActiveTap {
    stop: Arc<AtomicBool>,
    run_loop: RunLoopHandle,
}

fn stop_active_tap() {
    if let Some(active) = lock(&ACTIVE).take() {
        active.stop.store(true, Ordering::Release);
        // SAFETY: the run loop is retained by the handle; stopping a run loop
        // that has already exited is a no-op.
        unsafe { CFRunLoopStop(active.run_loop.0) };
    }
}

/// State owned by the tap thread and shared with its callbacks through the
/// tap's `userInfo` pointer. Only the tap thread touches it.
struct TapContext {
    tx: Sender<KeyEvent>,
    port: Cell<CFMachPortRef>,
    machine: RefCell<KeyMachine>,
    /// Tab and Esc presses the answer keys took, so their repeats and releases are taken too.
    answers: RefCell<Held>,
    /// The emergency stop's taps so far.
    emergency: Cell<Recognizer>,
    lost: Cell<bool>,
}

impl TapContext {
    /// Counts one stroke toward the emergency stop. No lock, no allocation but the channel's own, nothing swallowed.
    fn emergency(&self, stroke: impl FnOnce(StopKey) -> Option<Stroke>) {
        let shortcut = Shortcut::unpack(EMERGENCY.load(Ordering::Relaxed));
        let Some(stroke) = stroke(shortcut.key) else { return };
        let now = super::super::clock_ms();
        let mut recognizer = self.emergency.get();
        let step = recognizer.on(shortcut, stroke, now);
        self.emergency.set(recognizer);
        if let Some(step) = step {
            crate::emergency::from_key(step, now);
        }
    }

    /// The tap was disabled by a timeout or by user input: turn it back on and
    /// catch up with keys released while it was off.
    fn recover(&self) {
        let port = self.port.get();
        if port.is_null() || self.lost.get() {
            return;
        }
        // SAFETY: `port` is the live tap created and owned by this thread.
        let enabled = unsafe {
            ffi::CGEventTapEnable(port, true);
            ffi::CGEventTapIsEnabled(port)
        };
        // The probe, not AXIsProcessTrusted, says whether the grant is gone (D96).
        if !enabled || !probe_active_tap() {
            self.give_up();
            return;
        }
        // Presses may have been missed: the emergency stop counts from nothing.
        self.emergency.set(Recognizer::new());
        // SAFETY: plain queries of the global hardware state.
        let (flags, f19_down) = unsafe { (ffi::CGEventSourceFlagsState(ffi::kCGEventSourceStateHIDSystemState), ffi::CGEventSourceKeyState(ffi::kCGEventSourceStateHIDSystemState, keycode::F19)) };
        if let Ok(mut machine) = self.machine.try_borrow_mut()
            && let Some(event) = machine.reconcile(current_trigger(), flags, f19_down)
        {
            let _ = self.tx.send(event);
        }
    }

    /// Periodic health check (every [`WATCHDOG_SECONDS`]).
    fn watchdog(&self) {
        let port = self.port.get();
        if port.is_null() || self.lost.get() {
            return;
        }
        // SAFETY: `port` is the live tap owned by this thread.
        let enabled = unsafe {
            if !ffi::CGEventTapIsEnabled(port) {
                ffi::CGEventTapEnable(port, true);
            }
            ffi::CGEventTapIsEnabled(port)
        };
        if !(enabled && probe_active_tap()) {
            self.give_up();
        }
    }

    /// Reports `ListenerLost` once, disables the tap and ends the run loop.
    fn give_up(&self) {
        if self.lost.replace(true) {
            return;
        }
        let port = self.port.get();
        if !port.is_null() {
            // SAFETY: `port` is the live tap owned by this thread.
            unsafe { ffi::CGEventTapEnable(port, false) };
        }
        let _ = self.tx.send(KeyEvent::ListenerLost);
        // SAFETY: stops this thread's own run loop; `run_tap_thread` cleans up.
        unsafe { CFRunLoopStop(CFRunLoopGetCurrent()) };
    }
}

fn run_tap_thread(tx: Sender<KeyEvent>, stop: Arc<AtomicBool>, ready: mpsc::Sender<Result<RunLoopHandle, PlatformError>>) {
    let context = Box::into_raw(Box::new(TapContext {
        tx,
        port: Cell::new(ptr::null_mut()),
        machine: RefCell::new(KeyMachine::default()),
        answers: RefCell::new(Held::default()),
        emergency: Cell::new(Recognizer::new()),
        lost: Cell::new(false),
    }));

    // SAFETY: `tap_callback` matches `CGEventTapCallBack`; `context` stays
    // alive until after the tap is invalidated at the end of this function.
    let port = unsafe { ffi::CGEventTapCreate(ffi::kCGSessionEventTap, ffi::kCGHeadInsertEventTap, ffi::kCGEventTapOptionDefault, TAP_EVENTS, tap_callback, context.cast()) };
    if port.is_null() {
        // SAFETY: no tap exists, so nothing else can reach `context`.
        drop(unsafe { Box::from_raw(context) });
        let _ = ready.send(Err(PlatformError::MissingPermission("Accessibility")));
        return;
    }
    // SAFETY: `context` is valid and only this thread uses it.
    unsafe { (*context).port.set(port) };

    // SAFETY: `port` is a live CFMachPortRef returned by CGEventTapCreate.
    let source = unsafe { CFMachPortCreateRunLoopSource(kCFAllocatorDefault, port.cast(), 0) };
    if source.is_null() {
        // SAFETY: tear down the unused tap, then free the context nobody else holds.
        unsafe {
            CFMachPortInvalidate(port.cast());
            CFRelease(port as CFTypeRef);
            drop(Box::from_raw(context));
        }
        let _ = ready.send(Err(PlatformError::Other("could not attach the key listener to its run loop".into())));
        return;
    }

    // SAFETY: this thread's run loop; `source` and `port` are live.
    let run_loop = unsafe {
        let run_loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
        ffi::CGEventTapEnable(port, true);
        run_loop
    };

    let mut timer_context = CFRunLoopTimerContext { version: 0, info: context.cast(), retain: None, release: None, copyDescription: None };
    // SAFETY: the timer context is copied by CFRunLoopTimerCreate; `info`
    // (the TapContext) outlives the timer, which is invalidated below first.
    let timer = unsafe { CFRunLoopTimerCreate(kCFAllocatorDefault, CFAbsoluteTimeGetCurrent() + WATCHDOG_SECONDS, WATCHDOG_SECONDS, 0, 0, watchdog_callback, &mut timer_context) };
    if !timer.is_null() {
        // SAFETY: adds a live timer to this thread's run loop.
        unsafe { CFRunLoopAddTimer(run_loop, timer, kCFRunLoopCommonModes) };
    }

    // SAFETY: one extra retain, released by `RunLoopHandle::drop`.
    unsafe { CFRetain(run_loop as CFTypeRef) };
    TAPS_RUNNING.fetch_add(1, Ordering::SeqCst);
    if ready.send(Ok(RunLoopHandle(run_loop))).is_err() {
        // The starter timed out and is gone; nobody would ever stop us.
        stop.store(true, Ordering::Release);
    }

    // SAFETY (loop): `context` is valid until freed below; the run loop calls
    // the tap and timer callbacks on this thread only.
    while !stop.load(Ordering::Acquire) && !unsafe { (*context).lost.get() } {
        unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 1.0, 0) };
    }

    TAPS_RUNNING.fetch_sub(1, Ordering::SeqCst);
    // SAFETY: tear down in reverse order on the owning thread; after this no
    // callback can run, so freeing the context is sound.
    unsafe {
        ffi::CGEventTapEnable(port, false);
        if !timer.is_null() {
            CFRunLoopTimerInvalidate(timer);
            CFRelease(timer as CFTypeRef);
        }
        CFRunLoopRemoveSource(run_loop, source, kCFRunLoopCommonModes);
        CFMachPortInvalidate(port.cast());
        CFRelease(source as CFTypeRef);
        CFRelease(port as CFTypeRef);
        drop(Box::from_raw(context));
    }
}

unsafe extern "C" fn tap_callback(_proxy: CGEventTapProxy, event_type: u32, event: CGEventRef, user_info: *mut c_void) -> CGEventRef {
    if user_info.is_null() {
        return event;
    }
    // SAFETY: `user_info` is the TapContext created by `run_tap_thread`, which
    // outlives the tap; this callback only runs on that thread's run loop.
    let context = unsafe { &*user_info.cast::<TapContext>() };
    // A panic must never unwind into CoreGraphics; pass the event on instead.
    match catch_unwind(AssertUnwindSafe(|| handle_tap_event(context, event_type, event))) {
        Ok(true) => ptr::null_mut(),
        _ => event,
    }
}

/// Returns true when the event should be swallowed.
fn handle_tap_event(context: &TapContext, event_type: u32, event: CGEventRef) -> bool {
    match event_type {
        ffi::kCGEventTapDisabledByTimeout | ffi::kCGEventTapDisabledByUserInput => {
            context.recover();
            false
        }
        ffi::kCGEventLeftMouseDown | ffi::kCGEventRightMouseDown | ffi::kCGEventOtherMouseDown => {
            // SAFETY: a non-null event is the live CGEventRef handed to this callback.
            if !event.is_null() && unsafe { ffi::CGEventGetIntegerValueField(event, ffi::kCGEventSourceUserData) } != SYNTHETIC_EVENT_TAG {
                context.emergency(|_| Some(Stroke::Other));
            }
            false
        }
        ffi::kCGEventKeyDown | ffi::kCGEventKeyUp | ffi::kCGEventFlagsChanged => {
            if event.is_null() {
                return false;
            }
            // SAFETY: `event` is the live CGEventRef handed to this callback.
            let tag = unsafe { ffi::CGEventGetIntegerValueField(event, ffi::kCGEventSourceUserData) };
            if tag == SYNTHETIC_EVENT_TAG {
                return false;
            }
            // SAFETY: as above.
            let code = unsafe { ffi::CGEventGetIntegerValueField(event, ffi::kCGKeyboardEventKeycode) };
            let code = u16::try_from(code).unwrap_or(u16::MAX);
            let raw = match event_type {
                ffi::kCGEventKeyDown => {
                    // SAFETY: as above.
                    let repeat = unsafe { ffi::CGEventGetIntegerValueField(event, ffi::kCGKeyboardEventAutorepeat) };
                    RawKey::Down { code, repeat: repeat != 0 }
                }
                ffi::kCGEventKeyUp => RawKey::Up { code },
                _ => {
                    // SAFETY: as above.
                    let flags = unsafe { ffi::CGEventGetFlags(event) };
                    RawKey::Flags { code, flags }
                }
            };
            // First of all, so nothing that takes a key can hide it from the emergency stop.
            // SAFETY: as above.
            context.emergency(|key| stop_stroke(key, raw, unsafe { ffi::CGEventGetFlags(event) }));
            // A request waiting in the approval queue: Tab allows it, Esc denies it, before anything else sees the key.
            if let Ok(mut answers) = context.answers.try_borrow_mut() {
                let flags = match raw {
                    // SAFETY: as above.
                    RawKey::Down { code: keycode::TAB | keycode::ESCAPE, .. } => unsafe { ffi::CGEventGetFlags(event) },
                    _ => 0,
                };
                if let Some(taken) = answer_key(&mut answers, answer_front(), ANSWER_TYPING.load(Ordering::Relaxed), raw, flags, super::super::clock_ms()) {
                    if let Some((ticket, answer)) = taken.answer {
                        let event = match answer {
                            Answer::Open => KeyEvent::OpenQuestion { ticket },
                            Answer::Allow | Answer::Deny => KeyEvent::Answer { ticket, allow: answer == Answer::Allow },
                        };
                        let _ = context.tx.send(event);
                    }
                    return taken.swallow;
                }
            }
            let Ok(mut machine) = context.machine.try_borrow_mut() else {
                return false;
            };
            let outcome = machine.handle_with(current_trigger(), CAPTURE_ESCAPE.load(Ordering::Relaxed), BOUND.load(Ordering::Relaxed), raw);
            for reported in outcome.events.into_iter().flatten() {
                let _ = context.tx.send(reported);
            }
            outcome.swallow
        }
        _ => false,
    }
}

extern "C" fn watchdog_callback(_timer: CFRunLoopTimerRef, info: *mut c_void) {
    if info.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `info` is the TapContext; the timer is invalidated before the
        // context is freed, and it fires on the tap thread only.
        let context = unsafe { &*info.cast::<TapContext>() };
        context.watchdog();
    }));
}

/// Whether FlowShip may tap the keyboard: `AXIsProcessTrusted`, or failing
/// that a probe tap, since the first can lag a grant made while FlowShip runs.
pub(crate) fn accessibility_ready() -> bool {
    // SAFETY: plain query without arguments.
    (unsafe { accessibility_sys::AXIsProcessTrusted() }) || probe_active_tap()
}

/// What each Accessibility check says, for the log while FlowShip waits.
pub(crate) fn accessibility_checks() -> (bool, bool) {
    // SAFETY: plain query without arguments.
    (unsafe { accessibility_sys::AXIsProcessTrusted() }, probe_active_tap())
}

/// Creates and immediately discards an active keyboard tap. NULL means the
/// Accessibility grant is gone (removing the app from the list does not
/// reliably change `AXIsProcessTrusted` while the process runs, and a grant
/// made while it runs can take a while to show there).
pub(crate) fn probe_active_tap() -> bool {
    // SAFETY: the probe tap is never attached to a run loop and is disabled,
    // invalidated and released right away; its callback never runs.
    unsafe {
        let probe = ffi::CGEventTapCreate(ffi::kCGSessionEventTap, ffi::kCGHeadInsertEventTap, ffi::kCGEventTapOptionDefault, 1 << ffi::kCGEventKeyDown, probe_callback, ptr::null_mut());
        if probe.is_null() {
            return false;
        }
        ffi::CGEventTapEnable(probe, false);
        CFMachPortInvalidate(probe.cast());
        CFRelease(probe as CFTypeRef);
        true
    }
}

unsafe extern "C" fn probe_callback(_proxy: CGEventTapProxy, _event_type: u32, event: CGEventRef, _user_info: *mut c_void) -> CGEventRef {
    event
}

/* ------------------------------------------------------------------ tests */

#[cfg(test)]
mod tests {
    use super::*;

    const FN: u64 = ffi::kCGEventFlagMaskSecondaryFn;
    const CTRL: u64 = ffi::kCGEventFlagMaskControl;

    fn flags(code: u16, flags: u64) -> RawKey {
        RawKey::Flags { code, flags }
    }
    fn down(code: u16) -> RawKey {
        RawKey::Down { code, repeat: false }
    }
    fn repeat(code: u16) -> RawKey {
        RawKey::Down { code, repeat: true }
    }
    fn up(code: u16) -> RawKey {
        RawKey::Up { code }
    }

    const RCMD: u64 = ffi::kCGEventFlagMaskCommand | ffi::NX_DEVICERCMDKEYMASK;

    /// Runs events through the stop's reading of them; true when it fires.
    fn stops(shortcut: Shortcut, events: &[(RawKey, u64, u64)]) -> bool {
        let mut r = Recognizer::new();
        events.iter().any(|(raw, flags, at)| stop_stroke(shortcut.key, *raw, *flags).and_then(|s| r.on(shortcut, s, *at)) == Some(flowship_core::emergency::Step::Fire))
    }

    #[test]
    fn emergency_taps_of_right_command_fire_and_shortcuts_do_not() {
        let s = Shortcut::default();
        let tap = |at: u64| [(flags(keycode::RIGHT_COMMAND, RCMD), RCMD, at), (flags(keycode::RIGHT_COMMAND, 0), 0, at + 60)];
        assert!(stops(s, &[tap(0), tap(200), tap(400)].concat()));
        assert!(!stops(s, &[tap(0), tap(200)].concat()));
        // Caps Lock on changes nothing.
        let caps = 0x1_0000;
        let locked = |at: u64| [(flags(keycode::RIGHT_COMMAND, RCMD | caps), RCMD | caps, at), (flags(keycode::RIGHT_COMMAND, caps), caps, at + 60)];
        assert!(stops(s, &[locked(0), locked(200), locked(400)].concat()));
        // The left Command key never counts, nor right Command with the left one held.
        let left = ffi::kCGEventFlagMaskCommand | ffi::NX_DEVICELCMDKEYMASK;
        let lefts = |at: u64| [(flags(0x37, left), left, at), (flags(0x37, 0), 0, at + 60)];
        assert!(!stops(s, &[lefts(0), lefts(200), lefts(400)].concat()));
        let both = |at: u64| [(flags(keycode::RIGHT_COMMAND, left | RCMD), left | RCMD, at), (flags(keycode::RIGHT_COMMAND, left), left, at + 60)];
        assert!(!stops(s, &[both(0), both(200), both(400)].concat()));
        // Command-C typed three times with the right key.
        let copy = |at: u64| [(flags(keycode::RIGHT_COMMAND, RCMD), RCMD, at), (down(0x08), RCMD, at + 20), (up(0x08), RCMD, at + 40), (flags(keycode::RIGHT_COMMAND, 0), 0, at + 60)];
        assert!(!stops(s, &[copy(0), copy(200), copy(400)].concat()));
        // Shift held.
        let shift = ffi::kCGEventFlagMaskShift;
        let shifted = |at: u64| [(flags(keycode::RIGHT_COMMAND, RCMD | shift), RCMD | shift, at), (flags(keycode::RIGHT_COMMAND, shift), shift, at + 60)];
        assert!(!stops(s, &[shifted(0), shifted(200), shifted(400)].concat()));
    }

    #[test]
    fn emergency_works_with_every_key_it_offers() {
        let cases = [
            (StopKey::RightOption, keycode::RIGHT_OPTION, ffi::kCGEventFlagMaskAlternate | ffi::NX_DEVICERALTKEYMASK),
            (StopKey::RightControl, keycode::RIGHT_CONTROL, ffi::kCGEventFlagMaskControl | ffi::NX_DEVICERCTLKEYMASK),
            (StopKey::RightShift, keycode::RIGHT_SHIFT, ffi::kCGEventFlagMaskShift | ffi::NX_DEVICERSHIFTKEYMASK),
        ];
        for (key, code, on) in cases {
            let s = Shortcut { key, ..Shortcut::default() };
            let tap = |at: u64| [(flags(code, on), on, at), (flags(code, 0), 0, at + 60)];
            assert!(stops(s, &[tap(0), tap(200), tap(400)].concat()), "{key:?}");
        }
        let esc = Shortcut { key: StopKey::Escape, ..Shortcut::default() };
        let tap = |at: u64| [(down(keycode::ESCAPE), 0, at), (up(keycode::ESCAPE), 0, at + 60)];
        assert!(stops(esc, &[tap(0), tap(200), tap(400)].concat()));
        // Held Esc repeats: one long press, never three.
        let held: Vec<_> = std::iter::once((down(keycode::ESCAPE), 0, 0)).chain((1..9).map(|i| (repeat(keycode::ESCAPE), 0, i * 80))).chain([(up(keycode::ESCAPE), 0, 800)]).collect();
        assert!(!stops(esc, &held));
    }

    #[test]
    fn chord_reports_a_bound_key_by_identity_and_swallows_it() {
        let mut m = KeyMachine::default();
        let bound = bound_mask(&['a', '7']);
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, FN));
        let o = m.handle_with(Trigger::Fn, false, bound, down(0x00));
        assert!(o.swallow, "the A is not typed into the front app");
        assert_eq!(o.reported(), vec![KeyEvent::BoundWithTrigger('a')]);
        let o = m.handle_with(Trigger::Fn, false, bound, repeat(0x00));
        assert!(o.swallow && o.reported().is_empty());
        // Its key-up is swallowed even after the trigger was released.
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, 0));
        assert!(m.handle_with(Trigger::Fn, false, bound, up(0x00)).swallow);
        // A digit works the same way.
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, FN));
        assert_eq!(m.handle_with(Trigger::Fn, false, bound, down(0x1A)).reported(), vec![KeyEvent::BoundWithTrigger('7')]);
    }

    #[test]
    fn chord_unbound_key_passes_through() {
        let mut m = KeyMachine::default();
        let bound = bound_mask(&['a']);
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, FN));
        let o = m.handle_with(Trigger::Fn, false, bound, down(0x0B));
        assert!(!o.swallow, "B is not bound: it reaches the front app");
        assert_eq!(o.reported(), vec![KeyEvent::OtherWithTrigger]);
        assert!(!m.handle_with(Trigger::Fn, false, bound, up(0x0B)).swallow);
        // Without the trigger held, a bound key is an ordinary key.
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, 0));
        let o = m.handle_with(Trigger::Fn, false, bound, down(0x00));
        assert!(!o.swallow && o.reported().is_empty());
        // Nothing bound: today's behavior.
        let mut plain = KeyMachine::default();
        plain.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        assert_eq!(plain.handle(Trigger::Fn, false, down(0x00)).reported(), vec![KeyEvent::OtherWithTrigger]);
    }

    /// The keys bound by default for a trigger, as the app computes them.
    fn default_mask(trigger: flowship_core::bindings::TriggerKind) -> u64 {
        use flowship_core::bindings::{bound_keys, defaults, effective};
        bound_mask(&bound_keys(&effective(&defaults(), trigger)))
    }

    #[test]
    fn chord_right_command_a_still_selects_all() {
        use flowship_core::bindings::TriggerKind;
        const RCMD: u64 = ffi::kCGEventFlagMaskCommand | ffi::NX_DEVICERCMDKEYMASK;
        let bound = default_mask(TriggerKind::RightCommand);
        let mut m = KeyMachine::default();
        m.handle_with(Trigger::RightCommand, false, bound, flags(keycode::RIGHT_COMMAND, RCMD));
        let o = m.handle_with(Trigger::RightCommand, false, bound, down(0x00));
        assert!(!o.swallow, "Right Command + A reaches the app (Select All)");
        assert_eq!(o.reported(), vec![KeyEvent::OtherWithTrigger]);
        // Right Option + A still types its character.
        let bound = default_mask(TriggerKind::RightOption);
        let mut m = KeyMachine::default();
        m.handle_with(Trigger::RightOption, false, bound, flags(keycode::RIGHT_OPTION, ffi::kCGEventFlagMaskAlternate | ffi::NX_DEVICERALTKEYMASK));
        assert!(!m.handle_with(Trigger::RightOption, false, bound, down(0x00)).swallow);
        // fn and F19 take no letter by default either: Agent mode is fn + Control (Step 1).
        assert_eq!(default_mask(TriggerKind::Globe), 0);
        assert_eq!(default_mask(TriggerKind::F19), 0);
    }

    #[test]
    fn chord_two_bound_keys_and_a_release_in_between() {
        let bound = bound_mask(&['a', 's']);
        let mut m = KeyMachine::default();
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, FN));
        assert!(m.handle_with(Trigger::Fn, false, bound, down(0x00)).swallow);
        assert!(m.handle_with(Trigger::Fn, false, bound, down(0x01)).swallow);
        // The trigger goes up while A is still held.
        m.handle_with(Trigger::Fn, false, bound, flags(keycode::FUNCTION, 0));
        assert!(m.handle_with(Trigger::Fn, false, bound, up(0x00)).swallow, "the first bound key's key-up");
        assert!(m.handle_with(Trigger::Fn, false, bound, up(0x01)).swallow, "the second bound key's key-up");
        // Afterwards the same keys are ordinary again.
        assert!(!m.handle_with(Trigger::Fn, false, bound, down(0x00)).swallow);
        assert!(!m.handle_with(Trigger::Fn, false, bound, up(0x00)).swallow);
    }

    #[test]
    fn chord_follows_the_users_layout() {
        // AZERTY: the key in the US "Q" position types "a".
        let azerty = |code: u16| match code {
            0x0C => Some('a'),
            0x00 => Some('q'),
            _ => key_identity(code),
        };
        let bound = bound_mask(&['a']);
        let mut m = KeyMachine::default();
        m.handle_keyed(Trigger::Fn, false, bound, &azerty, flags(keycode::FUNCTION, FN));
        let o = m.handle_keyed(Trigger::Fn, false, bound, &azerty, down(0x0C));
        assert_eq!(o.reported(), vec![KeyEvent::BoundWithTrigger('a')], "fn + the key labelled A");
        assert!(o.swallow);
        let o = m.handle_keyed(Trigger::Fn, false, bound, &azerty, down(0x00));
        assert!(!o.swallow, "the key labelled Q is not A on this layout");
    }

    #[test]
    fn chord_key_identities_cover_letters_and_digits() {
        let mut seen: Vec<char> = (0..=0x7F).filter_map(key_identity).collect();
        seen.sort();
        let want: Vec<char> = ('0'..='9').chain('a'..='z').collect();
        assert_eq!(seen, want);
        assert_eq!(bound_mask(&['A', '!']), key_bit('a').unwrap());
    }

    #[test]
    fn trigger_keycodes_match_hitoolbox() {
        assert_eq!(trigger_keycode(Trigger::Fn), 63);
        assert_eq!(trigger_keycode(Trigger::RightOption), 61);
        assert_eq!(trigger_keycode(Trigger::RightCommand), 54);
        assert_eq!(trigger_keycode(Trigger::F19), 80);
        assert_eq!(trigger_keycode(Trigger::CtrlWin), 63);
    }

    #[test]
    fn trigger_encoding_round_trips() {
        for t in [Trigger::Fn, Trigger::RightOption, Trigger::RightCommand, Trigger::F19, Trigger::CtrlWin] {
            assert_eq!(decode_trigger(encode_trigger(t)), t);
        }
        assert_eq!(decode_trigger(200), Trigger::Fn);
    }

    #[test]
    fn fn_press_reports_down_and_up_once_and_is_swallowed() {
        let mut m = KeyMachine::default();
        let o = m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        // A duplicate flags event while held reports nothing.
        let o = m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        assert_eq!(o.reported(), vec![]);
        let o = m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, 0));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);
    }

    #[test]
    fn fn_flag_on_other_keys_is_not_the_trigger() {
        let mut m = KeyMachine::default();
        // Arrow key down with the SecondaryFn bit, no fn FlagsChanged first.
        let o = m.handle(Trigger::Fn, false, down(0x7E));
        assert_eq!(o.reported(), vec![]);
        assert!(!o.swallow);
    }

    #[test]
    fn space_while_held_latches_and_both_edges_are_swallowed() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        let o = m.handle(Trigger::Fn, false, down(keycode::SPACE));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::SpaceWithTrigger]);
        let o = m.handle(Trigger::Fn, false, repeat(keycode::SPACE));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![]);
        // Released after the trigger: the key-up is still swallowed.
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, 0));
        let o = m.handle(Trigger::Fn, false, up(keycode::SPACE));
        assert!(o.swallow);
    }

    #[test]
    fn space_without_trigger_passes_through() {
        let mut m = KeyMachine::default();
        let o = m.handle(Trigger::Fn, false, down(keycode::SPACE));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![]);
        assert!(!m.handle(Trigger::Fn, false, up(keycode::SPACE)).swallow);
    }

    #[test]
    fn other_key_while_held_is_reported_once_and_passed_on() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::RightOption, false, flags(keycode::RIGHT_OPTION, 0x0008_0040));
        let o = m.handle(Trigger::RightOption, false, down(0x00));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::OtherWithTrigger]);
        assert_eq!(m.handle(Trigger::RightOption, false, repeat(0x00)).reported(), vec![]);
    }

    #[test]
    fn control_while_held_is_command_mode() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        let o = m.handle(Trigger::Fn, false, flags(keycode::CONTROL, FN | CTRL));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::CommandWithTrigger]);
        // Releasing Control reports nothing.
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::CONTROL, FN)).reported(), vec![]);
    }

    #[test]
    fn control_held_before_trigger_counts_as_command_mode() {
        let mut m = KeyMachine::default();
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::CONTROL, CTRL)).reported(), vec![]);
        let o = m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN | CTRL));
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown, KeyEvent::CommandWithTrigger]);
    }

    const ALT: u64 = ffi::kCGEventFlagMaskAlternate;

    #[test]
    fn option_while_held_is_reported_and_passes_through() {
        let mut m = KeyMachine::default();
        // Option alone, without the trigger: nothing.
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::OPTION, ALT)).reported(), vec![]);
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::OPTION, 0)).reported(), vec![]);
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        let o = m.handle(Trigger::Fn, false, flags(keycode::OPTION, FN | ALT));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::OptionWithTrigger]);
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::OPTION, FN)).reported(), vec![]);
        // The right Option key too, and held before the trigger.
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::RIGHT_OPTION, ALT));
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN | ALT)).reported(), vec![KeyEvent::TriggerDown, KeyEvent::OptionWithTrigger]);
        // Control and Option both held at trigger-down: both reported, in that order.
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::CONTROL, CTRL));
        m.handle(Trigger::Fn, false, flags(keycode::OPTION, CTRL | ALT));
        assert_eq!(m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN | CTRL | ALT)).reported(), vec![KeyEvent::TriggerDown, KeyEvent::CommandWithTrigger, KeyEvent::OptionWithTrigger]);
    }

    #[test]
    fn option_is_the_trigger_itself_with_right_option() {
        let mut m = KeyMachine::default();
        let o = m.handle(Trigger::RightOption, false, flags(keycode::RIGHT_OPTION, ALT | ffi::NX_DEVICERALTKEYMASK));
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        // The left Option key with it is not a voice edit chord.
        let o = m.handle(Trigger::RightOption, false, flags(keycode::OPTION, ALT | ffi::NX_DEVICERALTKEYMASK | ffi::NX_DEVICELALTKEYMASK));
        assert!(!o.reported().contains(&KeyEvent::OptionWithTrigger));
    }

    #[test]
    fn escape_is_captured_only_when_enabled() {
        let mut m = KeyMachine::default();
        let o = m.handle(Trigger::Fn, false, down(keycode::ESCAPE));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![]);
        let o = m.handle(Trigger::Fn, true, down(keycode::ESCAPE));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::Escape]);
        // The matching key-up is swallowed even if capture was turned off meanwhile.
        assert!(m.handle(Trigger::Fn, false, up(keycode::ESCAPE)).swallow);
        assert!(!m.handle(Trigger::Fn, false, up(keycode::ESCAPE)).swallow);
    }

    #[test]
    fn answer_keys_take_tab_and_esc_only_for_a_waiting_request() {
        use flowship_core::answer_keys::{Front, GUARD_MS, Keyboard};
        let front = Some(Front { ticket: 3, since_ms: 1_000, keyboard: Keyboard::Tab });
        let late = 1_000 + GUARD_MS;
        let mut held = Held::default();
        // Tab past the guard: taken and answered once; its release is taken too, so the app never sees half a key.
        let taken = answer_key(&mut held, front, false, down(keycode::TAB), 0, late).expect("taken");
        assert_eq!(taken, Taken { swallow: true, answer: Some((3, Answer::Allow)) });
        assert_eq!(answer_key(&mut held, front, false, up(keycode::TAB), 0, late), Some(Taken { swallow: true, answer: None }));
        // Esc denies.
        assert_eq!(answer_key(&mut held, front, false, down(keycode::ESCAPE), 0, late).and_then(|t| t.answer), Some((3, Answer::Deny)));
        assert!(answer_key(&mut held, front, false, up(keycode::ESCAPE), 0, late).is_some());
        // Passed on to the trigger machine (and the app in front): inside the guard, with a modifier, while typing to Flow, nothing waiting, any other key.
        assert_eq!(answer_key(&mut held, front, false, down(keycode::TAB), 0, 1_100), None);
        assert_eq!(answer_key(&mut held, front, false, up(keycode::TAB), 0, 1_100), None);
        assert_eq!(answer_key(&mut held, front, false, down(keycode::TAB), ffi::kCGEventFlagMaskCommand, late), None, "Command-Tab still switches apps");
        assert_eq!(answer_key(&mut held, front, false, down(keycode::TAB), ffi::kCGEventFlagMaskShift, late), None, "Shift-Tab still moves back");
        assert_eq!(answer_key(&mut held, front, false, down(keycode::ESCAPE), ffi::kCGEventFlagMaskAlternate, late), None);
        assert_eq!(answer_key(&mut held, front, true, down(keycode::ESCAPE), 0, late), None, "the note box gets its Esc");
        assert_eq!(answer_key(&mut held, None, false, down(keycode::TAB), 0, late), None);
        assert_eq!(answer_key(&mut held, front, false, down(keycode::SPACE), 0, late), None);
        assert_eq!(answer_key(&mut held, front, false, flags(keycode::CONTROL, ffi::kCGEventFlagMaskControl), 0, late), None);
        // A payment or an install: Tab passes, Esc still denies.
        let click = Some(Front { ticket: 4, since_ms: 1_000, keyboard: Keyboard::ClickOnly });
        assert_eq!(answer_key(&mut held, click, false, down(keycode::TAB), 0, late), None);
        assert_eq!(answer_key(&mut held, click, false, down(keycode::ESCAPE), 0, late).and_then(|t| t.answer), Some((4, Answer::Deny)));
        // An Esc the answer keys passed on still reaches the machine, which captures it for a running task as before.
        let mut m = KeyMachine::default();
        assert_eq!(answer_key(&mut held, None, false, down(keycode::ESCAPE), 0, late), None);
        assert_eq!(m.handle(Trigger::Fn, true, down(keycode::ESCAPE)).reported(), vec![KeyEvent::Escape]);
    }

    #[test]
    fn right_option_uses_the_device_bit() {
        let mut m = KeyMachine::default();
        // Left Option held (generic + left device bit): not our trigger.
        let o = m.handle(Trigger::RightOption, false, flags(keycode::RIGHT_OPTION, 0x0008_0020));
        assert_eq!(o.reported(), vec![]);
        // Right Option down.
        let o = m.handle(Trigger::RightOption, false, flags(keycode::RIGHT_OPTION, 0x0008_0060));
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        assert!(!o.swallow);
        // Right released while left still held.
        let o = m.handle(Trigger::RightOption, false, flags(keycode::RIGHT_OPTION, 0x0008_0020));
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);
    }

    #[test]
    fn right_side_fallback_without_device_bits() {
        assert!(right_side_down(0x0010_0000, 0x0010_0000, 0x08, 0x10));
        assert!(!right_side_down(0x0010_0008, 0x0010_0000, 0x08, 0x10));
        assert!(!right_side_down(0, 0x0010_0000, 0x08, 0x10));
        assert!(right_side_down(0x0010_0010, 0x0010_0000, 0x08, 0x10));
    }

    #[test]
    fn f19_is_a_swallowed_key_trigger() {
        let mut m = KeyMachine::default();
        let o = m.handle(Trigger::F19, false, down(keycode::F19));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerDown]);
        let o = m.handle(Trigger::F19, false, repeat(keycode::F19));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![]);
        let o = m.handle(Trigger::F19, false, up(keycode::F19));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);
        // F19 is an ordinary key for other triggers.
        let mut m = KeyMachine::default();
        assert!(!m.handle(Trigger::Fn, false, down(keycode::F19)).swallow);
    }

    #[test]
    fn globe_action_key_is_swallowed_for_fn_only() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        let o = m.handle(Trigger::Fn, false, down(keycode::GLOBE_ACTION));
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![]);
        assert!(m.handle(Trigger::Fn, false, up(keycode::GLOBE_ACTION)).swallow);
        let mut m = KeyMachine::default();
        assert!(!m.handle(Trigger::RightCommand, false, down(keycode::GLOBE_ACTION)).swallow);
    }

    #[test]
    fn changing_the_trigger_mid_press_closes_the_press() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        let o = m.handle(Trigger::F19, false, down(0x00));
        assert_eq!(o.reported(), vec![KeyEvent::TriggerUp]);
        // CtrlWin maps to Fn, so switching between them does not close the press.
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        assert_eq!(m.handle(Trigger::CtrlWin, false, down(0x00)).reported(), vec![KeyEvent::OtherWithTrigger]);
    }

    #[test]
    fn reconcile_releases_a_missed_key_up() {
        let mut m = KeyMachine::default();
        m.handle(Trigger::Fn, false, flags(keycode::FUNCTION, FN));
        assert_eq!(m.reconcile(Trigger::Fn, FN, false), None);
        assert_eq!(m.reconcile(Trigger::Fn, 0, false), Some(KeyEvent::TriggerUp));
        assert_eq!(m.reconcile(Trigger::Fn, 0, false), None);

        let mut m = KeyMachine::default();
        m.handle(Trigger::F19, false, down(keycode::F19));
        assert_eq!(m.reconcile(Trigger::F19, 0, true), None);
        assert_eq!(m.reconcile(Trigger::F19, 0, false), Some(KeyEvent::TriggerUp));
    }
}
