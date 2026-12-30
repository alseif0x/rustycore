// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! lfg capability handler tests.

use super::*;

use crate::handlers::dungeon_finding::{
    LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP, LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP,
    LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP,
};
use crate::handlers::test_support::session_helpers::df_get_system_info;
use crate::handlers::test_support::session_helpers::set_loaded_identity;
use wow_world_instances::lfg_compatibility::{
    LFG_LOCKSTATUS_TOO_HIGH_LEVEL_LIKE_CPP, LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP,
};

#[tokio::test]
async fn df_get_system_info_player_sends_empty_player_info_like_cpp_without_lfg_mgr() {
    let (mut session, send_rx) = make_session();
    let mut request = WorldPacket::new_empty();
    request.write_bit(true); // Player
    request.write_bit(false); // PartyIndex.HasValue
    request.flush_bits();

    df_get_system_info(&mut session, request).await;

    let bytes = send_rx.try_recv().expect("LFG player info packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgPlayerInfo as u16
    );

    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 0); // Dungeon.Count
    assert!(!pkt.has_bit().unwrap()); // BlackList.PlayerGuid.HasValue
    assert_eq!(pkt.read_uint32().unwrap(), 0); // BlackList.Slot.Count
}

#[test]
fn lfg_lock_status_applies_access_requirement_order_like_cpp() {
    let (mut session, _send_rx) = make_session();
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    let dungeon = wow_data::LfgDungeonDataLikeCpp {
        id: 205,
        name: "Utgarde Pinnacle".to_string(),
        map: 575,
        type_id: wow_data::LFG_TYPE_DUNGEON_LIKE_CPP,
        expansion: 2,
        group: 5,
        min_level: 80,
        max_level: 83,
        difficulty: 2,
        seasonal: false,
        x: 0.0,
        y: 0.0,
        z: 0.0,
        o: 0.0,
        required_item_level: 0,
        final_dungeon_encounter_id: 0,
    };

    let install_requirement =
        |session: &mut crate::session::WorldSession,
         requirement: wow_data::AccessRequirementLikeCpp| {
            session.set_access_requirement_store(Arc::new(
                wow_data::AccessRequirementStoreLikeCpp::from_entries_like_cpp([requirement]),
            ));
        };

    install_requirement(
        &mut session,
        wow_data::AccessRequirementLikeCpp {
            map_id: dungeon.map,
            difficulty: dungeon.difficulty,
            level_min: 0,
            level_max: 0,
            item: 0,
            item2: 0,
            quest_done_a: 0,
            quest_done_h: 0,
            completed_achievement: 9001,
            quest_failed_text: String::new(),
        },
    );
    assert_eq!(
        wow_world_social::lfg_lock_status_like_cpp(&session, &dungeon, 80, 2),
        Some(LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP)
    );

    session
        .fixtures
        .collections
        .represented_completed_achievements_like_cpp
        .insert(9001);
    install_requirement(
        &mut session,
        wow_data::AccessRequirementLikeCpp {
            map_id: dungeon.map,
            difficulty: dungeon.difficulty,
            level_min: 0,
            level_max: 0,
            item: 0,
            item2: 0,
            quest_done_a: 42,
            quest_done_h: 0,
            completed_achievement: 0,
            quest_failed_text: String::new(),
        },
    );
    assert_eq!(
        wow_world_social::lfg_lock_status_like_cpp(&session, &dungeon, 80, 2),
        Some(LFG_LOCKSTATUS_QUEST_NOT_COMPLETED_LIKE_CPP)
    );

    session
        .quest_state
        .fixture_set_rewarded_quest_like_cpp(42, true);
    install_requirement(
        &mut session,
        wow_data::AccessRequirementLikeCpp {
            map_id: dungeon.map,
            difficulty: dungeon.difficulty,
            level_min: 0,
            level_max: 0,
            item: 6948,
            item2: 0,
            quest_done_a: 0,
            quest_done_h: 0,
            completed_achievement: 0,
            quest_failed_text: String::new(),
        },
    );
    assert_eq!(
        wow_world_social::lfg_lock_status_like_cpp(&session, &dungeon, 80, 2),
        Some(LFG_LOCKSTATUS_MISSING_ITEM_LIKE_CPP)
    );
}

