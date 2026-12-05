//! Settings for Flow Buddies (idea 7) (docs/flow-upgrade/contracts.md). Owner: builder-models.
//! Mirrors `apps/desktop/src/bridge/areas/buddies.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuddySettings {
    /// Flow may offer Buddies for a large task. Each time it still asks first.
    pub enabled: bool,
}

impl Default for BuddySettings {
    fn default() -> Self {
        BuddySettings { enabled: true }
    }
}

impl BuddySettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buddies_settings_default_on_and_read_old_files() {
        assert!(BuddySettings::default().enabled);
        let old: BuddySettings = serde_json::from_str("{}").unwrap();
        assert!(old.enabled, "a settings file from before Buddies gets the default");
        assert_eq!(serde_json::to_value(BuddySettings { enabled: false }).unwrap(), serde_json::json!({ "enabled": false }));
    }
}
