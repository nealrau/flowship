//! Answering Flow's questions from the keyboard (owner: "TAB to continue,
//! other button to disallow"). Pure rules; the app's key tap
//! (`platform/macos/keys.rs`) and the approval queue
//! (`apps/desktop/src-tauri/src/approvals.rs`) use them, with the time passed in.
//!
//! The rules:
//! - Only the front request is answered from the keyboard: the oldest one
//!   waiting, the top card of the queue. When it is answered the next becomes
//!   the front, with a guard of its own.
//! - Tab allows (the request's plain Allow, once) and Esc denies. No other
//!   key is ever taken, and Tab or Esc with Command, Control, Option, Shift or
//!   fn held passes on (Command-Tab switches apps, Shift-Tab moves back).
//! - A key is taken only once the front request has been on screen as the
//!   front for `GUARD_MS`, so a Tab the person was already typing when the
//!   card came up is never read as their OK. The clock starts when the queue
//!   page says it has drawn that card (`FrontTracker::seen`), not when the
//!   request was made: the first queue window can take longer than the guard
//!   to appear. Before that the key goes to the app in front.
//! - A request that must stay a deliberate click (spending money, installing
//!   software: `Request::click_only`) is never allowed by Tab; Tab passes on
//!   and the card says "Click to allow". Esc still denies it: a "no" is always
//!   safe.
//! - While the person talks to Flow (dictation records) or types to it (the
//!   note box or the notch's field has the keyboard), the keys are theirs:
//!   nothing is taken.
//! - A key whose press was taken has its repeats and its release taken too,
//!   and a held key's repeats never answer anything.
//! - A question Flow asks the person (`crate::ask`, choices A to D) waits
//!   behind every approval (`pick`): while an approval waits, the keys answer
//!   it first. Its Tab opens the question (`Answer::Open`: the notch's card
//!   takes the keyboard, so A to D, 1 to 4, typing and Esc reach it there).
//!   Before that Tab, Esc and every letter go to the app in front as usual.

use crate::approvals::Request;

/// How long the front request must have been the front before Tab or Esc answers it.
pub const GUARD_MS: u64 = 350;

/// How the front request may be answered from the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// Tab allows, Esc denies.
    Tab,
    /// Allowing takes a click on the card; Esc still denies.
    ClickOnly,
    /// A question Flow asks the person: Tab opens it; Esc passes on.
    Question,
}

impl Keyboard {
    pub fn of(request: &Request) -> Keyboard {
        if request.click_only { Keyboard::ClickOnly } else { Keyboard::Tab }
    }

    /// The wire name on a card: "tab" or "click".
    pub fn id(self) -> &'static str {
        match self {
            Keyboard::Tab => "tab",
            Keyboard::ClickOnly => "click",
            Keyboard::Question => "question",
        }
    }
}

/// The front request as the key tap sees it: a number that names it (never
/// its text), since when it is the front, and how it may be answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Front {
    pub ticket: u64,
    pub since_ms: u64,
    pub keyboard: Keyboard,
}

/// The keys the rules care about; every other key is `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab,
    Escape,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
    /// Open the question Flow asks (`Keyboard::Question`): its card takes the keyboard.
    Open,
}

/// What one key press does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The key goes on to the app in front (or to Flow's other uses of Esc).
    Pass,
    /// The key is taken and answers the request with this ticket.
    Answer { ticket: u64, answer: Answer },
}

/// Whether the front request takes keys at `now_ms`: it is past its guard and nobody is typing or talking to Flow.
pub fn ready(front: Option<Front>, typing: bool, now_ms: u64) -> bool {
    front.is_some_and(|f| !typing && now_ms.saturating_sub(f.since_ms) >= GUARD_MS && now_ms >= f.since_ms)
}

/// One key press, not a repeat. `modified`: Command, Control, Option, Shift
/// or fn is held. `typing`: dictation records, or the note box or the
/// notch's field has the keyboard.
pub fn decide(front: Option<Front>, typing: bool, key: Key, modified: bool, now_ms: u64) -> Decision {
    if key == Key::Other || modified || !ready(front, typing, now_ms) {
        return Decision::Pass;
    }
    let Some(front) = front else { return Decision::Pass };
    match (key, front.keyboard) {
        (Key::Tab, Keyboard::Tab) => Decision::Answer { ticket: front.ticket, answer: Answer::Allow },
        (Key::Tab, Keyboard::Question) => Decision::Answer { ticket: front.ticket, answer: Answer::Open },
        (Key::Tab, Keyboard::ClickOnly) | (Key::Other, _) | (Key::Escape, Keyboard::Question) => Decision::Pass,
        (Key::Escape, _) => Decision::Answer { ticket: front.ticket, answer: Answer::Deny },
    }
}

