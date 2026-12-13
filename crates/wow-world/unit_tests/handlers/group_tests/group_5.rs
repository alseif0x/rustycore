//! Group scenarios for [`super`].
//!
//! Split out of group_tests.rs under #628; assertions and
//! registrations are unchanged and shared fixtures stay in the parent module.

use super::*;

#[tokio::test]
async fn minimap_ping_party_index_instance_does_not_fanout_home_like_cpp() {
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
    session.set_group_registry(group_registry.clone(), Arc::new(PendingInvites::default()));

    minimap_ping(&mut session, minimap_ping_packet(1.0, 2.0, Some(1))).await;

    assert!(
        sender_rx.try_recv().is_err(),
        "sender must not receive a fanout"
    );
    assert!(
        other_rx.try_recv().is_err(),
        "HOME member must not receive minimap ping for PartyIndex INSTANCE"
    );
}
#[tokio::test]
async fn initiate_role_poll_uses_resolved_group_category_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send();
    let leader = ObjectGuid::create_player(1, 42);
    let member = ObjectGuid::create_player(1, 43);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.group_category = wow_social::group::GROUP_CATEGORY_INSTANCE_LIKE_CPP;
    group.add_member(member);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (leader_tx, leader_rx) = bounded(8);
    let (member_tx, member_rx) = bounded(8);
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

    session.set_player_guid(Some(leader));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    initiate_role_poll(&mut session, initiate_role_poll_packet(Some(1))).await;

    for sent in [
        leader_rx.try_recv().expect("leader role poll inform"),
        member_rx.try_recv().expect("member role poll inform"),
    ] {
        let mut pkt = WorldPacket::from_bytes(&sent);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::RolePollInform as u16
        );
        assert_eq!(
            pkt.read_int8().unwrap(),
            wow_social::group::GROUP_CATEGORY_INSTANCE_LIKE_CPP as i8
        );
        assert_eq!(pkt.read_packed_guid().unwrap(), leader);
    }
}

