//! Settings for Flow hearing the Mac's own sound (the `hear` tool, `agent::hear`).
//! Mirrors `apps/desktop/src/bridge/areas/hear.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HearSettings {
    /// Flow may listen to what the Mac plays during a task (a note, a
    /// recording, a video's speech), for a few seconds at a time. The sound
    /// stays on the Mac; only a short text of what was heard goes to the
    /// model. On by default.
    pub mac_sound: bool,
}

impl Default for HearSettings {
    fn default() -> Self {
        HearSettings { mac_sound: true }
    }
}

impl HearSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hearing_the_mac_is_on_by_default_and_old_settings_keep_it_on() {
        assert!(HearSettings::default().mac_sound);
        let empty: HearSettings = serde_json::from_str("{}").unwrap();
        assert!(empty.mac_sound);
        // A settings file saved before this setting existed gets the default.
        let old: crate::settings::Settings = serde_json::from_str(r#"{ "sounds": true }"#).unwrap();
        assert!(old.hear.mac_sound);
        let off = crate::settings::merge_patch(&crate::settings::Settings::default(), &json!({ "hear": { "macSound": false } })).unwrap();
        assert!(!off.hear.mac_sound);
        assert_eq!(serde_json::to_value(HearSettings::default()).unwrap(), json!({ "macSound": true }));
        assert_eq!(serde_json::to_value(crate::settings::Settings::default()).unwrap()["hear"], json!({ "macSound": true }));
    }
}
