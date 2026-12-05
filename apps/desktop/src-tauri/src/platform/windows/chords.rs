//! The Windows key hook's state machine: the trigger, its chords, Esc, and
//! bound second keys (idea 1). Standard library only, so check 9.1 runs these
//! tests on the Mac too; `keys.rs` feeds it from the low-level hook and turns
//! its `Chord`s into the platform's `KeyEvent`s (not verified on hardware).
//!
//! The caller passes `physical`, which reads a key's real state
//! (GetAsyncKeyState), so a key-up the hook never saw cannot leave the trigger
//! held: another low-level hook installed later can swallow it (Remote
//! Desktop sending Windows key combinations to the remote computer, VMware and
//! Hyper-V windows), and the secure desktop takes it (a UAC prompt,
//! Ctrl+Alt+Del, the lock screen).

use super::keymap::{BoundDown, bound_down};

/// Windows virtual-key codes.
pub mod vk {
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

/// How the trigger is pressed on Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookTrigger {
    /// Ctrl and Win held together.
    CtrlWin,
    /// One key, by virtual-key code (F19, Right Alt, Right Ctrl).
    Key(u32),
}

/// What the machine reports (the platform's `KeyEvent`s, by another name so this file needs nothing else).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chord {
    TriggerDown,
    TriggerUp,
    SpaceWithTrigger,
    CommandWithTrigger,
    Escape,
    OtherWithTrigger,
    /// A bound second key, by its letter or digit.
    Bound(char),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub swallow: bool,
    pub events: [Option<Chord>; 3],
    /// Inject the mask key (a Win or Alt trigger just went down).
    pub mask_menu: bool,
}

impl Outcome {
    fn push(&mut self, event: Chord) {
        if let Some(slot) = self.events.iter_mut().find(|slot| slot.is_none()) {
            *slot = Some(event);
        }
    }

    /// The events in order.
    #[cfg(test)]
    pub fn reported(&self) -> Vec<Chord> {
        self.events.iter().flatten().copied().collect()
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
    is_ctrl(code) || is_win(code) || is_alt(code) || matches!(code, vk::SHIFT | vk::LSHIFT | vk::RSHIFT)
}

/// Trigger and chord tracking for the low-level hook.
pub struct ChordMachine {
    down: [bool; 256],
    swallow_up: [bool; 256],
    held: Option<HookTrigger>,
    /// Second keys bound to a function (`keymap::bound_mask`).
    bound: u64,
}

impl Default for ChordMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl ChordMachine {
    pub fn new() -> Self {
        Self { down: [false; 256], swallow_up: [false; 256], held: None, bound: 0 }
    }

    pub fn set_bound(&mut self, mask: u64) {
        self.bound = mask;
    }

    /// Seeds the state of keys already held when the hook starts.
    pub fn seed(&mut self, physical: &dyn Fn(u32) -> Option<bool>) {
        for code in [vk::LCONTROL, vk::RCONTROL, vk::LWIN, vk::RWIN, vk::LMENU, vk::RMENU] {
            if let Some(state) = physical(code) {
                self.down[code as usize] = state;
            }
        }
    }

    /// One key event from the hook: what to report, and whether to swallow it.
    pub fn handle(&mut self, wanted: HookTrigger, capture_escape: bool, code: u32, is_down: bool, physical: &dyn Fn(u32) -> Option<bool>) -> Outcome {
        let out = self.decide(wanted, capture_escape, code, is_down, physical);
        // A key-down that reaches the app makes its key-up the app's too: a swallow left over from an earlier
        // press whose key-up never came (the lock screen took it) must not eat this one, or the app sees the key
        // held down.
        if is_down && !out.swallow {
            self.swallow_up[(code & 0xFF) as usize] = false;
        }
        out
    }

