//! When Flow reads the screen again after an action (Agent speed). Pure
//! rules, so the timing can be tested without a screen.
//!
//! After an action Flow reads the app until the change shows and two readings
//! in a row agree, or, when nothing changes, for `QUIET`; never longer than
//! `SETTLE`. Reads never wait at all: nothing on screen moves because Flow
//! looked at it.

use std::time::Duration;

/// How long an action's effects may take to show before Flow reads the result.
pub const SETTLE: Duration = Duration::from_secs(4);
/// How often the screen is read while Flow waits for an action's effect to show.
pub const SETTLE_POLL: Duration = Duration::from_millis(25);
/// When nothing on screen changes after an action, how long Flow looks before going on.
pub const QUIET: Duration = Duration::from_millis(120);

/// How a tool's result waits for the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settle {
    /// A pure read: the result is read at once, with no second reading.
    None,
    /// Only the pointer moved: one reading, no quiet wait.
    Quick,
    /// An action: read until the change shows and holds still, or `QUIET` with no change.
    Full,
}

/// How the result of `tool` waits for the screen.
pub fn settle_for(tool: &str) -> Settle {
    match tool {
        "read_screen" | "find" | "look" | "tabs" | "wait_for_user" | "think_harder" => Settle::None,
        "hover" => Settle::Quick,
        _ => Settle::Full,
    }
}

/// Before the next reading: whether Flow stops waiting now. `changed`: the
/// latest reading differs from the one before the action; `busy`: the page
/// says it is still loading.
pub fn done_waiting(settle: Settle, elapsed: Duration, changed: bool, busy: bool) -> bool {
    match settle {
        Settle::None | Settle::Quick => true,
        Settle::Full => elapsed >= SETTLE || (!changed && !busy && elapsed >= QUIET),
    }
}

/// After the next reading: the screen changed and two readings in a row
/// agree (and the page is not busy), so the change has settled.
pub fn held_still(changed: bool, same_as_last: bool, busy: bool) -> bool {
    changed && same_as_last && !busy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skydive_settle_reads_never_wait_and_actions_wait_briefly() {
        // Pure reads and a pointer move never wait.
        for tool in ["read_screen", "find", "look", "tabs", "wait_for_user", "think_harder"] {
            assert_eq!(settle_for(tool), Settle::None, "{tool}");
            assert!(done_waiting(settle_for(tool), Duration::ZERO, false, true), "{tool} goes on at once, even on a busy page");
        }
        assert_eq!(settle_for("hover"), Settle::Quick);
        assert!(done_waiting(Settle::Quick, Duration::ZERO, false, false));
        for tool in ["click", "type", "click_at", "drag", "scroll_at", "press_keys"] {
            assert_eq!(settle_for(tool), Settle::Full, "{tool}");
        }
        // Nothing changed: Flow looks for QUIET (120 ms), no longer.
        assert!(!done_waiting(Settle::Full, Duration::from_millis(100), false, false));
        assert!(done_waiting(Settle::Full, QUIET, false, false));
        // A busy page keeps Flow waiting, up to the cap.
        assert!(!done_waiting(Settle::Full, Duration::from_millis(500), false, true));
        assert!(done_waiting(Settle::Full, SETTLE, false, true), "never longer than four seconds");
        // A change is waited out until it holds still, up to the cap.
        assert!(!done_waiting(Settle::Full, Duration::from_millis(200), true, false));
        assert!(done_waiting(Settle::Full, SETTLE, true, false));
        assert!(held_still(true, true, false));
        assert!(!held_still(true, false, false), "still moving");
        assert!(!held_still(true, true, true), "still loading");
        assert!(!held_still(false, true, false), "no change yet: that is the quiet rule's to end");
        // The tighter numbers.
        assert_eq!((SETTLE_POLL, QUIET, SETTLE), (Duration::from_millis(25), Duration::from_millis(120), Duration::from_secs(4)));
    }
}
