//! Settings for updates (idea 15; docs/flow-upgrade/contracts.md). Owner: builder-updates.
//! Mirrors `apps/desktop/src/bridge/areas/updates.ts` (camelCase JSON, same defaults).
//! The channel itself stays in `Settings::update_channel` and `check_for_updates`.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateSettings {}

impl UpdateSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}
