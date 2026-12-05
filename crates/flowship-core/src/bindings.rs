//! Trigger bindings: which chord (the trigger key alone or with a second key) starts which function (idea 1). Owner: builder-shell.
//! See docs/flow-upgrade/contracts.md. Standard library only, like the rest of this crate.
//!
//! The trigger key alone, or held with one more key (a letter or a digit),
//! starts a function the user assigns: fn for dictation, fn + A for the
//! assistant. Hands-free (double tap, or Space while holding) and voice
//! edits (Control while holding) keep their own settings and work as before;
//! a chord can start them too.
//!
//! A second key is the character the user sees on their own keyboard layout
//! (on AZERTY, "fn + A" is the key labelled A). A default second key exists
//! only for triggers that are not ordinary modifiers (fn/Globe and F19):
//! with Right Option or Right Command as the trigger, Option + A types "å"
//! and Command + A selects all, so FlowShip never takes those by default. A
//! second key the user adds on purpose is `confirmed` and works with any
//! trigger, after a plain warning of what it replaces (`replaces`).

/// What a chord starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Function {
    /// Hold to talk, release to type (the default for the trigger alone).
    Dictation,
    /// Talk with hands free until the trigger is tapped again.
    HandsFree,
    /// Change the selected text by voice ("make this more formal").
    VoiceEdit,
    /// What you say goes to Flow, the assistant, as a request.
    Assistant,
    /// What you say goes to Code as a coding task.
    Code,
    /// Types the last dictation again where the cursor is.
    PasteLast,
}

impl Function {
    pub const ALL: [Function; 6] = [Function::Dictation, Function::HandsFree, Function::VoiceEdit, Function::Assistant, Function::Code, Function::PasteLast];

    pub fn id(self) -> &'static str {
        match self {
            Function::Dictation => "dictation",
            Function::HandsFree => "hands-free",
            Function::VoiceEdit => "voice-edit",
            Function::Assistant => "assistant",
            Function::Code => "code",
            Function::PasteLast => "paste-last",
        }
    }

    pub fn from_id(id: &str) -> Option<Function> {
        Function::ALL.into_iter().find(|f| f.id() == id)
    }

    /// The trigger alone starts a recording, so it can hold only functions that listen.
    pub fn fits_trigger_alone(self) -> bool {
        matches!(self, Function::Dictation | Function::VoiceEdit | Function::Assistant | Function::Code)
    }
}

/// The trigger alone, or the trigger held with one more key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Chord {
    Trigger,
    /// A letter `a` to `z` or a digit `0` to `9`, lowercase, as the user's layout types it.
    With(char),
}

impl Chord {
    /// `trigger` or `trigger+a`.
    pub fn id(self) -> String {
        match self {
            Chord::Trigger => "trigger".into(),
            Chord::With(k) => format!("trigger+{k}"),
        }
    }

    pub fn parse(id: &str) -> Option<Chord> {
        let id = id.trim().to_ascii_lowercase();
        if id == "trigger" {
            return Some(Chord::Trigger);
        }
        let key = id.strip_prefix("trigger+")?;
        let mut chars = key.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_lowercase() || c.is_ascii_digit() => Some(Chord::With(c)),
            _ => None,
        }
    }
}

/// The trigger key, for what a second key would replace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerKind {
    /// fn, the Globe key on Apple keyboards.
    Globe,
    F19,
    RightOption,
    RightCommand,
    /// Ctrl and Win held together (Windows).
    CtrlWin,
}

impl TriggerKind {
    /// An ordinary modifier: every letter with it already means something.
    pub fn is_modifier(self) -> bool {
        matches!(self, TriggerKind::RightOption | TriggerKind::RightCommand | TriggerKind::CtrlWin)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub chord: Chord,
    pub function: Function,
    /// The user added this second key on purpose, after the warning. Only
    /// confirmed second keys work with a modifier trigger.
    pub confirmed: bool,
}

impl Binding {
    pub fn new(chord: Chord, function: Function) -> Binding {
        Binding { chord, function, confirmed: false }
    }
}

/// Why a set of bindings was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    /// Two functions on one chord.
    Taken { chord: Chord, function: Function },
    /// The trigger alone must start something that listens.
    NotAlone(Function),
    /// The trigger alone always needs a function, so FlowShip can always be started.
    NoTrigger,
}

