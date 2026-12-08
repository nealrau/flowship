//! Telling a reply that ends a task part way from one that finishes it.
//! Standard library only, like the rest of this crate.
//!
//! A screen task ends when the model answers without an action. Sometimes
//! that answer is not an ending at all but an offer to go on: "Tell me to keep
//! going and I'll read the remaining questions", "I've filled in 12 of the 33
//! questions", "the rest is too long to do in one pass". The user asked for
//! the whole task, so Flow tells the model to carry on instead of ending.
//!
//! A reply that names something only the user can do (sign in, a password, a
//! payment, a code) is a real stop and is never read as stopping early, and
//! neither is a closing report that only says Flow left the final Submit for
//! the user to press.

/// Words that mean the model stopped before the work was done and is offering to go on later.
const EARLY: &[&str] = &[
    "tell me to keep going",
    "tell me to continue",
    "tell me to go on",
    "say keep going",
    "say continue",
    "say \"continue\"",
    "say \"keep going\"",
    "want me to continue",
    "want me to keep going",
    "want me to go on",
    "like me to continue",
    "like me to keep going",
    "shall i continue",
    "should i continue",
    "shall i keep going",
    "should i keep going",
    "if you'd like me to continue",
    "ask me to continue",
    "ask me to keep going",
    "i can continue",
    "i can keep going",
    "i'll continue when",
    "continue in another",
    "continue in a new",
    "in the next run",
    "in another run",
    "in one pass",
    "in a single pass",
    "too long to do",
    "haven't finished",
    "have not finished",
    "not finished yet",
    "isn't finished",
    "is not finished",
    "not done yet",
    "still to do",
    "haven't been read yet",
    "haven't read yet",
    "remaining questions",
    "the remaining problems",
    "pick up where i left off",
    "where i left off",
];

/// Words that name a step only the user can take: a stop for them, never one to push past.
const BLOCKED: &[&str] = &[
    "sign in",
    "signed in",
    "sign-in",
    "log in",
    "logged in",
    "password",
    "captcha",
    "verification code",
    "two-factor",
    "payment",
    "credit card",
];

/// Lowercased, with curly apostrophes and quotes made plain.
fn plain(text: &str) -> String {
    text.to_lowercase().replace(['\u{2019}', '\u{2018}'], "'").replace(['\u{201c}', '\u{201d}'], "\"")
}

/// Whether a reply that ends a turn without an action stopped before the task was done,
/// offering to go on later, with nothing in its way that only the user can clear.
pub fn stopped_early(said: &str) -> bool {
    let said = plain(said);
    if BLOCKED.iter().any(|b| said.contains(b)) {
        return false;
    }
    EARLY.iter().any(|e| said.contains(e))
}

/// What the model reads when it stopped early: go on, with no limit, until the task is done.
pub const GO_ON: &str = "You stopped before the task was done. The user asked for the whole task, so do not stop to offer to continue and do not stop because the task is long: there is no time or length limit, and your history is trimmed for you as it grows. Carry on from where you are now, read what is left, and keep working until every part is done. Stop only when the task is finished, or when the next step is one only the user can take (a sign-in, a payment, a choice only they can make, or a final Submit or Send they must approve); then say so in one sentence.";

/// Times in a row Flow tells the model to go on without it taking an action in between, before the task ends anyway.
pub const MAX_IN_A_ROW: u32 = 2;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_formative_reply_is_stopping_early() {
        assert!(stopped_early("Tell me to keep going and I'll read the remaining questions and continue. Once everything is filled in, I'll stop and show you the answers before I press Submit."));
        assert!(stopped_early("I've filled in 12 of the 33 questions, but I haven't finished the formative and haven't pressed Submit. I stopped here because the rest of the work is too long to do safely in one pass."));
        assert!(stopped_early("Q17 to Q33 haven\u{2019}t been read yet."));
        assert!(stopped_early("Done with page 1. Want me to continue with page 2?"));
    }

    #[test]
    fn a_finished_task_is_not() {
        assert!(!stopped_early("I filled in all 33 questions. I stopped before pressing Submit so you can check the answers first."));
        assert!(!stopped_early("Sent the message to Sam and closed the draft."));
        assert!(!stopped_early(""));
    }

    #[test]
    fn a_step_only_the_user_can_take_is_a_real_stop() {
        assert!(!stopped_early("The page asks you to sign in before I can continue. Tell me to keep going once you have."));
        assert!(!stopped_early("This needs your password; I haven't finished."));
        assert!(!stopped_early("Checkout needs a payment method, so I haven't finished the order."));
    }
}
