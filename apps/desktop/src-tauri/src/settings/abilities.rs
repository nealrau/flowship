//! Settings for what Flow may do beyond reading and acting in apps: draw on
//! the screen (agent/draw.rs) and search the web (agent/web.rs). Both are on
//! by default. Mirrors `apps/desktop/src/bridge/areas/abilities.ts` (camelCase
//! JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AbilitySettings {
    /// Flow can draw on the screen: arrows, circles, boxes, notes and step numbers that point at things.
    pub draw: bool,
    /// Flow can search the web and read pages to answer a question.
    pub web_search: bool,
}

impl Default for AbilitySettings {
    fn default() -> Self {
        AbilitySettings { draw: true, web_search: true }
    }
}

impl AbilitySettings {
    /// Clamps values the UI could send out of range (nothing to clamp: two switches).
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_are_on_by_default_and_old_files_keep_the_defaults() {
        let on = AbilitySettings::default();
        assert!(on.draw && on.web_search);
        // A settings file from before the area, or with only one switch saved, keeps the others on.
        let old: AbilitySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old, on);
        let one: AbilitySettings = serde_json::from_str(r#"{"draw": false}"#).unwrap();
        assert!(!one.draw && one.web_search);
        let other: AbilitySettings = serde_json::from_str(r#"{"webSearch": false}"#).unwrap();
        assert!(other.draw && !other.web_search);
        assert_eq!(serde_json::to_value(on).unwrap(), serde_json::json!({ "draw": true, "webSearch": true }));
    }
}