#[test]
fn lfg_reward_uses_other_quest_when_df_first_quest_on_cooldown_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let mut first = quest_template(24_710);
    first.special_flags = QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP;
    first.reward_currencies[0] = 341;
    first.reward_currency_amounts[0] = 2;
    let mut other = quest_template(24_711);
    other.reward_currencies[0] = 301;
    other.reward_currency_amounts[0] = 5;
    session.set_quest_store(Arc::new(QuestStore::from_quests_like_cpp([
        first.clone(),
        other.clone(),
    ])));
    session
        .quest_state
        .fixture_set_df_quest_like_cpp(first.id, true);

    let mut info =
        wow_packet::packets::misc::LfgPlayerDungeonInfo::random_dungeon_like_cpp(100_663_552);
    wow_world_social::populate_lfg_player_dungeon_reward_like_cpp(
        &session,
        &mut info,
        &wow_data::LfgDungeonRewardLikeCpp {
            max_level: 80,
            first_quest_id: first.id,
            other_quest_id: other.id,
        },
    );

    assert!(!info.first_reward);
    assert_eq!(info.rewards.currency.len(), 1);
    assert_eq!(info.rewards.currency[0].currency_id, 301);
    assert_eq!(info.rewards.currency[0].quantity, 5);
}

#[test]
fn lfg_reward_uses_first_df_quest_when_not_on_cooldown_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let mut first = quest_template(24_788);
    first.special_flags = QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP | 0x1;
    first.reward_currencies[0] = 341;
    first.reward_currency_amounts[0] = 2;
    let mut other = quest_template(24_789);
    other.special_flags = 0x1;
    other.reward_currencies[0] = 301;
    other.reward_currency_amounts[0] = 2;
    session.set_quest_store(Arc::new(QuestStore::from_quests_like_cpp([
        first.clone(),
        other,
    ])));

    let mut info =
        wow_packet::packets::misc::LfgPlayerDungeonInfo::random_dungeon_like_cpp(100_663_558);
    wow_world_social::populate_lfg_player_dungeon_reward_like_cpp(
        &session,
        &mut info,
        &wow_data::LfgDungeonRewardLikeCpp {
            max_level: 80,
            first_quest_id: first.id,
            other_quest_id: 24_789,
        },
    );

    assert!(info.first_reward);
    assert_eq!(info.rewards.currency.len(), 1);
    assert_eq!(info.rewards.currency[0].currency_id, 341);
    assert_eq!(info.rewards.currency[0].quantity, 2);
}

#[tokio::test]
async fn df_get_system_info_party_without_group_is_silent_like_cpp() {
    let (mut session, send_rx) = make_session();
    let mut request = WorldPacket::new_empty();
    request.write_bit(false); // Player
    request.write_bit(false); // PartyIndex.HasValue
    request.flush_bits();

    df_get_system_info(&mut session, request).await;

    assert!(send_rx.try_recv().is_err());
}

