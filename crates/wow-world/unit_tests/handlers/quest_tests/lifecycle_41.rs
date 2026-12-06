// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #41 `[M4.7] Complete quest admission, objectives and reward lifecycle`:
//! - `SatisfyQuestTimed` & recursive `SatisfyQuestBreadcrumbQuest` (with cycle guard)
//! - `CMSG_AREA_TRIGGER` `areatrigger_involvedrelation` / `QUEST_OBJECTIVE_AREATRIGGER`
//!   & `Player::AreaExploredOrEventHappens`
//! - Production reward participants: max-level XP→money conversion (`GetRewMoneyMaxLevel`),
//!   `SetQuestCompletedBit`, `UpdateSkillPro`, `SetTitle` + `SMSG_TITLE_EARNED`,
//!   `GetNextQuest` next-quest chain offer, and `RewardSpell` execution.

use super::*;
use wow_constants::ServerOpcodes;
use wow_constants::quest::{
    QUEST_FLAGS_COMPLETION_AREA_TRIGGER_LIKE_CPP, QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
};
use wow_data::progression_rewards::{QuestV2Entry, QuestV2Store};
use wow_data::{
    AreaTriggerDb2Entry, AreaTriggerDb2Store, Db2Position3, QuestAreaTriggerRowLikeCpp,
    QuestAreaTriggerStoreLikeCpp,
};
use wow_entities::{PlayerSkillLoadState, PlayerSkillRecord};

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn find_packets(frames: &[Vec<u8>], opcode: ServerOpcodes) -> Vec<&[u8]> {
    frames
        .iter()
        .filter(|f| f.len() >= 2 && u16::from_le_bytes([f[0], f[1]]) == opcode as u16)
        .map(Vec::as_slice)
        .collect()
}

fn db2_area_trigger(id: u32, map_id: i16, x: f32, y: f32, z: f32) -> AreaTriggerDb2Entry {
    AreaTriggerDb2Entry {
        id,
        message: String::new(),
        pos: Db2Position3 { x, y, z },
        continent_id: map_id,
        phase_use_flags: 0,
        phase_id: 0,
        phase_group_id: 0,
        radius: 15.0,
        box_length: 0.0,
        box_width: 0.0,
        box_height: 0.0,
        box_yaw: 0.0,
        shape_type: 0,
        shape_id: 0,
        area_trigger_action_set_id: 0,
        flags: 0,
    }
}

fn area_trigger_packet(trigger_id: u32, entered: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(trigger_id);
    pkt.write_bit(entered);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt
}

