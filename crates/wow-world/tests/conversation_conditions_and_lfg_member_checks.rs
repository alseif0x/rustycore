// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.123 integration tests:
//! 1. `CONDITION_SOURCE_TYPE_CONVERSATION_LINE` (`29`) remaining snapshot fields:
//!    uninitialized `Faction.db2` base standings, `can_be_game_master`, `battle_pet_counts`,
//!    and lazy `PlayerCondition.db2` evaluation.
//! 2. LFG 9-step remote-member `GetCompatibleDungeons` evaluation (`DisableMgr`, `InstanceLock`,
//!    level, seasonal, ilvl, `AccessRequirement` achievement/quest/item), `PlayerRegistry`
//!    directory snapshots (15-slot `avg_item_level`, auras `71041`/`71328`/`9454`), and mixed
//!    Random + Specific per-player `GetSelectedDungeons` matchmaking & reward gating.

use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::Team;
use wow_constants::conditions::{ConditionSourceType, ConditionType};
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::{FactionEntry, FactionStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
};
use wow_data::{
    AccessRequirementRowLikeCpp, AccessRequirementStoreLikeCpp, Condition,
    ConditionEntriesByTypeStore, DISABLE_TYPE_LFG_MAP, DISABLE_TYPE_MAP, DisableDbRowLikeCpp,
    DisableMgrLikeCpp, DisableMgrRefsLikeCpp, ItemRandomPropertyTemplateEntry, ItemStatsStore,
    LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonRewardLikeCpp,
    LfgDungeonRewardRowLikeCpp, LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp,
    LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
    PlayerConditionEntry, PlayerConditionStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, MapObjectRecord, Player, PlayerAchievementRecord, PlayerInventoryItem,
};
use wow_map::{Map, MapManager};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    ConversationLineConditionExtrasLikeCpp,
    is_conversation_line_condition_met_for_player_with_extras_like_cpp,
};
use wow_world_instances::lfg_compatibility::{
    LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP, LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP,
    LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP, LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP,
    LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP, LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP,
    LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP, LfgMemberLockSnapshotLikeCpp,
    evaluate_member_locked_dungeons_like_cpp, get_compatible_dungeons_like_cpp,
};
use wow_world_instances::lfg_manager::{
    LFG_PROPOSAL_SUCCESS_LIKE_CPP, LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP,
    LFG_ROLE_TANK_LIKE_CPP, LfgJoinOutcomeLikeCpp, LfgProposalOutcomeLikeCpp,
    LfgQueueManagerLikeCpp,
};
use wow_world_instances::{
    LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP, on_dungeon_encounter_done_on_map_like_cpp,
};

fn lfg_entry(
    id: u32,
    type_id: u8,
    map_id: i16,
    difficulty_id: u8,
    group_id: u8,
    min_gear: f32,
    final_encounter_id: u16,
) -> LfgDungeonsEntry {
    LfgDungeonsEntry {
        id,
        name: format!("Dungeon {id}"),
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
        difficulty_id,
        min_gear,
        group_id,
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
    }
}