#[tokio::test]
async fn raid_target_duplicate_target_clears_old_icon_before_final_update_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send();
    let leader = ObjectGuid::create_player(1, 42);
    let target = ObjectGuid::create_player(1, 77);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.convert_to_raid_like_cpp();
    group.target_icons[1] = target.to_raw_bytes();
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let (leader_tx, leader_rx) = bounded(8);
    let (target_tx, _target_rx) = bounded(8);
    player_registry.register_or_replace(
        leader,
        broadcast_info(leader, leader_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        target,
        broadcast_info(target, target_tx),
        Default::default(),
    );

    session.set_player_guid(Some(leader));
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_player_registry(player_registry);
    session.set_group_registry(group_registry.clone(), Arc::new(PendingInvites::default()));

    update_raid_target(&mut session, update_raid_target_packet(target, 5, None)).await;

    let first = leader_rx.try_recv().expect("clear old icon update");
    let mut first_pkt = WorldPacket::from_bytes(&first);
    assert_eq!(
        first_pkt.read_uint16().unwrap(),
        ServerOpcodes::SendRaidTargetUpdateSingle as u16
    );
    assert_eq!(first_pkt.read_uint8().unwrap(), 0);
    assert_eq!(first_pkt.read_uint8().unwrap(), 1);
    assert_eq!(first_pkt.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(first_pkt.read_packed_guid().unwrap(), leader);
    let second = leader_rx.try_recv().expect("set new icon update");
    let mut second_pkt = WorldPacket::from_bytes(&second);
    assert_eq!(
        second_pkt.read_uint16().unwrap(),
        ServerOpcodes::SendRaidTargetUpdateSingle as u16
    );
    assert_eq!(second_pkt.read_uint8().unwrap(), 0);
    assert_eq!(second_pkt.read_uint8().unwrap(), 5);
    assert_eq!(second_pkt.read_packed_guid().unwrap(), target);
    let group = group_registry.get(&group_guid).unwrap();
    assert_eq!(
        group.target_icons[1],
        wow_social::group::EMPTY_TARGET_ICON_RAW_LIKE_CPP
    );
    assert_eq!(group.target_icons[5], target.to_raw_bytes());
}

fn decode_party_command_result(bytes: &[u8]) -> (u8, u8, String) {
    let mut packet = WorldPacket::from_bytes(bytes);
    assert_eq!(
        packet.read_uint16().expect("opcode"),
        ServerOpcodes::PartyCommandResult as u16
    );
    let name_len = packet.read_bits(9).expect("name len") as usize;
    let command = packet.read_bits(4).expect("party operation") as u8;
    let result = packet.read_bits(6).expect("party result") as u8;
    let _result_data = packet.read_uint32().expect("result data");
    let _result_guid = packet.read_packed_guid().expect("result guid");
    let name_bytes = packet.read_bytes(name_len).expect("name bytes");
    let name = String::from_utf8(name_bytes).expect("utf8 name");
    (command, result, name)
}

#[tokio::test]
async fn party_invite_pending_invitee_cannot_hijack_uncreated_or_created_group_like_cpp() {
    let leader = ObjectGuid::create_player(1, 101);
    let invitee_a = ObjectGuid::create_player(1, 102);
    let invitee_b = ObjectGuid::create_player(1, 103);
    let invitee_c = ObjectGuid::create_player(1, 104);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let group_registry = Arc::new(GroupRegistry::default());
    let pending_invites = Arc::new(PendingInvites::default());

    let (leader_tx, _leader_rx) = bounded(16);
    let (a_tx, a_rx) = bounded(16);
    let (b_tx, b_rx) = bounded(16);
    let (c_tx, c_rx) = bounded(16);
    player_registry.register_or_replace(
        leader,
        broadcast_info(leader, leader_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        invitee_a,
        broadcast_info(invitee_a, a_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        invitee_b,
        broadcast_info(invitee_b, b_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        invitee_c,
        broadcast_info(invitee_c, c_tx),
        Default::default(),
    );

    let (mut leader_session, leader_send_rx) = make_session_with_send();
    leader_session.set_player_guid(Some(leader));
    set_loaded_identity(&mut leader_session, 0, 1, 1, 80, 0);
    leader_session.set_player_registry(Arc::clone(&player_registry));
    leader_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    let (mut a_session, a_send_rx) = make_session_with_send();
    a_session.set_player_guid(Some(invitee_a));
    set_loaded_identity(&mut a_session, 0, 1, 1, 80, 0);
    a_session.set_player_registry(Arc::clone(&player_registry));
    a_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    let (mut b_session, b_send_rx) = make_session_with_send();
    b_session.set_player_guid(Some(invitee_b));
    set_loaded_identity(&mut b_session, 0, 1, 1, 80, 0);
    b_session.set_player_registry(Arc::clone(&player_registry));
    b_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    // 1. Leader invites A (uncreated pending group).
    party_invite(
        &mut leader_session,
        party_invite_packet(invitee_a, "Player102", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("leader ok")),
        (0, party_result::OK, "Player102".to_owned())
    );
    assert!(party_invite_can_accept(&recv_dispatched_packet(
        &a_rx,
        "A invite dialog"
    )));

    // 2. Pending invitee A cannot invite B into the uncreated group (C++ GroupHandler.cpp:140 silent return).
    party_invite(
        &mut a_session,
        party_invite_packet(invitee_b, "Player103", None, 0),
    )
    .await;
    assert!(a_send_rx.try_recv().is_err());
    assert!(b_rx.try_recv().is_err());
    assert!(pending_invites.get(&invitee_b).is_none());

    // 3. Leader can invite B into the same pending group.
    party_invite(
        &mut leader_session,
        party_invite_packet(invitee_b, "Player103", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("leader ok B")),
        (0, party_result::OK, "Player103".to_owned())
    );
    assert!(party_invite_can_accept(&recv_dispatched_packet(
        &b_rx,
        "B invite dialog"
    )));
    assert_eq!(
        pending_invites
            .get(&invitee_b)
            .expect("B pending")
            .leader_guid,
        leader
    );

    // 4. A accepts -> group is created and B's pending invite promotes to the created group.
    party_invite_response(
        &mut a_session,
        party_invite_response_packet(true, Some(0), None),
    )
    .await;
    let promoted = pending_invites.get(&invitee_b).expect("B promoted invite");
    assert!(promoted.group_guid.is_some());

    // 5. Pending invitee B of an already-created group trying to invite C gets ERR_NOT_LEADER with empty name.
    party_invite(
        &mut b_session,
        party_invite_packet(invitee_c, "Player104", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&b_send_rx.try_recv().expect("B not leader")),
        (0, party_result::NOT_LEADER, String::new())
    );
    assert!(c_rx.try_recv().is_err());
    assert!(pending_invites.get(&invitee_c).is_none());
}

#[tokio::test]
async fn party_invite_not_leader_and_group_full_send_empty_name_like_cpp() {
    let leader = ObjectGuid::create_player(1, 201);
    let member = ObjectGuid::create_player(1, 202);
    let m3 = ObjectGuid::create_player(1, 203);
    let m4 = ObjectGuid::create_player(1, 204);
    let m5 = ObjectGuid::create_player(1, 205);
    let target = ObjectGuid::create_player(1, 206);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let group_registry = Arc::new(GroupRegistry::default());
    let pending_invites = Arc::new(PendingInvites::default());

    let mut group = GroupInfo::new(leader);
    assert!(group.add_member(member));
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let (target_tx, target_rx) = bounded(8);
    player_registry.register_or_replace(
        target,
        broadcast_info(target, target_tx),
        Default::default(),
    );

    // 1. Non-leader member invites target -> ERR_NOT_LEADER with empty name (GroupHandler.cpp:141).
    let (mut member_session, member_send_rx) = make_session_with_send();
    member_session.set_player_guid(Some(member));
    set_loaded_identity(&mut member_session, 0, 1, 1, 80, 0);
    member_session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    member_session.set_player_registry(Arc::clone(&player_registry));
    member_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));
    party_invite(
        &mut member_session,
        party_invite_packet(target, "Player206", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&member_send_rx.try_recv().expect("not leader")),
        (0, party_result::NOT_LEADER, String::new())
    );
    assert!(target_rx.try_recv().is_err());

    // 2. Fill the 5-player party, then leader invites target -> ERR_GROUP_FULL with empty name (GroupHandler.cpp:147).
    let mut full_group = group_registry.get(&group_guid).expect("group");
    assert!(full_group.add_member(m3));
    assert!(full_group.add_member(m4));
    assert!(full_group.add_member(m5));
    group_registry.register_group_like_cpp(group_guid, full_group);

    let (mut leader_session, leader_send_rx) = make_session_with_send();
    leader_session.set_player_guid(Some(leader));
    set_loaded_identity(&mut leader_session, 0, 1, 1, 80, 0);
    leader_session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    leader_session.set_player_registry(Arc::clone(&player_registry));
    leader_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));
    party_invite(
        &mut leader_session,
        party_invite_packet(target, "Player206", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("group full")),
        (0, party_result::GROUP_FULL, String::new())
    );
    assert!(target_rx.try_recv().is_err());
}

