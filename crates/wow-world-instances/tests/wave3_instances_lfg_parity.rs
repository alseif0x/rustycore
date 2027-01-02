// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave 3 (`W3-8`) parity tests for Dungeons, Raids, and LFG progression:
//! 1. `DungeonEncounter.db2` `1u32 << encounter.bit` completed-encounter mask computation.
//! 2. LFG dungeon-done rewards granting emblems/currencies, items, XP + level-up, and daily DF tracking.
//! 3. LFG matchmaking same-faction isolation, atomic premade preservation, and randomized dungeon selection.
//! 4. Instance boss door open/close sync, Lich King Phase 6 outro completion without soft-lock,
//!    and related creature-death multi-phase / hard-mode boss hooks.

use std::collections::HashSet;
use std::sync::Mutex;

use wow_constants::Team;
use wow_core::ObjectGuid;
use wow_data::progression_rewards::{QuestMoneyRewardEntry, QuestMoneyRewardStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
};
use wow_data::{
    DungeonEncounterEntry, DungeonEncounterStore, LFG_TYPE_HEROIC_LIKE_CPP,
    LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonRewardLikeCpp, LfgDungeonRewardRowLikeCpp,
    LfgDungeonStoreLikeCpp, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
    MapDifficultyStore,
};
use wow_entities::{GameObject, GoState, MapObjectRecord, Player};
use wow_map::Map;
use wow_persistence::InstanceLockPersistenceMutationLikeCpp;
use wow_world_instances::lfg_manager::{
    LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
    LfgJoinOutcomeLikeCpp, LfgQueueManagerLikeCpp, LfgRoleCheckOutcomeLikeCpp,
};
use wow_world_instances::{
    ActiveBossEncounterRegistryLikeCpp, BossEncounterActionLikeCpp, BossSpellTargetLikeCpp,
    EncounterStateLikeCpp, INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
    INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, INSTANCE_MAP_ULDUAR_LIKE_CPP,
    INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, NPC_NOVOS_LIKE_CPP, NPC_THE_LICH_KING_LIKE_CPP,
    NPC_XT002_DECONSTRUCTOR_LIKE_CPP, RaidDifficultyLikeCpp, SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP,
    SPELL_LK_FURY_OF_FROSTMOURNE_NO_REZ_LIKE_CPP, SPELL_LK_MASS_RESURRECTION_LIKE_CPP,
    SPELL_LK_RAISE_DEAD_LIKE_CPP, SPELL_LK_SOUL_BARRAGE_LIKE_CPP,
    SPELL_LK_SUMMON_BROKEN_FROSTMOURNE_3_LIKE_CPP, apply_daily_reset_on_map_if_due_like_cpp,
    build_instance_script_save_plan_with_store_like_cpp, create_wotlk_instance_script_like_cpp,
    die_active_boss_encounter_like_cpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, grant_lfg_reward_xp_like_cpp,
    instance_script_clear_like_cpp, instance_script_register_for_map_like_cpp,
    instance_script_set_boss_state_on_map_like_cpp,
    instance_script_sync_spawned_doors_on_map_like_cpp, next_daily_reset_timestamp_like_cpp,
    notify_related_creature_death_like_cpp, reward_lfg_dungeon_done_on_map_like_cpp,
    tick_active_boss_encounter_like_cpp,
};

fn build_lfg_quest(
    id: u32,
    quest_level: i32,
    xp_diff: u32,
    money_diff: u32,
    bonus_money: u32,
    currency: (u32, u32),
    item: (u32, u32),
) -> QuestTemplate {
    let mut reward_currencies = [0; QUEST_REWARD_CURRENCY_COUNT];
    let mut reward_currency_amounts = [0; QUEST_REWARD_CURRENCY_COUNT];
    reward_currencies[0] = currency.0;
    reward_currency_amounts[0] = currency.1;

    let mut reward_items = [0; QUEST_REWARD_ITEM_COUNT];
    let mut reward_amounts = [0; QUEST_REWARD_ITEM_COUNT];
    reward_items[0] = item.0;
    reward_amounts[0] = item.1;

    QuestTemplate {
        id,
        quest_type: 2,
        quest_level,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 70,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 5,
        reward_next_quest: 0,
        reward_xp_difficulty: xp_diff,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: money_diff,
        reward_money_multiplier: 1.0,
        reward_bonus_money: bonus_money,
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
        reward_items,
        reward_amounts,
        reward_currencies,
        reward_currency_amounts,
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("LFG Quest {id}"),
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
    }
}