#[test]
fn conversation_line_conditions_evaluate_base_reputation_gm_battle_pets_and_player_condition() {
    let mut player = Player::new(Some(1), false);
    let guid = ObjectGuid::create_player(1, 123_001);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().set_race(1); // Human (Alliance, mask 1 << 0 = 1)
    player.unit_mut().set_class(1); // Warrior (class_mask = 1 << 0 = 1)
    player.unit_mut().set_level(80);
    // Deliberately leave `player.reputation` empty -> must resolve Stormwind (72) from Faction.db2 base!

    let factions = FactionStore::from_entries([FactionEntry {
        id: 72,
        reputation_race_mask: [1, 2, 0, 0], // Human -> slot 0 (+3000 Friendly), Orc -> slot 1 (-3000 Hostile)
        reputation_index: 1,
        parent_faction_id: 0,
        friendship_rep_id: 0,
        flags: 0,
        paragon_faction_id: 0,
        renown_faction_id: 0,
        renown_currency_id: 0,
        reputation_class_mask: [0; 4],
        reputation_flags: [0; 4],
        reputation_base: [3000, -3000, 0, 0],
        reputation_max: [42_999; 4],
        parent_faction_mod: [0.0; 2],
        parent_faction_cap: [0; 2],
    }]);

    // PlayerCondition 5001 requires Warrior class_mask (1) and Stormwind Friendly+ (rank 4).
    let mut pc_entry = PlayerConditionEntry::default();
    pc_entry.id = 5001;
    pc_entry.class_mask = 1;
    pc_entry.min_faction_id = [72, 0, 0];
    pc_entry.min_reputation = [4, 0, 0];
    let player_conditions = PlayerConditionStore::from_entries([pc_entry]);

    let conditions = ConditionEntriesByTypeStore::from_conditions_like_cpp([
        // Line 101: uninitialized Faction 72 must be Friendly (rank bit 1 << 4 = 16).
        Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: 101,
            condition_type: ConditionType::ReputationRank,
            condition_value1: 72,
            condition_value2: 1 << 4,
            ..Default::default()
        },
        // Line 102: CONDITION_GAMEMASTER (value1 = 1 -> CAN_BE_GM checks `can_be_game_master`).
        Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: 102,
            condition_type: ConditionType::GameMaster,
            condition_value1: 1,
            ..Default::default()
        },
        // Line 103: CONDITION_BATTLE_PET_COUNT (species 42, count == 2, comparision_type = 0 Equal).
        Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: 103,
            condition_type: ConditionType::BattlePetCount,
            condition_value1: 42,
            condition_value2: 2,
            condition_value3: 0,
            ..Default::default()
        },
        // Line 104: CONDITION_PLAYER_CONDITION -> PlayerCondition 5001.
        Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: 104,
            condition_type: ConditionType::PlayerCondition,
            condition_value1: 5001,
            ..Default::default()
        },
    ]);

    let pet_counts = [(42_u32, 2_u32)];
    let full_extras = ConversationLineConditionExtrasLikeCpp {
        can_be_game_master: true,
        active_expansion: 2,
        server_expansion: 2,
        battle_pet_counts: &pet_counts,
        faction_store: Some(&factions),
        player_condition_store: Some(&player_conditions),
    };
    assert!(
        is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            101,
            &player,
            None,
            full_extras
        )
    );
    assert!(
        is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            102,
            &player,
            None,
            full_extras
        )
    );
    assert!(
        is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            103,
            &player,
            None,
            full_extras
        )
    );
    assert!(
        is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            104,
            &player,
            None,
            full_extras
        )
    );

    // Negative cases: non-GM, wrong battle-pet count, Horde race (Hostile base rep -> fails 101 & 104).
    let non_gm_extras = ConversationLineConditionExtrasLikeCpp {
        can_be_game_master: false,
        battle_pet_counts: &[(42, 1)],
        ..full_extras
    };
    assert!(
        !is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            102,
            &player,
            None,
            non_gm_extras
        )
    );
    assert!(
        !is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            103,
            &player,
            None,
            non_gm_extras
        )
    );
    player.unit_mut().set_race(2); // Orc -> base standing -3000 (Hostile)
    assert!(
        !is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            101,
            &player,
            None,
            full_extras
        )
    );
    assert!(
        !is_conversation_line_condition_met_for_player_with_extras_like_cpp(
            Some(&conditions),
            None,
            None,
            104,
            &player,
            None,
            full_extras
        )
    );
}