impl BindError {
    /// Plain words for the settings screen.
    pub fn message(&self) -> String {
        match self {
            BindError::Taken { chord, function } => format!("{} already starts {}. Pick another key, or change that one first.", words(*chord), name(*function)),
            BindError::NotAlone(f) => format!("The trigger key alone starts a recording, so it cannot start {}.", name(*f)),
            BindError::NoTrigger => "The trigger key alone needs a function.".into(),
        }
    }
}

/// The chord in words: "The trigger key", "Trigger + A".
pub fn words(chord: Chord) -> String {
    match chord {
        Chord::Trigger => "The trigger key".into(),
        Chord::With(k) => format!("Trigger + {}", k.to_ascii_uppercase()),
    }
}

pub fn name(f: Function) -> &'static str {
    match f {
        Function::Dictation => "dictation",
        Function::HandsFree => "hands-free dictation",
        Function::VoiceEdit => "voice edits",
        Function::Assistant => "the assistant",
        Function::Code => "Code",
        Function::PasteLast => "paste last",
    }
}

/// What the trigger with this key does without FlowShip, in plain words,
/// when it does something: the system shortcut or the character it types.
pub fn replaces(trigger: TriggerKind, key: char) -> Option<&'static str> {
    let key = key.to_ascii_lowercase();
    match trigger {
        TriggerKind::F19 => None,
        TriggerKind::Globe => match key {
            'a' => Some("moves the focus to the Dock"),
            'c' => Some("opens Control Center"),
            'e' => Some("opens the emoji picker"),
            'f' => Some("makes the window full screen"),
            'h' => Some("shows the desktop"),
            'm' => Some("moves the focus to the menu bar"),
            'n' => Some("opens Notification Center"),
            'q' => Some("starts a Quick Note"),
            _ => None,
        },
        TriggerKind::RightOption => Some("types a special character, like å or ß"),
        TriggerKind::RightCommand => Some(match key {
            'a' => "selects all",
            'c' => "copies",
            'v' => "pastes",
            'x' => "cuts",
            'z' => "undoes",
            's' => "saves",
            'q' => "quits the app",
            'w' => "closes the window",
            'n' => "opens a new window",
            't' => "opens a new tab",
            'f' => "finds",
            'p' => "prints",
            'o' => "opens a file",
            'h' => "hides the app",
            'm' => "minimizes the window",
            _ => "is a shortcut in many apps",
        }),
        TriggerKind::CtrlWin => Some("may be a Windows shortcut"),
    }
}

/// A fresh install: the trigger dictates, and trigger + A asks Flow (used only
/// with fn/Globe and F19, see `effective`).
pub fn defaults() -> Vec<Binding> {
    vec![Binding::new(Chord::Trigger, Function::Dictation), Binding::new(Chord::With('a'), Function::Assistant)]
}

/// An existing install from before chords: nothing new, so no key changes
/// what it did before the upgrade.
pub fn upgraded() -> Vec<Binding> {
    vec![Binding::new(Chord::Trigger, Function::Dictation)]
}

/// The bindings that work with this trigger: with a modifier trigger only the
/// second keys the user confirmed.
pub fn effective(list: &[Binding], trigger: TriggerKind) -> Vec<Binding> {
    list.iter().copied().filter(|b| b.chord == Chord::Trigger || b.confirmed || !trigger.is_modifier()).collect()
}