    /// The session changed (locked or unlocked, switched to another account, Remote Desktop connected or
    /// disconnected). Key-ups may have gone elsewhere meanwhile, so nothing counts as held any more: an open
    /// press is closed (TriggerUp) and no key-up is waiting to be swallowed.
    pub fn session_changed(&mut self) -> Outcome {
        let mut out = Outcome::default();
        if self.held.take().is_some() {
            out.push(Chord::TriggerUp);
        }
        self.down = [false; 256];
        self.swallow_up = [false; 256];
        out
    }

    /// The trigger is no longer held on the keyboard, though its key-up never reached the hook: another
    /// low-level hook took it, or the secure desktop did. Reads only the trigger's own keys; a state that
    /// cannot be read changes nothing.
    fn trigger_let_go(&mut self, wanted: HookTrigger, physical: &dyn Fn(u32) -> Option<bool>) -> bool {
        match wanted {
            HookTrigger::Key(trigger_code) => {
                let up = physical(trigger_code) == Some(false);
                if up {
                    self.down[(trigger_code & 0xFF) as usize] = false;
                }
                up
            }
            HookTrigger::CtrlWin => {
                for key in [vk::CONTROL, vk::LCONTROL, vk::RCONTROL, vk::LWIN, vk::RWIN] {
                    if let Some(state) = physical(key) {
                        self.down[key as usize] = state;
                    }
                }
                let ctrl = self.down[vk::LCONTROL as usize] || self.down[vk::RCONTROL as usize] || self.down[vk::CONTROL as usize];
                let win = self.down[vk::LWIN as usize] || self.down[vk::RWIN as usize];
                !(ctrl && win)
            }
        }
    }

