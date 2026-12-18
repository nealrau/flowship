//! The emergency stop's key: a few clean taps of one key stop everything
//! Flow does. Pure rules; the app's key tap (`platform/macos/keys.rs`) feeds
//! the recognizer and `apps/desktop/src-tauri/src/emergency.rs` does the stopping.
//!
//! The rules:
//! - Right Command, tapped three times, unless the person chose another key
//!   (right Option, right Control, right Shift or Esc) or another count (2, 3
//!   or 4; Esc at least 3, since Esc twice already stops a task).
//! - A tap is down and up again in under `TAP_MS`. All of them, from the first
//!   press to the last release, fit in `window_ms` (900 ms for three).
//! - Anything else starts the count over: another key, another modifier held
//!   or pressed, a mouse button, a key held down. So Command-C, Command-Tab
//!   and a shortcut typed quickly never count.
//! - It fires on the last release, once. Nothing is ever swallowed: the app
//!   in front sees every key as before.
//! - The dictation key is never the emergency key: `free_key` moves it.

/// A press shorter than this is a tap.
pub const TAP_MS: u64 = 350;
/// How long each tap adds to the time all of them may take.
pub const PER_TAP_MS: u64 = 300;

/// The keys the emergency stop may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StopKey {
    #[default]
    RightCommand,
    RightOption,
    RightControl,
    RightShift,
    Escape,
}

impl StopKey {
    /// Every key, in the order a taken one moves on to.
    pub const ALL: [StopKey; 5] = [StopKey::RightCommand, StopKey::RightOption, StopKey::RightControl, StopKey::RightShift, StopKey::Escape];

    /// The id in Settings.
    pub fn id(self) -> &'static str {
        match self {
            StopKey::RightCommand => "right-command",
            StopKey::RightOption => "right-option",
            StopKey::RightControl => "right-control",
            StopKey::RightShift => "right-shift",
            StopKey::Escape => "escape",
        }
    }

    pub fn parse(id: &str) -> Option<StopKey> {
        StopKey::ALL.into_iter().find(|k| k.id() == id)
    }

    /// The key's name in a sentence.
    pub fn words(self) -> &'static str {
        match self {
            StopKey::RightCommand => "right Command",
            StopKey::RightOption => "right Option",
            StopKey::RightControl => "right Control",
            StopKey::RightShift => "right Shift",
            StopKey::Escape => "Esc",
        }
    }

    /// The fewest taps this key may take.
    pub fn least(self) -> u8 {
        if self == StopKey::Escape { 3 } else { 2 }
    }
}

/// The most taps the stop may take.
pub const MOST_TAPS: u8 = 4;
/// The taps it takes until the person picks another count.
pub const DEFAULT_TAPS: u8 = 3;

/// A count in range for `key`.
pub fn taps_for(key: StopKey, taps: u8) -> u8 {
    taps.clamp(key.least(), MOST_TAPS)
}

/// `wanted`, or the next key that is not the dictation key (`taken`).
pub fn free_key(wanted: StopKey, taken: Option<StopKey>) -> StopKey {
    if taken != Some(wanted) {
        return wanted;
    }
    StopKey::ALL.into_iter().find(|k| Some(*k) != taken).unwrap_or(wanted)
}

/// The key, how many taps, and whether the shortcut is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub on: bool,
    pub key: StopKey,
    pub taps: u8,
}

impl Default for Shortcut {
    fn default() -> Self {
        Shortcut { on: true, key: StopKey::default(), taps: DEFAULT_TAPS }
    }
}

impl Shortcut {
    /// One number, so the key tap reads it from an atomic.
    pub fn pack(self) -> u32 {
        let key = StopKey::ALL.iter().position(|k| *k == self.key).unwrap_or(0) as u32;
        u32::from(self.on) | (key << 1) | (u32::from(taps_for(self.key, self.taps)) << 8)
    }

    pub fn unpack(n: u32) -> Shortcut {
        let key = StopKey::ALL.get(((n >> 1) & 0x7F) as usize).copied().unwrap_or_default();
        Shortcut { on: n & 1 != 0, key, taps: taps_for(key, ((n >> 8) & 0xFF) as u8) }
    }

    /// How long all the taps may take together.
    pub fn window_ms(self) -> u64 {
        u64::from(self.taps) * PER_TAP_MS
    }
}

/// What happened on the keyboard or the mouse, as far as the recognizer cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    /// The emergency key went down; `alone` when no other modifier is held.
    Down { alone: bool },
    /// It was let go.
    Up { alone: bool },
    /// Any other key, modifier or mouse button.
    Other,
}

/// What one stroke came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A clean tap: this many so far.
    Tap(u8),
    /// The last tap: stop everything.
    Fire,
}

/// Counts clean taps of the key. One per key tap; it keeps only times, never what else was typed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Recognizer {
    /// When each of the last clean taps in a row went down, oldest first.
    taps: [u64; MOST_TAPS as usize],
    count: usize,
    /// When the key now held went down, while it can still be a tap.
    down: Option<u64>,
}