/// Checks a whole set: one function per chord, a listening function on the trigger alone.
pub fn validate(list: &[Binding]) -> Result<(), BindError> {
    for (i, b) in list.iter().enumerate() {
        if let Some(earlier) = list[..i].iter().find(|e| e.chord == b.chord) {
            return Err(BindError::Taken { chord: b.chord, function: earlier.function });
        }
        if b.chord == Chord::Trigger && !b.function.fits_trigger_alone() {
            return Err(BindError::NotAlone(b.function));
        }
    }
    if !list.iter().any(|b| b.chord == Chord::Trigger) {
        return Err(BindError::NoTrigger);
    }
    Ok(())
}

/// Assigns a function to a chord, as the user's own choice (confirmed). The
/// user's binding replaces what the chord started before (a default
/// included); a function moved to a new chord leaves its old one, except
/// the trigger alone, which always keeps one.
pub fn bind(list: &[Binding], chord: Chord, function: Function) -> Result<Vec<Binding>, BindError> {
    if chord == Chord::Trigger && !function.fits_trigger_alone() {
        return Err(BindError::NotAlone(function));
    }
    let mut next: Vec<Binding> = list.iter().copied().filter(|b| b.chord != chord && !(b.function == function && b.chord != Chord::Trigger)).collect();
    next.push(Binding { chord, function, confirmed: true });
    next.sort_by_key(|b| match b.chord {
        Chord::Trigger => (0, ' '),
        Chord::With(k) => (1, k),
    });
    validate(&next)?;
    Ok(next)
}

/// Takes a chord off. The trigger alone cannot be removed.
pub fn unbind(list: &[Binding], chord: Chord) -> Result<Vec<Binding>, BindError> {
    if chord == Chord::Trigger {
        return Err(BindError::NoTrigger);
    }
    Ok(list.iter().copied().filter(|b| b.chord != chord).collect())
}

/// What a chord starts, if anything.
pub fn lookup(list: &[Binding], chord: Chord) -> Option<Function> {
    list.iter().find(|b| b.chord == chord).map(|b| b.function)
}

/// The second keys that start something: the key listener swallows only these.
pub fn bound_keys(list: &[Binding]) -> Vec<char> {
    list.iter()
        .filter_map(|b| match b.chord {
            Chord::With(k) => Some(k),
            Chord::Trigger => None,
        })
        .collect()
}

