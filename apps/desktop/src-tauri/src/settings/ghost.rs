//! Settings for Ghost mode, its indicator and the approval queue (ideas 3 and 4) (docs/flow-upgrade/contracts.md). Owner: builder-ghost.
//! Mirrors `apps/desktop/src/bridge/areas/ghost.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GhostSettings {}

impl GhostSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}