    fn decide(&mut self, wanted: HookTrigger, capture_escape: bool, code: u32, is_down: bool, physical: &dyn Fn(u32) -> Option<bool>) -> Outcome {
        let mut out = Outcome::default();
        let index = (code & 0xFF) as usize;
        let repeat = is_down && self.down[index];
        self.down[index] = is_down;

        if self.held.is_some_and(|held| held != wanted) {
            self.held = None;
            out.push(Chord::TriggerUp);
        }

        // Another key goes down while the trigger counts as held: check that it really is. If its key-up was
        // lost, close the press now and let this key through, so no letter is swallowed and nothing starts.
        let trigger_key = match wanted {
            HookTrigger::CtrlWin => is_ctrl(code) || is_win(code),
            HookTrigger::Key(trigger_code) => code == trigger_code,
        };
        if is_down && !trigger_key && self.held.is_some() && self.trigger_let_go(wanted, physical) {
            self.held = None;
            out.push(Chord::TriggerUp);
        }

        if !is_down && self.swallow_up[index] {
            self.swallow_up[index] = false;
            out.swallow = true;
        }

        match wanted {
            HookTrigger::CtrlWin => {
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
                    let ctrl = self.down[vk::LCONTROL as usize] || self.down[vk::RCONTROL as usize] || self.down[vk::CONTROL as usize];
                    let win = self.down[vk::LWIN as usize] || self.down[vk::RWIN as usize];
                    if ctrl && win && self.held.is_none() {
                        self.held = Some(wanted);
                        out.push(Chord::TriggerDown);
                        out.mask_menu = true;
                    } else if !(ctrl && win) && self.held.is_some() {
                        self.held = None;
                        out.push(Chord::TriggerUp);
                    }
                    return out;
                }
            }
            HookTrigger::Key(trigger_code) => {
                if code == trigger_code {
                    let is_f19 = trigger_code == vk::F19;
                    if is_down && !repeat && self.held.is_none() {
                        self.held = Some(wanted);
                        out.push(Chord::TriggerDown);
                        out.mask_menu = trigger_code == vk::RMENU;
                    } else if !is_down && self.held.is_some() {
                        self.held = None;
                        out.push(Chord::TriggerUp);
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
                out.push(Chord::Escape);
            }
            return out;
        }
        if self.held.is_none() {
            return out;
        }
        // A bound second key: reported by its letter or digit and swallowed, with its key-up (even when the
        // trigger is let go first), so the letter is not typed into the front app.
        if let BoundDown::Swallow { report } = bound_down(true, code, repeat, self.bound) {
            out.swallow = true;
            self.swallow_up[index] = true;
            if let Some(key) = report {
                out.push(Chord::Bound(key));
            }
            return out;
        }
        if code == vk::SPACE {
            out.swallow = true;
            self.swallow_up[index] = true;
            if !repeat {
                out.push(Chord::SpaceWithTrigger);
            }
            return out;
        }
        if is_alt(code) {
            if !repeat {
                out.push(Chord::CommandWithTrigger);
            }
            return out;
        }
        if !repeat && !is_modifier(code) {
            out.push(Chord::OtherWithTrigger);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::keymap::bound_mask;
    use super::*;

    const F19: HookTrigger = HookTrigger::Key(vk::F19);
    const RIGHT_ALT: HookTrigger = HookTrigger::Key(vk::RMENU);
    const RIGHT_CTRL: HookTrigger = HookTrigger::Key(vk::RCONTROL);
    const CTRL_WIN: HookTrigger = HookTrigger::CtrlWin;
    const A: u32 = 0x41;
    const B: u32 = 0x42;

    /// The hook's own tracking: nothing read from the keyboard.
    fn tracked(_: u32) -> Option<bool> {
        None
    }

    fn press(m: &mut ChordMachine, t: HookTrigger, code: u32, down: bool) -> Outcome {
        m.handle(t, false, code, down, &tracked)
    }

    /* ------------------------------------------- the machine as before (moved from keys.rs) */

    #[test]
    fn chords_ctrl_win_chord_down_and_up_once() {
        let mut m = ChordMachine::new();
        assert_eq!(press(&mut m, CTRL_WIN, vk::LCONTROL, true).reported(), vec![]);
        let o = press(&mut m, CTRL_WIN, vk::LWIN, true);
        assert_eq!(o.reported(), vec![Chord::TriggerDown]);
        assert!(o.mask_menu);
        assert!(!o.swallow);
        // Auto-repeat of either key reports nothing.
        assert_eq!(press(&mut m, CTRL_WIN, vk::LWIN, true).reported(), vec![]);
        assert_eq!(press(&mut m, CTRL_WIN, vk::LCONTROL, true).reported(), vec![]);
        // Releasing either key ends the press.
        assert_eq!(press(&mut m, CTRL_WIN, vk::LCONTROL, false).reported(), vec![Chord::TriggerUp]);
        assert_eq!(press(&mut m, CTRL_WIN, vk::LWIN, false).reported(), vec![]);
    }

    #[test]
    fn chords_stale_win_key_is_refreshed() {
        let mut m = ChordMachine::new();
        // Win went down, but its key-up went to the lock screen.
        press(&mut m, CTRL_WIN, vk::LWIN, true);
        let really_up = |code: u32| Some(code == vk::LCONTROL);
        let o = m.handle(CTRL_WIN, false, vk::LCONTROL, true, &really_up);
        assert_eq!(o.reported(), vec![]);
    }

    #[test]
    fn chords_space_and_alt_and_other_keys_while_held() {
        let mut m = ChordMachine::new();
        press(&mut m, CTRL_WIN, vk::RCONTROL, true);
        press(&mut m, CTRL_WIN, vk::RWIN, true);
        let o = press(&mut m, CTRL_WIN, vk::SPACE, true);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![Chord::SpaceWithTrigger]);
        assert!(press(&mut m, CTRL_WIN, vk::SPACE, true).swallow);
        assert!(press(&mut m, CTRL_WIN, vk::SPACE, false).swallow);
        let o = press(&mut m, CTRL_WIN, vk::LMENU, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![Chord::CommandWithTrigger]);
        let o = press(&mut m, CTRL_WIN, vk::V, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![Chord::OtherWithTrigger]);
        // Shift is a modifier, not an accidental chord.
        assert_eq!(press(&mut m, CTRL_WIN, vk::LSHIFT, true).reported(), vec![]);
    }

    #[test]
    fn chords_space_without_trigger_passes() {
        let mut m = ChordMachine::new();
        let o = press(&mut m, CTRL_WIN, vk::SPACE, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![]);
    }

    #[test]
    fn chords_escape_capture() {
        let mut m = ChordMachine::new();
        assert!(!press(&mut m, CTRL_WIN, vk::ESCAPE, true).swallow);
        press(&mut m, CTRL_WIN, vk::ESCAPE, false);
        let o = m.handle(CTRL_WIN, true, vk::ESCAPE, true, &tracked);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![Chord::Escape]);
        assert!(m.handle(CTRL_WIN, false, vk::ESCAPE, false, &tracked).swallow);
    }

    #[test]
    fn chords_f19_and_right_alt_triggers() {
        let mut m = ChordMachine::new();
        let o = press(&mut m, F19, vk::F19, true);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![Chord::TriggerDown]);
        assert!(!o.mask_menu);
        assert_eq!(press(&mut m, F19, vk::F19, true).reported(), vec![]);
        let o = press(&mut m, F19, vk::F19, false);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![Chord::TriggerUp]);

