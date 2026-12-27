// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.47 live session delivery hooks for `SMSG_LFG_PLAYER_REWARD` (`0x2A38`)
//! and server-clock periodic daily/weekly/monthly quest resets (`SMSG_DAILY_QUESTS_RESET`
//! `0x2A80` + `PeriodicQuestResetPersistencePortLikeCpp`, L27 / #48).

use tracing::{info, warn};
use wow_core::ObjectGuid;
use wow_data::LfgDungeonStoreLikeCpp;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::QuestStore;
use wow_data::quest_xp::QuestXpStore;
use wow_map::Map;
use wow_packet::ServerPacket;
use wow_persistence::{
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
};
use wow_world_core::session::SharedCanonicalMapManager;

use crate::lfg_manager::{GLOBAL_LFG_MANAGER, LfgQueueManagerLikeCpp};
use crate::lfg_rewards::{
    LfgRewardCompletionSummaryLikeCpp, PeriodicQuestResetScheduleLikeCpp,
    PeriodicQuestResetTickOutcomeLikeCpp, apply_periodic_resets_on_map_if_due_like_cpp,
    persist_due_periodic_quest_resets_like_cpp, reward_lfg_dungeon_done_on_map_like_cpp,
    reward_lfg_dungeon_done_with_selected_on_map_like_cpp,
};

/// Execute `LFGMgr::RewardDungeonDoneFor` against participants on `map` AND deliver
/// `SMSG_LFG_PLAYER_REWARD` (`0x2A38`) directly to every rewarded online player via
/// `send_packet`. Returns `(summary, packets_delivered)`.
#[allow(clippy::too_many_arguments)]
pub fn deliver_lfg_dungeon_rewards_on_map_like_cpp<F>(
    map: &mut Map,
    lfg_store: &LfgDungeonStoreLikeCpp,
    quest_store: &QuestStore,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
    random_dungeon_id: u32,
    actual_dungeon_id: u32,
    participants: &[(ObjectGuid, u8)],
    max_player_level: u8,
    now_unix_secs: i64,
    mut send_packet: F,
) -> (LfgRewardCompletionSummaryLikeCpp, usize)
where
    F: FnMut(ObjectGuid, Vec<u8>) -> bool,
{
    let summary = reward_lfg_dungeon_done_on_map_like_cpp(
        map,
        lfg_store,
        quest_store,
        money_store,
        xp_store,
        random_dungeon_id,
        actual_dungeon_id,
        participants,
        max_player_level,
        now_unix_secs,
    );
    let mut delivered = 0usize;
    for payout in &summary.payouts {
        if send_packet(payout.player_guid, payout.packet.to_bytes()) {
            delivered += 1;
        }
    }
    (summary, delivered)
}

/// Outcome of C++ `LFGMgr::OnDungeonEncounterDone` + `LFGMgr::FinishDungeon`
/// (`LFGMgr.cpp:1449-1540`, called from `InstanceScript::UpdateLfgEncounterState`,
/// `InstanceScript.cpp:863-882`).
#[derive(Debug, Clone, Default)]
pub struct LfgEncounterCompletionOutcomeLikeCpp {
    /// True when the defeated encounter matched `LFGDungeonData::final_dungeon_encounter_id`.
    pub matched_final_encounter: bool,
    /// True when the LFG run had already been marked `LFG_STATE_FINISHED_DUNGEON`.
    pub already_rewarded: bool,
    /// Number of participants whose `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) aura was cleared.
    pub cooldown_auras_removed: usize,
    /// Reward payout summary when newly rewarded.
    pub summary: Option<LfgRewardCompletionSummaryLikeCpp>,
    /// Number of `SMSG_LFG_PLAYER_REWARD` (`0x2A38`) packets delivered to online sessions.
    pub packets_delivered: usize,
}

