//! Session-free quest query, packet decode, and POI store rule tests moved
//! from `wow-world` (`handlers/quest_tests/{creature,quest_1}.rs`) under #1441 T1.

use crate::quest_query_handlers::{
    quest_giver_creature_id_from_source_like_cpp,
    represented_quest_completion_npc_response_like_cpp,
};
use crate::quest_session::{
    build_quest_poi_store_like_cpp, read_quest_giver_accept_quest_like_cpp,
    read_quest_giver_query_quest_like_cpp,
};
use wow_core::{ObjectGuid, guid::HighGuid};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_packet::WorldPacket;
use wow_persistence::{QuestPoiBlobLoadRowLikeCpp, QuestPoiPointLoadRowLikeCpp};

fn creature_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, entry, counter)
}

fn gameobject_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, entry, counter)
}

fn quest_giver_cmsg_packet(guid: ObjectGuid, quest_id: u32, bit_byte: u8) -> WorldPacket {
    let mut packet = WorldPacket::new_empty();
    packet.write_packed_guid(&guid);
    packet.write_uint32(quest_id);
    packet.write_uint8(bit_byte);
    packet.reset_read();
    packet
}

fn quest_template(id: u32) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 1,
        quest_max_scaling_level: 0,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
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
        expansion: 0,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 0,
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

fn store_with_quests(ids: &[u32]) -> QuestStore {
    QuestStore::from_quests_like_cpp(ids.iter().copied().map(quest_template))
}

fn quest_poi_blob_row_like_cpp(quest_id: i32, idx1: i32) -> QuestPoiBlobLoadRowLikeCpp {
    QuestPoiBlobLoadRowLikeCpp {
        quest_id,
        blob_index: 1,
        idx1,
        objective_index: -1,
        quest_objective_id: 2,
        quest_object_id: 3,
        map_id: 571,
        ui_map_id: 486,
        priority: 4,
        flags: 5,
        world_effect_id: 6,
        player_condition_id: 7,
        navigation_player_condition_id: 8,
        spawn_tracking_id: 9,
        always_allow_merging_blobs: false,
    }
}

#[test]
fn quest_giver_creature_id_is_zero_for_gameobject_sources_like_cpp() {
    assert_eq!(
        quest_giver_creature_id_from_source_like_cpp(creature_guid(15513, 27)),
        15513
    );
    assert_eq!(
        quest_giver_creature_id_from_source_like_cpp(gameobject_guid(180516, 301)),
        0
    );
}

#[test]
fn query_quest_completion_builds_creature_then_masked_go_entries_like_cpp() {
    let mut store = store_with_quests(&[77]);
    store.ender_quests.entry(1234).or_default().push(77);
    store.ender_quests.entry(12).or_default().push(77);
    store
        .gameobject_ender_quests
        .entry(0x5678)
        .or_default()
        .push(77);

    let response = represented_quest_completion_npc_response_like_cpp(&store, &[77]);

    assert_eq!(response.len(), 1);
    assert_eq!(response[0].quest_id, 77);
    assert_eq!(response[0].npcs, vec![12, 1234, 0x8000_5678u32 as i32]);
}

#[test]
fn query_quest_completion_skips_negative_missing_and_oversized_creature_entries_like_cpp() {
    let mut store = store_with_quests(&[5]);
    store
        .ender_quests
        .entry(i32::MAX as u32 + 1)
        .or_default()
        .push(5);
    store
        .gameobject_ender_quests
        .entry(u32::MAX)
        .or_default()
        .push(5);

    let response = represented_quest_completion_npc_response_like_cpp(&store, &[-1, 999, 5]);

    assert_eq!(response.len(), 1);
    assert_eq!(response[0].quest_id, 5);
    assert_eq!(response[0].npcs, vec![-1]);
}