        let mut m = ChordMachine::new();
        let o = press(&mut m, RIGHT_ALT, vk::RMENU, true);
        assert_eq!(o.reported(), vec![Chord::TriggerDown]);
        assert!(o.mask_menu);
        assert!(!o.swallow);
        // Left Alt while Right Alt is the trigger is the command modifier.
        assert_eq!(press(&mut m, RIGHT_ALT, vk::LMENU, true).reported(), vec![Chord::CommandWithTrigger]);
        assert_eq!(press(&mut m, RIGHT_ALT, vk::RMENU, false).reported(), vec![Chord::TriggerUp]);
    }

    #[test]
    fn chords_switching_trigger_mid_press_closes_it() {
        let mut m = ChordMachine::new();
        press(&mut m, F19, vk::F19, true);
        let o = press(&mut m, CTRL_WIN, A, true);
        assert_eq!(o.reported(), vec![Chord::TriggerUp]);
    }

    #[test]
    fn chords_bound_second_keys_are_swallowed_and_reported_by_identity() {
        let mut m = ChordMachine::new();
        m.set_bound(bound_mask(&['a', '7']));
        press(&mut m, CTRL_WIN, vk::LCONTROL, true);
        press(&mut m, CTRL_WIN, vk::LWIN, true);
        let o = press(&mut m, CTRL_WIN, A, true);
        assert!(o.swallow);
        assert_eq!(o.reported(), vec![Chord::Bound('a')]);
        // Auto-repeat stays swallowed without a second report; the key-up is swallowed too.
        let o = press(&mut m, CTRL_WIN, A, true);
        assert!(o.swallow && o.reported().is_empty());
        assert!(press(&mut m, CTRL_WIN, A, false).swallow);
        // A digit, by its digit.
        assert_eq!(press(&mut m, CTRL_WIN, 0x37, true).reported(), vec![Chord::Bound('7')]);
        press(&mut m, CTRL_WIN, 0x37, false);
        // An unbound key passes through as an accidental chord.
        let o = press(&mut m, CTRL_WIN, B, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![Chord::OtherWithTrigger]);
        // Without the trigger a bound key is an ordinary key.
        press(&mut m, CTRL_WIN, vk::LCONTROL, false);
        let o = press(&mut m, CTRL_WIN, A, true);
        assert!(!o.swallow && o.reported().is_empty());
        assert!(!press(&mut m, CTRL_WIN, A, false).swallow, "its key-up reaches the app too");
    }

