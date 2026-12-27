// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 live startup/session loaders for `CriteriaTreeCatalogLikeCpp`
//! (`Achievement.db2` + `Criteria.db2` + `CriteriaTree.db2`) and `PetStable` hydration
//! from `SessionDirectory::pet_stable_persistence` (L18 / L19 / #48).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;

use tracing::{info, warn};
use wow_core::{ObjectGuid, pack_session_wow_time};
use wow_data::progression_rewards::{AchievementStore, CriteriaStore, CriteriaTreeStore};
use wow_entities::Player;
use wow_packet::packets::misc::{AccountCriteriaUpdate, AchievementProgress, AllAccountCriteria};
use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, AchievementCriteriaPersistencePortLikeCpp,
    CharacterAchievementPersistRowLikeCpp, CharacterCriteriaProgressPersistRowLikeCpp,
    CharacterPetPersistRowLikeCpp,
};

use super::achievements_runtime::{CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp};
use super::criteria_tree::CriteriaTreeCatalogLikeCpp;
use crate::session::{CharacterPetStableRowLikeCpp, HubMut};

/// C++ `ACHIEVEMENT_FLAG_ACCOUNT` (`DBCEnums.h:101`): criteria beneath achievements with
/// this flag replicate via `SMSG_ALL_ACCOUNT_CRITERIA` (`0x2571`) and
/// `SMSG_ACCOUNT_CRITERIA_UPDATE` (`0x2868`).
pub const ACHIEVEMENT_FLAG_ACCOUNT_LIKE_CPP: i32 = 0x0002_0000;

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
    let overlays = wow_data::WorldMapOverlayStore::load(data_dir, locale).ok();
    let catalog = CriteriaTreeCatalogLikeCpp::from_db2_stores_with_overlays_like_cpp(
        &ach,
        &crit,
        &tree,
        overlays.as_ref(),
    );
    info!(
        criteria = catalog.criteria_count(),
        tree_nodes = catalog.node_count(),
        "Loaded 3.4.3 CriteriaTreeCatalog from DB2 stores"
    );
    Some(catalog)
}

fn persist_pet_row_to_stable_row(
    row: CharacterPetPersistRowLikeCpp,
) -> CharacterPetStableRowLikeCpp {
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
    let rows = match port
        .load_owner_pets_like_cpp(player_guid.counter() as u64)
        .await
    {
        Ok(rows) => rows,
        Err(error) => {
            warn!(player = %player_guid, %error, "Failed to hydrate player PetStable from DB");
            return None;
        }
    };
    let stable_rows = rows.into_iter().map(persist_pet_row_to_stable_row);
    Some(hub.load_represented_pet_stable_rows_like_cpp(summoned_pet_number, stable_rows))
}

/// Collect every `criteria_id` reachable from an `Achievement.db2` row bearing
/// `ACHIEVEMENT_FLAG_ACCOUNT` (`0x0002_0000`, `CriteriaHandler.cpp` / `AchievementMgr.cpp:377,563`).
#[must_use]
pub fn collect_account_criteria_ids_from_db2_like_cpp(
    achievements: &AchievementStore,
    trees: &CriteriaTreeStore,
) -> HashSet<u32> {
    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for node in trees.entries() {
        if node.parent != 0 {
            children_by_parent
                .entry(node.parent)
                .or_default()
                .push(node.id);
        }
    }
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    for ach in achievements.entries() {
        if (ach.flags & ACHIEVEMENT_FLAG_ACCOUNT_LIKE_CPP) != 0 && ach.criteria_tree != 0 {
            if visited.insert(ach.criteria_tree) {
                queue.push_back(ach.criteria_tree);
            }
        }
    }
    let mut account_criteria = HashSet::new();
    while let Some(tree_id) = queue.pop_front() {
        if let Some(node) = trees.get(tree_id) {
            if node.criteria_id != 0 {
                account_criteria.insert(node.criteria_id);
            }
        }
        if let Some(children) = children_by_parent.get(&tree_id) {
            for &child_id in children {
                if visited.insert(child_id) {
                    queue.push_back(child_id);
                }
            }
        }
    }
    account_criteria
}

/// Result of evaluating a criteria event against account-scoped and player-scoped criteria.
#[derive(Debug, Default)]
pub struct AccountCriteriaEvaluationOutcomeLikeCpp {
    pub criteria_updated: Vec<(u32, u64)>,
    pub achievements_earned: Vec<u32>,
    /// `SMSG_ACCOUNT_CRITERIA_UPDATE` (`0x2868`) packets for every updated criteria flagged
    /// `CRITERIA_FLAG_CU_ACCOUNT` (`AchievementMgr.cpp:563-580`).
    pub account_criteria_packets: Vec<AccountCriteriaUpdate>,
}

