//! The user's own answers to FlowShip's questions on Windows (idea 9): what
//! is kept, and for how long. Standard library only, so check 9.1 also runs
//! these tests on the build Mac; `consent` reads and writes the file.
//!
//! - A yes is kept until the user takes it back.
//! - The user's no is kept, so a rescan every hour does not ask again, until
//!   the user turns the source on again under What Flow knows (`forget_no`).
//! - A no for something with no switch to turn it on again (looking at the
//!   screen), a no that nobody gave (a withdrawn request, the queue's stub),
//!   and no answer at all, last for this run of FlowShip only (`lasting`).

/// Whether an answer is kept beyond this run: a yes always; a no only when
/// the user gave it and there is a switch to turn the source on again.
pub(crate) fn lasting(yes: bool, by_user: bool, has_switch: bool) -> bool {
    yes || (by_user && has_switch)
}

/// What is known about one question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Known {
    Yes,
    No,
    Ask,
}

/// The kept answers by key ("contacts", "browser", "screen").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Answers {
    /// Kept in the file.
    pub(crate) allowed: Vec<String>,
    /// Kept in the file until the source is turned on again.
    pub(crate) denied: Vec<String>,
    /// Kept for this run only.
    pub(crate) session_no: Vec<String>,
}

impl Answers {
    pub(crate) fn known(&self, key: &str) -> Known {
        let has = |list: &[String]| list.iter().any(|k| k == key);
        if has(&self.allowed) {
            Known::Yes
        } else if has(&self.denied) || has(&self.session_no) {
            Known::No
        } else {
            Known::Ask
        }
    }

    /// Records an answer: a yes, a no kept until the source is turned on again
    /// (`lasting`), or a no for this run only.
    pub(crate) fn answer(&mut self, key: &str, yes: bool, lasting: bool) {
        for list in [&mut self.allowed, &mut self.denied, &mut self.session_no] {
            list.retain(|k| k != key);
        }
        let list = if yes {
            &mut self.allowed
        } else if lasting {
            &mut self.denied
        } else {
            &mut self.session_no
        };
        list.push(key.to_string());
    }

    /// The user turned the source on again: its no is forgotten, so the next
    /// use asks. A yes stays. Returns whether a kept no was dropped.
    pub(crate) fn forget_no(&mut self, key: &str) -> bool {
        let before = self.denied.len();
        self.denied.retain(|k| k != key);
        self.session_no.retain(|k| k != key);
        before != self.denied.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_no_is_kept_until_the_source_is_turned_on_again() {
        let mut a = Answers::default();
        assert_eq!(a.known("contacts"), Known::Ask);
        a.answer("contacts", false, true);
        // Every rescan sees the no and does not ask.
        for _ in 0..3 {
            assert_eq!(a.known("contacts"), Known::No);
        }
        assert_eq!(a.denied, vec!["contacts"]);
        // Turned on again under What Flow knows: asked again.
        assert!(a.forget_no("contacts"));
        assert_eq!(a.known("contacts"), Known::Ask);
        assert!(!a.forget_no("contacts"));
    }

    #[test]
    fn a_yes_stays_and_replaces_a_no() {
        let mut a = Answers::default();
        a.answer("browser", false, true);
        a.answer("browser", true, true);
        assert_eq!((a.known("browser"), a.denied.len()), (Known::Yes, 0));
        assert!(!a.forget_no("browser"));
        assert_eq!(a.known("browser"), Known::Yes);
        a.answer("browser", false, true);
        assert_eq!((a.known("browser"), a.allowed.len()), (Known::No, 0));
    }

    #[test]
    fn only_the_users_own_no_is_kept() {
        assert!(lasting(true, false, false), "a yes is kept");
        assert!(lasting(false, true, true), "the user's no for contacts or sites is kept");
        assert!(!lasting(false, false, true), "a no that nobody gave (withdrawn, the stub) is not");
        assert!(!lasting(false, true, false), "a no for the screen, which has no switch, is not");
    }

    #[test]
    fn no_answer_and_a_no_without_a_switch_last_this_run_only() {
        let mut a = Answers::default();
        a.answer("screen", false, false);
        assert_eq!(a.known("screen"), Known::No);
        assert!(a.denied.is_empty(), "nothing kept in the file");
        // The next run starts from the file alone.
        let next_run = Answers { allowed: a.allowed.clone(), denied: a.denied.clone(), session_no: Vec::new() };
        assert_eq!(next_run.known("screen"), Known::Ask);
        // Turning a source on also clears a no of this run.
        a.answer("contacts", false, false);
        a.forget_no("contacts");
        assert_eq!(a.known("contacts"), Known::Ask);
    }
}