/// Reads saved bindings (chord, function, confirmed); a broken or
/// conflicting set falls back to `fallback`.
pub fn from_saved(saved: &[(String, String, bool)], fallback: Vec<Binding>) -> Vec<Binding> {
    let parsed: Option<Vec<Binding>> = saved.iter().map(|(c, f, ok)| Some(Binding { chord: Chord::parse(c)?, function: Function::from_id(f)?, confirmed: *ok })).collect();
    match parsed {
        Some(list) if validate(&list).is_ok() => list,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_default_to_dictation_and_trigger_a_for_the_assistant() {
        let d = defaults();
        assert_eq!(lookup(&d, Chord::Trigger), Some(Function::Dictation));
        assert_eq!(lookup(&d, Chord::With('a')), Some(Function::Assistant));
        assert_eq!(lookup(&d, Chord::With('b')), None);
        assert_eq!(bound_keys(&d), vec!['a']);
        assert!(validate(&d).is_ok());
        assert_eq!(bound_keys(&effective(&d, TriggerKind::Globe)), vec!['a']);
        assert_eq!(bound_keys(&effective(&d, TriggerKind::F19)), vec!['a']);
    }

    #[test]
    fn bindings_take_no_default_second_key_from_a_modifier_trigger() {
        // Right Command + A selects all and Right Option + A types "å": not taken by default.
        for trigger in [TriggerKind::RightOption, TriggerKind::RightCommand, TriggerKind::CtrlWin] {
            assert!(bound_keys(&effective(&defaults(), trigger)).is_empty(), "{trigger:?}");
        }
        // One the user adds on purpose works, and the warning says what it replaces.
        let mine = bind(&defaults(), Chord::With('j'), Function::Code).unwrap();
        assert_eq!(bound_keys(&effective(&mine, TriggerKind::RightCommand)), vec!['j']);
        assert_eq!(replaces(TriggerKind::RightCommand, 'a'), Some("selects all"));
        assert!(replaces(TriggerKind::RightOption, 'a').unwrap().contains("special character"));
        assert_eq!(replaces(TriggerKind::Globe, 'a'), Some("moves the focus to the Dock"));
        assert_eq!(replaces(TriggerKind::Globe, 'j'), None);
        assert_eq!(replaces(TriggerKind::F19, 'a'), None);
    }

    #[test]
    fn bindings_an_upgrade_changes_no_key() {
        let old = upgraded();
        assert!(bound_keys(&old).is_empty(), "keys that passed through before the upgrade still do");
        assert_eq!(lookup(&old, Chord::Trigger), Some(Function::Dictation));
    }

    #[test]
    fn bindings_a_user_binding_replaces_a_default() {
        let list = bind(&defaults(), Chord::With('a'), Function::Code).unwrap();
        assert_eq!(lookup(&list, Chord::With('a')), Some(Function::Code));
        assert!(list.iter().find(|b| b.chord == Chord::With('a')).unwrap().confirmed);
        assert_eq!(list.len(), 2);
        let list = bind(&list, Chord::Trigger, Function::Assistant).unwrap();
        assert_eq!(lookup(&list, Chord::Trigger), Some(Function::Assistant));
        // Moving a function to a new chord frees its old one.
        let moved = bind(&defaults(), Chord::With('j'), Function::Assistant).unwrap();
        assert_eq!(lookup(&moved, Chord::With('a')), None);
        assert_eq!(lookup(&moved, Chord::With('j')), Some(Function::Assistant));
    }

    #[test]
    fn bindings_refuse_two_functions_on_one_chord() {
        let clash = vec![Binding::new(Chord::Trigger, Function::Dictation), Binding::new(Chord::With('a'), Function::Assistant), Binding::new(Chord::With('a'), Function::Code)];
        assert_eq!(validate(&clash), Err(BindError::Taken { chord: Chord::With('a'), function: Function::Assistant }));
        assert!(validate(&clash).unwrap_err().message().contains("Trigger + A already starts the assistant"));
        // Saved settings with a clash fall back.
        let saved: Vec<(String, String, bool)> = clash.iter().map(|b| (b.chord.id(), b.function.id().to_string(), b.confirmed)).collect();
        assert_eq!(from_saved(&saved, upgraded()), upgraded());
    }

    #[test]
    fn bindings_keep_the_trigger_alone_listening() {
        assert_eq!(bind(&defaults(), Chord::Trigger, Function::PasteLast), Err(BindError::NotAlone(Function::PasteLast)));
        assert_eq!(unbind(&defaults(), Chord::Trigger), Err(BindError::NoTrigger));
        assert_eq!(validate(&[Binding::new(Chord::With('a'), Function::Assistant)]), Err(BindError::NoTrigger));
        assert_eq!(unbind(&defaults(), Chord::With('a')).unwrap(), vec![Binding::new(Chord::Trigger, Function::Dictation)]);
    }

    #[test]
    fn bindings_round_trip_through_their_ids() {
        for f in Function::ALL {
            assert_eq!(Function::from_id(f.id()), Some(f));
        }
        assert_eq!(Chord::parse("trigger+A"), Some(Chord::With('a')));
        assert_eq!(Chord::parse("trigger+7"), Some(Chord::With('7')));
        assert_eq!(Chord::parse("trigger+ab"), None);
        assert_eq!(Chord::parse("trigger+ "), None);
        assert_eq!(Chord::With('a').id(), "trigger+a");
        let saved = vec![("trigger".to_string(), "dictation".to_string(), false), ("trigger+p".to_string(), "paste-last".to_string(), true)];
        let list = from_saved(&saved, defaults());
        assert_eq!(lookup(&list, Chord::With('p')), Some(Function::PasteLast));
        assert!(list[1].confirmed);
    }
}