/// What the key tap answers: the approval queue's front while any approval
/// waits (even one whose card is not drawn yet, so a Tab meant for it never
/// opens a question instead), else the question Flow asks the person.
pub fn pick(approval_waiting: bool, approval: Option<Front>, question: Option<Front>) -> Option<Front> {
    if approval_waiting { approval } else { question }
}

/// Which waiting request the keys answer, since when, and by what ticket.
/// The queue calls `update` with its front request each time what waits
/// changes, and `seen` when its page has drawn that request's card.
#[derive(Clone, Debug, Default)]
pub struct FrontTracker {
    current: Option<Current>,
    last_ticket: u64,
}

#[derive(Clone, Debug)]
struct Current {
    id: String,
    front: Front,
    /// The page has drawn its card as the front one; until then no key answers it.
    seen: bool,
}

impl FrontTracker {
    /// The front request now (its id and how it may be answered), or None
    /// when nothing waits or keyboard answers are off. A request that stays
    /// the front keeps its ticket; a new front gets a new ticket and waits to
    /// be seen. Returns what the key tap may use: the front once seen, else None.
    pub fn update(&mut self, front: Option<(&str, Keyboard)>) -> Option<Front> {
        let Some((id, keyboard)) = front else {
            self.current = None;
            return None;
        };
        match &mut self.current {
            Some(current) if current.id == id => current.front.keyboard = keyboard,
            _ => {
                self.last_ticket += 1;
                let front = Front { ticket: self.last_ticket, since_ms: 0, keyboard };
                self.current = Some(Current { id: id.to_string(), front, seen: false });
            }
        }
        self.front()
    }

    /// The queue page drew request `id`'s card as the front one at `now_ms`:
    /// its guard starts now (once; drawing it again changes nothing). Returns
    /// what the key tap may use, as `update` does.
    pub fn seen(&mut self, id: &str, now_ms: u64) -> Option<Front> {
        if let Some(current) = &mut self.current
            && current.id == id
            && !current.seen
        {
            current.seen = true;
            current.front.since_ms = now_ms;
        }
        self.front()
    }

    /// The front request, when `ticket` still names it and its card was seen.
    pub fn id_for(&self, ticket: u64) -> Option<(&str, Front)> {
        self.current.as_ref().filter(|c| c.seen && c.front.ticket == ticket).map(|c| (c.id.as_str(), c.front))
    }

    /// The front request, once its card was seen.
    pub fn front(&self) -> Option<Front> {
        self.current.as_ref().filter(|c| c.seen).map(|c| c.front)
    }
}

/// What the tap does with one Tab or Esc event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// Keep the event from the app in front.
    pub swallow: bool,
    /// The answer to send, once per press.
    pub answer: Option<(u64, Answer)>,
}

/// Pairs each taken press with its repeats and its release, so the app in
/// front never sees half of a key.
#[derive(Clone, Debug, Default)]
pub struct Held {
    tab: bool,
    escape: bool,
}

impl Held {
    fn slot(&mut self, key: Key) -> Option<&mut bool> {
        match key {
            Key::Tab => Some(&mut self.tab),
            Key::Escape => Some(&mut self.escape),
            Key::Other => None,
        }
    }

    /// A key went down (`repeat`: the key is held and the system repeats it).
    pub fn down(&mut self, front: Option<Front>, typing: bool, key: Key, modified: bool, repeat: bool, now_ms: u64) -> Taken {
        let Some(slot) = self.slot(key) else { return Taken::default() };
        if repeat {
            // A held key never answers; its repeats follow its first press.
            return Taken { swallow: *slot, answer: None };
        }
        match decide(front, typing, key, modified, now_ms) {
            Decision::Answer { ticket, answer } => {
                *slot = true;
                Taken { swallow: true, answer: Some((ticket, answer)) }
            }
            Decision::Pass => {
                *slot = false;
                Taken::default()
            }
        }
    }

