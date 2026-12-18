//! Settings for trigger keys and the wake word (idea 1) (docs/flow-upgrade/contracts.md). Owner: builder-shell.
//! Mirrors `apps/desktop/src/bridge/areas/triggers.ts` (camelCase JSON, same defaults).
//!
//! The trigger key itself (`Settings::push_key`), the wake word
//! (`Settings::wake_word`) and the wake word inside a dictation
//! (`Settings::wake_enabled`, D85) stay where they were.
//!
//! An existing install has no `triggers` in its settings file; it gets
//! `upgraded()`, with no second keys, so the upgrade changes no key. A fresh
//! install gets `Default`: the trigger alone dictates, and no letter is
//! taken. Agent mode is the trigger with Control
//! (`flowship_core::bindings::modifier_function`, Step 1); an install that
//! still has the old default fn + A for Flow loses it once
//! (`Settings::agent_keys_v1`).

use flowship_core::bindings::{self, Binding, Chord, Function, TriggerKind};
use serde::{Deserialize, Serialize};

/// One chord and the function it starts: `{"chord": "trigger+a", "function": "assistant", "confirmed": false}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BindingSetting {
    pub chord: String,
    pub function: String,
    /// The user added this second key on purpose, after being told what it replaces.
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TriggerSettings {
    /// The always-on wake word listener: the microphone stays open for the
    /// wake word. Off until the user says yes (setup or Settings).
    pub listen: bool,
    /// Ask before running what the listener heard, every time, instead of a
    /// short moment to stop it.
    pub confirm_heard: bool,
    /// Which chord starts which function.
    pub bindings: Vec<BindingSetting>,
    /// The live transcript in the dictation popup (Settings, Speech): the
    /// words as they are heard and what FlowShip changes. On by default.
    pub live_transcript: bool,
}

impl Default for TriggerSettings {
    fn default() -> Self {
        TriggerSettings { listen: false, confirm_heard: false, bindings: to_settings(&bindings::defaults()), live_transcript: true }
    }
}

pub fn to_settings(list: &[Binding]) -> Vec<BindingSetting> {
    list.iter().map(|b| BindingSetting { chord: b.chord.id(), function: b.function.id().to_string(), confirmed: b.confirmed }).collect()
}

/// The trigger kind of a push key, for what a second key would replace.
pub fn trigger_kind(key: crate::settings::PushKey) -> TriggerKind {
    use crate::settings::PushKey;
    match key {
        PushKey::Fn => TriggerKind::Globe,
        PushKey::F19 => TriggerKind::F19,
        PushKey::RightOption => TriggerKind::RightOption,
        PushKey::RightCommand => TriggerKind::RightCommand,
        PushKey::CtrlWin => TriggerKind::CtrlWin,
    }
}

impl TriggerSettings {
    /// What an install from before chords reads: no second keys.
    pub fn upgraded() -> Self {
        TriggerSettings { bindings: to_settings(&bindings::upgraded()), ..TriggerSettings::default() }
    }

    /// A broken or conflicting set of bindings goes back to no second keys.
    pub fn normalized(mut self) -> Self {
        self.bindings = to_settings(&self.list());
        self
    }

    /// The bindings as saved, checked.
    pub fn list(&self) -> Vec<Binding> {
        let saved: Vec<(String, String, bool)> = self.bindings.iter().map(|b| (b.chord.clone(), b.function.clone(), b.confirmed)).collect();
        bindings::from_saved(&saved, bindings::upgraded())
    }

    /// The bindings that work with this trigger key.
    pub fn effective(&self, key: crate::settings::PushKey) -> Vec<Binding> {
        bindings::effective(&self.list(), trigger_kind(key))
    }

    /// What the trigger alone starts.
    pub fn alone(&self, key: crate::settings::PushKey) -> Function {
        bindings::lookup(&self.effective(key), Chord::Trigger).unwrap_or(Function::Dictation)
    }

    /// What the trigger with this key starts.
    pub fn with_key(&self, key: crate::settings::PushKey, second: char) -> Option<Function> {
        bindings::lookup(&self.effective(key), Chord::With(second))
    }