/// Evaluate a criteria event on `player` via `catalog` and emit `SMSG_ACCOUNT_CRITERIA_UPDATE`
/// (`0x2868`) packets for every updated account-wide criteria (`AchievementMgr.cpp:563-580`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_account_criteria_event_like_cpp(
    player: &mut Player,
    account_guid: ObjectGuid,
    catalog: &CriteriaTreeCatalogLikeCpp,
    account_criteria_ids: &HashSet<u32>,
    criteria_type: CriteriaTypeLikeCpp,
    asset_id: u32,
    change: u64,
    mode: CriteriaProgressModeLikeCpp,
    is_alliance: bool,
    now_secs: u64,
    tz_offset_secs: i32,
) -> AccountCriteriaEvaluationOutcomeLikeCpp {
    let eval = catalog.evaluate_event_on_player_like_cpp(
        player,
        criteria_type,
        asset_id,
        change,
        mode,
        is_alliance,
        now_secs,
    );
    let packed_date = pack_session_wow_time(now_secs as i64, tz_offset_secs);
    let account_criteria_packets = eval
        .criteria_updated
        .iter()
        .filter(|(criteria_id, _)| account_criteria_ids.contains(criteria_id))
        .map(|&(criteria_id, quantity)| {
            AccountCriteriaUpdate(AchievementProgress {
                id: criteria_id,
                quantity,
                player: account_guid,
                packed_date,
            })
        })
        .collect();
    AccountCriteriaEvaluationOutcomeLikeCpp {
        criteria_updated: eval.criteria_updated,
        achievements_earned: eval.achievements_earned,
        account_criteria_packets,
    }
}

/// Build `SMSG_ALL_ACCOUNT_CRITERIA` (`0x2571`) from the player's current account-flagged
/// criteria progress (`PlayerAchievementMgr::SendAllData`, `AchievementMgr.cpp:361-445`).
#[must_use]
pub fn build_all_account_criteria_packet_like_cpp(
    player: &Player,
    account_guid: ObjectGuid,
    account_criteria_ids: &HashSet<u32>,
    tz_offset_secs: i32,
) -> AllAccountCriteria {
    let progress = player
        .gameplay_state()
        .achievement_criteria
        .iter()
        .filter(|rec| rec.counter > 0 && account_criteria_ids.contains(&rec.criteria_id))
        .map(|rec| AchievementProgress {
            id: rec.criteria_id,
            quantity: rec.counter,
            player: account_guid,
            packed_date: pack_session_wow_time(
                rec.completed_at.unwrap_or(0) as i64,
                tz_offset_secs,
            ),
        })
        .collect();
    AllAccountCriteria { progress }
}