#[test]
fn lfg_directory_snapshot_and_nine_step_remote_member_checks_enforce_all_cpp_gates() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_guid = ObjectGuid::create_player(1, 123_100);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(571, 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player.unit_mut().world_mut().set_map(571, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(1.0, 2.0, 3.0, 0.0));
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1000);
        player.unit_mut().set_health(1000);
        // Equip 15 slots (head=0 -> ilvl 200; tabard=18 ilvl 999 MUST be excluded by C++ 15-slot rule).
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.inventory_items_mut().insert(
            0,
            PlayerInventoryItem {
                guid: ObjectGuid::create_item(1, 1),
                entry_id: 40_001,
                db_guid: 1,
                inventory_type: Some(1),
            },
        );
        inv.inventory_items_mut().insert(
            18,
            PlayerInventoryItem {
                guid: ObjectGuid::create_item(1, 2),
                entry_id: 40_999,
                db_guid: 2,
                inventory_type: Some(19),
            },
        );
        player
            .gameplay_state_mut()
            .achievements
            .push(PlayerAchievementRecord {
                achievement_id: 4_530,
                completed_at: None,
            });
        player
            .gameplay_state_mut()
            .quests
            .set_rewarded_like_cpp(24_500, true);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: 71_041, // LFG_SPELL_DUNGEON_DESERTER
                difficulty_id: 0,
                caster_guid: p_guid,
                slot: 0,
                duration_total: 1_800_000,
                duration_remaining: 1_800_000,
                stack_count: 1,
                aura_flags: 1,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(p_guid).unwrap()
    };
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        p_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "RemoteMage",
                123_100,
                0,
                0,
                1,
                8,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 571,
                instance_id: 0,
                position: Position::new(1.0, 2.0, 3.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let item_stats = ItemStatsStore::from_random_property_templates([
        (
            40_001,
            ItemRandomPropertyTemplateEntry {
                item_level: 300,
                quality: 4,
                inventory_type: 1,
            },
        ),
        (
            40_999,
            ItemRandomPropertyTemplateEntry {
                item_level: 999,
                quality: 4,
                inventory_type: 19,
            },
        ),
    ]);
    let snap = registry
        .lfg_member_directory_snapshot_like_cpp(p_guid, Some(&item_stats), None)
        .expect("connected snapshot");
    // 300 / 15 == 20.0 (tabard slot 18 with ilvl 999 excluded per Player.cpp:27917!).
    assert!((snap.avg_item_level - 20.0).abs() < 1e-4);
    assert!(snap.has_deserter_aura);
    assert!(snap.achievements.contains(&4_530));
    assert!(snap.rewarded_quests.contains(&24_500));
    assert!(snap.item_ids.contains(&40_001));

    // Evaluate all 9 GetLockedDungeons gates across 6 dungeons for a remote member.
    let db2 = LfgDungeonsStore::from_entries([
        lfg_entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574, 2, 1, 200.0, 0), // ilvl gate
        lfg_entry(243, LFG_TYPE_HEROIC_LIKE_CPP, 576, 2, 1, 0.0, 0),   // achievement gate
        lfg_entry(244, LFG_TYPE_HEROIC_LIKE_CPP, 595, 2, 1, 0.0, 0),   // quest gate
        lfg_entry(245, LFG_TYPE_HEROIC_LIKE_CPP, 600, 2, 1, 0.0, 0),   // item gate
        lfg_entry(246, LFG_TYPE_HEROIC_LIKE_CPP, 601, 2, 1, 0.0, 0),   // DISABLE_TYPE_MAP
        lfg_entry(247, LFG_TYPE_HEROIC_LIKE_CPP, 602, 2, 1, 0.0, 0),   // DISABLE_TYPE_LFG_MAP
    ]);
    let maps =
        MapStore::from_entries(
            [574, 576, 595, 600, 601, 602]
                .into_iter()
                .map(|id| MapEntry {
                    id,
                    instance_type: 1,
                    expansion_id: 2,
                    parent_map_id: -1,
                    cosmetic_parent_map_id: -1,
                    flags1: 0,
                    flags2: 0,
                }),
        );
    let diffs = MapDifficultyStore::from_entries(
        [574, 576, 595, 600, 601, 602]
            .into_iter()
            .enumerate()
            .map(|(i, map_id)| MapDifficultyEntry {
                id: (i + 1) as u32,
                message: String::new(),
                map_id,
                difficulty_id: 2,
                lock_id: 0,
                reset_interval: 1,
                max_players: 5,
                flags: 0,
            }),
    );
    let lfg_store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &diffs,
        [LfgDungeonTemplateRowLikeCpp {
            dungeon_id: 242,
            position_x: 0.0,
            position_y: 0.0,
            position_z: 0.0,
            orientation: 0.0,
            required_item_level: 200,
        }],
        [],
        &QuestStore::default(),
    )
    .store;
    let (disable_mgr, _) = DisableMgrLikeCpp::from_rows_like_cpp(
        [
            DisableDbRowLikeCpp {
                source_type: DISABLE_TYPE_MAP,
                entry: 601,
                flags: 0x02, // MAP_DISABLE_HEROIC
                params_0: String::new(),
                params_1: String::new(),
            },
            DisableDbRowLikeCpp {
                source_type: DISABLE_TYPE_LFG_MAP,
                entry: 602,
                flags: 0x02,
                params_0: String::new(),
                params_1: String::new(),
            },
        ],
        DisableMgrRefsLikeCpp {
            map_store: Some(&maps),
            ..Default::default()
        },
    );
    let ar_store = AccessRequirementStoreLikeCpp::from_rows_like_cpp(
        [
            AccessRequirementRowLikeCpp {
                map_id: 576,
                difficulty: 2,
                level_min: 0,
                level_max: 0,
                item: 0,
                item2: 0,
                quest_done_a: 0,
                quest_done_h: 0,
                completed_achievement: 9_999,
                quest_failed_text: String::new(),
            },
            AccessRequirementRowLikeCpp {
                map_id: 595,
                difficulty: 2,
                level_min: 0,
                level_max: 0,
                item: 0,
                item2: 0,
                quest_done_a: 8_888,
                quest_done_h: 0,
                completed_achievement: 0,
                quest_failed_text: String::new(),
            },
            AccessRequirementRowLikeCpp {
                map_id: 600,
                difficulty: 2,
                level_min: 0,
                level_max: 0,
                item: 7_777,
                item2: 0,
                quest_done_a: 0,
                quest_done_h: 0,
                completed_achievement: 0,
                quest_failed_text: String::new(),
            },
        ],
        |_| true,
        |_, _| true,
        |_| true,
        |_| true,
        |_| true,
    )
    .store;

    let remote_member = LfgMemberLockSnapshotLikeCpp {
        guid: p_guid,
        name: "RemoteMage".into(),
        expansion: 2,
        level: 80,
        team: Team::Alliance,
        can_join_dungeon_finder: true,
        map_id: 571,
        area_id: 0,
        in_battleground_or_arena: false,
        has_deserter_aura: false,
        has_cooldown_aura: false,
        has_freeze_aura: false,
        avg_item_level: 150.0,
        achievements: HashSet::new(),
        rewarded_quests: HashSet::new(),
        item_ids: HashSet::new(),
    };
    let locks = evaluate_member_locked_dungeons_like_cpp(
        &remote_member,
        &[242, 243, 244, 245, 246, 247],
        &lfg_store,
        Some(&maps),
        Some(&disable_mgr),
        Some(&ar_store),
        |_| true,
        |_, _| false,
    );
    let status_map: std::collections::HashMap<u32, u32> = locks
        .iter()
        .map(|(id, info)| (*id, info.lock_status))
        .collect();
    assert_eq!(
        status_map.get(&242),
        Some(&LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP)
    );
    assert_eq!(
        status_map.get(&243),
        Some(&LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP)
    );
    assert_eq!(
        status_map.get(&244),
        Some(&LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP)
    );
    assert_eq!(
        status_map.get(&245),
        Some(&LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP)
    );
    assert_eq!(
        status_map.get(&246),
        Some(&LFG_LOCKSTATUS_NOT_IN_SEASON_LIKE_CPP)
    );
    assert_eq!(
        status_map.get(&247),
        Some(&LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP)
    );

    // Low-level remote member blocks party join via `get_compatible_dungeons_like_cpp`.
    let low_lvl_member = LfgMemberLockSnapshotLikeCpp {
        level: 70,
        ..remote_member
    };
    let mut dungeons = BTreeSet::from([242]);
    let (party_locks, missing_names) = get_compatible_dungeons_like_cpp(
        &mut dungeons,
        &[p_guid],
        false,
        |_| {
            evaluate_member_locked_dungeons_like_cpp(
                &low_lvl_member,
                &[242],
                &lfg_store,
                Some(&maps),
                None,
                None,
                |_| true,
                |_, _| false,
            )
        },
        |_, _| None,
        |_| "RemoteMage".into(),
    );
    assert!(dungeons.is_empty());
    assert_eq!(missing_names, vec!["RemoteMage"]);
    assert_eq!(
        party_locks[&p_guid][&242].lock_status,
        LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP
    );
}