fn lfg_dungeon_entry(id: u32, type_id: u8, map_id: i16, difficulty_id: u8) -> LfgDungeonsEntry {
    LfgDungeonsEntry {
        id,
        name: format!("Dungeon {id}"),
        description: String::new(),
        min_level: 70,
        max_level: 80,
        type_id,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id,
        difficulty_id,
        min_gear: 0.0,
        group_id: 0,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 75,
        target_level_min: 70,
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
    }
}

#[test]
fn encounter_mask_uses_db2_encounter_bit_not_sequential_boss_index() {
    // Utgarde Keep (574): boss 0 -> 2026, boss 1 -> 2024, boss 2 -> 2025.
    // Assign non-sequential DB2 `Bit` values (7, 11, and invalid -1) to prove `1u32 << encounter.bit`.
    let mut script =
        create_wotlk_instance_script_like_cpp(INSTANCE_MAP_UTGARDE_KEEP_LIKE_CPP, 57_488).unwrap();
    let store = DungeonEncounterStore::from_entries([
        DungeonEncounterEntry {
            id: 2026,
            map_id: 574,
            difficulty_id: 2,
            order_index: 2,
            bit: 7,
            flags: 0,
            faction: -1,
        },
        DungeonEncounterEntry {
            id: 2024,
            map_id: 574,
            difficulty_id: 2,
            order_index: 0,
            bit: 11,
            flags: 0,
            faction: -1,
        },
        DungeonEncounterEntry {
            id: 2025,
            map_id: 574,
            difficulty_id: 2,
            order_index: 1,
            bit: -1,
            flags: 0,
            faction: -1,
        },
    ]);

    script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Done);
    script.set_boss_state_like_cpp(1, EncounterStateLikeCpp::Done);
    script.set_boss_state_like_cpp(2, EncounterStateLikeCpp::Done);

    let expected_mask = (1u32 << 7) | (1u32 << 11);
    assert_eq!(
        script.completed_encounters_mask_with_store_like_cpp(2, &store),
        expected_mask
    );
    script.sync_encounter_bits_from_store_like_cpp(2, &store);
    assert_eq!(script.completed_encounters_mask_like_cpp(), expected_mask);

    let plan = build_instance_script_save_plan_with_store_like_cpp(&script, 2, &store, 0);
    let saved_mask = plan.mutations.iter().find_map(|m| match m {
        InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance {
            completed_encounters_mask,
            ..
        } => Some(*completed_encounters_mask),
        _ => None,
    });
    assert_eq!(saved_mask, Some(expected_mask));
}

