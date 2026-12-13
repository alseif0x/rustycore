// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! pvp capability handler tests.

use super::*;
use crate::handlers::test_support::session_helpers::set_loaded_player_name;
use wow_constants::unit::NPCFlags1;
use wow_world_social::handle_accept_wargame_invite;

#[tokio::test]
async fn battlemaster_hello_missing_or_non_battlemaster_is_silent_like_cpp() {
    let (mut session, send_rx) = make_session();
    let missing = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 90_001, 1);

    battlemaster_hello(&mut session, battlemaster_hello_packet(missing)).await;

    assert!(
        session
            .represented_battlemaster_hellos_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    let non_battlemaster =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 90_002, 2);
    register_misc_test_creature(&mut session, non_battlemaster, 90_002, 0);

    battlemaster_hello(&mut session, battlemaster_hello_packet(non_battlemaster)).await;

    assert!(
        session
            .represented_battlemaster_hellos_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_hello_records_represented_list_intent_like_cpp() {
    let (mut session, send_rx) = make_session();
    let battlemaster = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 90_003, 3);

    register_misc_test_creature(
        &mut session,
        battlemaster,
        90_003,
        NPCFlags1::BATTLE_MASTER.bits() as u64,
    );

    battlemaster_hello(&mut session, battlemaster_hello_packet(battlemaster)).await;

    assert_eq!(
        session.represented_battlemaster_hellos_like_cpp(),
        &[crate::session::RepresentedBattlemasterHelloLikeCpp {
            unit: battlemaster,
            entry: 90_003,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_skirmish_missing_disabled_or_in_bg_gates_are_silent_like_cpp() {
    let (mut missing_template_session, missing_rx) = make_session();
    join_skirmish(
        &mut missing_template_session,
        battlemaster_join_skirmish_packet(0, 0, 0, 1),
    )
    .await;
    assert!(
        missing_template_session
            .represented_battlemaster_join_skirmishes_like_cpp()
            .is_empty()
    );
    assert!(missing_rx.try_recv().is_err());

    let (disable_mgr, report) = wow_data::DisableMgrLikeCpp::from_rows_like_cpp(
        [wow_data::DisableDbRowLikeCpp {
            source_type: wow_data::DISABLE_TYPE_BATTLEGROUND,
            entry: wow_data::BATTLEGROUND_AA_LIKE_CPP,
            flags: 0,
            params_0: String::new(),
            params_1: String::new(),
        }],
        wow_data::DisableMgrRefsLikeCpp::default(),
    );
    assert_eq!(report.loaded_count, 1);
    let (mut disabled_session, disabled_rx) = make_session();
    set_battlemaster_list_store(
        &mut disabled_session,
        Arc::new(wow_data::BattlemasterListStore::from_entries([
            battlemaster_entry_like_cpp(
                wow_data::BATTLEGROUND_AA_LIKE_CPP,
                wow_data::MAP_ARENA_LIKE_CPP,
                0,
            ),
        ])),
    );
    disabled_session.set_disable_mgr(Arc::new(disable_mgr));
    join_skirmish(
        &mut disabled_session,
        battlemaster_join_skirmish_packet(0, 0, 0, 0),
    )
    .await;
    assert!(
        disabled_session
            .represented_battlemaster_join_skirmishes_like_cpp()
            .is_empty()
    );
    assert!(disabled_rx.try_recv().is_err());

    let (mut in_bg_session, in_bg_rx) = make_session();
    set_battlemaster_list_store(
        &mut in_bg_session,
        Arc::new(wow_data::BattlemasterListStore::from_entries([
            battlemaster_entry_like_cpp(
                wow_data::BATTLEGROUND_AA_LIKE_CPP,
                wow_data::MAP_ARENA_LIKE_CPP,
                0,
            ),
        ])),
    );
    in_bg_session.set_player_battleground_type_id_like_cpp(wow_data::BATTLEGROUND_AA_LIKE_CPP);
    join_skirmish(
        &mut in_bg_session,
        battlemaster_join_skirmish_packet(0, 0, 0, 0),
    )
    .await;
    assert!(
        in_bg_session
            .represented_battlemaster_join_skirmishes_like_cpp()
            .is_empty()
    );
    assert!(in_bg_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_skirmish_group_request_requires_group_leader_like_cpp() {
    let player = ObjectGuid::create_player(1, 42);
    let leader = ObjectGuid::create_player(1, 99);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    let group_guid = group.group_guid;
    group.members.push(player);
    group_registry.register_group_like_cpp(group_guid, group);

    let (mut session, send_rx) = make_session();
    session.set_player_guid(Some(player));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));
    set_battlemaster_list_store(
        &mut session,
        Arc::new(wow_data::BattlemasterListStore::from_entries([
            battlemaster_entry_like_cpp(
                wow_data::BATTLEGROUND_AA_LIKE_CPP,
                wow_data::MAP_ARENA_LIKE_CPP,
                0,
            ),
        ])),
    );

    join_skirmish(&mut session, battlemaster_join_skirmish_packet(5, 0, 1, 0)).await;

    assert!(
        session
            .represented_battlemaster_join_skirmishes_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_skirmish_records_solo_and_group_intents_like_cpp() {
    let player = ObjectGuid::create_player(1, 42);
    let group_registry = Arc::new(GroupRegistry::default());
    let group = GroupInfo::new(player);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let (mut session, send_rx) = make_session();
    session.set_player_guid(Some(player));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));
    set_battlemaster_list_store(
        &mut session,
        Arc::new(wow_data::BattlemasterListStore::from_entries([
            battlemaster_entry_like_cpp(
                wow_data::BATTLEGROUND_AA_LIKE_CPP,
                wow_data::MAP_ARENA_LIKE_CPP,
                0,
            ),
        ])),
    );

    join_skirmish(&mut session, battlemaster_join_skirmish_packet(0, 0, 0, 1)).await;
    join_skirmish(&mut session, battlemaster_join_skirmish_packet(0, 3, 1, 0)).await;

    assert_eq!(
        session.represented_battlemaster_join_skirmishes_like_cpp(),
        &[
            crate::session::RepresentedBattlemasterJoinSkirmishLikeCpp {
                bg_type_id: 0,
                bracket_id: 0,
                as_group: false,
                is_rated_packet_value: 1,
                arena_type: 2,
                group_guid: None,
                queue_type_id: crate::session::RepresentedBattlegroundQueueTypeIdLikeCpp {
                    battlemaster_list_id: wow_data::BATTLEGROUND_AA_LIKE_CPP as u16,
                    queue_type: 4,
                    rated: false,
                    team_size: 2,
                },
            },
            crate::session::RepresentedBattlemasterJoinSkirmishLikeCpp {
                bg_type_id: 0,
                bracket_id: 3,
                as_group: true,
                is_rated_packet_value: 0,
                arena_type: 3,
                group_guid: Some(group_guid),
                queue_type_id: crate::session::RepresentedBattlegroundQueueTypeIdLikeCpp {
                    battlemaster_list_id: wow_data::BATTLEGROUND_AA_LIKE_CPP as u16,
                    queue_type: 4,
                    rated: false,
                    team_size: 3,
                },
            },
        ]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_wargame_invite_missing_inviter_is_silent_like_cpp() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 100);
    let group_registry = Arc::new(GroupRegistry::default());
    let player_registry = Arc::new(PlayerRegistry::default());
    let group = GroupInfo::new(player_guid);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session.set_player_guid(Some(player_guid));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    handle_accept_wargame_invite(&mut session, accept_wargame_invite_packet("Missing")).await;

    assert!(
        session
            .represented_wargame_invite_acceptances_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn accept_wargame_invite_records_ready_to_queue_when_groups_match_like_cpp() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 100);
    let player_ally_guid = ObjectGuid::create_player(1, 101);
    let inviter_guid = ObjectGuid::create_player(1, 200);
    let inviter_ally_guid = ObjectGuid::create_player(1, 201);
    let group_registry = Arc::new(GroupRegistry::default());
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());

    let mut player_group = GroupInfo::new(player_guid);
    player_group.members.push(player_ally_guid);
    let player_group_guid = player_group.group_guid;
    group_registry.register_group_like_cpp(player_group_guid, player_group);

    let mut inviter_group = GroupInfo::new(inviter_guid);
    inviter_group.members.push(inviter_ally_guid);
    let inviter_group_guid = inviter_group.group_guid;
    group_registry.register_group_like_cpp(inviter_group_guid, inviter_group);

    let (command_tx, _command_rx) = flume::bounded::<SessionCommand>(4);
    let mut inviter_info = broadcast_info_with_command_tx(command_tx);
    inviter_info.identity.player_name = "Inviter".to_string();
    player_registry.register_or_replace(inviter_guid, inviter_info, Default::default());

    session.set_player_guid(Some(player_guid));
    set_loaded_player_name(&mut session, "Player".to_string());
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(player_group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    handle_accept_wargame_invite(&mut session, accept_wargame_invite_packet("inviter")).await;

    assert_eq!(
        session.represented_wargame_invite_acceptances_like_cpp(),
        &[crate::session::RepresentedWargameInviteAcceptanceLikeCpp {
            inviter_name: "inviter".to_string(),
            inviter_guid,
            player_group_guid,
            inviter_group_guid,
            group_size: 2,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}