#[tokio::test]
async fn party_invite_canonical_name_decline_uninvite_and_pending_leader_leave_like_cpp() {
    let leader = ObjectGuid::create_player(1, 301);
    let target_a = ObjectGuid::create_player(1, 302);
    let target_b = ObjectGuid::create_player(1, 303);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let group_registry = Arc::new(GroupRegistry::default());
    let pending_invites = Arc::new(PendingInvites::default());

    let (leader_tx, leader_rx) = bounded(16);
    let (a_tx, a_rx) = bounded(16);
    let (b_tx, b_rx) = bounded(16);
    player_registry.register_or_replace(
        leader,
        broadcast_info(leader, leader_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        target_a,
        broadcast_info(target_a, a_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        target_b,
        broadcast_info(target_b, b_tx),
        Default::default(),
    );

    let (mut leader_session, leader_send_rx) = make_session_with_send();
    leader_session.set_player_guid(Some(leader));
    set_loaded_identity(&mut leader_session, 0, 1, 1, 80, 0);
    leader_session.set_player_registry(Arc::clone(&player_registry));
    leader_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    let (mut a_session, _a_send_rx) = make_session_with_send();
    a_session.set_player_guid(Some(target_a));
    set_loaded_identity(&mut a_session, 0, 1, 1, 80, 0);
    a_session.set_player_registry(Arc::clone(&player_registry));
    a_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    // 1. Different casing in CMSG_PARTY_INVITE resolves to canonical target name in PartyCommandResult.
    party_invite(
        &mut leader_session,
        party_invite_packet(target_a, "pLaYeR302", None, 0),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("canonical ok")),
        (0, party_result::OK, "Player302".to_owned())
    );
    let _ = recv_dispatched_packet(&a_rx, "target A invite");

    // 2. Decline sends SMSG_GROUP_DECLINE to leader and cleans up pending group (leader + target_a).
    party_invite_response(
        &mut a_session,
        party_invite_response_packet(false, Some(0), None),
    )
    .await;
    let decline_bytes = recv_dispatched_packet(&leader_rx, "SMSG_GROUP_DECLINE");
    let mut decline_pkt = WorldPacket::from_bytes(&decline_bytes);
    assert_eq!(
        decline_pkt.read_uint16().unwrap(),
        ServerOpcodes::GroupDecline as u16
    );
    assert!(pending_invites.get(&target_a).is_none());
    assert!(pending_invites.get(&leader).is_none());

    // 3. Re-invite A and B into uncreated pending group:
    //    - Uninvite before group creation returns ERR_NOT_IN_GROUP (Player::CanUninviteFromGroup, Player.cpp:25119)
    //    - Leader LeaveGroup cancels all pending invites and returns PARTY_OP_LEAVE OK (GroupHandler.cpp:355-359)
    party_invite(
        &mut leader_session,
        party_invite_packet(target_a, "Player302", None, 0),
    )
    .await;
    let _ = leader_send_rx.try_recv().expect("ok A");
    let _ = recv_dispatched_packet(&a_rx, "invite A");
    party_invite(
        &mut leader_session,
        party_invite_packet(target_b, "Player303", None, 0),
    )
    .await;
    let _ = leader_send_rx.try_recv().expect("ok B");
    let _ = recv_dispatched_packet(&b_rx, "invite B");

    party_uninvite(
        &mut leader_session,
        party_uninvite_packet(target_a, Some(0), ""),
    )
    .await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("uninvite not in group")),
        (1, party_result::NOT_IN_GROUP, String::new())
    );
    assert!(pending_invites.get(&target_a).is_some());
    assert!(pending_invites.get(&target_b).is_some());

    leave_group(&mut leader_session, leave_group_packet(Some(0))).await;
    assert_eq!(
        decode_party_command_result(&leader_send_rx.try_recv().expect("leave pending ok")),
        (2, party_result::OK, String::new())
    );
    assert!(pending_invites.get(&target_a).is_none());
    assert!(pending_invites.get(&target_b).is_none());
    assert!(pending_invites.get(&leader).is_none());

    // 4. Once a group exists, leader uninviting a pending invitee cancels the invite silently
    //    (GroupHandler.cpp:284-288).
    let mut created_group = GroupInfo::new(leader);
    assert!(created_group.add_member(target_a));
    let created_group_guid = created_group.group_guid;
    group_registry.register_group_like_cpp(created_group_guid, created_group);
    leader_session
        .social
        .set_group_guid_for_test_like_cpp(Some(created_group_guid));
    party_invite(
        &mut leader_session,
        party_invite_packet(target_b, "Player303", None, 0),
    )
    .await;
    let _ = leader_send_rx.try_recv().expect("ok B existing group");
    let _ = recv_dispatched_packet(&b_rx, "invite B existing group");
    assert!(pending_invites.get(&target_b).is_some());

    party_uninvite(
        &mut leader_session,
        party_uninvite_packet(target_b, Some(0), ""),
    )
    .await;
    assert!(pending_invites.get(&target_b).is_none());
    assert!(leader_send_rx.try_recv().is_err());
    assert!(group_registry.get(&created_group_guid).is_some());
}