#[test]
fn quest_giver_query_quest_reads_respond_to_giver_as_bit_like_cpp() {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 123, 456);

    for (bit_byte, expected) in [(0x80, true), (0x00, false), (0x01, false)] {
        let mut packet = quest_giver_cmsg_packet(guid, 7001, bit_byte);
        let (parsed_guid, quest_id, respond_to_giver) =
            read_quest_giver_query_quest_like_cpp(&mut packet).unwrap();

        assert_eq!(parsed_guid, guid);
        assert_eq!(quest_id, 7001);
        assert_eq!(
            respond_to_giver, expected,
            "C++ ReadBit reads the high bit; byte {bit_byte:#04x} must not be treated as bool"
        );
    }
}

#[test]
fn quest_giver_accept_quest_reads_start_cheat_as_bit_like_cpp() {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 123, 456);

    for (bit_byte, expected) in [(0x80, true), (0x00, false), (0x01, false)] {
        let mut packet = quest_giver_cmsg_packet(guid, 7002, bit_byte);
        let (parsed_guid, quest_id, start_cheat) =
            read_quest_giver_accept_quest_like_cpp(&mut packet).unwrap();

        assert_eq!(parsed_guid, guid);
        assert_eq!(quest_id, 7002);
        assert_eq!(
            start_cheat, expected,
            "C++ ReadBit reads the high bit; byte {bit_byte:#04x} must not be treated as bool"
        );
    }
}

#[test]
fn quest_poi_typed_rows_join_points_and_skip_unknown_groups_like_cpp() {
    let store = build_quest_poi_store_like_cpp(
        vec![QuestPoiPointLoadRowLikeCpp {
            quest_id: 77,
            idx1: 3,
            x: 10,
            y: 11,
            z: 12,
        }],
        vec![
            quest_poi_blob_row_like_cpp(77, 3),
            quest_poi_blob_row_like_cpp(88, 9),
        ],
    );

    assert_eq!(store.len(), 1);
    assert_eq!(store[&77].blobs[0].points[0].x, 10);
    assert!(!store.contains_key(&88));
}

#[test]
fn quest_money_reward_resolves_db2_level_80_difficulty_5_instead_of_raw_index_like_cpp() {
    use wow_data::progression_rewards::{QuestMoneyRewardEntry, QuestMoneyRewardStore};

    // Authentic 3.4.3 QuestMoneyReward.db2 level 80 values (7g 40s = 74_000c at difficulty 5).
    let store = QuestMoneyRewardStore::from_entries([QuestMoneyRewardEntry {
        id: 80,
        difficulty: [
            0, 9_500, 19_000, 37_000, 55_500, 74_000, 148_000, 222_000, 296_000, 370_000,
        ],
    }]);

    let mut quest = quest_template(13_100);
    quest.quest_level = 80;
    quest.reward_money_difficulty = 5;
    quest.reward_money_multiplier = 1.0;

    let money = crate::calculate_quest_money_reward_like_cpp(
        Some(&store),
        quest.quest_level,
        quest.reward_money_difficulty,
        quest.reward_money_multiplier,
    );
    assert_eq!(
        money, 74_000,
        "level 80 difficulty 5 must award 7g 40s, not 5 copper"
    );

    let doubled = crate::calculate_quest_money_reward_like_cpp(
        Some(&store),
        quest.quest_level,
        quest.reward_money_difficulty,
        2.0,
    );
    assert_eq!(doubled, 148_000);

    // Out-of-range difficulty index or missing store must return 0, never raw difficulty.
    assert_eq!(
        crate::calculate_quest_money_reward_like_cpp(Some(&store), 80, 10, 1.0),
        0
    );
    assert_eq!(
        crate::calculate_quest_money_reward_like_cpp(None, 80, 5, 1.0),
        0
    );

    // Dialog rewards blocks carry resolved copper and never leak raw difficulty index.
    let resolved_block =
        crate::represented_quest_rewards_block_with_money_like_cpp(&quest, money as i32);
    assert_eq!(resolved_block.money, 74_000);

    let fallback_block = crate::represented_quest_rewards_block_like_cpp(&quest);
    assert_eq!(fallback_block.money, 0);
}