/// Evaluate C++ `LFGMgr::OnDungeonEncounterDone` + `LFGMgr::FinishDungeon` when a boss
/// encounter completes on `map`.
///
/// Mirrors `LFGMgr.cpp:1449-1540`:
/// - Checks whether `group_guid` has an active LFG dungeon run.
/// - Guards against double payout (`LFG_STATE_FINISHED_DUNGEON`).
/// - Matches any encounter ID in `dungeon_encounter_ids` against the active dungeon's
///   `LFGDungeons.db2` `final_dungeon_encounter_id` (non-zero).
/// - Atomically claims the run (`rewarded = true`, participants -> `FinishedDungeon`),
///   removes `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) from participants present on `map`,
///   and delivers `SMSG_LFG_PLAYER_REWARD` via `send_packet`.
#[allow(clippy::too_many_arguments)]
pub fn on_dungeon_encounter_done_on_map_like_cpp<F>(
    map: &mut Map,
    lfg_manager: &mut LfgQueueManagerLikeCpp,
    lfg_store: &LfgDungeonStoreLikeCpp,
    quest_store: &QuestStore,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
    group_guid: ObjectGuid,
    dungeon_encounter_ids: &[u32],
    max_player_level: u8,
    now_unix_secs: i64,
    send_packet: F,
) -> LfgEncounterCompletionOutcomeLikeCpp
where
    F: FnMut(ObjectGuid, Vec<u8>) -> bool,
{
    let Some(active_run) = lfg_manager.active_dungeon_run_like_cpp(group_guid) else {
        return LfgEncounterCompletionOutcomeLikeCpp::default();
    };
    if active_run.rewarded {
        return LfgEncounterCompletionOutcomeLikeCpp {
            matched_final_encounter: true,
            already_rewarded: true,
            ..Default::default()
        };
    }
    let Some(actual_dungeon) = lfg_store.get(active_run.actual_dungeon_id) else {
        return LfgEncounterCompletionOutcomeLikeCpp::default();
    };
    let final_encounter_id = actual_dungeon.final_dungeon_encounter_id;
    if final_encounter_id == 0 || !dungeon_encounter_ids.contains(&final_encounter_id) {
        return LfgEncounterCompletionOutcomeLikeCpp::default();
    }
    let Some(claimed) = lfg_manager.claim_dungeon_run_reward_like_cpp(group_guid) else {
        return LfgEncounterCompletionOutcomeLikeCpp {
            matched_final_encounter: true,
            already_rewarded: true,
            ..Default::default()
        };
    };

    // `reward_lfg_dungeon_done_with_selected_on_map_like_cpp` removes `71328` and checks each
    // participant's own `selected_dungeons` (`LFGMgr.cpp:1499-1528`).
    let selected_map = (!claimed.participant_selected_dungeons.is_empty())
        .then_some(&claimed.participant_selected_dungeons);
    let summary = reward_lfg_dungeon_done_with_selected_on_map_like_cpp(
        map,
        lfg_store,
        quest_store,
        money_store,
        xp_store,
        claimed.random_dungeon_id,
        claimed.actual_dungeon_id,
        &claimed.participants,
        selected_map,
        max_player_level,
        now_unix_secs,
    );
    let mut packets_delivered = 0usize;
    let mut send_packet = send_packet;
    for payout in &summary.payouts {
        if send_packet(payout.player_guid, payout.packet.to_bytes()) {
            packets_delivered += 1;
        }
    }
    let cooldown_auras_removed = summary
        .payouts
        .iter()
        .filter(|payout| payout.cooldown_aura_removed)
        .count();
    LfgEncounterCompletionOutcomeLikeCpp {
        matched_final_encounter: true,
        already_rewarded: false,
        cooldown_auras_removed,
        summary: Some(summary),
        packets_delivered,
    }
}

/// Process-global convenience wrapper calling [`on_dungeon_encounter_done_on_map_like_cpp`]
/// against `GLOBAL_LFG_MANAGER`.
#[allow(clippy::too_many_arguments)]
pub fn try_reward_global_lfg_on_encounter_done_like_cpp<F>(
    map: &mut Map,
    lfg_store: &LfgDungeonStoreLikeCpp,
    quest_store: &QuestStore,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
    group_guid: ObjectGuid,
    dungeon_encounter_ids: &[u32],
    max_player_level: u8,
    now_unix_secs: i64,
    send_packet: F,
) -> LfgEncounterCompletionOutcomeLikeCpp
where
    F: FnMut(ObjectGuid, Vec<u8>) -> bool,
{
    let Ok(mut manager) = GLOBAL_LFG_MANAGER.lock() else {
        return LfgEncounterCompletionOutcomeLikeCpp::default();
    };
    on_dungeon_encounter_done_on_map_like_cpp(
        map,
        &mut manager,
        lfg_store,
        quest_store,
        money_store,
        xp_store,
        group_guid,
        dungeon_encounter_ids,
        max_player_level,
        now_unix_secs,
        send_packet,
    )
}

