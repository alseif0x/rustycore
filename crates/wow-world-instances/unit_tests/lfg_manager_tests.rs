// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests split from `src/lfg_manager.rs` to keep the runtime module compact.

use super::*;

#[test]
fn solo_join_leave_and_five_player_matchmaking_proposal_flow() {
    let mut mgr = LfgQueueManagerLikeCpp::default();
    let p = |id: i64| ObjectGuid::create_player(0, id);

    // Invalid join: empty slots or zero roles rejected.
    assert_eq!(
        mgr.join_lfg(p(1), None, &[], LFG_ROLE_TANK_LIKE_CPP, vec![], 100),
        LfgJoinOutcomeLikeCpp::Rejected {
            result: LFG_JOIN_NO_SLOTS_LIKE_CPP
        }
    );
    assert_eq!(
        mgr.join_lfg(p(1), None, &[], 0, vec![261], 100),
        LfgJoinOutcomeLikeCpp::Rejected {
            result: LFG_JOIN_NO_ROLES_LIKE_CPP
        }
    );

    // Queue 1 tank, 1 healer, 3 dps for Utgarde Keep (slot 202).
    let _ = mgr.join_lfg(p(1), None, &[], LFG_ROLE_TANK_LIKE_CPP, vec![202], 100);
    let _ = mgr.join_lfg(p(2), None, &[], LFG_ROLE_HEALER_LIKE_CPP, vec![202], 101);
    let _ = mgr.join_lfg(p(3), None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 102);
    let _ = mgr.join_lfg(p(4), None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 103);
    let last = mgr.join_lfg(p(5), None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 104);

    let proposal_id = match last {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(id),
            ..
        } => id,
        other => panic!("expected matched proposal, got {other:?}"),
    };

    // All 5 players accept -> transitions to Dungeon state.
    for id in 1..=4 {
        let out = mgr.update_proposal(proposal_id, p(id), true);
        assert!(matches!(
            out,
            LfgProposalOutcomeLikeCpp::Updated {
                state: LFG_PROPOSAL_INITIATING_LIKE_CPP,
                ..
            }
        ));
    }
    let final_out = mgr.update_proposal(proposal_id, p(5), true);
    assert!(matches!(
        final_out,
        LfgProposalOutcomeLikeCpp::Updated {
            state: LFG_PROPOSAL_SUCCESS_LIKE_CPP,
            ..
        }
    ));
    assert_eq!(
        mgr.get_player_state(p(1)).unwrap().state,
        LfgStateLikeCpp::Dungeon
    );

    // Leave cleans up player state.
    assert_eq!(mgr.leave_lfg(p(1)), vec![p(1)]);
    assert!(mgr.get_player_state(p(1)).is_none());
}

#[test]
fn group_role_check_and_boot_vote_resolve_cleanly() {
    let mut mgr = LfgQueueManagerLikeCpp::default();
    let p1 = ObjectGuid::create_player(0, 10);
    let p2 = ObjectGuid::create_player(0, 11);
    let g = ObjectGuid::create_player(0, 999);

    let started = mgr.join_lfg(
        p1,
        Some(g),
        &[p1, p2],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![202],
        200,
    );
    assert!(matches!(
        started,
        LfgJoinOutcomeLikeCpp::RoleCheckStarted { .. }
    ));

    let done = mgr.update_role_check(g, p2, LFG_ROLE_HEALER_LIKE_CPP);
    assert!(matches!(
        done,
        LfgRoleCheckOutcomeLikeCpp::CompletedAndQueued { .. }
    ));
    assert_eq!(
        mgr.get_player_state(p2).unwrap().state,
        LfgStateLikeCpp::Queued
    );

    // Boot vote: 3 voters, initiator votes yes + 1 more yes -> passes.
    mgr.start_boot_vote(g, p2, p1, 3);
    let p3 = ObjectGuid::create_player(0, 12);
    let vote = mgr.update_boot(p3, true);
    assert_eq!(
        vote,
        LfgBootVoteOutcomeLikeCpp::Recorded {
            yes_votes: 2,
            no_votes: 0,
            passed: Some(true),
        }
    );
}