#[tokio::test]
async fn satisfy_quest_timed_and_recursive_breadcrumb_admission_like_cpp() {
    let (mut session, _send_rx) = make_session();
    install_native_quest_log_player_like_cpp(&mut session);
    session.set_player_level_like_cpp(50);

    let mut timed_1 = quest_template(41_001);
    timed_1.limit_time_secs = 600;
    let mut timed_2 = quest_template(41_002);
    timed_2.limit_time_secs = 300;
    let untimed = quest_template(41_003);

    // Breadcrumb chain: 41_010 -> 41_011 -> 41_012 (min_level = 60)
    let mut crumb_a = quest_template(41_010);
    crumb_a.breadcrumb_for_quest_id = 41_011;
    let mut crumb_b = quest_template(41_011);
    crumb_b.breadcrumb_for_quest_id = 41_012;
    let mut target_c = quest_template(41_012);
    target_c.min_level = 60;

    // Cyclic breadcrumbs: 41_020 <-> 41_021 must fail closed without recursing infinitely
    let mut cyc_1 = quest_template(41_020);
    cyc_1.breadcrumb_for_quest_id = 41_021;
    let mut cyc_2 = quest_template(41_021);
    cyc_2.breadcrumb_for_quest_id = 41_020;

    let store = QuestStore::from_quests_like_cpp([
        timed_1.clone(),
        timed_2.clone(),
        untimed.clone(),
        crumb_a.clone(),
        crumb_b.clone(),
        target_c.clone(),
        cyc_1.clone(),
        cyc_2.clone(),
    ]);
    session.set_quest_store(Arc::new(store));

    // 1. SatisfyQuestTimed: both timed quests are initially takeable.
    assert!(wow_world_quest::can_take_quest(&session, &timed_1));
    assert!(wow_world_quest::can_take_quest(&session, &timed_2));

    // Holding an active timed quest (end_time_secs > 0) blocks a second timed quest,
    // while still permitting untimed quests.
    insert_player_quest_status_fixture_like_cpp(
        &mut session,
        41_001,
        PlayerQuestStatus {
            quest_id: 41_001,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 1_000,
            end_time_secs: 1_600,
            objective_counts: Vec::new(),
            slot: 0,
        },
    );
    assert!(
        !wow_world_quest::can_take_quest(&session, &timed_2),
        "active timed quest must block taking a second timed quest"
    );
    assert!(
        wow_world_quest::can_take_quest(&session, &untimed),
        "active timed quest must still allow untimed quests"
    );

    // 2. Recursive SatisfyQuestBreadcrumbQuest: at level 50, target_c (min_level=60) fails,
    // so both crumb_b and crumb_a are untakeable.
    assert!(!wow_world_quest::can_take_quest(&session, &target_c));
    assert!(!wow_world_quest::can_take_quest(&session, &crumb_b));
    assert!(!wow_world_quest::can_take_quest(&session, &crumb_a));

    // At level 60, target_c becomes takeable -> crumb_b and crumb_a both become takeable!
    session.set_player_level_like_cpp(60);
    assert!(wow_world_quest::can_take_quest(&session, &target_c));
    assert!(wow_world_quest::can_take_quest(&session, &crumb_b));
    assert!(wow_world_quest::can_take_quest(&session, &crumb_a));

    // Once target_c is rewarded, both crumb_b and crumb_a become untakeable again.
    add_rewarded_quest(&mut session, 41_012);
    assert!(!wow_world_quest::can_take_quest(&session, &crumb_b));
    assert!(!wow_world_quest::can_take_quest(&session, &crumb_a));

    // 3. Cyclic breadcrumb quests fail closed cleanly without stack overflow.
    assert!(!wow_world_quest::can_take_quest(&session, &cyc_1));
    let mut self_cyc = quest_template(41_022);
    self_cyc.breadcrumb_for_quest_id = 41_022;
    assert!(!wow_world_quest::can_take_quest(&session, &self_cyc));
}

