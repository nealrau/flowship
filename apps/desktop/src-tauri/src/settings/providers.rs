//! Settings for provider behavior and automatic model selection (ideas 5 and 6) (docs/flow-upgrade/contracts.md). Owner: builder-models.
//! Mirrors `apps/desktop/src/bridge/areas/providers.ts` (camelCase JSON, same defaults).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderSettings {}

impl ProviderSettings {
    /// Clamps values the UI could send out of range.
    pub fn normalized(self) -> Self {
        self
    }
}
