//! Bound second keys on Windows (idea 1): which letter or digit a key is, and
//! whether the key hook swallows it. Standard library only, so check 9.1 runs
//! these tests on the Mac too (not verified on hardware).
//!
//! A key's identity is the letter or digit it types on the keyboard layout of
//! the app the person is typing in, as on the Mac since S35. Windows applies
//! that layout before the low-level hook sees a key: the virtual-key code the
//! hook gets for a letter key is the letter that key types there (VK_A is the
//! key that types "a" on AZERTY too), and the digit row gives its digit even
//! where the digits need Shift. A layout without Latin letters (Russian, Greek)
//! keeps the Latin codes of the US positions, which is the Mac's fallback too.
//! So the identity needs no layout table of its own, and a layout switch is in
//! effect from the next key.
//!
//! The bits of the bound-keys mask are the Mac's (`platform/macos/keys.rs`):
//! `a` to `z` are bits 0 to 25, `0` to `9` bits 26 to 35.

/// The letter (lowercase) or digit a key types, by its virtual-key code; None
/// for every other key. The number pad's digits count, as on the Mac.
pub fn identity(vk: u32) -> Option<char> {
    match vk {
        // VK_A to VK_Z are the ASCII capitals.
        0x41..=0x5A => char::from_u32(vk + 0x20),
        // VK_0 to VK_9 are the ASCII digits.
        0x30..=0x39 => char::from_u32(vk),
        // VK_NUMPAD0 to VK_NUMPAD9 (Num Lock on).
        0x60..=0x69 => char::from_u32(vk - 0x60 + u32::from(b'0')),
        _ => None,
    }
}

/// The bit of a letter or digit in the bound-keys mask.
pub fn key_bit(key: char) -> Option<u64> {
    match key {
        'a'..='z' => Some(1 << (key as u64 - 'a' as u64)),
        '0'..='9' => Some(1 << (26 + key as u64 - '0' as u64)),
        _ => None,
    }
}

/// The mask of the second keys bound to a function. Capitals count as their
/// letter; anything that is not a letter or digit is left out.
pub fn bound_mask(keys: &[char]) -> u64 {
    keys.iter().filter_map(|k| key_bit(k.to_ascii_lowercase())).fold(0, |m, b| m | b)
}

/// What the hook does with a key going down, for bound second keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundDown {
    /// The trigger is not held, or the key is not bound: the key reaches the app as before.
    Pass,
    /// A bound key while the trigger is held: swallowed, and its key-up with it. Reported by its identity
    /// once (`report`), never again on auto-repeat.
    Swallow { report: Option<char> },
}

/// The decision for one key-down: `held` is whether the trigger is held right now, `repeat` whether this is
/// the key's auto-repeat, `mask` the bound keys (`bound_mask`).
pub fn bound_down(held: bool, vk: u32, repeat: bool, mask: u64) -> BoundDown {
    if !held {
        return BoundDown::Pass;
    }
    match identity(vk) {
        Some(key) if key_bit(key).is_some_and(|bit| mask & bit != 0) => BoundDown::Swallow { report: (!repeat).then_some(key) },
        _ => BoundDown::Pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keymap_letters_digits_and_the_number_pad_have_an_identity() {
        assert_eq!(identity(0x41), Some('a'));
        assert_eq!(identity(0x5A), Some('z'));
        assert_eq!(identity(0x30), Some('0'));
        assert_eq!(identity(0x39), Some('9'));
        assert_eq!(identity(0x61), Some('1'), "number pad 1 with Num Lock on");
        assert_eq!(identity(0x69), Some('9'));
        for other in [0x20u32, 0x0D, 0x1B, 0x10, 0x11, 0x12, 0x5B, 0x70, 0xBA, 0xBF, 0xC0, 0xDE, 0x6A, 0x40, 0x2F, 0x3A] {
            assert_eq!(identity(other), None, "VK 0x{other:X} is not a letter or digit");
        }
    }

    #[test]
    fn keymap_mask_bits_are_the_macs() {
        assert_eq!(key_bit('a'), Some(1));
        assert_eq!(key_bit('z'), Some(1 << 25));
        assert_eq!(key_bit('0'), Some(1 << 26));
        assert_eq!(key_bit('9'), Some(1 << 35));
        assert_eq!(key_bit('A'), None, "the mask is built from lowercase keys");
        assert_eq!(key_bit('/'), None);
        assert_eq!(bound_mask(&['a', 'A', '7', '/', ' ']), 1 | (1 << 33));
        assert_eq!(bound_mask(&[]), 0);
    }

    #[test]
    fn keymap_a_bound_key_is_swallowed_only_while_the_trigger_is_held() {
        let mask = bound_mask(&['a', '7']);
        // Held: swallowed and reported once by identity; auto-repeat stays swallowed without a report.
        assert_eq!(bound_down(true, 0x41, false, mask), BoundDown::Swallow { report: Some('a') });
        assert_eq!(bound_down(true, 0x41, true, mask), BoundDown::Swallow { report: None });
        assert_eq!(bound_down(true, 0x37, false, mask), BoundDown::Swallow { report: Some('7') });
        assert_eq!(bound_down(true, 0x67, false, mask), BoundDown::Swallow { report: Some('7') }, "the number pad's 7 is 7");
        // Not held: the same key reaches the app.
        assert_eq!(bound_down(false, 0x41, false, mask), BoundDown::Pass);
        assert_eq!(bound_down(false, 0x41, true, mask), BoundDown::Pass);
        // An unbound key, or a key that is no letter or digit, passes even while held.
        assert_eq!(bound_down(true, 0x42, false, mask), BoundDown::Pass);
        assert_eq!(bound_down(true, 0x20, false, u64::MAX), BoundDown::Pass, "Space has its own meaning");
        assert_eq!(bound_down(true, 0x0D, false, u64::MAX), BoundDown::Pass);
        // Nothing bound: every key passes, as before chords.
        assert_eq!(bound_down(true, 0x41, false, 0), BoundDown::Pass);
    }

    #[test]
    fn keymap_the_identity_follows_the_layouts_codes() {
        // On AZERTY the key in the US "Q" position sends VK_A: it is "a", the letter it types there.
        // On QWERTZ the key in the US "Y" position sends VK_Z. Either way the code is the identity.
        let mask = bound_mask(&['a']);
        assert_eq!(bound_down(true, u32::from(b'A'), false, mask), BoundDown::Swallow { report: Some('a') });
        assert_eq!(bound_down(true, u32::from(b'Q'), false, mask), BoundDown::Pass);
    }
}
