//! Pure decisions about Windows' integrity levels (idea 9). Standard library only, so check 9.1 also runs
//! these tests on the build Mac.

/// What FlowShip says when an app runs as administrator and FlowShip does not: Windows then keeps FlowShip's
/// UI Automation actions and keystrokes away from it (User Interface Privilege Isolation).
pub(crate) const ELEVATED_APP: &str = "That app runs as administrator, so Windows does not let FlowShip act on it. Run it normally, or do this step yourself.";

/// Windows blocks a process from driving one with a higher integrity level: exactly when the app runs as
/// administrator and FlowShip does not. When either side cannot be read, FlowShip tries, and the action
/// fails with its own message if Windows blocks it; a FlowShip run as administrator reaches every app.
pub(crate) fn blocked_by_elevation(theirs: Option<bool>, ours: Option<bool>) -> bool {
    theirs == Some(true) && ours == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_administrator_app_above_a_normal_flowship_is_refused() {
        assert!(blocked_by_elevation(Some(true), Some(false)));
        // Both normal, or both administrator: Windows lets it through.
        assert!(!blocked_by_elevation(Some(false), Some(false)));
        assert!(!blocked_by_elevation(Some(true), Some(true)));
        // FlowShip as administrator acting on a normal app.
        assert!(!blocked_by_elevation(Some(false), Some(true)));
        // Not read on either side: try, never a refusal on a guess.
        assert!(!blocked_by_elevation(None, Some(false)));
        assert!(!blocked_by_elevation(Some(true), None));
        assert!(!blocked_by_elevation(None, None));
    }

    #[test]
    fn the_refusal_says_what_to_do_in_plain_words() {
        assert!(ELEVATED_APP.contains("administrator") && ELEVATED_APP.contains("Run it normally"));
        assert!(!ELEVATED_APP.contains('\u{2014}'), "no em dash");
        assert!(ELEVATED_APP.split(". ").all(|s| s.split_whitespace().count() <= 16), "short sentences");
    }
}