    /// A key came up: taken when its press was.
    pub fn up(&mut self, key: Key) -> bool {
        self.slot(key).map(std::mem::take).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: Option<Front> = Some(Front { ticket: 7, since_ms: 1_000, keyboard: Keyboard::Tab });
    const CLICK: Option<Front> = Some(Front { ticket: 8, since_ms: 1_000, keyboard: Keyboard::ClickOnly });
    const ALLOW: Decision = Decision::Answer { ticket: 7, answer: Answer::Allow };
    const DENY: Decision = Decision::Answer { ticket: 7, answer: Answer::Deny };

    #[test]
    fn answer_keys_wait_out_the_guard() {
        // A Tab typed as the card comes up goes to the app; once the card has been up 350 ms, Tab allows.
        assert_eq!(decide(TAB, false, Key::Tab, false, 1_000), Decision::Pass);
        assert_eq!(decide(TAB, false, Key::Tab, false, 1_000 + GUARD_MS - 1), Decision::Pass);
        assert_eq!(decide(TAB, false, Key::Tab, false, 1_000 + GUARD_MS), ALLOW);
        assert_eq!(decide(TAB, false, Key::Escape, false, 1_000 + GUARD_MS - 1), Decision::Pass);
        assert_eq!(decide(TAB, false, Key::Escape, false, 5_000), DENY);
        // A clock behind the card's start (never expected) takes nothing.
        assert_eq!(decide(TAB, false, Key::Tab, false, 10), Decision::Pass);
    }

    #[test]
    fn answer_keys_take_only_tab_and_esc_alone() {
        assert_eq!(decide(TAB, false, Key::Other, false, 5_000), Decision::Pass, "every other key passes");
        assert_eq!(decide(TAB, false, Key::Tab, true, 5_000), Decision::Pass, "Command-Tab and Shift-Tab pass");
        assert_eq!(decide(TAB, false, Key::Escape, true, 5_000), Decision::Pass, "Option-Esc and Command-Esc pass");
        assert_eq!(decide(None, false, Key::Tab, false, 5_000), Decision::Pass, "nothing waits");
        assert_eq!(decide(None, false, Key::Escape, false, 5_000), Decision::Pass);
    }

    #[test]
    fn answer_keys_never_allow_a_click_only_request() {
        assert_eq!(decide(CLICK, false, Key::Tab, false, 5_000), Decision::Pass, "Tab does nothing for a payment or an install");
        assert_eq!(decide(CLICK, false, Key::Escape, false, 5_000), Decision::Answer { ticket: 8, answer: Answer::Deny }, "Esc still says no");
        let spend = Request { click_only: true, ..crate::approvals::tests::req("s", "task") };
        assert_eq!(Keyboard::of(&spend), Keyboard::ClickOnly);
        assert_eq!(Keyboard::of(&crate::approvals::tests::req("t", "task")), Keyboard::Tab);
        assert_eq!((Keyboard::Tab.id(), Keyboard::ClickOnly.id()), ("tab", "click"));
    }

    #[test]
    fn answer_keys_leave_typing_and_talking_alone() {
        assert_eq!(decide(TAB, true, Key::Tab, false, 5_000), Decision::Pass);
        assert_eq!(decide(TAB, true, Key::Escape, false, 5_000), Decision::Pass);
        assert!(!ready(TAB, true, 5_000) && ready(TAB, false, 5_000) && !ready(None, false, 5_000));
    }

    #[test]
    fn answer_keys_answer_the_front_then_the_next_with_its_own_guard() {
        let mut t = FrontTracker::default();
        // A request waits, but its card is not on screen yet (the queue window is still opening): no key answers it.
        assert_eq!(t.update(Some(("a", Keyboard::Tab))), None);
        assert_eq!(t.seen("other", 900), None, "another card drawn says nothing about this one");
        let a = t.seen("a", 1_000).unwrap();
        assert_eq!(a.since_ms, 1_000, "the guard starts when the card is drawn");
        // Drawn again, or another request arriving behind it: the front and its guard stay.
        assert_eq!(t.seen("a", 1_300), Some(a));
        assert_eq!(t.update(Some(("a", Keyboard::Tab))), Some(a));
        assert_eq!(t.id_for(a.ticket).map(|(id, _)| id), Some("a"));
        assert_eq!(decide(Some(a), false, Key::Tab, false, 1_400), Decision::Answer { ticket: a.ticket, answer: Answer::Allow });
        // "a" answered: "b" is the front now, with a new ticket, unseen until the page draws it on top.
        assert_eq!(t.update(Some(("b", Keyboard::Tab))), None);
        assert_eq!(t.id_for(a.ticket), None, "an old ticket answers nothing");
        let b = t.seen("b", 1_420).unwrap();
        assert_ne!(a.ticket, b.ticket);
        assert_eq!(decide(Some(b), false, Key::Tab, false, 1_500), Decision::Pass, "a quick second Tab goes to the app");
        assert_eq!(decide(Some(b), false, Key::Tab, false, 1_420 + GUARD_MS), Decision::Answer { ticket: b.ticket, answer: Answer::Allow });
        assert_eq!(t.update(None), None);
        assert_eq!((t.front(), t.id_for(b.ticket)), (None, None));
        // The same id back later is a new front, with a new ticket and a new guard.
        t.update(Some(("a", Keyboard::ClickOnly)));
        let again = t.seen("a", 3_000).unwrap();
        assert!(again.ticket > b.ticket && again.since_ms == 3_000 && again.keyboard == Keyboard::ClickOnly);
    }

    #[test]
    fn answer_keys_open_a_question_with_tab_after_its_guard_and_leave_esc_and_letters() {
        let ask = Some(Front { ticket: 3, since_ms: 1_000, keyboard: Keyboard::Question });
        assert_eq!(decide(ask, false, Key::Tab, false, 1_000 + GUARD_MS - 1), Decision::Pass, "a Tab typed as the card comes up goes to the app");
        assert_eq!(decide(ask, false, Key::Tab, false, 1_000 + GUARD_MS), Decision::Answer { ticket: 3, answer: Answer::Open });
        assert_eq!(decide(ask, false, Key::Escape, false, 9_000), Decision::Pass, "Esc skips only once the card has the keyboard");
        assert_eq!(decide(ask, false, Key::Other, false, 9_000), Decision::Pass, "letters reach the card only after Tab");
        assert_eq!(decide(ask, false, Key::Tab, true, 9_000), Decision::Pass, "Shift-Tab and Command-Tab pass");
        assert_eq!(decide(ask, true, Key::Tab, false, 9_000), Decision::Pass, "the card's field, or the person's own typing to Flow, has the keyboard");
        assert_eq!(Keyboard::Question.id(), "question");
        let mut held = Held::default();
        assert_eq!(held.down(ask, false, Key::Tab, false, false, 9_000), Taken { swallow: true, answer: Some((3, Answer::Open)) });
        assert!(held.up(Key::Tab));
    }

    #[test]
    fn answer_keys_answer_an_approval_before_a_question() {
        let ask = Some(Front { ticket: 3, since_ms: 1_000, keyboard: Keyboard::Question });
        assert_eq!(pick(false, None, ask), ask, "only a question waits");
        assert_eq!(pick(true, TAB, ask), TAB, "the approval comes first");
        assert_eq!(pick(true, None, ask), None, "an approval whose card is not drawn yet still comes first: Tab goes to the app");
        assert_eq!(pick(true, CLICK, ask), CLICK, "a click-only approval holds Tab too");
        assert_eq!(decide(pick(true, CLICK, ask), false, Key::Tab, false, 9_000), Decision::Pass);
        assert_eq!(pick(false, None, None), None);
    }

    #[test]
    fn answer_keys_take_a_whole_key_or_none_of_it() {
        let mut held = Held::default();
        // Taken: the press answers once; its repeats and its release are taken, and answer nothing.
        let first = held.down(TAB, false, Key::Tab, false, false, 5_000);
        assert_eq!(first, Taken { swallow: true, answer: Some((7, Answer::Allow)) });
        assert_eq!(held.down(TAB, false, Key::Tab, false, true, 5_030), Taken { swallow: true, answer: None });
        assert!(held.up(Key::Tab));
        assert!(!held.up(Key::Tab), "one release per press");
        // Passed: a Tab held down from before the card came up keeps going to the app, repeats included, even past the guard.
        assert_eq!(held.down(TAB, false, Key::Tab, false, false, 1_010), Taken::default());
        assert_eq!(held.down(TAB, false, Key::Tab, false, true, 1_900), Taken::default());
        assert!(!held.up(Key::Tab));
        // Esc is paired the same way, and other keys are never touched.
        assert!(held.down(TAB, false, Key::Escape, false, false, 5_000).swallow);
        assert!(held.up(Key::Escape));
        assert_eq!(held.down(TAB, false, Key::Other, false, false, 5_000), Taken::default());
        assert!(!held.up(Key::Other));
    }
}