#[tokio::test]
async fn party_invite_response_missing_leader_clears_all_pending_invites_like_cpp() {
    let leader = ObjectGuid::create_player(1, 401);
    let target_a = ObjectGuid::create_player(1, 402);
    let target_b = ObjectGuid::create_player(1, 403);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let group_registry = Arc::new(GroupRegistry::default());
    let pending_invites = Arc::new(PendingInvites::default());

    let invite = wow_social::group::PendingInviteLikeCpp::new_pending_group(
        leader,
        GROUP_CATEGORY_HOME_LIKE_CPP,
    );
    pending_invites.seed_invite_like_cpp(leader, invite);
    pending_invites.seed_invite_like_cpp(target_a, invite);
    pending_invites.seed_invite_like_cpp(target_b, invite);

    let (mut a_session, _a_send_rx) = make_session_with_send();
    a_session.set_player_guid(Some(target_a));
    set_loaded_identity(&mut a_session, 0, 1, 1, 80, 0);
    a_session.set_player_registry(Arc::clone(&player_registry));
    a_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    // Leader is not online in player_registry -> GroupHandler.cpp:223 clears all pending invites.
    party_invite_response(
        &mut a_session,
        party_invite_response_packet(true, Some(0), None),
    )
    .await;
    assert!(pending_invites.get(&leader).is_none());
    assert!(pending_invites.get(&target_a).is_none());
    assert!(pending_invites.get(&target_b).is_none());
    assert_eq!(group_registry.member_group_state_like_cpp(target_a), None);
}

