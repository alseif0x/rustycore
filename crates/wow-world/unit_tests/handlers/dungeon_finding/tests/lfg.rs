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