    pub fn bound_keys(&self, key: crate::settings::PushKey) -> Vec<char> {
        bindings::bound_keys(&self.effective(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::PushKey;

    #[test]
    fn bindings_settings_default_and_fall_back() {
        let s = TriggerSettings::default();
        assert_eq!(s.alone(PushKey::Fn), Function::Dictation);
        assert_eq!(s.with_key(PushKey::Fn, 'a'), None, "Agent mode is fn + Control, so no letter is taken");
        assert_eq!(s.with_key(PushKey::RightCommand, 'a'), None, "no default second key with a modifier trigger");
        assert!(!s.listen && !s.confirm_heard);
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["bindings"], serde_json::json!([{ "chord": "trigger", "function": "dictation", "confirmed": false }]));
        let broken =
            TriggerSettings { listen: true, confirm_heard: false, bindings: vec![BindingSetting { chord: "trigger+a".into(), function: "nope".into(), confirmed: true }], live_transcript: true }
                .normalized();
        assert_eq!(broken.bindings, TriggerSettings::upgraded().bindings);
        assert!(broken.listen);
    }

    #[test]
    fn live_transcript_is_on_by_default_and_for_older_settings_files() {
        assert!(TriggerSettings::default().live_transcript);
        assert!(TriggerSettings::upgraded().live_transcript);
        assert_eq!(serde_json::to_value(TriggerSettings::default()).unwrap()["liveTranscript"], serde_json::json!(true));
        // A file from before the setting: on. A file that turned it off: off.
        let before: TriggerSettings = serde_json::from_str(r#"{"listen":true,"confirmHeard":false,"bindings":[]}"#).unwrap();
        assert!(before.live_transcript);
        let off: TriggerSettings = serde_json::from_str(r#"{"liveTranscript":false}"#).unwrap();
        assert!(!off.live_transcript);
        let old: crate::settings::Settings = serde_json::from_str(r#"{"pushKey":"fn"}"#).unwrap();
        assert!(old.triggers.live_transcript);
    }

    #[test]
    fn bindings_settings_an_upgrade_changes_no_key() {
        // A settings file from before chords has no `triggers` at all.
        let old: crate::settings::Settings = serde_json::from_str(r#"{"pushKey":"fn"}"#).unwrap();
        assert!(old.triggers.bound_keys(PushKey::Fn).is_empty(), "fn + A keeps doing what it did");
        // A fresh install takes no letter either.
        assert!(crate::settings::Settings::default().triggers.bound_keys(PushKey::Fn).is_empty());
    }

    #[test]
    fn agent_mode_moves_to_control_once_for_earlier_installs() {
        use crate::settings::{CommandModifier, Settings};
        // A 0.2.x settings file: voice edits on Control, fn + A for Flow by default, a key of the user's own.
        let old = serde_json::json!({
            "pushKey": "fn",
            "commandModifier": "control",
            "triggers": { "bindings": [
                { "chord": "trigger", "function": "dictation", "confirmed": false },
                { "chord": "trigger+a", "function": "assistant", "confirmed": false },
                { "chord": "trigger+p", "function": "paste-last", "confirmed": true },
            ] },
        });
        let s = serde_json::from_value::<Settings>(old).unwrap().normalized();
        assert!(s.agent_keys_v1);
        assert_eq!(s.triggers.with_key(PushKey::Fn, 'a'), None, "the old default for Flow goes");
        assert_eq!(s.triggers.with_key(PushKey::Fn, 'p'), Some(Function::PasteLast), "a key the user chose stays");
        if cfg!(target_os = "windows") {
            assert_eq!(s.command_modifier, CommandModifier::Control, "Windows keeps Alt for voice edits until Step 10");
        } else {
            assert_eq!(s.command_modifier, CommandModifier::Option, "Control is Agent mode now, voice edits move to Option");
        }
        // Only once: Control chosen afterwards stays, and so does fn + A for Flow chosen afterwards.
        let mut chosen = s.clone();
        chosen.command_modifier = CommandModifier::Control;
        chosen.triggers.bindings.push(BindingSetting { chord: "trigger+a".into(), function: "assistant".into(), confirmed: false });
        let again = chosen.normalized();
        assert_eq!(again.command_modifier, CommandModifier::Control);
        assert_eq!(again.triggers.with_key(PushKey::Fn, 'a'), Some(Function::Assistant));
        // A user who set Option or Off before keeps it.
        for (saved, kept) in [("option", CommandModifier::Option), ("off", CommandModifier::Off)] {
            let s = serde_json::from_value::<Settings>(serde_json::json!({ "commandModifier": saved })).unwrap().normalized();
            assert_eq!(s.command_modifier, kept);
        }
        // A fresh install starts there.
        let fresh = Settings::default();
        assert!(fresh.agent_keys_v1);
        assert_eq!(fresh.command_modifier, if cfg!(target_os = "windows") { CommandModifier::Control } else { CommandModifier::Option });
    }
}
