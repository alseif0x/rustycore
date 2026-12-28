//! Loot scenarios for [`super`].
//!
//! Split out of group_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::set_loaded_player_name;

#[test]
fn party_update_sends_master_looter_only_for_master_loot_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let master = ObjectGuid::create_player(1, 77);
    let (tx, rx) = bounded(8);
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    registry.register_or_replace(leader, broadcast_info(leader, tx), Default::default());
    let mut group = GroupInfo::new(leader);
    group.loot_method = 2;
    group.master_looter_guid = master;
    let master_bytes = packed_guid_bytes(master);

    send_party_update(&group, &registry, 0);

    let sent = recv_dispatched_packet(&rx, "raid PartyUpdate");
    let mut pkt = WorldPacket::from_bytes(&sent);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::PartyUpdate as u16
    );
    assert!(
        sent.windows(master_bytes.len())
            .any(|window| window == master_bytes.as_slice())
    );

    let (tx, rx) = bounded(8);
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    registry.register_or_replace(leader, broadcast_info(leader, tx), Default::default());
    group.loot_method = 0;

    send_party_update(&group, &registry, 0);

    let sent = recv_dispatched_packet(&rx, "non-master-loot PartyUpdate");
    assert!(
        !sent
            .windows(master_bytes.len())
            .any(|window| window == master_bytes.as_slice())
    );
}
#[tokio::test]
async fn party_invite_closed_command_channel_rolls_back_pending_like_cpp() {
    let (mut session, send_rx) = make_session_with_send();
    let inviter = ObjectGuid::create_player(1, 42);
    let target = ObjectGuid::create_player(1, 77);
    let target_name = format!("Player{}", target.low_value());
    session.set_player_guid(Some(inviter));
    set_loaded_player_name(&mut session, "Leader".to_string());

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (target_send_tx, target_send_rx) = bounded(8);
    let (target_command_tx, target_command_rx) = bounded(1);
    drop(target_command_rx);
    player_registry.register_or_replace(
        target,
        broadcast_info_with_command_tx(target, target_send_tx, target_command_tx),
        Default::default(),
    );
    let pending = Arc::new(PendingInvites::default());
    session.set_player_registry(player_registry);
    session.set_group_registry(Arc::new(GroupRegistry::default()), Arc::clone(&pending));

    party_invite(
        &mut session,
        party_invite_packet(target, &target_name, None, 0),
    )
    .await;

    assert_eq!(
        party_command_result_code(&send_rx.try_recv().expect("failed invite result")),
        party_result::BAD_PLAYER_NAME
    );
    assert!(pending.get(&target).is_none());
    assert!(pending.get(&inviter).is_none());
    assert!(target_send_rx.try_recv().is_err());
}
#[tokio::test]
async fn lfg_uninvite_target_loot_rolls_returns_code_without_removal_like_cpp() {
    let leader = ObjectGuid::create_player(1, 42);
    let sender = ObjectGuid::create_player(1, 100);
    let target = ObjectGuid::create_player(1, 101);
    let group = lfg_group_like_cpp(leader, 5);
    let (mut session, send_rx, group_registry, group_guid) =
        lfg_uninvite_session_like_cpp(group, sender);
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (target_tx, _target_rx) = flume::bounded(8);
    let mut target_info = broadcast_info(target, target_tx);
    target_info.active_loot_rolls.push(
        crate::session::mailbox::LootRollCommandIdentityLikeCpp::new_like_cpp(
            ObjectGuid::create_item(1, 9001),
            1,
            wow_loot::OwnedLootAuthority::default(),
            1,
        ),
    );
    player_registry.register_or_replace(target, target_info, Default::default());
    session.set_player_registry(player_registry);

    party_uninvite(&mut session, party_uninvite_packet(target, None, "boot")).await;

    assert_eq!(
        party_command_result_code(&send_rx.try_recv().expect("loot rolls result")),
        party_result::PARTY_LFG_BOOT_LOOT_ROLLS
    );
    assert!(
        group_registry
            .get(&group_guid)
            .expect("group")
            .members
            .contains(&target)
    );
}
#[tokio::test]
async fn set_loot_method_updates_group_and_broadcasts_party_update_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send();
    let leader = ObjectGuid::create_player(1, 42);
    let member = ObjectGuid::create_player(1, 77);
    let (leader_tx, leader_rx) = bounded(16);
    let (member_tx, member_rx) = bounded(16);
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    player_registry.register_or_replace(
        leader,
        broadcast_info(leader, leader_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        member,
        broadcast_info(member, member_tx),
        Default::default(),
    );

    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.add_member(member);
    assert_eq!(
        group.loot_method,
        wow_social::group_loot::LOOT_METHOD_GROUP_LIKE_CPP
    );
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session.set_player_guid(Some(leader));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry.clone(), Arc::new(PendingInvites::default()));

    // Switch to MASTER_LOOT (2) with member as master looter and Rare threshold (3).
    set_loot_method(
        &mut session,
        set_loot_method_packet(
            true,
            wow_social::group_loot::LOOT_METHOD_MASTER_LIKE_CPP,
            member,
            3,
        ),
    )
    .await;

    let updated = group_registry.get(&group_guid).unwrap();
    assert_eq!(
        updated.loot_method,
        wow_social::group_loot::LOOT_METHOD_MASTER_LIKE_CPP
    );
    assert_eq!(updated.master_looter_guid, member);
    assert_eq!(updated.loot_threshold, 3);

    let member_bytes = packed_guid_bytes(member);
    let leader_update = recv_dispatched_packet(&leader_rx, "leader PartyUpdate");
    let mut leader_pkt = WorldPacket::from_bytes(&leader_update);
    assert_eq!(
        leader_pkt.read_uint16().unwrap(),
        ServerOpcodes::PartyUpdate as u16
    );
    assert!(
        leader_update
            .windows(member_bytes.len())
            .any(|window| window == member_bytes.as_slice())
    );
    let member_update = recv_dispatched_packet(&member_rx, "member PartyUpdate");
    let mut member_pkt = WorldPacket::from_bytes(&member_update);
    assert_eq!(
        member_pkt.read_uint16().unwrap(),
        ServerOpcodes::PartyUpdate as u16
    );
    while leader_rx.try_recv().is_ok() {}
    while member_rx.try_recv().is_ok() {}

    // Switch back to GROUP_LOOT (3) threshold Uncommon (2) — clears master_looter_guid.
    set_loot_method(
        &mut session,
        set_loot_method_packet(
            false,
            wow_social::group_loot::LOOT_METHOD_GROUP_LIKE_CPP,
            ObjectGuid::EMPTY,
            2,
        ),
    )
    .await;

    let updated = group_registry.get(&group_guid).unwrap();
    assert_eq!(
        updated.loot_method,
        wow_social::group_loot::LOOT_METHOD_GROUP_LIKE_CPP
    );
    assert_eq!(updated.master_looter_guid, ObjectGuid::EMPTY);
    assert_eq!(updated.loot_threshold, 2);
    let leader_update = recv_dispatched_packet(&leader_rx, "leader group-loot PartyUpdate");
    let mut leader_pkt = WorldPacket::from_bytes(&leader_update);
    assert_eq!(
        leader_pkt.read_uint16().unwrap(),
        ServerOpcodes::PartyUpdate as u16
    );
    let member_update = recv_dispatched_packet(&member_rx, "member group-loot PartyUpdate");
    let mut member_pkt = WorldPacket::from_bytes(&member_update);
    assert_eq!(
        member_pkt.read_uint16().unwrap(),
        ServerOpcodes::PartyUpdate as u16
    );
}
#[tokio::test]
async fn set_loot_method_rejects_non_leader_invalid_method_threshold_lfg_and_non_member_master() {
    let (mut session, _send_rx) = make_session_with_send();
    let leader = ObjectGuid::create_player(1, 42);
    let member = ObjectGuid::create_player(1, 77);
    let outsider = ObjectGuid::create_player(1, 99);
    let (leader_tx, leader_rx) = bounded(8);
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    player_registry.register_or_replace(
        leader,
        broadcast_info(leader, leader_tx),
        Default::default(),
    );

    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.add_member(member);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry.clone(), Arc::new(PendingInvites::default()));

    // Non-leader rejected.
    session.set_player_guid(Some(member));
    set_loot_method(
        &mut session,
        set_loot_method_packet(false, 0, ObjectGuid::EMPTY, 2),
    )
    .await;

    // Leader with invalid Retail PERSONAL_LOOT (5), invalid threshold (1 and 7), and non-member master rejected.
    session.set_player_guid(Some(leader));
    set_loot_method(
        &mut session,
        set_loot_method_packet(
            false,
            wow_social::group::LOOT_METHOD_PERSONAL_LIKE_CPP,
            ObjectGuid::EMPTY,
            2,
        ),
    )
    .await;
    set_loot_method(
        &mut session,
        set_loot_method_packet(false, 0, ObjectGuid::EMPTY, 1),
    )
    .await;
    set_loot_method(
        &mut session,
        set_loot_method_packet(false, 0, ObjectGuid::EMPTY, 7),
    )
    .await;
    set_loot_method(&mut session, set_loot_method_packet(false, 2, outsider, 2)).await;

    let unchanged = group_registry.get(&group_guid).unwrap();
    assert_eq!(
        unchanged.loot_method,
        wow_social::group_loot::LOOT_METHOD_GROUP_LIKE_CPP
    );
    assert_eq!(unchanged.loot_threshold, 2);
    assert_eq!(unchanged.master_looter_guid, ObjectGuid::EMPTY);
    assert!(leader_rx.try_recv().is_err());

    // LFG group rejected.
    let mut lfg_group = lfg_group_like_cpp(leader, 2);
    lfg_group.loot_method = wow_social::group_loot::LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP;
    let lfg_guid = lfg_group.group_guid;
    group_registry.register_group_like_cpp(lfg_guid, lfg_group);
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(lfg_guid));
    set_loot_method(
        &mut session,
        set_loot_method_packet(false, 0, ObjectGuid::EMPTY, 2),
    )
    .await;
    assert_eq!(
        group_registry.get(&lfg_guid).unwrap().loot_method,
        wow_social::group_loot::LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP
    );
    assert!(leader_rx.try_recv().is_err());
}
#[tokio::test]
async fn opt_out_of_loot_sets_pass_on_group_loot_like_cpp() {
    let (mut session, send_rx) = make_session_with_send();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    assert!(!session.loot.pass_on_group_loot_for_test_like_cpp());

    opt_out_of_loot(&mut session, opt_out_of_loot_packet(true)).await;

    assert!(session.loot.pass_on_group_loot_for_test_like_cpp());
    assert!(send_rx.try_recv().is_err());

    opt_out_of_loot(&mut session, opt_out_of_loot_packet(false)).await;

    assert!(!session.loot.pass_on_group_loot_for_test_like_cpp());
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn opt_out_of_loot_without_loaded_player_is_ignored_like_cpp() {
    let (mut session, send_rx) = make_session_with_send();

    opt_out_of_loot(&mut session, opt_out_of_loot_packet(true)).await;

    assert!(!session.loot.pass_on_group_loot_for_test_like_cpp());
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn random_roll_without_group_sends_to_self_like_cpp() {
    let (mut session, send_rx) = make_session_with_send();
    let sender = ObjectGuid::create_player(1, 42);
    session.set_player_guid(Some(sender));

    random_roll(&mut session, random_roll_packet(1, 100, None)).await;

    let sent = send_rx
        .try_recv()
        .expect("solo random roll should be sent to self");
    assert_random_roll_packet(&sent, sender, 1, 1, 100);
}
#[tokio::test]
async fn random_roll_ignores_party_index_for_home_group_lookup_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send();
    let sender = ObjectGuid::create_player(1, 42);
    let other = ObjectGuid::create_player(1, 43);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(sender);
    group.add_member(other);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (sender_tx, sender_rx) = bounded(8);
    let (other_tx, other_rx) = bounded(8);
    player_registry.register_or_replace(
        sender,
        broadcast_info(sender, sender_tx),
        Default::default(),
    );
    player_registry.register_or_replace(other, broadcast_info(other, other_tx), Default::default());

    session.set_player_guid(Some(sender));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    random_roll(&mut session, random_roll_packet(1, 2, Some(1))).await;

    assert!(
        sender_rx.try_recv().is_ok(),
        "RandomRoll parses but ignores PartyIndex like C++ DoRandomRoll/GetGroup"
    );
    assert!(
        other_rx.try_recv().is_ok(),
        "RandomRoll must still broadcast to represented HOME group"
    );
}
#[tokio::test]
async fn random_roll_rejects_invalid_bounds_like_cpp() {
    let (mut session, send_rx) = make_session_with_send();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));

    random_roll(&mut session, random_roll_packet(100, 1, None)).await;
    random_roll(&mut session, random_roll_packet(1, 1_000_001, None)).await;

    assert!(send_rx.try_recv().is_err());
}