impl Recognizer {
    pub const fn new() -> Recognizer {
        Recognizer { taps: [0; MOST_TAPS as usize], count: 0, down: None }
    }

    /// Starts over.
    pub fn reset(&mut self) {
        *self = Recognizer::new();
    }

    /// One stroke at `now` (any steady clock, in milliseconds).
    pub fn on(&mut self, shortcut: Shortcut, stroke: Stroke, now: u64) -> Option<Step> {
        match stroke {
            _ if !shortcut.on => {
                self.reset();
                None
            }
            Stroke::Other | Stroke::Down { alone: false } | Stroke::Up { alone: false } => {
                self.reset();
                None
            }
            Stroke::Down { alone: true } => {
                // Already down: its release was never seen, so what came before proves nothing.
                if self.down.is_some() {
                    self.count = 0;
                }
                self.down = Some(now);
                None
            }
            Stroke::Up { alone: true } => {
                let down = self.down.take()?;
                if now.saturating_sub(down) >= TAP_MS {
                    self.reset();
                    return None;
                }
                if self.count == self.taps.len() {
                    self.taps.rotate_left(1);
                    self.count -= 1;
                }
                self.taps[self.count] = down;
                self.count += 1;
                // Taps too long ago to belong to this count leave it, so quick taps after a slow one still fire.
                let fresh = self.taps[..self.count].iter().position(|t| now.saturating_sub(*t) <= shortcut.window_ms()).unwrap_or(self.count);
                self.taps.rotate_left(fresh);
                self.count -= fresh;
                if self.count >= usize::from(shortcut.taps) {
                    self.reset();
                    return Some(Step::Fire);
                }
                Some(Step::Tap(self.count as u8))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: Stroke = Stroke::Down { alone: true };
    const UP: Stroke = Stroke::Up { alone: true };

    fn run(shortcut: Shortcut, strokes: &[(Stroke, u64)]) -> Vec<Step> {
        let mut r = Recognizer::new();
        strokes.iter().filter_map(|(s, t)| r.on(shortcut, *s, *t)).collect()
    }

    fn fires(shortcut: Shortcut, strokes: &[(Stroke, u64)]) -> bool {
        run(shortcut, strokes).contains(&Step::Fire)
    }

    #[test]
    fn three_quick_taps_fire_once_on_the_last_release() {
        let s = Shortcut::default();
        assert_eq!((s.key, s.taps, s.window_ms()), (StopKey::RightCommand, 3, 900));
        let taps = [(DOWN, 1000), (UP, 1080), (DOWN, 1250), (UP, 1330), (DOWN, 1500), (UP, 1580)];
        assert_eq!(run(s, &taps), vec![Step::Tap(1), Step::Tap(2), Step::Fire]);
        // A fourth tap right after starts a new count: it does not fire again.
        let more: Vec<_> = taps.iter().copied().chain([(DOWN, 1700), (UP, 1780)]).collect();
        assert_eq!(run(s, &more), vec![Step::Tap(1), Step::Tap(2), Step::Fire, Step::Tap(1)]);
    }

    #[test]
    fn the_whole_count_fits_the_window() {
        let s = Shortcut::default();
        // Exactly 900 ms from the first press to the last release.
        assert!(fires(s, &[(DOWN, 0), (UP, 100), (DOWN, 400), (UP, 500), (DOWN, 800), (UP, 900)]));
        assert!(!fires(s, &[(DOWN, 0), (UP, 100), (DOWN, 400), (UP, 500), (DOWN, 800), (UP, 901)]));
        // Slow taps never add up, however many there are.
        let slow: Vec<_> = (0..20).flat_map(|i| [(DOWN, i * 500), (UP, i * 500 + 60)]).collect();
        assert!(!fires(s, &slow));
        // A lone tap before three quick ones does not spoil them.
        assert!(fires(s, &[(DOWN, 0), (UP, 60), (DOWN, 2000), (UP, 2060), (DOWN, 2200), (UP, 2260), (DOWN, 2400), (UP, 2460)]));
        // Nor does one that came just too early.
        assert!(fires(s, &[(DOWN, 0), (UP, 60), (DOWN, 500), (UP, 560), (DOWN, 700), (UP, 760), (DOWN, 900), (UP, 960)]));
    }

    #[test]
    fn a_held_key_is_not_a_tap() {
        let s = Shortcut::default();
        assert!(!fires(s, &[(DOWN, 0), (UP, 60), (DOWN, 150), (UP, 210), (DOWN, 300), (UP, 300 + TAP_MS)]));
        assert!(!fires(s, &[(DOWN, 0), (UP, TAP_MS), (DOWN, 400), (UP, 450), (DOWN, 500), (UP, 550)]));
        assert!(fires(s, &[(DOWN, 0), (UP, 60), (DOWN, 150), (UP, 210), (DOWN, 300), (UP, 300 + TAP_MS - 1)]));
    }

    #[test]
    fn shortcuts_never_fire() {
        let s = Shortcut::default();
        // Command-C three times, quickly: the C comes between down and up each time.
        let copy: Vec<_> = (0..3).flat_map(|i| [(DOWN, i * 200), (Stroke::Other, i * 200 + 30), (Stroke::Other, i * 200 + 60), (UP, i * 200 + 90)]).collect();
        assert_eq!(run(s, &copy), vec![]);
        // Holding Command and pressing Tab over and over.
        let mut tabs = vec![(DOWN, 0)];
        tabs.extend((1..8).map(|i| (Stroke::Other, i * 90)));
        tabs.push((UP, 800));
        assert!(!fires(s, &tabs));
        // A key between two taps, then only two more taps.
        assert!(!fires(s, &[(DOWN, 0), (UP, 50), (Stroke::Other, 100), (DOWN, 150), (UP, 200), (DOWN, 250), (UP, 300)]));
        // Command with Shift, Option or Control held.
        let with = [(Stroke::Down { alone: false }, 0), (Stroke::Up { alone: false }, 50)];
        assert!(!fires(s, &[with, [(with[0].0, 100), (with[1].0, 150)], [(with[0].0, 200), (with[1].0, 250)]].concat()));
        // Another modifier pressed while the key is down: its release is not a tap.
        assert!(!fires(s, &[(DOWN, 0), (UP, 50), (DOWN, 100), (UP, 150), (DOWN, 200), (Stroke::Other, 220), (UP, 250)]));
    }

    #[test]
    fn a_mouse_button_starts_the_count_over() {
        let s = Shortcut::default();
        assert!(!fires(s, &[(DOWN, 0), (UP, 50), (DOWN, 100), (UP, 150), (Stroke::Other, 170), (DOWN, 200), (UP, 250)]));
    }

    #[test]
    fn a_missed_release_starts_a_new_count() {
        let s = Shortcut::default();
        // Down, down (the release was never seen), then two taps: that is three presses but only two clean taps after it.
        assert!(!fires(s, &[(DOWN, 0), (DOWN, 100), (UP, 150), (DOWN, 200), (UP, 250)]));
        // A release with no press is nothing.
        assert!(!fires(s, &[(UP, 0), (UP, 50), (UP, 100)]));
    }

    #[test]
    fn two_and_four_taps_have_their_own_windows() {
        let two = Shortcut { taps: 2, ..Shortcut::default() };
        assert_eq!(two.window_ms(), 600);
        assert!(fires(two, &[(DOWN, 0), (UP, 50), (DOWN, 300), (UP, 360)]));
        let four = Shortcut { taps: 4, ..Shortcut::default() };
        assert_eq!(four.window_ms(), 1200);
        let taps: Vec<_> = (0..4).flat_map(|i| [(DOWN, i * 250), (UP, i * 250 + 60)]).collect();
        assert!(fires(four, &taps));
        assert!(!fires(four, &taps[..6]));
    }

    #[test]
    fn off_means_off() {
        let off = Shortcut { on: false, ..Shortcut::default() };
        let taps: Vec<_> = (0..6).flat_map(|i| [(DOWN, i * 100), (UP, i * 100 + 40)]).collect();
        assert_eq!(run(off, &taps), vec![]);
    }

    #[test]
    fn esc_takes_at_least_three() {
        assert_eq!(taps_for(StopKey::Escape, 2), 3);
        assert_eq!(taps_for(StopKey::RightShift, 2), 2);
        assert_eq!(taps_for(StopKey::RightCommand, 0), 2);
        assert_eq!(taps_for(StopKey::RightCommand, 9), 4);
    }

    #[test]
    fn the_dictation_key_is_never_the_emergency_key() {
        for key in StopKey::ALL {
            assert_ne!(free_key(key, Some(key)), key);
            assert_eq!(free_key(key, None), key);
        }
        assert_eq!(free_key(StopKey::RightCommand, Some(StopKey::RightCommand)), StopKey::RightOption);
        assert_eq!(free_key(StopKey::RightOption, Some(StopKey::RightOption)), StopKey::RightCommand);
        assert_eq!(free_key(StopKey::RightShift, Some(StopKey::RightOption)), StopKey::RightShift);
    }

    #[test]
    fn the_shortcut_survives_one_number() {
        for key in StopKey::ALL {
            assert_eq!(StopKey::parse(key.id()), Some(key));
            for taps in key.least()..=MOST_TAPS {
                for on in [false, true] {
                    let s = Shortcut { on, key, taps };
                    assert_eq!(Shortcut::unpack(s.pack()), s);
                }
            }
        }
        assert_eq!(StopKey::parse("f19"), None);
        // Whatever the number, the counts stay in range.
        assert!((2..=4).contains(&Shortcut::unpack(u32::MAX).taps));
    }
}
