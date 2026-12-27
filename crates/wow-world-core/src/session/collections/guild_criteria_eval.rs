// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.117 guild criteria evaluation over [`CriteriaTreeCatalogLikeCpp`]
//! and [`GuildAchievementStateLikeCpp`], mirroring C++ `GuildAchievementMgr::UpdateCriteria`
//! (`AchievementMgr.cpp:925-982, 1022-1025`, `CriteriaHandler.cpp:4170-4174`, `L18` / `#48`).

use std::collections::HashSet;

use wow_core::ObjectGuid;

use super::achievements_runtime::{CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp};
use super::criteria_tree::{CRITERIA_FLAG_CU_GUILD_LIKE_CPP, CriteriaTreeCatalogLikeCpp};
use super::guild_achievements::{
    ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP,
    GuildAchievementStateLikeCpp,
};

/// Result of evaluating one gameplay criteria event against a guild's canonical achievement state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GuildCriteriaEvaluationOutcomeLikeCpp {
    /// Updated `(criteria_id, new_quantity, completed_guid_low)` rows that changed counter.
    pub criteria_updated: Vec<(u32, u64, u64)>,
    /// Newly completed guild achievement IDs (including cascaded `EarnAchievement` metas).
    pub achievements_earned: Vec<u32>,
}

/// Evaluate a gameplay criteria event against [`GuildAchievementStateLikeCpp`], mirroring
/// C++ `GuildAchievementMgr::UpdateCriteria` -> `CompletedAchievement` (`AchievementMgr.cpp:925-963`):
/// - Matches only criteria flagged with `CRITERIA_FLAG_CU_GUILD` (`CriteriaHandler.cpp:4170-4174`).
/// - Enforces exact non-zero asset matching for `PlayerTriggerGameEvent` (`73`),
///   `DefeatDungeonEncounter` (`165`), and `DefeatDungeonEncounterWhileEligibleForLoot` (`97`).
/// - Evaluates root trees marked with `ACHIEVEMENT_FLAG_GUILD` (skipping `ACHIEVEMENT_FLAG_COUNTER`
///   and already-completed achievements), recording `eligible_member_guids_low` when
///   `ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS` is set, and cascading `CriteriaType::EarnAchievement (8)`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_event_on_guild_like_cpp(
    catalog: &CriteriaTreeCatalogLikeCpp,
    state: &mut GuildAchievementStateLikeCpp,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    value: u64,
    mode: CriteriaProgressModeLikeCpp,
    actor_guid: ObjectGuid,
    eligible_member_guids_low: &[u64],
    is_alliance: bool,
    now_secs: u64,
) -> GuildCriteriaEvaluationOutcomeLikeCpp {
    let mut outcome = GuildCriteriaEvaluationOutcomeLikeCpp::default();
    let actor_low = u64::try_from(actor_guid.counter()).unwrap_or(0);
    let now_i64 = now_secs.min(i64::MAX as u64) as i64;
    let mut queue: Vec<(CriteriaTypeLikeCpp, u32, u64, CriteriaProgressModeLikeCpp)> =
        vec![(criteria_type, asset, value, mode)];
    let mut visited_awards: HashSet<u32> = HashSet::new();

    while let Some((ctype, ev_asset, ev_val, ev_mode)) = queue.pop() {
        let exact_nonzero_asset = matches!(
            ctype,
            CriteriaTypeLikeCpp::PlayerTriggerGameEvent
                | CriteriaTypeLikeCpp::AnyoneTriggerGameEventScenario
                | CriteriaTypeLikeCpp::DefeatDungeonEncounter
                | CriteriaTypeLikeCpp::DefeatDungeonEncounterWhileEligibleForLoot
        );
        if exact_nonzero_asset && ev_asset == 0 {
            continue;
        }
        let mut matched_ids: Vec<u32> = Vec::new();
        matched_ids
            .extend_from_slice(catalog.criteria_ids_for_type_asset_like_cpp(ctype, ev_asset));
        if ev_asset != 0 && !exact_nonzero_asset {
            matched_ids.extend_from_slice(catalog.criteria_ids_for_type_asset_like_cpp(ctype, 0));
        }
        if matched_ids.is_empty() {
            continue;
        }

        let mut candidate_roots: Vec<u32> = Vec::new();
        for criteria_id in matched_ids {
            if catalog.criteria_flags_cu_like_cpp(criteria_id) & CRITERIA_FLAG_CU_GUILD_LIKE_CPP
                == 0
            {
                continue;
            }
            let trees = catalog.tree_ids_for_criteria_like_cpp(criteria_id);
            if !trees.is_empty()
                && !trees.iter().any(|&tid| {
                    catalog.node(tid).is_some_and(|n| {
                        CriteriaTreeCatalogLikeCpp::faction_allows_tree_like_cpp(
                            n.flags,
                            is_alliance,
                        )
                    })
                })
            {
                continue;
            }
            if let Some(next) = state.update_guild_criteria_like_cpp(
                criteria_id,
                ev_mode,
                ev_val,
                now_i64,
                actor_low,
            ) {
                outcome
                    .criteria_updated
                    .push((criteria_id, next, actor_low));
            }
            for &tid in trees {
                let root = catalog.root_tree_id_like_cpp(tid);
                if !candidate_roots.contains(&root) {
                    candidate_roots.push(root);
                }
            }
        }

        for root_id in candidate_roots {
            let Some(ach_id) = catalog.node(root_id).and_then(|n| n.achievement_id) else {
                continue;
            };
            let flags = catalog.achievement_flags_like_cpp(ach_id);
            if (flags & ACHIEVEMENT_FLAG_GUILD_LIKE_CPP) == 0
                || (flags & ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP) != 0
                || visited_awards.contains(&ach_id)
                || state.has_achieved(ach_id)
            {
                continue;
            }
            let completed = catalog.is_tree_completed_like_cpp(root_id, is_alliance, &|cid| {
                state.progress.get(&cid).map_or(0, |entry| entry.counter)
            });
            if !completed {
                continue;
            }
            let points = catalog.achievement_points_like_cpp(ach_id);
            if state
                .complete_guild_achievement_like_cpp(
                    ach_id,
                    flags,
                    points,
                    now_i64,
                    0,
                    eligible_member_guids_low,
                )
                .is_some()
            {
                visited_awards.insert(ach_id);
                outcome.achievements_earned.push(ach_id);
                queue.push((
                    CriteriaTypeLikeCpp::EarnAchievement,
                    ach_id,
                    1,
                    CriteriaProgressModeLikeCpp::Set,
                ));
            }
        }
    }

    outcome
}