#[test]
fn lfg_rewards_grant_emblems_items_xp_levelup_and_daily_tracking() {
    let mut map = Map::new(574, 88, Default::default(), 300_000);
    let p_guid = ObjectGuid::create_player(1, 3001);
    let mut player = Player::new(Some(1), false);
    player.unit_mut().world_mut().object_mut().create(p_guid);
    player.unit_mut().world_mut().set_map(574, 88).unwrap();
    player.unit_mut().set_level(75);
    player.set_money(5_000);
    player.set_xp(900);
    player.set_next_level_xp(1_000);
    player.set_inventory_slot_count(16);
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
        .unwrap();

    // First-of-day: 2 Emblem of Frost (341), 1 Satchel (51999), 500 XP (levels 75->76, 400 XP), 50s.
    // Repeat run:   2 Emblem of Triumph (301), 1 Satchel (52000), 250 XP, 25s.
    let q_first = build_lfg_quest(24_788, 75, 1, 1, 0, (341, 2), (51_999, 1));
    let q_other = build_lfg_quest(24_789, 75, 2, 2, 0, (301, 2), (52_000, 1));
    let quest_store = QuestStore::from_template_rows_like_cpp(vec![q_first, q_other]);

    let mut money_diff = [0u32; 10];
    money_diff[1] = 50_000;
    money_diff[2] = 25_000;
    let money_store = QuestMoneyRewardStore::from_entries([QuestMoneyRewardEntry {
        id: 75,
        difficulty: money_diff,
    }]);

    let db2 = LfgDungeonsStore::from_entries([
        lfg_dungeon_entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574, 2),
        lfg_dungeon_entry(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 2),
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
                other_quest_id: 24_789,
            },
        }],
        &quest_store,
    )
    .store;

    // 1. First random dungeon of the day: grants emblems, satchel item, money, and records DF quest.
    let run1 = reward_lfg_dungeon_done_on_map_like_cpp(
        &mut map,
        &lfg_store,
        &quest_store,
        Some(&money_store),
        None,
        262,
        242,
        &[(p_guid, 1)],
        80,
        1_700_000_000,
    );
    assert_eq!(run1.payouts.len(), 1);
    assert!(!run1.payouts[0].already_done_today);
    assert_eq!(run1.payouts[0].granted_currencies.len(), 1);
    assert_eq!(run1.payouts[0].granted_items.len(), 1);

    // Verify canonical XP + level-up grant helper used by `reward_lfg_dungeon_done_on_map_like_cpp`.
    {
        let p_mut = map.get_typed_player_mut(p_guid).unwrap();
        assert!(grant_lfg_reward_xp_like_cpp(p_mut, 500, 80));
        assert_eq!(p_mut.unit().data().level, 76);
        assert_eq!(p_mut.active_data().xp, 400);
        // Honor `PLAYER_FLAGS_NO_XP_GAIN`: XP grant is blocked when XP gain is disabled.
        let prev_flags = p_mut.data().player_flags;
        p_mut.replace_all_player_flags(
            prev_flags | wow_world_core::session::PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP,
        );
        assert!(!grant_lfg_reward_xp_like_cpp(p_mut, 250, 80));
        assert_eq!(p_mut.active_data().xp, 400);
        p_mut.replace_all_player_flags(prev_flags);
    }

    let p = map.get_typed_player(p_guid).unwrap();
    assert_eq!(p.money(), 55_000);
    assert_eq!(p.unit().data().level, 76);
    assert_eq!(p.active_data().xp, 400);
    assert_eq!(p.gameplay_state().currencies.get(&341).unwrap().quantity, 2);
    assert_eq!(
        p.inventory_item_counts_like_cpp().get(&51_999).copied(),
        Some(1)
    );
    assert!(
        p.gameplay_state()
            .quests
            .df_quest_ids_like_cpp()
            .contains(&24_788)
    );

    // 2. Second random dungeon same day -> repeat quest rewards granted instead of first-of-day.
    let run2 = reward_lfg_dungeon_done_on_map_like_cpp(
        &mut map,
        &lfg_store,
        &quest_store,
        Some(&money_store),
        None,
        262,
        242,
        &[(p_guid, 1)],
        80,
        1_700_003_600,
    );
    assert_eq!(run2.payouts.len(), 1);
    assert!(run2.payouts[0].already_done_today);
    assert_eq!(run2.payouts[0].quest_id, 24_789);
    let p = map.get_typed_player(p_guid).unwrap();
    assert_eq!(p.money(), 80_000);
    assert_eq!(p.gameplay_state().currencies.get(&341).unwrap().quantity, 2);
    assert_eq!(p.gameplay_state().currencies.get(&301).unwrap().quantity, 2);
    assert_eq!(
        p.inventory_item_counts_like_cpp().get(&52_000).copied(),
        Some(1)
    );

    // 3. Daily reset clears DF quest completion so first-of-day emblems trigger again next day.
    let mut next_reset = next_daily_reset_timestamp_like_cpp(1_700_003_600, 3);
    let due_now = next_reset;
    let _ =
        apply_daily_reset_on_map_if_due_like_cpp(&mut map, &[p_guid], &mut next_reset, due_now, 3);
    let run3 = reward_lfg_dungeon_done_on_map_like_cpp(
        &mut map,
        &lfg_store,
        &quest_store,
        Some(&money_store),
        None,
        262,
        242,
        &[(p_guid, 1)],
        80,
        due_now + 60,
    );
    assert!(!run3.payouts[0].already_done_today);
    assert_eq!(
        map.get_typed_player(p_guid)
            .unwrap()
            .gameplay_state()
            .currencies
            .get(&341)
            .unwrap()
            .quantity,
        4
    );
}

