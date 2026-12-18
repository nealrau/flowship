//! Settings for Ghost mode, its indicator and the approval queue (ideas 3 and 4) (docs/flow-upgrade/contracts.md). Owner: builder-ghost.
//! Mirrors `apps/desktop/src/bridge/areas/ghost.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GhostSettings {
    /// Flow's mark beside the pointer while Flow listens, works or speaks, with its short lines (companion.rs). On by default.
    pub companion: bool,
    /// Taps on a Force Touch trackpad when the pointer reaches or leaves the notch, Flow starts listening, and an answer shows (notch.rs). On by default.
    pub haptics: bool,
    /// Tab allows and Esc denies the request on top of the approval queue (approvals.rs, `flowship_core::answer_keys`). On by default.
    pub answer_keys: bool,
}

impl Default for GhostSettings {
    fn default() -> Self {
        GhostSettings { companion: true, haptics: true, answer_keys: true }
    }
}

impl GhostSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_companion_is_on_unless_turned_off() {
        assert!(GhostSettings::default().companion);
        let old: GhostSettings = serde_json::from_str("{}").unwrap();
        assert!(old.companion, "settings saved before the companion keep it on");
        let off: GhostSettings = serde_json::from_str(r#"{ "companion": false }"#).unwrap();
        assert!(!off.companion);
        assert_eq!(serde_json::to_value(GhostSettings::default()).unwrap()["companion"], true);
    }

    #[test]
    fn haptics_are_on_unless_turned_off() {
        let old: GhostSettings = serde_json::from_str(r#"{ "companion": false }"#).unwrap();
        assert!(old.haptics, "settings saved before haptics keep them on");
        let off: GhostSettings = serde_json::from_str(r#"{ "haptics": false }"#).unwrap();
        assert!(!off.haptics && off.companion);
    }

    #[test]
    fn answer_keys_are_on_unless_turned_off() {
        assert!(GhostSettings::default().answer_keys);
        let old: GhostSettings = serde_json::from_str(r#"{ "companion": true, "haptics": false }"#).unwrap();
        assert!(old.answer_keys, "settings saved before keyboard answers keep them on");
        let off: GhostSettings = serde_json::from_str(r#"{ "answerKeys": false }"#).unwrap();
        assert!(!off.answer_keys && off.haptics && off.companion);
        assert_eq!(serde_json::to_value(GhostSettings::default()).unwrap()["answerKeys"], true);
    }
}