#[test]
fn lfg_mixed_random_and_specific_group_matches_and_rewards_only_random_participants() {
    let q_first = QuestTemplate {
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
        reward_bonus_money: 100_000,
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
    let quest_store = QuestStore::from_template_rows_like_cpp(vec![q_first]);

    let db2 = LfgDungeonsStore::from_entries([
        lfg_entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574, 2, 1, 0.0, 2024),
        lfg_entry(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 2, 1, 0.0, 0),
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

    let mut mgr = LfgQueueManagerLikeCpp::default();
    let p_rand_tank = ObjectGuid::create_player(1, 123_201);
    let p_rand_heal = ObjectGuid::create_player(1, 123_202);
    let p_spec_1 = ObjectGuid::create_player(1, 123_203);
    let p_spec_2 = ObjectGuid::create_player(1, 123_204);
    let p_spec_3 = ObjectGuid::create_player(1, 123_205);

    // 2 Random Heroic (selected = [262], expanded queue_slots = [242]) + 3 Specific ([242]).
    let _ = mgr.join_lfg_with_selected_dungeons_like_cpp(
        p_rand_tank,
        None,
        &[],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![242],
        vec![262],
        false,
        100,
    );
    let _ = mgr.join_lfg_with_selected_dungeons_like_cpp(
        p_rand_heal,
        None,
        &[],
        LFG_ROLE_HEALER_LIKE_CPP,
        vec![242],
        vec![262],
        false,
        101,
    );
    let _ = mgr.join_lfg_with_selected_dungeons_like_cpp(
        p_spec_1,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![242],
        vec![242],
        false,
        102,
    );
    let _ = mgr.join_lfg_with_selected_dungeons_like_cpp(
        p_spec_2,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![242],
        vec![242],
        false,
        103,
    );
    let last = mgr.join_lfg_with_selected_dungeons_like_cpp(
        p_spec_3,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![242],
        vec![242],
        false,
        104,
    );
    let proposal_id = match last {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(id),
            slots,
            ..
        } => {
            assert_eq!(slots, vec![242]);
            id
        }
        other => panic!("expected mixed Random+Specific proposal match, got {other:?}"),
    };

    // Per-player GetSelectedRandomDungeon returns Some(262) ONLY for Random-queued players.
    assert_eq!(
        mgr.get_selected_random_dungeon_like_cpp(p_rand_tank, &lfg_store),
        Some(262)
    );
    assert_eq!(
        mgr.get_selected_random_dungeon_like_cpp(p_rand_heal, &lfg_store),
        Some(262)
    );
    assert_eq!(
        mgr.get_selected_random_dungeon_like_cpp(p_spec_1, &lfg_store),
        None
    );

    // All 5 accept -> start_run_for_accepted_proposal_with_picker_like_cpp preserves per-player selections.
    let mut final_players = Vec::new();
    let mut final_slot = 0;
    for g in [p_rand_tank, p_rand_heal, p_spec_1, p_spec_2, p_spec_3] {
        if let LfgProposalOutcomeLikeCpp::Updated {
            slot,
            state,
            players,
            ..
        } = mgr.update_proposal(proposal_id, g, true)
            && state == LFG_PROPOSAL_SUCCESS_LIKE_CPP
        {
            final_slot = slot;
            final_players = players;
        }
    }
    assert_eq!(final_slot, 242);
    let group_guid = mgr
        .start_run_for_accepted_proposal_with_picker_like_cpp(
            final_slot,
            &final_players,
            &lfg_store,
            |_| 0,
        )
        .expect("run started");

    // Spawn all 5 players on Utgarde Keep Heroic (574), give p_rand_tank & p_spec_1 cooldown aura 71328.
    let mut map = Map::new(574, 123_200, Default::default(), 300_000);
    for g in [p_rand_tank, p_rand_heal, p_spec_1, p_spec_2, p_spec_3] {
        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(g);
        p.unit_mut().world_mut().set_map(574, 123_200).unwrap();
        p.unit_mut().set_level(80);
        if g == p_rand_tank || g == p_spec_1 {
            p.unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                    spell_id: LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP as i32,
                    difficulty_id: 0,
                    caster_guid: g,
                    slot: 0,
                    duration_total: 900_000,
                    duration_remaining: 900_000,
                    stack_count: 1,
                    aura_flags: 1,
                    effect_mask: 1,
                    aura_interrupt_flags: 0,
                    aura_interrupt_flags2: 0,
                    represented_effect: None,
                    represented_amount: 0,
                    represented_effect_amounts: Vec::new(),
                    represented_misc_value: None,
                    represented_multiplier: 1.0,
                    applied_at: Instant::now(),
                });
        }
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
    }

    let mut rewarded_guids = Vec::new();
    let outcome = on_dungeon_encounter_done_on_map_like_cpp(
        &mut map,
        &mut mgr,
        &lfg_store,
        &quest_store,
        None,
        None,
        group_guid,
        &[2024],
        80,
        1_700_000_000,
        |guid, _bytes| {
            rewarded_guids.push(guid);
            true
        },
    );
    assert!(outcome.matched_final_encounter);
    assert_eq!(outcome.packets_delivered, 2);
    assert_eq!(rewarded_guids, vec![p_rand_tank, p_rand_heal]);
    // Both Random players got bonus gold; all 3 Specific players got 0 gold, while cooldown 71328 cleared on p_spec_1!
    assert_eq!(map.get_typed_player(p_rand_tank).unwrap().money(), 100_000);
    assert_eq!(map.get_typed_player(p_rand_heal).unwrap().money(), 100_000);
    assert_eq!(map.get_typed_player(p_spec_1).unwrap().money(), 0);
    assert_eq!(map.get_typed_player(p_spec_2).unwrap().money(), 0);
    assert_eq!(map.get_typed_player(p_spec_3).unwrap().money(), 0);
    assert!(
        map.get_typed_player(p_spec_1)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .is_empty()
    );
}