/// Summary returned by [`run_periodic_quest_resets_across_maps_like_cpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeriodicQuestResetDeliverySummaryLikeCpp {
    pub daily_reset_triggered: bool,
    pub weekly_reset_triggered: bool,
    pub monthly_reset_triggered: bool,
    pub weekly_players_reset: usize,
    pub monthly_players_reset: usize,
    /// Serialized `SMSG_DAILY_QUESTS_RESET` (`0x2A80`) packets to send to online players.
    pub packets_to_deliver: Vec<(ObjectGuid, Vec<u8>)>,
    pub db_outcomes: Vec<(&'static str, PeriodicQuestResetPersistenceOutcomeLikeCpp)>,
}

/// Execute `World::CheckScheduledResetTimes` across every loaded canonical `Map` in
/// `map_manager`, persist due `character_queststatus_{daily,weekly,monthly}` clears via
/// `port` (with ZERO map lock held across `.await`), and return `SMSG_DAILY_QUESTS_RESET`
/// (`0x2A80`) packet payloads for online delivery.
pub async fn run_periodic_quest_resets_across_maps_like_cpp(
    map_manager: &SharedCanonicalMapManager,
    online_guids: &[ObjectGuid],
    port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
    schedule: &mut PeriodicQuestResetScheduleLikeCpp,
    now_unix_secs: i64,
) -> PeriodicQuestResetDeliverySummaryLikeCpp {
    let mut summary = PeriodicQuestResetDeliverySummaryLikeCpp::default();
    if now_unix_secs < schedule.next_daily_reset_unix
        && now_unix_secs < schedule.next_weekly_reset_unix
        && now_unix_secs < schedule.next_monthly_reset_unix
    {
        return summary;
    }

    let mut daily_packets = Vec::new();
    let merged = PeriodicQuestResetTickOutcomeLikeCpp {
        daily_reset_triggered: now_unix_secs >= schedule.next_daily_reset_unix,
        weekly_reset_triggered: now_unix_secs >= schedule.next_weekly_reset_unix,
        monthly_reset_triggered: now_unix_secs >= schedule.next_monthly_reset_unix,
        ..Default::default()
    };

    // Apply across all loaded maps under a short synchronous lock, then advance `schedule` once.
    let base_schedule = *schedule;
    let mut advanced_schedule = *schedule;
    {
        match map_manager.lock() {
            Ok(mut manager) => {
                manager.do_for_all_maps_mut(|managed| {
                    let mut per_map_schedule = base_schedule;
                    let tick = apply_periodic_resets_on_map_if_due_like_cpp(
                        managed.map_mut(),
                        online_guids,
                        &mut per_map_schedule,
                        now_unix_secs,
                    );
                    advanced_schedule = per_map_schedule;
                    for (guid, daily_out) in tick.daily_outcomes {
                        daily_packets.push((guid, daily_out.packet.to_bytes()));
                    }
                    summary.weekly_players_reset += tick.weekly_cleared_by_player.len();
                    summary.monthly_players_reset += tick.monthly_cleared_by_player.len();
                });
            }
            Err(_) => {
                warn!("MapManager mutex poisoned during periodic quest reset pass");
            }
        }
    }
    if merged.daily_reset_triggered && advanced_schedule.next_daily_reset_unix <= now_unix_secs {
        advanced_schedule.next_daily_reset_unix =
            crate::lfg_rewards::next_daily_reset_timestamp_like_cpp(
                now_unix_secs,
                advanced_schedule.daily_reset_hour_utc,
            );
    }
    if merged.weekly_reset_triggered && advanced_schedule.next_weekly_reset_unix <= now_unix_secs {
        advanced_schedule.next_weekly_reset_unix =
            crate::lfg_rewards::next_weekly_reset_timestamp_like_cpp(
                now_unix_secs,
                advanced_schedule.daily_reset_hour_utc,
                advanced_schedule.weekly_reset_wday,
            );
    }
    if merged.monthly_reset_triggered && advanced_schedule.next_monthly_reset_unix <= now_unix_secs
    {
        advanced_schedule.next_monthly_reset_unix =
            crate::lfg_rewards::next_monthly_reset_timestamp_like_cpp(
                now_unix_secs,
                advanced_schedule.daily_reset_hour_utc,
            );
    }
    *schedule = advanced_schedule;

    // Lock is dropped: execute DB cleanup outside any map/entity lock.
    let db_outcomes = persist_due_periodic_quest_resets_like_cpp(port, &merged).await;

    summary.daily_reset_triggered = merged.daily_reset_triggered;
    summary.weekly_reset_triggered = merged.weekly_reset_triggered;
    summary.monthly_reset_triggered = merged.monthly_reset_triggered;
    summary.packets_to_deliver = daily_packets;
    summary.db_outcomes = db_outcomes;
    info!(
        daily = summary.daily_reset_triggered,
        weekly = summary.weekly_reset_triggered,
        monthly = summary.monthly_reset_triggered,
        daily_packets = summary.packets_to_deliver.len(),
        "Completed scheduled periodic quest reset pass"
    );
    summary
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use wow_data::quest::{
        QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
        QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
        QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestTemplate,
    };
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonRewardLikeCpp,
        LfgDungeonRewardRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
        MapDifficultyStore,
    };
    use wow_entities::{MapObjectRecord, Player};
    use wow_map::MapManager;
    use wow_persistence::PersistenceFutureLikeCpp;

    use super::*;

    #[tokio::test]
    async fn delivers_lfg_player_reward_and_periodic_quest_reset_packets_to_online_sessions() {
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let guid = ObjectGuid::create_player(1, 555);
        {
            let mut mgr = manager.lock().unwrap();
            let managed = mgr.create_world_map(574, 1);
            let mut player = Player::new(Some(1), false);
            player.unit_mut().world_mut().object_mut().create(guid);
            player.unit_mut().world_mut().set_map(574, 1).unwrap();
            player.unit_mut().set_level(80);
            player
                .gameplay_state_mut()
                .quests
                .replace_daily_quest_ids_like_cpp(BTreeSet::from([10_001]));
            player
                .gameplay_state_mut()
                .quests
                .replace_weekly_quest_ids_like_cpp(BTreeSet::from([24_579]));
            managed
                .map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
        }

        // 1. Deliver SMSG_LFG_PLAYER_REWARD to online player on map 574.
        let mut reward_currencies = [0; QUEST_REWARD_CURRENCY_COUNT];
        let mut reward_currency_amounts = [0; QUEST_REWARD_CURRENCY_COUNT];
        reward_currencies[0] = 341;
        reward_currency_amounts[0] = 2;
        let q = QuestTemplate {
            id: 24_788,
            quest_type: 2,
            quest_level: 80,
            quest_max_scaling_level: 80,
            quest_package_id: 0,
            min_level: 80,
            quest_sort_id: 0,
            quest_info_id: 0,
            suggested_group_num: 5,
            reward_next_quest: 0,
            reward_xp_difficulty: 0,
            reward_xp_multiplier: 1.0,
            reward_money_difficulty: 0,
            reward_money_multiplier: 1.0,
            reward_bonus_money: 132_300,
            reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
            reward_spell: 0,
            reward_honor: 0,
            reward_title_id: 0,
            reward_skill_line_id: 0,
            reward_skill_points: 0,
            reward_mail_template_id: 0,
            reward_mail_delay_secs: 0,
            reward_mail_sender_entry: 0,
            reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_flags: 0,
            source_item_id: 0,
            source_item_count: 0,
            source_spell_id: 0,
            limit_time_secs: 0,
            expansion: 2,
            flags: 0,
            flags_ex: 0,
            flags_ex2: 0,
            special_flags: QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
            event_id_for_quest: 0,
            reward_items: [0; QUEST_REWARD_ITEM_COUNT],
            reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
            reward_currencies,
            reward_currency_amounts,
            item_drop: [0; QUEST_ITEM_DROP_COUNT],
            item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
            log_title: "Daily Heroic".to_string(),
            log_description: String::new(),
            quest_description: String::new(),
            area_description: String::new(),
            quest_completion_log: String::new(),
            objectives: Vec::new(),
            allowable_races: 0,
            allowable_classes: 0,
            max_level: 80,
            prev_quest_id: 0,
            next_quest_id: 0,
            exclusive_group: 0,
            breadcrumb_for_quest_id: 0,
            dependent_previous_quests: Vec::new(),
            dependent_breadcrumb_quests: Vec::new(),
            required_min_rep_faction: 0,
            required_min_rep_value: 0,
            required_max_rep_faction: 0,
            required_max_rep_value: 0,
            required_skill_id: 0,
            required_skill_points: 0,
            reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
            reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
        };
        let quest_store = QuestStore::from_template_rows_like_cpp(vec![q]);
        let entry = |id, type_id, map_id| LfgDungeonsEntry {
            id,
            name: format!("D{id}"),
            description: String::new(),
            min_level: 80,
            max_level: 80,
            type_id,
            subtype: 0,
            faction: 0,
            icon_texture_file_id: 0,
            rewards_bg_texture_file_id: 0,
            popup_bg_texture_file_id: 0,
            expansion_level: 2,
            map_id,
            difficulty_id: 2,
            min_gear: 0.0,
            group_id: 0,
            order_index: 0,
            required_player_condition_id: 0,
            target_level: 80,
            target_level_min: 80,
            target_level_max: 80,
            random_id: 0,
            scenario_id: 0,
            final_encounter_id: 0,
            count_tank: 1,
            count_healer: 1,
            count_damage: 3,
            min_count_tank: 1,
            min_count_healer: 1,
            min_count_damage: 3,
            bonus_reputation_amount: 0,
            mentor_item_level: 0,
            mentor_char_level: 0,
            flags: [0; 2],
        };
        let db2 = LfgDungeonsStore::from_entries([
            entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574),
            entry(262, LFG_TYPE_RANDOM_LIKE_CPP, -1),
        ]);
        let diffs = MapDifficultyStore::from_entries([MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: 574,
            difficulty_id: 2,
            lock_id: 0,
            reset_interval: 1,
            max_players: 5,
            flags: 0,
        }]);
        let lfg_store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &diffs,
            [],
            [LfgDungeonRewardRowLikeCpp {
                dungeon_id: 262,
                reward: LfgDungeonRewardLikeCpp {
                    max_level: 80,
                    first_quest_id: 24_788,
                    other_quest_id: 24_788,
                },
            }],
            &quest_store,
        )
        .store;

        let mut sent_lfg = Vec::new();
        let delivered = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.find_map_mut(574, 1).unwrap().map_mut();
            let (summary, delivered) = deliver_lfg_dungeon_rewards_on_map_like_cpp(
                map,
                &lfg_store,
                &quest_store,
                None,
                None,
                262,
                242,
                &[(guid, 1)],
                80,
                1_700_000_000,
                |target, bytes| {
                    sent_lfg.push((target, bytes));
                    true
                },
            );
            assert_eq!(summary.payouts.len(), 1);
            delivered
        };
        assert_eq!(delivered, 1);
        assert_eq!(sent_lfg.len(), 1);
        assert_eq!(sent_lfg[0].0, guid);
        assert!(!sent_lfg[0].1.is_empty());

        // 2. Run periodic quest reset across live maps -> clears daily & weekly + returns SMSG_DAILY_QUESTS_RESET.
        struct RecordingPort(Mutex<Vec<&'static str>>);
        impl PeriodicQuestResetPersistencePortLikeCpp for RecordingPort {
            fn reset_daily_quests_db_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>
            {
                Box::pin(async {
                    self.0.lock().unwrap().push("daily");
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
                })
            }
            fn reset_weekly_quests_db_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>
            {
                Box::pin(async {
                    self.0.lock().unwrap().push("weekly");
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
                })
            }
            fn reset_monthly_quests_db_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>
            {
                Box::pin(async {
                    self.0.lock().unwrap().push("monthly");
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
                })
            }
        }
        let port = RecordingPort(Mutex::new(Vec::new()));
        let mut sched = PeriodicQuestResetScheduleLikeCpp {
            daily_reset_hour_utc: 3,
            weekly_reset_wday: 3,
            next_daily_reset_unix: 1_700_000_000,
            next_weekly_reset_unix: 1_700_000_000,
            next_monthly_reset_unix: 1_800_000_000,
        };
        let reset_summary = run_periodic_quest_resets_across_maps_like_cpp(
            &manager,
            &[guid],
            &port,
            &mut sched,
            1_700_000_100,
        )
        .await;
        assert!(reset_summary.daily_reset_triggered);
        assert!(reset_summary.weekly_reset_triggered);
        assert!(!reset_summary.monthly_reset_triggered);
        assert_eq!(reset_summary.packets_to_deliver.len(), 1);
        assert_eq!(reset_summary.packets_to_deliver[0].0, guid);
        assert_eq!(reset_summary.weekly_players_reset, 1);
        assert_eq!(*port.0.lock().unwrap(), vec!["daily", "weekly"]);
        assert!(sched.next_daily_reset_unix > 1_700_000_100);
        assert!(sched.next_weekly_reset_unix > 1_700_000_100);
    }

    #[test]
    fn on_dungeon_encounter_done_rewards_only_final_boss_once_and_clears_lfg_cooldown() {
        use crate::lfg_manager::LfgStateLikeCpp;
        use crate::lfg_rewards::LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP;
        use wow_entities::AppliedAuraRef;

        let mut manager = MapManager::new(300_000, 10);
        let managed = manager.create_world_map(574, 42);
        let map = managed.map_mut();
        let player_guid = ObjectGuid::create_player(1, 777);
        let group_guid = ObjectGuid::create_group(901);

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(574, 42).unwrap();
        player.unit_mut().set_level(80);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_applied(AppliedAuraRef::new(
                LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                player_guid,
                0,
                0x01,
            ));
        map.insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let q = QuestTemplate {
            id: 24_788,
            quest_type: 2,
            quest_level: 80,
            quest_max_scaling_level: 80,
            quest_package_id: 0,
            min_level: 80,
            quest_sort_id: 0,
            quest_info_id: 0,
            suggested_group_num: 5,
            reward_next_quest: 0,
            reward_xp_difficulty: 0,
            reward_xp_multiplier: 1.0,
            reward_money_difficulty: 0,
            reward_money_multiplier: 1.0,
            reward_bonus_money: 132_300,
            reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
            reward_spell: 0,
            reward_honor: 0,
            reward_title_id: 0,
            reward_skill_line_id: 0,
            reward_skill_points: 0,
            reward_mail_template_id: 0,
            reward_mail_delay_secs: 0,
            reward_mail_sender_entry: 0,
            reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_flags: 0,
            source_item_id: 0,
            source_item_count: 0,
            source_spell_id: 0,
            limit_time_secs: 0,
            expansion: 2,
            flags: 0,
            flags_ex: 0,
            flags_ex2: 0,
            special_flags: QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
            event_id_for_quest: 0,
            reward_items: [0; QUEST_REWARD_ITEM_COUNT],
            reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
            reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
            reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
            item_drop: [0; QUEST_ITEM_DROP_COUNT],
            item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
            log_title: "Daily Heroic".to_string(),
            log_description: String::new(),
            quest_description: String::new(),
            area_description: String::new(),
            quest_completion_log: String::new(),
            objectives: Vec::new(),
            allowable_races: 0,
            allowable_classes: 0,
            max_level: 80,
            prev_quest_id: 0,
            next_quest_id: 0,
            exclusive_group: 0,
            breadcrumb_for_quest_id: 0,
            dependent_previous_quests: Vec::new(),
            dependent_breadcrumb_quests: Vec::new(),
            required_min_rep_faction: 0,
            required_min_rep_value: 0,
            required_max_rep_faction: 0,
            required_max_rep_value: 0,
            required_skill_id: 0,
            required_skill_points: 0,
            reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
            reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
        };
        let quest_store = QuestStore::from_template_rows_like_cpp(vec![q]);
        let make_entry = |id, type_id, map_id, final_encounter_id| LfgDungeonsEntry {
            id,
            name: format!("D{id}"),
            description: String::new(),
            min_level: 80,
            max_level: 80,
            type_id,
            subtype: 0,
            faction: 0,
            icon_texture_file_id: 0,
            rewards_bg_texture_file_id: 0,
            popup_bg_texture_file_id: 0,
            expansion_level: 2,
            map_id,
            difficulty_id: 2,
            min_gear: 0.0,
            group_id: 0,
            order_index: 0,
            required_player_condition_id: 0,
            target_level: 80,
            target_level_min: 80,
            target_level_max: 80,
            random_id: 0,
            scenario_id: 0,
            final_encounter_id,
            count_tank: 1,
            count_healer: 1,
            count_damage: 3,
            min_count_tank: 1,
            min_count_healer: 1,
            min_count_damage: 3,
            bonus_reputation_amount: 0,
            mentor_item_level: 0,
            mentor_char_level: 0,
            flags: [0; 2],
        };
        // Utgarde Keep Heroic (242) final encounter = Ingvar (2026)
        let db2 = LfgDungeonsStore::from_entries([
            make_entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574, 2026),
            make_entry(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 0),
        ]);
        let diffs = MapDifficultyStore::from_entries([MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: 574,
            difficulty_id: 2,
            lock_id: 0,
            reset_interval: 1,
            max_players: 5,
            flags: 0,
        }]);
        let lfg_store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &diffs,
            [],
            [LfgDungeonRewardRowLikeCpp {
                dungeon_id: 262,
                reward: LfgDungeonRewardLikeCpp {
                    max_level: 80,
                    first_quest_id: 24_788,
                    other_quest_id: 24_788,
                },
            }],
            &quest_store,
        )
        .store;

        let mut lfg_mgr = LfgQueueManagerLikeCpp::default();
        let _ = lfg_mgr.join_lfg(player_guid, None, &[], 0x08, vec![262], 1_700_000_000);
        lfg_mgr.start_dungeon_run_like_cpp(group_guid, 262, 242, vec![(player_guid, 1)]);

        // 1. Mid-dungeon boss (Keleseth = 2024) must NOT trigger reward.
        let mut delivered_packets = Vec::new();
        let mid = on_dungeon_encounter_done_on_map_like_cpp(
            map,
            &mut lfg_mgr,
            &lfg_store,
            &quest_store,
            None,
            None,
            group_guid,
            &[2024],
            80,
            1_700_000_100,
            |g, b| {
                delivered_packets.push((g, b));
                true
            },
        );
        assert!(!mid.matched_final_encounter);
        assert_eq!(mid.packets_delivered, 0);
        assert!(delivered_packets.is_empty());

        // 2. Final boss (Ingvar = 2026) triggers payout, clears cooldown aura, transitions to FinishedDungeon.
        let end = on_dungeon_encounter_done_on_map_like_cpp(
            map,
            &mut lfg_mgr,
            &lfg_store,
            &quest_store,
            None,
            None,
            group_guid,
            &[2025, 2026],
            80,
            1_700_000_200,
            |g, b| {
                delivered_packets.push((g, b));
                true
            },
        );
        assert!(end.matched_final_encounter);
        assert!(!end.already_rewarded);
        assert_eq!(end.cooldown_auras_removed, 1);
        assert_eq!(end.packets_delivered, 1);
        assert_eq!(delivered_packets.len(), 1);
        assert_eq!(
            lfg_mgr.get_player_state(player_guid).unwrap().state,
            LfgStateLikeCpp::FinishedDungeon
        );

        // 3. Re-triggering final encounter must be idempotent (zero duplicate reward).
        let repeat = on_dungeon_encounter_done_on_map_like_cpp(
            map,
            &mut lfg_mgr,
            &lfg_store,
            &quest_store,
            None,
            None,
            group_guid,
            &[2026],
            80,
            1_700_000_300,
            |g, b| {
                delivered_packets.push((g, b));
                true
            },
        );
        assert!(repeat.matched_final_encounter);
        assert!(repeat.already_rewarded);
        assert_eq!(repeat.packets_delivered, 0);
        assert_eq!(delivered_packets.len(), 1);
    }
}