#[test]
fn lfg_player_lock_info_emits_random_level_and_gear_locks_and_ignores_map_zero_like_cpp() {
    let (mut session, _send_rx) = make_session();
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);

    let random_entry =
        |id: u32, min_level: u8, max_level: u16, expansion_level: u8, group_id: u8| {
            wow_data::LfgDungeonsEntry {
                id,
                name: format!("Random_{id}"),
                description: String::new(),
                min_level,
                max_level,
                type_id: wow_data::LFG_TYPE_RANDOM_LIKE_CPP,
                subtype: 1,
                faction: -1,
                icon_texture_file_id: 0,
                rewards_bg_texture_file_id: 0,
                popup_bg_texture_file_id: 0,
                expansion_level,
                map_id: -1,
                difficulty_id: 0,
                min_gear: 0.0,
                group_id,
                order_index: 0,
                required_player_condition_id: 0,
                target_level: max_level.min(80) as u8,
                target_level_min: min_level,
                target_level_max: max_level,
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
                flags: [3, 0],
            }
        };
    let template_row =
        |dungeon_id: u32, required_item_level: u16| wow_data::LfgDungeonTemplateRowLikeCpp {
            dungeon_id,
            position_x: 0.0,
            position_y: 0.0,
            position_z: 0.0,
            orientation: 0.0,
            required_item_level,
        };

    let db2 = wow_data::LfgDungeonsStore::from_entries([
        random_entry(258, 15, 58, 0, 1),    // Classic
        random_entry(259, 59, 68, 1, 2),    // BC Normal
        random_entry(260, 70, 73, 1, 3),    // BC Heroic
        random_entry(261, 69, 80, 2, 4),    // LK Normal (ilvl 0)
        random_entry(262, 80, 83, 2, 5),    // LK Heroic (ilvl 180)
        random_entry(2485, 80, 83, 2, 176), // Alpha (ilvl 187)
        random_entry(2470, 80, 83, 2, 175), // Beta (ilvl 200)
        random_entry(2447, 80, 83, 2, 174), // Gamma (ilvl 210)
    ]);
    let store = wow_data::LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &MapDifficultyStore::from_entries([]),
        [
            template_row(262, 180),
            template_row(2485, 187),
            template_row(2470, 200),
            template_row(2447, 210),
        ],
        [],
        &QuestStore::default(),
    )
    .store;

    // Map 0 (Eastern Kingdoms) has both DISABLE_TYPE_MAP and an access_requirement; random
    // dungeons (`MapID = -1` aliased to `0`) must ignore both.
    let map_store = Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]));
    let (disable_mgr, disable_report) = wow_data::DisableMgrLikeCpp::from_rows_like_cpp(
        [wow_data::DisableDbRowLikeCpp {
            source_type: wow_data::DISABLE_TYPE_MAP,
            entry: 0,
            flags: 0,
            params_0: String::new(),
            params_1: String::new(),
        }],
        wow_data::DisableMgrRefsLikeCpp {
            map_store: Some(&map_store),
            ..Default::default()
        },
    );
    assert_eq!(disable_report.loaded_count, 1);
    session.set_map_store(map_store);
    session.set_disable_mgr(Arc::new(disable_mgr));
    session.set_access_requirement_store(Arc::new(
        wow_data::AccessRequirementStoreLikeCpp::from_entries_like_cpp([
            wow_data::AccessRequirementLikeCpp {
                map_id: 0,
                difficulty: 0,
                level_min: 0,
                level_max: 0,
                item: 0,
                item2: 0,
                quest_done_a: 0,
                quest_done_h: 0,
                completed_achievement: 9001,
                quest_failed_text: String::new(),
            },
        ]),
    ));

    let info = wow_world_social::lfg_player_lock_info_like_cpp(&session, &store)
        .expect("level 80 player lock info");
    let slot_of = |id: u32| store.get(id).unwrap().entry_like_cpp();
    let by_slot: HashMap<u32, (u32, i32, i32)> = info
        .blacklist
        .slots
        .iter()
        .map(|entry| {
            (
                entry.slot,
                (entry.reason, entry.sub_reason1, entry.sub_reason2),
            )
        })
        .collect();
    let dungeon_slots: HashSet<u32> = info.dungeons.iter().map(|d| d.slot).collect();

    for id in [258, 259, 260] {
        assert_eq!(
            by_slot.get(&slot_of(id)).map(|&(reason, _, _)| reason),
            Some(LFG_LOCKSTATUS_TOO_HIGH_LEVEL_LIKE_CPP),
            "out-of-level random {id} must emit TOO_HIGH_LEVEL"
        );
        assert!(
            !dungeon_slots.contains(&slot_of(id)),
            "out-of-level random {id} must be excluded from dungeons"
        );
    }

    for (id, req_ilvl) in [(262, 180), (2485, 187), (2470, 200), (2447, 210)] {
        assert_eq!(
            by_slot.get(&slot_of(id)),
            Some(&(LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP, req_ilvl, 0)),
            "gear-gated random {id} must emit TOO_LOW_GEAR_SCORE with sub_reason1={req_ilvl}"
        );
    }

    assert!(
        !by_slot.contains_key(&slot_of(261)),
        "LK Normal (261, ilvl 0) must not be locked by Map 0 disables or access_requirement"
    );
    assert!(dungeon_slots.contains(&slot_of(261)));

    // Random dungeons are also exempt from known-map checks when Map 0 is absent from MapStore.
    session.set_map_store(Arc::new(MapStore::from_entries([])));
    let info_without_map_zero = wow_world_social::lfg_player_lock_info_like_cpp(&session, &store)
        .expect("lock info without map 0");
    assert_eq!(info_without_map_zero.blacklist.slots, info.blacklist.slots);
}
