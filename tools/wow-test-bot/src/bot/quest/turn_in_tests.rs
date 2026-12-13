// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[test]
fn quest_turn_in_packet_builders_and_parsers_match_wire_layout() {
    let packed_guid = vec![0x01, 0x01, 0x42, 0x20];
    let complete = build_quest_giver_complete_quest(&packed_guid, 783);
    assert_eq!(&complete[0..4], packed_guid.as_slice());
    assert_eq!(u32::from_le_bytes(complete[4..8].try_into().unwrap()), 783);
    assert_eq!(complete[8], 0x00);

    let choose = build_quest_giver_choose_reward(&packed_guid, 783, 0, 0);
    assert_eq!(choose.len(), packed_guid.len() + 4 + 1 + 12 + 2 + 4);
    assert_eq!(u32::from_le_bytes(choose[4..8].try_into().unwrap()), 783);
    assert_eq!(choose[8], 0x00); // LootItemType

    // SMSG_QUEST_GIVER_OFFER_REWARD_MESSAGE (0x2A94)
    let mut offer = packed_guid.clone();
    offer.extend_from_slice(&197i32.to_le_bytes());
    offer.extend_from_slice(&783u32.to_le_bytes());
    assert_eq!(
        packet_parser::parse_quest_offer_reward_summary(&offer),
        Some(packet_parser::QuestOfferRewardSummary { quest_id: 783 })
    );

    // SMSG_QUEST_GIVER_QUEST_COMPLETE (0x2A83)
    let mut complete_pkt = Vec::new();
    complete_pkt.extend_from_slice(&783u32.to_le_bytes());
    complete_pkt.extend_from_slice(&40u32.to_le_bytes());
    complete_pkt.extend_from_slice(&0i64.to_le_bytes());
    assert_eq!(
        packet_parser::parse_quest_complete_summary(&complete_pkt),
        Some(packet_parser::QuestCompleteSummary {
            quest_id: 783,
            xp: 40,
            money: 0,
        })
    );

    // SMSG_LEVEL_UP_INFO (0x26E9)
    let level_up = 2i32.to_le_bytes();
    assert_eq!(
        packet_parser::parse_level_up_info_summary(&level_up),
        Some(packet_parser::LevelUpInfoSummary { level: 2 })
    );
}

#[test]
fn quest_turn_in_verdict_checks_reward_level_up_and_system_chat() {
    let options = QuestSmokeOptions {
        creature_entry: 197,
        creature_spawn_guid: None,
        creature_guid_counter: None,
        map_id: Some(0),
        expected_quest_id: Some(783),
        forbidden_quest_id: None,
        forbidden_title_contains: None,
        query_details: false,
        accept: false,
        turn_in: true,
        expect_level_up: true,
        reward_choice_item: 0,
        reset_before_run: false,
        relocate_before_login: true,
        set_level_before_login: Some(1),
        set_xp_before_login: Some(399),
        set_race_before_login: None,
        set_class_before_login: None,
        objective_persist: false,
        objective_seed: Vec::new(),
        objective_status: 1,
        gossip_select_option_id: None,
        expect_trainer_list: false,
        expect_trainer_id: None,
        timeout_secs: 15,
    };
    let mut result = BotRunResult {
        quest_complete_sent: true,
        quest_offer_reward_seen: true,
        quest_choose_reward_sent: true,
        quest_reward_complete_seen: true,
        quest_rewarded_db_verified: true,
        quest_level_up_seen: Some(2),
        quest_db_level_after: Some(2),
        quest_ids_seen: vec![783],
        chat_received: vec![
            crate::chat_say::ChatSeen {
                msg_type: CHAT_MSG_SYSTEM,
                sender_guid_low: 0,
                sender: String::new(),
                text: "Quest 783 done: 1 this session.".into(),
            },
            crate::chat_say::ChatSeen {
                msg_type: CHAT_MSG_SYSTEM,
                sender_guid_low: 0,
                sender: String::new(),
                text: "Milestone reached: level 2!".into(),
            },
        ],
        ..Default::default()
    };
    let expected = vec![
        "Quest 783 done: 1 this session.".to_string(),
        "Milestone reached: level 2!".to_string(),
    ];
    assert!(quest_smoke_has_enough_signal(&options, &expected, &result));
    result.chat_say = Some(crate::chat_say::judge(vec![], vec![], expected, &result));
    assert!(quest_smoke_passes(&options, &mut result));

    // Missing a required system chat message fails the verdict.
    result.chat_say = Some(crate::chat_say::judge(
        vec![],
        vec![],
        vec!["Milestone reached: level 99!".into()],
        &result,
    ));
    assert!(!quest_smoke_passes(&options, &mut result));
}