/// Snapshot the player's current completed achievements and criteria progress and persist
/// them atomically via `AchievementCriteriaPersistencePortLikeCpp` (ZERO lock held across `.await`,
/// mirroring `PlayerAchievementMgr::SaveToDB`, `AchievementMgr.cpp:307-356`).
pub async fn persist_player_achievements_and_criteria_like_cpp(
    character_guid_low: u64,
    player: &Player,
    port: &dyn AchievementCriteriaPersistencePortLikeCpp,
) -> AchievementCriteriaPersistenceOutcomeLikeCpp {
    let state = player.gameplay_state();
    let earned: Vec<CharacterAchievementPersistRowLikeCpp> = state
        .achievements
        .iter()
        .map(|rec| CharacterAchievementPersistRowLikeCpp {
            achievement_id: rec.achievement_id,
            date: rec.completed_at.unwrap_or(0) as i64,
        })
        .collect();
    let progress: Vec<CharacterCriteriaProgressPersistRowLikeCpp> = state
        .achievement_criteria
        .iter()
        .map(|rec| CharacterCriteriaProgressPersistRowLikeCpp {
            criteria_id: rec.criteria_id,
            counter: rec.counter,
            date: rec.completed_at.unwrap_or(0) as i64,
        })
        .collect();
    port.save_character_achievements_and_criteria_like_cpp(character_guid_low, &earned, &progress)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_criteria_tree_catalog_handles_missing_dir_and_real_343_fixture() {
        assert!(
            load_criteria_tree_catalog_from_data_dir_like_cpp("/nonexistent/path", "enUS")
                .is_none()
        );

        let data_dir = "/home/server/woltk-server-core/Data";
        let locale = "esES";
        if Path::new(data_dir)
            .join("dbc")
            .join(locale)
            .join("Achievement.db2")
            .exists()
        {
            let cat = load_criteria_tree_catalog_from_data_dir_like_cpp(data_dir, locale)
                .expect("should load real 3.4.3 CriteriaTreeCatalog");
            assert!(cat.criteria_count() > 500);
            assert!(cat.node_count() > 1000);
        }
    }

    #[tokio::test]
    async fn account_criteria_evaluation_emits_account_packets_and_persists_atomically() {
        use std::sync::Mutex;
        use wow_data::progression_rewards::{AchievementEntry, CriteriaEntry, CriteriaTreeEntry};
        use wow_packet::ServerPacket;
        use wow_persistence::PersistenceFutureLikeCpp;

        let ach_store = AchievementStore::from_entries([AchievementEntry {
            id: 9000,
            description: String::new(),
            title: "Account Milestone".to_string(),
            reward: String::new(),
            instance_id: -1,
            faction: -1,
            supercedes: 0,
            category: 0,
            minimum_criteria: 0,
            points: 10,
            flags: ACHIEVEMENT_FLAG_ACCOUNT_LIKE_CPP,
            ui_order: 0,
            icon_file_id: 0,
            criteria_tree: 8000,
            shares_criteria: 0,
        }]);
        let crit_store = CriteriaStore::from_entries([CriteriaEntry {
            id: 7000,
            criteria_type: CriteriaTypeLikeCpp::ReachLevel as i16,
            asset: 0,
            modifier_tree_id: 0,
            start_event: 0,
            start_asset: 0,
            start_timer: 0,
            fail_event: 0,
            fail_asset: 0,
            flags: 0,
            eligibility_world_state_id: 0,
            eligibility_world_state_value: 0,
        }]);
        let tree_store = CriteriaTreeStore::from_entries([
            CriteriaTreeEntry {
                id: 8000,
                description: String::new(),
                parent: 0,
                amount: 1,
                operator: 4, // CompleteAll
                criteria_id: 0,
                order_index: 0,
                flags: 0,
            },
            CriteriaTreeEntry {
                id: 8001,
                description: String::new(),
                parent: 8000,
                amount: 80,
                operator: 0, // Complete
                criteria_id: 7000,
                order_index: 0,
                flags: 0,
            },
        ]);

        let account_ids = collect_account_criteria_ids_from_db2_like_cpp(&ach_store, &tree_store);
        assert!(account_ids.contains(&7000));

        let catalog = CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(
            &ach_store,
            &crit_store,
            &tree_store,
        );
        let mut player = Player::new(Some(1), false);
        let account_guid = ObjectGuid::create_player(1, 100);

        let out = evaluate_account_criteria_event_like_cpp(
            &mut player,
            account_guid,
            &catalog,
            &account_ids,
            CriteriaTypeLikeCpp::ReachLevel,
            0,
            80,
            CriteriaProgressModeLikeCpp::Highest,
            true,
            1_700_000_000,
            0,
        );
        assert_eq!(out.criteria_updated, vec![(7000, 80)]);
        assert_eq!(out.achievements_earned, vec![9000]);
        assert_eq!(out.account_criteria_packets.len(), 1);
        assert!(!out.account_criteria_packets[0].to_bytes().is_empty());

        let all_pkt =
            build_all_account_criteria_packet_like_cpp(&player, account_guid, &account_ids, 0);
        assert_eq!(all_pkt.progress.len(), 1);
        assert_eq!(all_pkt.progress[0].id, 7000);
        assert_eq!(all_pkt.progress[0].quantity, 80);

        struct RecordingAchPort(
            Mutex<(
                Vec<CharacterAchievementPersistRowLikeCpp>,
                Vec<CharacterCriteriaProgressPersistRowLikeCpp>,
            )>,
        );
        impl AchievementCriteriaPersistencePortLikeCpp for RecordingAchPort {
            fn load_character_achievements_like_cpp(
                &self,
                _: u64,
            ) -> PersistenceFutureLikeCpp<
                '_,
                Result<Vec<CharacterAchievementPersistRowLikeCpp>, String>,
            > {
                Box::pin(async { Ok(Vec::new()) })
            }
            fn load_character_criteria_progress_like_cpp(
                &self,
                _: u64,
            ) -> PersistenceFutureLikeCpp<
                '_,
                Result<Vec<CharacterCriteriaProgressPersistRowLikeCpp>, String>,
            > {
                Box::pin(async { Ok(Vec::new()) })
            }
            fn save_character_achievements_and_criteria_like_cpp<'a>(
                &'a self,
                _: u64,
                earned: &'a [CharacterAchievementPersistRowLikeCpp],
                progress: &'a [CharacterCriteriaProgressPersistRowLikeCpp],
            ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp>
            {
                let mut guard = self.0.lock().unwrap();
                guard.0.extend_from_slice(earned);
                guard.1.extend_from_slice(progress);
                Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
            }
            fn delete_character_achievements_and_criteria_like_cpp(
                &self,
                _: u64,
            ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp>
            {
                Box::pin(async { AchievementCriteriaPersistenceOutcomeLikeCpp::Committed })
            }
        }
        let port = RecordingAchPort(Mutex::new((Vec::new(), Vec::new())));
        let persist_outcome =
            persist_player_achievements_and_criteria_like_cpp(42, &player, &port).await;
        assert_eq!(
            persist_outcome,
            AchievementCriteriaPersistenceOutcomeLikeCpp::Committed
        );
        let guard = port.0.lock().unwrap();
        assert_eq!(guard.0.len(), 1);
        assert_eq!(guard.0[0].achievement_id, 9000);
        assert_eq!(guard.1.len(), 1);
        assert_eq!(guard.1[0].criteria_id, 7000);
        assert_eq!(guard.1[0].counter, 80);
    }
}