#[tokio::test]
async fn area_trigger_advances_quest_objective_areatrigger_and_explore_completion_like_cpp() {
    let (mut session, send_rx) = make_session();
    install_native_quest_log_player_like_cpp(&mut session);
    let player_map_id = session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 20.0, 30.0, 0.0));
            player
                .unit_mut()
                .set_death_state(wow_constants::DeathState::Alive);
            player.unit().world().map_id() as i16
        })
        .expect("canonical player");

    // Quest 1: QUEST_OBJECTIVE_AREATRIGGER with wildcard ObjectID == -1 linked via areatrigger_involvedrelation
    let q_obj_id = 41_101;
    let mut q_obj = quest_template(q_obj_id);
    q_obj.objectives.push(QuestObjective {
        id: 411_010,
        quest_id: q_obj_id,
        obj_type: QUEST_OBJECTIVE_AREATRIGGER_LIKE_CPP,
        order: 0,
        storage_index: 0,
        object_id: -1,
        amount: 1,
        flags: 0,
        flags2: 0,
        progress_bar_weight: 0.0,
        completion_effect: None,
        description: String::new(),
    });

    // Quest 2: QUEST_FLAGS_COMPLETION_AREA_TRIGGER (AreaExploredOrEventHappens)
    let q_exp_id = 41_102;
    let mut q_exp = quest_template(q_exp_id);
    q_exp.flags |= QUEST_FLAGS_COMPLETION_AREA_TRIGGER_LIKE_CPP;

    let quest_store = Arc::new(QuestStore::from_quests_like_cpp([q_obj, q_exp]));
    let at_db2 = Arc::new(AreaTriggerDb2Store::from_entries([
        db2_area_trigger(4101, player_map_id, 10.0, 20.0, 30.0),
        db2_area_trigger(4102, player_map_id, 10.0, 20.0, 30.0),
    ]));
    let quest_at_outcome = QuestAreaTriggerStoreLikeCpp::from_rows_like_cpp(
        [
            QuestAreaTriggerRowLikeCpp {
                trigger_id: 4101,
                quest_id: q_obj_id,
            },
            QuestAreaTriggerRowLikeCpp {
                trigger_id: 4102,
                quest_id: q_exp_id,
            },
        ],
        |id| at_db2.get(id).is_some(),
        &quest_store,
    );
    session.set_quest_store(Arc::clone(&quest_store));
    session.catalogs.quests.area_trigger_store = Some(Arc::new(quest_at_outcome.store));
    session.set_area_trigger_db2_store(at_db2);

    insert_player_quest_status_fixture_like_cpp(
        &mut session,
        q_obj_id,
        PlayerQuestStatus {
            quest_id: q_obj_id,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: vec![0],
            slot: 0,
        },
    );
    insert_player_quest_status_fixture_like_cpp(
        &mut session,
        q_exp_id,
        PlayerQuestStatus {
            quest_id: q_exp_id,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: Vec::new(),
            slot: 1,
        },
    );
    let _ = drain_packets(&send_rx);

    // 1. Leave (entered = false) and dead enter must NOT credit explore objectives.
    session
        .handle_area_trigger(area_trigger_packet(4101, false))
        .await;
    assert_eq!(
        canonical_player_quest_status_like_cpp(&session, q_obj_id)
            .expect("q_obj status")
            .status,
        QUEST_STATUS_INCOMPLETE_LIKE_CPP
    );
    session.core.with_owned_player_mut_like_cpp(|player| {
        player
            .unit_mut()
            .set_death_state(wow_constants::DeathState::Dead);
    });
    session
        .handle_area_trigger(area_trigger_packet(4102, true))
        .await;
    assert!(
        !canonical_player_quest_status_like_cpp(&session, q_exp_id)
            .expect("q_exp status")
            .explored
    );
    session.core.with_owned_player_mut_like_cpp(|player| {
        player
            .unit_mut()
            .set_death_state(wow_constants::DeathState::Alive);
    });
    let _ = drain_packets(&send_rx);

    // 2. Alive enter on trigger 4101 completes QUEST_OBJECTIVE_AREATRIGGER + quest.
    session
        .handle_area_trigger(area_trigger_packet(4101, true))
        .await;
    let frames1 = drain_packets(&send_rx);
    assert_eq!(
        find_packets(&frames1, ServerOpcodes::QuestUpdateAddCreditSimple).len(),
        1,
        "QUEST_OBJECTIVE_AREATRIGGER must emit SMSG_QUEST_UPDATE_ADD_CREDIT_SIMPLE"
    );
    let q_obj_after = canonical_player_quest_status_like_cpp(&session, q_obj_id).unwrap();
    assert_eq!(q_obj_after.objective_counts, vec![1]);
    assert_eq!(q_obj_after.status, QUEST_STATUS_COMPLETE_LIKE_CPP);

    // 3. Alive enter on trigger 4102 runs AreaExploredOrEventHappens -> explored=true,
    // SMSG_QUEST_UPDATE_COMPLETE, and status=COMPLETE.
    session
        .handle_area_trigger(area_trigger_packet(4102, true))
        .await;
    let frames2 = drain_packets(&send_rx);
    assert!(
        !find_packets(&frames2, ServerOpcodes::QuestUpdateComplete).is_empty(),
        "QUEST_FLAGS_COMPLETION_AREA_TRIGGER must emit SMSG_QUEST_UPDATE_COMPLETE"
    );
    let q_exp_after = canonical_player_quest_status_like_cpp(&session, q_exp_id).unwrap();
    assert!(q_exp_after.explored);
    assert_eq!(q_exp_after.status, QUEST_STATUS_COMPLETE_LIKE_CPP);
}