    #[test]
    fn chords_bound_key_up_after_the_trigger_is_released_is_still_swallowed() {
        let mut m = ChordMachine::new();
        m.set_bound(bound_mask(&['a']));
        assert_eq!(press(&mut m, F19, vk::F19, true).reported(), vec![Chord::TriggerDown]);
        assert_eq!(press(&mut m, F19, A, true).reported(), vec![Chord::Bound('a')]);
        assert_eq!(press(&mut m, F19, vk::F19, false).reported(), vec![Chord::TriggerUp]);
        assert!(press(&mut m, F19, A, false).swallow, "the app never sees half a key press");
        // Nothing bound: the same chord is an accidental chord, as before.
        let mut m = ChordMachine::new();
        press(&mut m, F19, vk::F19, true);
        let o = press(&mut m, F19, A, true);
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![Chord::OtherWithTrigger]);
    }

    #[test]
    fn chords_seeding_picks_up_held_modifiers() {
        let mut m = ChordMachine::new();
        m.seed(&|code| Some(code == vk::LWIN));
        let o = press(&mut m, CTRL_WIN, vk::LCONTROL, true);
        assert_eq!(o.reported(), vec![Chord::TriggerDown]);
    }

    /* -------------------------------- a trigger key-up the hook never saw (review of part B1) */

    /// What the keyboard says: only these keys are down.
    fn only(keys: &'static [u32]) -> impl Fn(u32) -> Option<bool> {
        move |code| Some(keys.contains(&code))
    }

    /// Holds the trigger as the hook sees it, with `a` bound.
    fn holding(t: HookTrigger) -> ChordMachine {
        let mut m = ChordMachine::new();
        m.set_bound(bound_mask(&['a']));
        let held: &'static [u32] = match t {
            HookTrigger::CtrlWin => &[vk::LCONTROL, vk::LWIN],
            HookTrigger::Key(code) => match code {
                vk::F19 => &[vk::F19],
                vk::RMENU => &[vk::RMENU],
                _ => &[vk::RCONTROL],
            },
        };
        let mut started = false;
        for &code in held {
            started |= m.handle(t, false, code, true, &only(held)).reported().contains(&Chord::TriggerDown);
        }
        assert!(started, "{t:?} is held");
        m
    }

    #[test]
    fn chords_a_lost_trigger_key_up_lets_the_next_bound_letter_through_for_every_trigger() {
        for t in [F19, RIGHT_ALT, RIGHT_CTRL, CTRL_WIN] {
            let mut m = holding(t);
            // The trigger's key-up went to another hook or the secure desktop: the keyboard says nothing is down.
            let o = m.handle(t, false, A, true, &only(&[]));
            assert!(!o.swallow, "{t:?}: the letter reaches the app");
            assert_eq!(o.reported(), vec![Chord::TriggerUp], "{t:?}: the press is closed, and nothing starts");
            assert!(!m.handle(t, false, A, false, &only(&[])).swallow, "{t:?}: its key-up reaches the app too");
            // Every later letter is an ordinary key.
            let o = m.handle(t, false, A, true, &only(&[]));
            assert!(!o.swallow && o.reported().is_empty(), "{t:?}");
            m.handle(t, false, A, false, &only(&[]));
            // The next real press of the trigger works again.
            let again = holding_again(&mut m, t);
            assert!(again, "{t:?}: the trigger starts again");
        }
    }

    /// Presses the trigger again on a machine that already ran.
    fn holding_again(m: &mut ChordMachine, t: HookTrigger) -> bool {
        let keys: &'static [u32] = match t {
            HookTrigger::CtrlWin => &[vk::LCONTROL, vk::LWIN],
            HookTrigger::Key(vk::F19) => &[vk::F19],
            HookTrigger::Key(vk::RMENU) => &[vk::RMENU],
            HookTrigger::Key(_) => &[vk::RCONTROL],
        };
        let mut started = false;
        for &code in keys {
            started |= m.handle(t, false, code, true, &only(keys)).reported().contains(&Chord::TriggerDown);
        }
        started
    }

    #[test]
    fn chords_a_trigger_that_is_really_held_still_swallows_the_bound_letter() {
        for t in [F19, RIGHT_ALT, RIGHT_CTRL, CTRL_WIN] {
            let mut m = holding(t);
            let keys: &'static [u32] = match t {
                HookTrigger::CtrlWin => &[vk::LCONTROL, vk::LWIN],
                HookTrigger::Key(vk::F19) => &[vk::F19],
                HookTrigger::Key(vk::RMENU) => &[vk::RMENU],
                HookTrigger::Key(_) => &[vk::RCONTROL],
            };
            let o = m.handle(t, false, A, true, &only(keys));
            assert!(o.swallow, "{t:?}");
            assert_eq!(o.reported(), vec![Chord::Bound('a')], "{t:?}");
            // A keyboard state that cannot be read changes nothing: the hook's own tracking stands.
            let mut m = holding(t);
            assert_eq!(m.handle(t, false, A, true, &tracked).reported(), vec![Chord::Bound('a')], "{t:?}");
        }
    }

    #[test]
    fn chords_ctrl_win_half_released_unseen_closes_on_the_next_key() {
        // Only Win's key-up was lost; Ctrl is still down. Ctrl + Win is no longer held.
        let mut m = holding(CTRL_WIN);
        let o = m.handle(CTRL_WIN, false, A, true, &only(&[vk::LCONTROL]));
        assert!(!o.swallow);
        assert_eq!(o.reported(), vec![Chord::TriggerUp]);
    }

    #[test]
    fn chords_a_session_change_while_held_closes_the_press() {
        for t in [F19, RIGHT_ALT, RIGHT_CTRL, CTRL_WIN] {
            let mut m = holding(t);
            // A bound letter is down (swallowed) when the PC locks.
            assert!(m.handle(t, false, A, true, &tracked).swallow, "{t:?}");
            assert_eq!(m.session_changed().reported(), vec![Chord::TriggerUp], "{t:?}: locked, switched or remote");
            assert_eq!(m.session_changed().reported(), vec![], "{t:?}: once");
            // After it, with the hook's own tracking only, a letter is an ordinary key, down and up.
            let o = m.handle(t, false, A, true, &tracked);
            assert!(!o.swallow && o.reported().is_empty(), "{t:?}");
            assert!(!m.handle(t, false, A, false, &tracked).swallow, "{t:?}: no stale swallow of the key-up");
        }
        // Nothing held: nothing to say.
        assert_eq!(ChordMachine::new().session_changed().reported(), vec![]);
    }

    #[test]
    fn chords_a_stale_swallow_never_eats_an_ordinary_key_up() {
        let mut m = holding(F19);
        // A bound A goes down with the trigger (swallowed); its key-up goes to the lock screen.
        assert!(m.handle(F19, false, A, true, &tracked).swallow);
        assert!(m.handle(F19, false, vk::F19, false, &tracked).reported().contains(&Chord::TriggerUp));
        // Later an ordinary A: its down passes, and so must its up, or the app sees A held down.
        let o = m.handle(F19, false, A, true, &tracked);
        assert!(!o.swallow);
        assert!(!m.handle(F19, false, A, false, &tracked).swallow, "the up of an ordinary press reaches the app");
        // The same for Space and a captured Esc.
        let mut m = holding(CTRL_WIN);
        assert!(m.handle(CTRL_WIN, false, vk::SPACE, true, &tracked).swallow);
        m.handle(CTRL_WIN, false, vk::LWIN, false, &tracked);
        m.handle(CTRL_WIN, false, vk::LCONTROL, false, &tracked);
        assert!(!m.handle(CTRL_WIN, false, vk::SPACE, true, &tracked).swallow);
        assert!(!m.handle(CTRL_WIN, false, vk::SPACE, false, &tracked).swallow);
        let mut m = ChordMachine::new();
        assert!(m.handle(CTRL_WIN, true, vk::ESCAPE, true, &tracked).swallow);
        assert!(!m.handle(CTRL_WIN, false, vk::ESCAPE, true, &tracked).swallow, "capture is off now");
        assert!(!m.handle(CTRL_WIN, false, vk::ESCAPE, false, &tracked).swallow);
    }
}
