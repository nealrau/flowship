//! Settings for the emergency stop (`crate::emergency`): a few taps of one key
//! stop everything Flow does. Mirrors
//! `apps/desktop/src/bridge/areas/emergency.ts` (camelCase JSON, same
//! defaults). The rules for keys and counts are `flowship_core::emergency`.

use flowship_core::emergency::{self as rules, Shortcut, StopKey};
use serde::{Deserialize, Serialize};

use super::PushKey;

/// The key to tap. The ids are `StopKey::id`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EmergencyKey {
    #[default]
    RightCommand,
    RightOption,
    RightControl,
    RightShift,
    Escape,
}

impl EmergencyKey {
    pub fn core(self) -> StopKey {
        match self {
            EmergencyKey::RightCommand => StopKey::RightCommand,
            EmergencyKey::RightOption => StopKey::RightOption,
            EmergencyKey::RightControl => StopKey::RightControl,
            EmergencyKey::RightShift => StopKey::RightShift,
            EmergencyKey::Escape => StopKey::Escape,
        }
    }

    fn of(key: StopKey) -> EmergencyKey {
        match key {
            StopKey::RightCommand => EmergencyKey::RightCommand,
            StopKey::RightOption => EmergencyKey::RightOption,
            StopKey::RightControl => EmergencyKey::RightControl,
            StopKey::RightShift => EmergencyKey::RightShift,
            StopKey::Escape => EmergencyKey::Escape,
        }
    }
}

/// The emergency key the dictation key would collide with, if it is one of them.
pub fn taken_by(push_key: PushKey) -> Option<StopKey> {
    match push_key {
        PushKey::RightCommand => Some(StopKey::RightCommand),
        PushKey::RightOption => Some(StopKey::RightOption),
        PushKey::Fn | PushKey::F19 | PushKey::CtrlWin => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EmergencySettings {
    /// The shortcut is on. The menu bar's Stop everything works either way.
    pub on: bool,
    pub key: EmergencyKey,
    /// Taps of the key: 2 to 4, Esc at least 3.
    pub presses: u8,
}

impl Default for EmergencySettings {
    fn default() -> Self {
        EmergencySettings { on: true, key: EmergencyKey::default(), presses: rules::DEFAULT_TAPS }
    }
}

impl EmergencySettings {
    /// A count in range, and never the dictation key: it moves to another one.
    pub fn normalized(mut self, push_key: PushKey) -> Self {
        let key = rules::free_key(self.key.core(), taken_by(push_key));
        self.key = EmergencyKey::of(key);
        self.presses = rules::taps_for(key, self.presses);
        self
    }

    pub fn shortcut(&self) -> Shortcut {
        Shortcut { on: self.on, key: self.key.core(), taps: self.presses }
    }
}

/// Why a settings patch is refused: it asks for the dictation key as the emergency key.
pub fn refused(patch: &serde_json::Value, push_key: PushKey) -> Option<String> {
    let wanted = StopKey::parse(patch.get("emergency")?.get("key")?.as_str()?)?;
    (taken_by(push_key) == Some(wanted)).then(|| taken_line(wanted))
}

/// "right Command is your dictation key..."
pub fn taken_line(key: StopKey) -> String {
    let mut words = key.words().to_string();
    if let Some(first) = words.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    format!("{words} is your dictation key. Choose another key for the emergency stop.")
}

/// What the person reads when the dictation key took the emergency key and it moved; None when it did not move.
pub fn moved_line(before: &super::Settings, after: &super::Settings) -> Option<String> {
    let (was, now) = (before.emergency.key.core(), after.emergency.key.core());
    (before.push_key != after.push_key && was != now && taken_by(after.push_key) == Some(was))
        .then(|| format!("The emergency stop moved to {}, because {} is your dictation key now.", now.words(), was.words()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, merge_patch};
    use serde_json::json;

    #[test]
    fn it_is_on_with_three_taps_of_right_command_and_old_files_get_it() {
        let d = EmergencySettings::default();
        assert_eq!(serde_json::to_value(&d).unwrap(), json!({ "on": true, "key": "right-command", "presses": 3 }));
        let old: Settings = serde_json::from_str(r#"{"pushKey":"fn"}"#).unwrap();
        assert_eq!(old.normalized().emergency, d);
        for key in StopKey::ALL {
            assert_eq!(serde_json::to_value(EmergencyKey::of(key)).unwrap(), json!(key.id()));
            assert_eq!(EmergencyKey::of(key).core(), key);
        }
    }

    #[test]
    fn it_never_shares_the_dictation_key() {
        let before = Settings::default();
        let after = merge_patch(&before, &json!({ "pushKey": "right-command" })).unwrap();
        assert_eq!(after.emergency.key, EmergencyKey::RightOption);
        assert_eq!(moved_line(&before, &after).unwrap(), "The emergency stop moved to right Option, because right Command is your dictation key now.");
        // A file that already had both on one key is put right at load too.
        let file: Settings = serde_json::from_value(json!({ "pushKey": "right-command" })).unwrap();
        assert_eq!(file.normalized().emergency.key, EmergencyKey::RightOption);
        // Another trigger moves nothing and says nothing.
        let f19 = merge_patch(&before, &json!({ "pushKey": "f19" })).unwrap();
        assert_eq!(f19.emergency, before.emergency);
        assert_eq!(moved_line(&before, &f19), None);
    }

    #[test]
    fn asking_for_the_dictation_key_is_refused() {
        let patch = json!({ "emergency": { "key": "right-option" } });
        assert_eq!(refused(&patch, PushKey::RightOption).unwrap(), "Right Option is your dictation key. Choose another key for the emergency stop.");
        assert_eq!(refused(&patch, PushKey::Fn), None);
        assert_eq!(refused(&json!({ "emergency": { "presses": 4 } }), PushKey::RightOption), None);
        assert_eq!(refused(&json!({ "theme": "dark" }), PushKey::RightOption), None);
    }

    #[test]
    fn esc_takes_three_at_least() {
        let s = merge_patch(&Settings::default(), &json!({ "emergency": { "key": "escape", "presses": 2 } })).unwrap();
        assert_eq!((s.emergency.key, s.emergency.presses), (EmergencyKey::Escape, 3));
    }
}