#[test]
fn p2_99_start_run_for_accepted_proposal_resolves_random_specific_and_party_sizes() {
    use wow_data::quest::QuestStore;
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
        MapDifficultyStore,
    };

    let mk = |id, type_id, group_id, map_id| LfgDungeonsEntry {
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
        group_id,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 2026,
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
        mk(242, LFG_TYPE_HEROIC_LIKE_CPP, 2, 574),
        mk(262, LFG_TYPE_RANDOM_LIKE_CPP, 2, -1),
        mk(263, LFG_TYPE_RANDOM_LIKE_CPP, 9, -1), // empty group -> fail-closed
        mk(264, LFG_TYPE_RANDOM_LIKE_CPP, 0, -1), // group 0 -> fail-closed
    ]);
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: 574,
        difficulty_id: 2,
        lock_id: 0,
        reset_interval: 1,
        max_players: 5,
        flags: 0,
    }]);
    let store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [],
        [],
        &QuestStore::default(),
    )
    .store;

    let mut mgr = LfgQueueManagerLikeCpp::default();
    let solo = ObjectGuid::create_player(1, 1);
    let premade_a = ObjectGuid::create_player(1, 2);
    let premade_b = ObjectGuid::create_player(1, 3);
    let premade_grp = ObjectGuid::create_group(55);
    let _ = mgr.join_lfg(solo, None, &[], LFG_ROLE_TANK_LIKE_CPP, vec![262], 100);
    let _ = mgr.join_lfg(
        premade_a,
        Some(premade_grp),
        &[premade_a, premade_b],
        LFG_ROLE_HEALER_LIKE_CPP,
        vec![262],
        100,
    );
    let roster = vec![
        (solo, LFG_ROLE_TANK_LIKE_CPP, Some(true)),
        (premade_a, LFG_ROLE_HEALER_LIKE_CPP, Some(true)),
        (premade_b, LFG_ROLE_DAMAGE_LIKE_CPP, Some(true)),
    ];

    assert!(
        mgr.start_run_for_accepted_proposal_like_cpp(263, &roster, &store)
            .is_none()
    );
    assert!(
        mgr.start_run_for_accepted_proposal_like_cpp(264, &roster, &store)
            .is_none()
    );
    // Wire-tagged random slot `(6 << 24) | 262` resolves to (262, 242) with fresh group GUID.
    let gg = mgr
        .start_run_for_accepted_proposal_like_cpp((6 << 24) | 262, &roster, &store)
        .unwrap();
    assert_ne!(gg, premade_grp);
    let run = mgr.active_dungeon_run_like_cpp(gg).unwrap();
    assert_eq!((run.random_dungeon_id, run.actual_dungeon_id), (262, 242));
    assert_eq!(
        run.participants,
        vec![(solo, 0), (premade_a, 2), (premade_b, 2)]
    );
    assert_eq!(
        mgr.active_run_group_guid_for_player_like_cpp(solo),
        Some(gg)
    );
    // Full shared premade reuses its existing `group_guid`.
    let mut mgr2 = LfgQueueManagerLikeCpp::default();
    let _ = mgr2.join_lfg(
        premade_a,
        Some(premade_grp),
        &[premade_a, premade_b],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![242],
        100,
    );
    let gg2 = mgr2
        .start_run_for_accepted_proposal_like_cpp(
            242,
            &[
                (premade_a, LFG_ROLE_TANK_LIKE_CPP, Some(true)),
                (premade_b, LFG_ROLE_HEALER_LIKE_CPP, Some(true)),
            ],
            &store,
        )
        .unwrap();
    assert_eq!(gg2, premade_grp);

    // Multi-candidate random queue selects the candidate returned by `pick_index`.
    let db2_multi = LfgDungeonsStore::from_entries([
        mk(242, LFG_TYPE_HEROIC_LIKE_CPP, 2, 574),
        mk(243, LFG_TYPE_HEROIC_LIKE_CPP, 2, 574),
        mk(262, LFG_TYPE_RANDOM_LIKE_CPP, 2, -1),
    ]);
    let store_multi = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2_multi,
        &map_diff,
        [],
        [],
        &QuestStore::default(),
    )
    .store;
    let expected = store_multi.dungeons_by_random_like_cpp(262);
    assert_eq!(expected.len(), 2);
    let mut mgr3 = LfgQueueManagerLikeCpp::default();
    let gg_second = mgr3
        .start_run_for_accepted_proposal_with_picker_like_cpp(262, &roster, &store_multi, |_| 1)
        .unwrap();
    assert_eq!(
        mgr3.active_dungeon_run_like_cpp(gg_second)
            .unwrap()
            .actual_dungeon_id,
        expected.iter().copied().nth(1).unwrap()
    );
}
