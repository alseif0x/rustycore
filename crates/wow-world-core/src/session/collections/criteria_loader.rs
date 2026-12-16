// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 live startup/session loaders for `CriteriaTreeCatalogLikeCpp`
//! (`Achievement.db2` + `Criteria.db2` + `CriteriaTree.db2`) and `PetStable` hydration
//! from `SessionDirectory::pet_stable_persistence` (L18 / L19 / #48).

use std::path::Path;

use tracing::{info, warn};
use wow_data::progression_rewards::{AchievementStore, CriteriaStore, CriteriaTreeStore};
use wow_persistence::CharacterPetPersistRowLikeCpp;

use super::criteria_tree::CriteriaTreeCatalogLikeCpp;
use crate::session::{CharacterPetStableRowLikeCpp, HubMut};

/// Load and index `CriteriaTreeCatalogLikeCpp` from `data_dir/dbc/<locale>/{Achievement,Criteria,CriteriaTree}.db2`.
/// Returns `None` cleanly if any DB2 file is absent or cannot be parsed.
#[must_use]
pub fn load_criteria_tree_catalog_from_data_dir_like_cpp(
    data_dir: &str,
    locale: &str,
) -> Option<CriteriaTreeCatalogLikeCpp> {
    let dbc_dir = Path::new(data_dir).join("dbc").join(locale);
    if !dbc_dir.join("Achievement.db2").exists()
        || !dbc_dir.join("Criteria.db2").exists()
        || !dbc_dir.join("CriteriaTree.db2").exists()
    {
        return None;
    }
    let ach = match AchievementStore::load(data_dir, locale) {
        Ok(store) => store,
        Err(error) => {
            warn!(%error, "Skipping CriteriaTreeCatalog startup load: Achievement.db2 failed");
            return None;
        }
    };
    let crit = match CriteriaStore::load(data_dir, locale) {
        Ok(store) => store,
        Err(error) => {
            warn!(%error, "Skipping CriteriaTreeCatalog startup load: Criteria.db2 failed");
            return None;
        }
    };
    let tree = match CriteriaTreeStore::load(data_dir, locale) {
        Ok(store) => store,
        Err(error) => {
            warn!(%error, "Skipping CriteriaTreeCatalog startup load: CriteriaTree.db2 failed");
            return None;
        }
    };
    let catalog = CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(&ach, &crit, &tree);
    info!(
        criteria = catalog.criteria_count(),
        tree_nodes = catalog.node_count(),
        "Loaded 3.4.3 CriteriaTreeCatalog from DB2 stores"
    );
    Some(catalog)
}

fn persist_pet_row_to_stable_row(row: CharacterPetPersistRowLikeCpp) -> CharacterPetStableRowLikeCpp {
    CharacterPetStableRowLikeCpp {
        pet_number: row.pet_number,
        creature_id: row.entry,
        display_id: row.model_id,
        level: u8::try_from(row.level.min(u16::from(u8::MAX))).unwrap_or(1),
        experience: row.exp,
        react_state: row.react_state,
        slot: i16::from(row.slot),
        name: row.name,
        was_renamed: row.renamed != 0,
        health: row.cur_health,
        mana: row.cur_mana,
        action_bar: row.abdata,
        last_save_time: row.save_time,
        created_by_spell_id: row.created_by_spell,
        pet_type: row.pet_type,
        specialization_id: row.specialization,
    }
}

/// Hydrate the current player's canonical `PetStable` from `SessionDirectory::pet_stable_persistence`
/// with zero locks held across `.await` (`NPCHandler.cpp:406-420`, `HandleRequestStabledPets`).
pub async fn hydrate_session_pet_stable_from_directory_like_cpp(
    hub: &mut HubMut<'_>,
) -> Option<usize> {
    let player_guid = hub.core.player_guid()?;
    let port = hub.core.directory.pet_stable_persistence.clone()?;
    let summoned_pet_number = hub
        .shared()
        .player_pet_lifecycle_state_snapshot_like_cpp()
        .and_then(|s| {
            s.stable
                .current_pet_index
                .and_then(|idx| s.stable.active_pets.get(idx as usize))
                .and_then(|opt| opt.as_ref())
                .map(|pet| pet.pet_number)
        })
        .unwrap_or(0);
    let rows = match port.load_owner_pets_like_cpp(player_guid.counter() as u64).await {
        Ok(rows) => rows,
        Err(error) => {
            warn!(player = %player_guid, %error, "Failed to hydrate player PetStable from DB");
            return None;
        }
    };
    let stable_rows = rows.into_iter().map(persist_pet_row_to_stable_row);
    Some(hub.load_represented_pet_stable_rows_like_cpp(summoned_pet_number, stable_rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_criteria_tree_catalog_handles_missing_dir_and_real_343_fixture() {
        assert!(load_criteria_tree_catalog_from_data_dir_like_cpp("/nonexistent/path", "enUS").is_none());

        let data_dir = "/home/server/woltk-server-core/Data";
        let locale = "esES";
        if Path::new(data_dir).join("dbc").join(locale).join("Achievement.db2").exists() {
            let cat = load_criteria_tree_catalog_from_data_dir_like_cpp(data_dir, locale)
                .expect("should load real 3.4.3 CriteriaTreeCatalog");
            assert!(cat.criteria_count() > 500);
            assert!(cat.node_count() > 1000);
        }
    }
}