#[tokio::test]
async fn party_invite_instance_category_mismatch_and_disband_category_preservation_like_cpp() {
    let leader = ObjectGuid::create_player(1, 501);
    let invitee = ObjectGuid::create_player(1, 502);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    let group_registry = Arc::new(GroupRegistry::default());
    let pending_invites = Arc::new(PendingInvites::default());

    let (leader_tx, _leader_rx) = bounded(16);
    let (leader_cmd_tx, leader_observed_rx) = flume::unbounded();
    player_registry.register_or_replace(
        leader,
        broadcast_info_with_command_tx(leader, leader_tx, leader_cmd_tx),
        Default::default(),
    );
    let (invitee_tx, _invitee_rx) = bounded(16);
    player_registry.register_or_replace(
        invitee,
        broadcast_info(invitee, invitee_tx),
        Default::default(),
    );

    let instance_category = wow_social::group::GROUP_CATEGORY_INSTANCE_LIKE_CPP;
    let invite =
        wow_social::group::PendingInviteLikeCpp::new_pending_group(leader, instance_category);
    pending_invites.seed_invite_like_cpp(leader, invite);
    pending_invites.seed_invite_like_cpp(invitee, invite);

    let (mut invitee_session, _invitee_send_rx) = make_session_with_send();
    invitee_session.set_player_guid(Some(invitee));
    set_loaded_identity(&mut invitee_session, 0, 1, 1, 80, 0);
    invitee_session.set_player_registry(Arc::clone(&player_registry));
    invitee_session.set_group_registry(Arc::clone(&group_registry), Arc::clone(&pending_invites));

    // 1. Mismatched party_index (HOME instead of INSTANCE) is ignored and keeps invite pending.
    party_invite_response(
        &mut invitee_session,
        party_invite_response_packet(true, Some(GROUP_CATEGORY_HOME_LIKE_CPP), None),
    )
    .await;
    assert_eq!(pending_invites.get(&invitee), Some(invite));

    // 2. Matching party_index creates the group with GROUP_CATEGORY_INSTANCE.
    party_invite_response(
        &mut invitee_session,
        party_invite_response_packet(true, Some(instance_category), None),
    )
    .await;
    let group_guid = group_registry
        .member_group_state_like_cpp(invitee)
        .expect("instance group created")
        .group_guid;
    assert_eq!(
        group_registry
            .get(&group_guid)
            .expect("group info")
            .group_category_like_cpp(),
        instance_category
    );
    let join_cmd = std::iter::from_fn(|| leader_observed_rx.try_recv().ok())
        .find_map(|cmd| match cmd {
            SessionCommand::ApplyGroupJoinLikeCpp(cmd) => Some(cmd),
            _ => None,
        })
        .expect("leader join command");
    assert_eq!(join_cmd.group_guid, group_guid);
    assert_eq!(join_cmd.category, instance_category);

    // 3. Invitee leaves the instance group -> disband propagates GROUP_CATEGORY_INSTANCE to leader.
    leave_group(
        &mut invitee_session,
        leave_group_packet(Some(instance_category)),
    )
    .await;
    let removal_cmd = std::iter::from_fn(|| leader_observed_rx.try_recv().ok())
        .find_map(|cmd| match cmd {
            SessionCommand::ApplyGroupRemovalLikeCpp(cmd) => Some(cmd),
            _ => None,
        })
        .expect("leader removal command");
    assert_eq!(removal_cmd.group_guid, group_guid);
    assert_eq!(removal_cmd.category, instance_category);
    assert!(removal_cmd.send_group_destroyed);
    assert!(group_registry.get(&group_guid).is_none());
}