#[tokio::test]
async fn reward_quest_applies_max_level_money_completed_bit_skill_title_and_next_quest_like_cpp() {
    let (mut session, send_rx) = make_session();
    install_native_quest_log_player_like_cpp(&mut session);
    let player_guid = session.player_guid().expect("player guid");
    session.set_player_level_like_cpp(80);
    session.config.max_player_level_config_like_cpp = 80;
    session.core.with_owned_player_mut_like_cpp(|player| {
        player.set_money(1_000);
        player.replace_skill_records_like_cpp(
            vec![PlayerSkillRecord {
                skill_line_id: 333,
                current_value: 295,
                max_value: 300,
                step: 1,
                profession_slot: 0,
                state: PlayerSkillLoadState::Unchanged,
            }],
            true,
            true,
            Some(1),
            Default::default(),
        );
    });

    let quest_a_id = 41_201;
    let quest_b_id = 41_202;
    let mut quest_a = quest_template(quest_a_id);
    quest_a.flags = QUEST_FLAGS_AUTO_COMPLETE_LIKE_CPP;
    quest_a.reward_money_difficulty = 500;
    quest_a.reward_bonus_money = 1_250; // C++ GetRewMoneyMaxLevel()
    quest_a.reward_skill_line_id = 333;
    quest_a.reward_skill_points = 10; // clamps 295 + 10 -> 300
    quest_a.reward_title_id = 77;
    quest_a.reward_next_quest = quest_b_id;

    let mut quest_b = quest_template(quest_b_id);
    quest_b.prev_quest_id = quest_a_id as i32;

    session.set_quest_store(Arc::new(QuestStore::from_quests_like_cpp([
        quest_a, quest_b,
    ])));
    session.set_quest_v2_store(Arc::new(QuestV2Store::from_entries([QuestV2Entry {
        id: quest_a_id,
        unique_bit_flag: 65, // block 1, bit 0 (1u64 << 0)
    }])));

    insert_player_quest_status_fixture_like_cpp(
        &mut session,
        quest_a_id,
        PlayerQuestStatus {
            quest_id: quest_a_id,
            status: QUEST_STATUS_COMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: Vec::new(),
            slot: 0,
        },
    );
    let _ = drain_packets(&send_rx);

    // 1. ChooseReward at max level: grants 500 + 1250 = 1750 copper (0 XP), sets QuestCompletedBit 65,
    // advances skill 333 (295 -> 300, state=Changed), learns title 77 + emits SMSG_TITLE_EARNED,
    // and offers next quest 41_202 via SMSG_QUEST_GIVER_QUEST_DETAILS!
    session
        .handle_quest_giver_choose_reward(quest_giver_choose_reward_packet_like_cpp(
            player_guid,
            quest_a_id,
            QUEST_CHOICE_LOOT_ITEM_TYPE_ITEM_LIKE_CPP,
            0,
        ))
        .await;

    let frames = drain_packets(&send_rx);

    // Check SMSG_TITLE_EARNED (0x26d7) payload == 77u32 LE.
    let title_pkts = find_packets(&frames, ServerOpcodes::TitleEarned);
    assert_eq!(
        title_pkts.len(),
        1,
        "new reward title must emit SMSG_TITLE_EARNED"
    );
    assert_eq!(title_pkts[0].len(), 6);
    assert_eq!(
        u32::from_le_bytes([
            title_pkts[0][2],
            title_pkts[0][3],
            title_pkts[0][4],
            title_pkts[0][5]
        ]),
        77
    );

    // Check SMSG_QUEST_GIVER_QUEST_DETAILS emitted for next quest 41_202!
    let next_details = find_packets(&frames, ServerOpcodes::QuestGiverQuestDetails);
    assert_eq!(
        next_details.len(),
        1,
        "reward_next_quest must auto-offer follow-up quest details"
    );

    // Verify canonical Player mutations:
    let (coinage, completed_block_1, skill_333, has_title_77) = session
        .core
        .with_owned_player_like_cpp(|player| {
            let skill = player
                .skill_records_like_cpp()
                .iter()
                .find(|s| s.skill_line_id == 333)
                .cloned();
            (
                player.money(),
                player.quest_completed_block_like_cpp(1),
                skill,
                player.has_title_like_cpp(77),
            )
        })
        .expect("canonical player");

    assert_eq!(
        coinage,
        1_000 + 500 + 1_250,
        "max-level reward must include reward_bonus_money (GetRewMoneyMaxLevel)"
    );
    assert_eq!(
        completed_block_1,
        Some(1u64),
        "SetQuestCompletedBit(65, true) must set block 1 bit 0"
    );
    let skill_333 = skill_333.expect("skill 333 present");
    assert_eq!(skill_333.current_value, 300);
    assert_eq!(skill_333.state, PlayerSkillLoadState::Changed);
    assert!(has_title_77);
    assert!(canonical_player_has_rewarded_quest_like_cpp(
        &session, quest_a_id
    ));
}
