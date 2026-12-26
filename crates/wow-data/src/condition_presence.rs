//! Effective ID presence and UnitCondition payload catalog for caster condition lookups.

use std::sync::Arc;

use anyhow::{Context, Result};

use crate::{
    Db2HotfixRemovalStoreLikeCpp, Db2IdStore, UnitConditionEntryLikeCpp, UnitConditionStoreLikeCpp,
};

/// Complete file stores kept private to startup until SQL additions and final
/// hotfix removals have been applied.
pub struct ConditionPresenceCatalogFiles {
    player_conditions: Db2IdStore,
    unit_conditions: Db2IdStore,
    unit_condition_store: UnitConditionStoreLikeCpp,
}

impl ConditionPresenceCatalogFiles {
    /// Load both complete WDC4 ID sets and UnitCondition payloads before querying SQL overlays.
    pub fn load(data_dir: &str, locale: &str) -> Result<Self> {
        let player_conditions = Db2IdStore::load_complete(data_dir, locale, "PlayerCondition.db2")
            .context("failed to load complete PlayerCondition.db2 ID set")?;
        let unit_conditions = Db2IdStore::load_complete(data_dir, locale, "UnitCondition.db2")
            .context("failed to load complete UnitCondition.db2 ID set")?;
        let unit_condition_store = UnitConditionStoreLikeCpp::load_from_wdc4(data_dir, locale)
            .context("failed to load UnitCondition.db2 entries")?;
        Ok(Self {
            player_conditions,
            unit_conditions,
            unit_condition_store,
        })
    }

    /// Apply both SQL ID additions and then the final table-scoped removals.
    pub fn apply_hotfix_ids(
        self,
        player_condition_ids: impl IntoIterator<Item = u32>,
        unit_condition_ids: impl IntoIterator<Item = u32>,
        removals: &Db2HotfixRemovalStoreLikeCpp,
    ) -> Result<ConditionPresenceCatalog> {
        self.apply_hotfix_ids_and_unit_condition_rows(
            player_condition_ids,
            unit_condition_ids,
            std::iter::empty(),
            removals,
        )
    }

    /// Apply SQL ID additions, `hotfixes.unit_condition` payload rows, and final removals.
    pub fn apply_hotfix_ids_and_unit_condition_rows(
        mut self,
        player_condition_ids: impl IntoIterator<Item = u32>,
        unit_condition_ids: impl IntoIterator<Item = u32>,
        unit_condition_rows: impl IntoIterator<Item = UnitConditionEntryLikeCpp>,
        removals: &Db2HotfixRemovalStoreLikeCpp,
    ) -> Result<ConditionPresenceCatalog> {
        self.player_conditions
            .apply_effective_overlay(player_condition_ids, removals)
            .context("failed to apply PlayerCondition hotfix IDs")?;
        self.unit_conditions
            .apply_effective_overlay(unit_condition_ids, removals)
            .context("failed to apply UnitCondition hotfix IDs")?;
        self.unit_condition_store
            .apply_hotfix_rows_and_removals(unit_condition_rows, removals);
        Ok(ConditionPresenceCatalog {
            player_conditions: self.player_conditions,
            unit_conditions: self.unit_conditions,
            unit_condition_store: Some(Arc::new(self.unit_condition_store)),
        })
    }
}

/// Immutable effective presence (and optional hydrated `UnitCondition` payloads) for the
/// two condition row types used by `SpellInfo::GetSpellXSpellVisualId`.
pub struct ConditionPresenceCatalog {
    player_conditions: Db2IdStore,
    unit_conditions: Db2IdStore,
    unit_condition_store: Option<Arc<UnitConditionStoreLikeCpp>>,
}

impl ConditionPresenceCatalog {
    /// Construct a known effective catalog from complete ID sets supplied by
    /// the caller. This does not load files or SQL; callers own the proof that
    /// both sets include every addition and final removal.
    pub fn from_effective_ids(
        player_condition_ids: impl IntoIterator<Item = u32>,
        unit_condition_ids: impl IntoIterator<Item = u32>,
    ) -> Self {
        Self {
            player_conditions: Db2IdStore::from_ids("PlayerCondition.db2", player_condition_ids),
            unit_conditions: Db2IdStore::from_ids("UnitCondition.db2", unit_condition_ids),
            unit_condition_store: None,
        }
    }

    /// Attach a hydrated [`UnitConditionStoreLikeCpp`] onto this catalog.
    #[must_use]
    pub fn with_unit_condition_store(mut self, store: Arc<UnitConditionStoreLikeCpp>) -> Self {
        self.unit_condition_store = Some(store);
        self
    }

    pub fn contains_player_condition(&self, id: u32) -> bool {
        self.player_conditions.contains(id)
    }

    pub fn contains_unit_condition(&self, id: u32) -> bool {
        self.unit_conditions.contains(id)
    }

    #[must_use]
    pub fn unit_condition(&self, id: u32) -> Option<&UnitConditionEntryLikeCpp> {
        self.unit_condition_store.as_deref()?.get(id)
    }

    #[must_use]
    pub fn unit_condition_store(&self) -> Option<&Arc<UnitConditionStoreLikeCpp>> {
        self.unit_condition_store.as_ref()
    }
}

#[cfg(test)]
#[path = "condition_presence/tests.rs"]
mod tests;