/// Evaluate one guild-scoped gameplay criteria event for the session's current player
/// (`GuildAchievementMgr::UpdateCriteria`, `AchievementMgr.cpp:925-1015`), strictly
/// outside `GuildRegistry` and canonical `MapManager` locks, and deliver
/// `SMSG_GUILD_CRITERIA_UPDATE` / `SMSG_GUILD_ACHIEVEMENT_EARNED` over the Realm channel.
pub fn evaluate_session_guild_criteria_like_cpp(
    core: &crate::session::SessionCore,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    value: u64,
) -> GuildCriteriaEvaluationOutcomeLikeCpp {
    use wow_core::guid::HighGuid;
    use wow_packet::ServerPacket;
    use wow_packet::packets::misc::{
        GuildAchievementEarned, GuildCriteriaProgress, GuildCriteriaUpdate,
    };

    if value == 0
        || core.account_state.cannot_earn_achievements
        || core.player_is_game_master_canonical_like_cpp() != Some(false)
    {
        return GuildCriteriaEvaluationOutcomeLikeCpp::default();
    }
    let (Some(catalog), Some(guild_registry), Some(actor_guid)) = (
        core.directory.criteria_tree_catalog.as_ref(),
        core.directory.guild_registry.as_ref(),
        core.player_guid(),
    ) else {
        return GuildCriteriaEvaluationOutcomeLikeCpp::default();
    };
    let Some((guild_id, online_members)) = guild_registry
        .get_by_player(&actor_guid)
        .map(|guild| (guild.id, guild.online_member_guids()))
    else {
        return GuildCriteriaEvaluationOutcomeLikeCpp::default();
    };
    let is_alliance = core
        .with_owned_player_like_cpp(|player| {
            matches!(
                player.unit().data().race,
                1 | 3 | 4 | 7 | 11 | 22 | 25 | 29 | 30 | 32 | 34 | 37 | 52
            )
        })
        .unwrap_or(false);
    let actor_low = u64::try_from(actor_guid.counter()).unwrap_or(0);
    let eligible_lows = if actor_low != 0 {
        vec![actor_low]
    } else {
        Vec::new()
    };
    let now_secs = crate::session::connection_identity::unix_now().max(0) as u64;
    let now_i64 = now_secs.min(i64::MAX as u64) as i64;
    let realm_id = actor_guid.realm_id();
    let registry = super::guild_achievement_registry::global_guild_achievement_registry_like_cpp();
    let Some(outcome) = registry.with_guild_state_mut_like_cpp(guild_id, realm_id, |state| {
        evaluate_event_on_guild_like_cpp(
            catalog,
            state,
            criteria_type,
            asset,
            value,
            CriteriaProgressModeLikeCpp::Accumulate,
            actor_guid,
            &eligible_lows,
            is_alliance,
            now_secs,
        )
    }) else {
        return GuildCriteriaEvaluationOutcomeLikeCpp::default();
    };
    if outcome.criteria_updated.is_empty() && outcome.achievements_earned.is_empty() {
        return outcome;
    }

    let tz_offset = core.account_state.timezone_offset_minutes;
    let packed_date = wow_core::pack_session_wow_time(now_i64, tz_offset);
    for &(criteria_id, quantity, completed_guid_low) in &outcome.criteria_updated {
        let tracking =
            registry.guild_members_tracking_criteria_like_cpp(criteria_id, &online_members);
        if tracking.is_empty() {
            continue;
        }
        let player_guid = if completed_guid_low == 0 {
            ObjectGuid::EMPTY
        } else {
            ObjectGuid::create_player(realm_id, completed_guid_low as i64)
        };
        let bytes = GuildCriteriaUpdate {
            progress: vec![GuildCriteriaProgress {
                criteria_id: criteria_id as i32,
                date_created: 0,
                date_started: 0,
                packed_date_updated: packed_date,
                quantity,
                player_guid,
                unused_10_1_5: 0,
                flags: 0,
            }],
        }
        .to_bytes();
        let _ = crate::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
            core, &tracking, &bytes,
        );
    }
    let guild_guid = ObjectGuid::create_guild(HighGuid::Guild, realm_id, guild_id as i64);
    for &achievement_id in &outcome.achievements_earned {
        let bytes = GuildAchievementEarned {
            guild_guid,
            achievement_id,
            packed_time_earned: packed_date,
        }
        .to_bytes();
        let _ = crate::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
            core,
            &online_members,
            &bytes,
        );
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::collections::{
        ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP, CriteriaEntryLikeCpp,
        CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, GuildAchievementRegistryLikeCpp,
    };
    use wow_entities::Player;

    #[test]
    fn guild_only_criteria_skips_player_evaluates_guild_cascades_meta_and_isolates_tracking() {
        let mut cat = CriteriaTreeCatalogLikeCpp::new();
        // Guild-only encounter defeat criterion 80_001 -> guild achievement 5_100 (10 pts, SHOW_GUILD_MEMBERS)
        // Guild meta criterion 80_002 (EarnAchievement 5_100) -> guild achievement 5_101 (25 pts)
        // Player criterion 80_003 (same encounter 1_118) -> player achievement 5_102
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 80_001,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset: 1_118,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 80_002,
            criteria_type: CriteriaTypeLikeCpp::EarnAchievement,
            asset: 5_100,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: 80_003,
            criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            asset: 1_118,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_achievement_flags_like_cpp(
            5_100,
            ACHIEVEMENT_FLAG_GUILD_LIKE_CPP | ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP,
        );
        cat.insert_achievement_points_like_cpp(5_100, 10);
        cat.insert_achievement_flags_like_cpp(5_101, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP);
        cat.insert_achievement_points_like_cpp(5_101, 25);

        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 90_001,
            parent_id: 0,
            criteria_id: Some(80_001),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 2,
            flags: 0,
            achievement_id: Some(5_100),
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 90_002,
            parent_id: 0,
            criteria_id: Some(80_002),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(5_101),
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: 90_003,
            parent_id: 0,
            criteria_id: Some(80_003),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(5_102),
        });
        cat.recompute_criteria_flags_cu_like_cpp();

        // 1. Player evaluation MUST skip guild-only criteria 80_001 and only touch player criteria 80_003.
        let mut player = Player::new(Some(1), false);
        let p_out = cat.evaluate_event_on_player_like_cpp(
            &mut player,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1_118,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            true,
            1_700_000_000,
        );
        assert_eq!(p_out.criteria_updated, vec![(80_003, 1)]);
        assert_eq!(p_out.achievements_earned, vec![5_102]);
        assert!(
            player
                .gameplay_state()
                .achievement_criteria
                .iter()
                .all(|r| r.criteria_id != 80_001)
        );

        // 2. Guild evaluation increments 80_001 (1/2 -> not earned yet), ignores player 80_003.
        let mut guild = GuildAchievementStateLikeCpp::new(42, 1);
        let actor = ObjectGuid::create_player(1, 10);
        let g1 = evaluate_event_on_guild_like_cpp(
            &cat,
            &mut guild,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1_118,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            actor,
            &[10, 11],
            true,
            1_700_000_010,
        );
        assert_eq!(g1.criteria_updated, vec![(80_001, 1, 10)]);
        assert!(g1.achievements_earned.is_empty());
        assert!(!guild.progress.contains_key(&80_003));

        // 3. Second defeat reaches 2/2 -> completes 5_100 (recording members 10, 11) and cascades meta 5_101.
        let g2 = evaluate_event_on_guild_like_cpp(
            &cat,
            &mut guild,
            CriteriaTypeLikeCpp::DefeatDungeonEncounter,
            1_118,
            1,
            CriteriaProgressModeLikeCpp::Accumulate,
            actor,
            &[10, 11],
            true,
            1_700_000_020,
        );
        assert_eq!(g2.criteria_updated, vec![(80_001, 2, 10), (80_002, 1, 10)]);
        assert_eq!(g2.achievements_earned, vec![5_100, 5_101]);
        assert_eq!(guild.achievement_points, 35);
        assert_eq!(
            guild
                .build_guild_achievement_members_packet_like_cpp(5_100)
                .unwrap()
                .members,
            vec![
                ObjectGuid::create_player(1, 10),
                ObjectGuid::create_player(1, 11)
            ]
        );

        // 4. Guild-scoped tracking query isolates Guild 42 from Guild 99 even on the same criteria ID.
        let reg = GuildAchievementRegistryLikeCpp::new();
        let g42_a = ObjectGuid::create_player(1, 10);
        let g42_b = ObjectGuid::create_player(1, 11);
        let g99_c = ObjectGuid::create_player(1, 20);
        let _ = reg.set_member_tracked_achievements_like_cpp(42, g42_a, &[5_100], Some(&cat), 0);
        let _ = reg.set_member_tracked_achievements_like_cpp(99, g99_c, &[5_100], Some(&cat), 0);
        assert_eq!(
            reg.guild_members_tracking_criteria_like_cpp(80_001, &[g42_a, g42_b]),
            vec![g42_a]
        );
        assert_eq!(
            reg.guild_members_tracking_criteria_like_cpp(80_001, &[g99_c]),
            vec![g99_c]
        );
    }
}