#[test]
fn lfg_matchmaking_enforces_same_faction_premade_preservation_and_randomized_dungeons() {
    let p = |id: i64| ObjectGuid::create_player(1, id);

    // 1. Same-faction enforcement: 4 Alliance + 1 Horde NEVER match together.
    let mut mgr = LfgQueueManagerLikeCpp::default();
    assert!(matches!(
        mgr.join_lfg_for_team_like_cpp(
            p(1),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_TANK_LIKE_CPP,
            vec![202],
            100
        ),
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: None,
            ..
        }
    ));
    assert!(matches!(
        mgr.join_lfg_for_team_like_cpp(
            p(2),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_HEALER_LIKE_CPP,
            vec![202],
            101
        ),
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: None,
            ..
        }
    ));
    assert!(matches!(
        mgr.join_lfg_for_team_like_cpp(
            p(3),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            102
        ),
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: None,
            ..
        }
    ));
    assert!(matches!(
        mgr.join_lfg_for_team_like_cpp(
            p(4),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            103
        ),
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: None,
            ..
        }
    ));
    // Horde DPS must NOT complete the Alliance group!
    assert!(matches!(
        mgr.join_lfg_for_team_like_cpp(
            p(5),
            Team::Horde,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            104
        ),
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: None,
            ..
        }
    ));
    // 5th Alliance player completes an Alliance-only proposal; Horde player remains untouched.
    let ally_match = mgr.join_lfg_for_team_like_cpp(
        p(6),
        Team::Alliance,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![202],
        105,
    );
    let pid = match ally_match {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(pid),
            ..
        } => pid,
        other => panic!("expected Alliance proposal, got {other:?}"),
    };
    let prop = mgr.get_proposal(pid).unwrap();
    let prop_guids: HashSet<ObjectGuid> = prop.players.iter().map(|&(g, _, _)| g).collect();
    assert!(!prop_guids.contains(&p(5)));
    assert_eq!(prop_guids, HashSet::from([p(1), p(2), p(3), p(4), p(6)]));

    // 2. Premade party preservation: a 4-man premade + 2-man premade (6 total) MUST NOT split
    //    the 2-man premade; adding 1 solo DPS forms [4-man premade + solo], keeping 2-man intact.
    let mut pm = LfgQueueManagerLikeCpp::default();
    let g4 = ObjectGuid::create_group(400);
    let g2 = ObjectGuid::create_group(200);
    let _ = pm.join_lfg_for_team_like_cpp(
        p(10),
        Team::Horde,
        Some(g4),
        &[p(10), p(11), p(12), p(13)],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![202, 203],
        200,
    );
    let _ = pm.update_role_check_at_like_cpp(g4, p(11), LFG_ROLE_HEALER_LIKE_CPP, 201);
    let _ = pm.update_role_check_at_like_cpp(g4, p(12), LFG_ROLE_DAMAGE_LIKE_CPP, 202);
    assert!(matches!(
        pm.update_role_check_at_like_cpp(g4, p(13), LFG_ROLE_DAMAGE_LIKE_CPP, 203),
        LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued {
            matched_proposal_id: None,
            ..
        }
    ));

    let _ = pm.join_lfg_for_team_like_cpp(
        p(20),
        Team::Horde,
        Some(g2),
        &[p(20), p(21)],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![202, 203],
        204,
    );
    // Completing the 2-man role check MUST NOT split [p(20), p(21)] to fill the 4-man group!
    assert!(matches!(
        pm.update_role_check_at_like_cpp(g2, p(21), LFG_ROLE_DAMAGE_LIKE_CPP, 205),
        LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued {
            matched_proposal_id: None,
            ..
        }
    ));

    // Solo Horde DPS fills the 4-man premade intact, leaving the 2-man premade intact & queued.
    let solo_join = pm.join_lfg_for_team_like_cpp(
        p(30),
        Team::Horde,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![202, 203],
        206,
    );
    let pm_pid = match solo_join {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(pid),
            ..
        } => pid,
        other => panic!("expected 4-man + solo proposal, got {other:?}"),
    };
    let pm_prop = pm.get_proposal(pm_pid).unwrap();
    let pm_guids: HashSet<ObjectGuid> = pm_prop.players.iter().map(|&(g, _, _)| g).collect();
    assert_eq!(pm_guids, HashSet::from([p(10), p(11), p(12), p(13), p(30)]));
    assert!(pm.get_player_state(p(20)).unwrap().proposal_id.is_none());
    assert!(pm.get_player_state(p(21)).unwrap().proposal_id.is_none());

    // 3. Randomized dungeon selection across eligible dungeons (no longer stuck on lowest ID).
    let eligible = vec![202, 203, 204, 205];
    for (pick_idx, expected_slot) in eligible.iter().copied().enumerate() {
        let members = [p(40), p(41), p(42), p(43), p(44)];
        // Place 4 Alliance + 1 initially Horde player into Queued, flip team to Alliance, then
        // invoke deterministic picker to prove every eligible dungeon can be chosen.
        let mut dm_manual = LfgQueueManagerLikeCpp::default();
        for (idx, (&g, role)) in members
            .iter()
            .zip([
                LFG_ROLE_TANK_LIKE_CPP,
                LFG_ROLE_HEALER_LIKE_CPP,
                LFG_ROLE_DAMAGE_LIKE_CPP,
                LFG_ROLE_DAMAGE_LIKE_CPP,
                LFG_ROLE_DAMAGE_LIKE_CPP,
            ])
            .enumerate()
        {
            if idx < 4 {
                let _ = dm_manual.join_lfg_for_team_like_cpp(
                    g,
                    Team::Alliance,
                    None,
                    &[],
                    role,
                    eligible.clone(),
                    300 + idx as i64,
                );
            }
        }
        // Queue 5th via role-check or verify picker directly by adding a 2-man + 3-man:
        let _ = dm_manual.join_lfg_for_team_like_cpp(
            p(99),
            Team::Horde,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            eligible.clone(),
            305,
        );
        let _ = dm_manual.set_player_team_like_cpp(p(99), Team::Alliance);
        let chosen_pid = dm_manual
            .try_form_proposal_with_picker_like_cpp(310, |_| pick_idx)
            .unwrap();
        assert_eq!(
            dm_manual.get_proposal(chosen_pid).unwrap().slot,
            expected_slot
        );
    }

    // Live `try_form_proposal` randomizes across eligible dungeons over repeated matches.
    let mut observed_slots = HashSet::new();
    for trial in 0..40 {
        let mut rm = LfgQueueManagerLikeCpp::default();
        let base = 1_000 + trial * 10;
        let _ = rm.join_lfg_for_team_like_cpp(
            p(base),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_TANK_LIKE_CPP,
            eligible.clone(),
            400,
        );
        let _ = rm.join_lfg_for_team_like_cpp(
            p(base + 1),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_HEALER_LIKE_CPP,
            eligible.clone(),
            401,
        );
        let _ = rm.join_lfg_for_team_like_cpp(
            p(base + 2),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            eligible.clone(),
            402,
        );
        let _ = rm.join_lfg_for_team_like_cpp(
            p(base + 3),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            eligible.clone(),
            403,
        );
        if let LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(pid),
            ..
        } = rm.join_lfg_for_team_like_cpp(
            p(base + 4),
            Team::Alliance,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            eligible.clone(),
            404,
        ) {
            observed_slots.insert(rm.get_proposal(pid).unwrap().slot);
        }
    }
    assert!(
        observed_slots.len() > 1,
        "expected randomized selection across eligible dungeons, only saw {observed_slots:?}"
    );
}

