//! Settings for what Flow may do beyond reading and acting in apps: draw on
//! the screen (agent/draw.rs), search the web (agent/web.rs), and use the
//! pointer for a moment when an app takes no other clicks (uia/pointer.rs).
//! All are on by default. Mirrors `apps/desktop/src/bridge/areas/abilities.ts` (camelCase
//! JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AbilitySettings {
    /// Flow can draw on the screen: arrows, circles, boxes, notes and step numbers that point at things.
    pub draw: bool,
    /// Flow can search the web and read pages to answer a question.
    pub web_search: bool,
    /// In Watch mode, when an app ignores every other way (a drawing in a web page), Flow may use the
    /// real pointer for a moment: only while the person's pointer is still, and it goes back at once.
    pub real_pointer: bool,
}

impl Default for AbilitySettings {
    fn default() -> Self {
        AbilitySettings { draw: true, web_search: true, real_pointer: true }
    }
}

impl AbilitySettings {
    /// Clamps values the UI could send out of range (nothing to clamp: switches only).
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
        assert!(on.draw && on.web_search && on.real_pointer);
        // A settings file from before the area, or with only one switch saved, keeps the others on.
        let old: AbilitySettings = serde_json::from_str("{}").unwrap();
        assert_eq!(old, on);
        let one: AbilitySettings = serde_json::from_str(r#"{"draw": false}"#).unwrap();
        assert!(!one.draw && one.web_search);
        let other: AbilitySettings = serde_json::from_str(r#"{"webSearch": false}"#).unwrap();
        assert!(other.draw && !other.web_search);
        let pointer: AbilitySettings = serde_json::from_str(r#"{"realPointer": false}"#).unwrap();
        assert!(pointer.draw && pointer.web_search && !pointer.real_pointer);
        assert_eq!(serde_json::to_value(on).unwrap(), serde_json::json!({ "draw": true, "webSearch": true, "realPointer": true }));
    }
}