#[test]
fn boss_doors_lich_king_phase6_outro_and_related_creature_death_hooks_work_cleanly() {
    // 1. Instance boss door sync on spawn + IN_PROGRESS / FAIL / DONE transitions (ICC Lord Marrowgar).
    let icc_inst = 63_177;
    instance_script_clear_like_cpp(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, icc_inst);
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        icc_inst
    ));
    let mut map = Map::new(
        u32::from(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP),
        icc_inst,
        Default::default(),
        300_000,
    );
    let room_door_guid = ObjectGuid::create_gameobject_like_cpp(1, 631, 201_857, 7001);
    let exit_door_guid = ObjectGuid::create_gameobject_like_cpp(1, 631, 201_910, 7002);
    for (guid, entry) in [(room_door_guid, 201_857), (exit_door_guid, 201_910)] {
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(guid);
        go.world_mut().object_mut().set_entry(entry);
        go.world_mut().set_map(631, icc_inst).unwrap();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }
    assert_eq!(
        instance_script_sync_spawned_doors_on_map_like_cpp(
            &mut map,
            INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
            icc_inst
        ),
        2
    );
    // Initial: room door OpenWhenNotInProgress -> Active (0), exit door OpenWhenDone -> Ready (1).
    assert_eq!(
        map.get_typed_game_object(room_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    assert_eq!(
        map.get_typed_game_object(exit_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );
    // IN_PROGRESS closes room door.
    let _ = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        icc_inst,
        0,
        EncounterStateLikeCpp::InProgress,
    );
    assert_eq!(
        map.get_typed_game_object(room_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );
    // FAIL reopens room door; exit door remains closed.
    let _ = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        icc_inst,
        0,
        EncounterStateLikeCpp::Fail,
    );
    assert_eq!(
        map.get_typed_game_object(room_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    assert_eq!(
        map.get_typed_game_object(exit_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );
    // DONE opens exit door and leaves room door open.
    let _ = instance_script_set_boss_state_on_map_like_cpp(
        &mut map,
        INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
        icc_inst,
        0,
        EncounterStateLikeCpp::Done,
    );
    assert_eq!(
        map.get_typed_game_object(room_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    assert_eq!(
        map.get_typed_game_object(exit_door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );

    // 2. Lich King Phase 6 outro: blocks premature evade during Fury of Frostmourne, fires full
    //    outro sequence through Terenas Mass Resurrection, and completes cleanly on death!
    let reg = Mutex::new(ActiveBossEncounterRegistryLikeCpp::new());
    let lk_guid = ObjectGuid::create_creature_like_cpp(1, 631, NPC_THE_LICH_KING_LIKE_CPP, 11);
    assert!(
        engage_active_boss_encounter_like_cpp(
            &reg,
            INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP,
            icc_inst,
            lk_guid,
            NPC_THE_LICH_KING_LIKE_CPP,
            RaidDifficultyLikeCpp::Heroic25,
        )
        .is_some()
    );
    let _ = tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 1_000, 70);
    let _ = tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 62_000, 68);
    let _ = tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 1_000, 40);
    let _ = tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 62_000, 38);
    let p6_enter =
        tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 500, 10).unwrap();
    assert!(
        p6_enter
            .remaining_actions
            .contains(&BossEncounterActionLikeCpp::CastSpell {
                spell_id: SPELL_LK_FURY_OF_FROSTMOURNE_LIKE_CPP,
                target: BossSpellTargetLikeCpp::SelfUnit,
                triggered: true,
            })
    );
    // Evade is blocked while Phase 6 outro is running so Fury of Frostmourne does not soft-lock!
    assert!(evade_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid).is_none());
    assert_eq!(reg.lock().unwrap().len(), 1);

    let mut outro_spells = HashSet::new();
    for _ in 0..16 {
        let step =
            tick_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid, 10_000, 10).unwrap();
        for action in step.remaining_actions {
            if let BossEncounterActionLikeCpp::CastSpell { spell_id, .. } = action {
                outro_spells.insert(spell_id);
            }
        }
    }
    for expected_spell in [
        SPELL_LK_FURY_OF_FROSTMOURNE_NO_REZ_LIKE_CPP,
        SPELL_LK_RAISE_DEAD_LIKE_CPP,
        SPELL_LK_SUMMON_BROKEN_FROSTMOURNE_3_LIKE_CPP,
        SPELL_LK_SOUL_BARRAGE_LIKE_CPP,
        SPELL_LK_MASS_RESURRECTION_LIKE_CPP,
    ] {
        assert!(
            outro_spells.contains(&expected_spell),
            "missing Phase 6 outro spell {expected_spell}; saw {outro_spells:?}"
        );
    }
    let lk_die = die_active_boss_encounter_like_cpp(&reg, 631, icc_inst, lk_guid).unwrap();
    assert_eq!(
        lk_die.maps_to_persist,
        vec![INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP]
    );
    instance_script_clear_like_cpp(INSTANCE_MAP_ICECROWN_CITADEL_LIKE_CPP, icc_inst);

    // 3. Related creature death hooks: XT-002 Heart (33329) triggers Hard Mode; Novos Crystal Handlers drop shield.
    let uld_inst = 60_377;
    instance_script_clear_like_cpp(INSTANCE_MAP_ULDUAR_LIKE_CPP, uld_inst);
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_ULDUAR_LIKE_CPP,
        uld_inst
    ));
    let xt_guid =
        ObjectGuid::create_creature_like_cpp(1, 603, NPC_XT002_DECONSTRUCTOR_LIKE_CPP, 20);
    let heart_guid = ObjectGuid::create_creature_like_cpp(1, 603, 33_329, 21);
    let _ = engage_active_boss_encounter_like_cpp(
        &reg,
        INSTANCE_MAP_ULDUAR_LIKE_CPP,
        uld_inst,
        xt_guid,
        NPC_XT002_DECONSTRUCTOR_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal25,
    );
    let rel_xt = notify_related_creature_death_like_cpp(&reg, 603, uld_inst, heart_guid, 33_329);
    assert_eq!(rel_xt.len(), 1);
    assert!(rel_xt[0].1.remaining_actions.iter().any(|a| matches!(
        a,
        BossEncounterActionLikeCpp::CastSpell {
            spell_id: 65_737,
            ..
        }
    )));
    instance_script_clear_like_cpp(INSTANCE_MAP_ULDUAR_LIKE_CPP, uld_inst);

    let dtk_inst = 60_077;
    instance_script_clear_like_cpp(INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP, dtk_inst);
    assert!(instance_script_register_for_map_like_cpp(
        INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
        dtk_inst
    ));
    let novos_guid = ObjectGuid::create_creature_like_cpp(1, 600, NPC_NOVOS_LIKE_CPP, 30);
    let handler_guid = ObjectGuid::create_creature_like_cpp(1, 600, 26_627, 31);
    let _ = engage_active_boss_encounter_like_cpp(
        &reg,
        INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP,
        dtk_inst,
        novos_guid,
        NPC_NOVOS_LIKE_CPP,
        RaidDifficultyLikeCpp::Heroic10,
    );
    for _ in 0..3 {
        assert!(
            notify_related_creature_death_like_cpp(&reg, 600, dtk_inst, handler_guid, 26_627)
                .is_empty()
        );
    }
    let novos_p2 =
        notify_related_creature_death_like_cpp(&reg, 600, dtk_inst, handler_guid, 26_627);
    assert_eq!(novos_p2.len(), 1);
    assert!(
        novos_p2[0]
            .1
            .remaining_actions
            .contains(&BossEncounterActionLikeCpp::EnterPhase { phase: 2 })
    );
    instance_script_clear_like_cpp(INSTANCE_MAP_DRAKTHARON_KEEP_LIKE_CPP, dtk_inst);
}
