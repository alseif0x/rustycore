// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session addon chat routing and restriction tests.

use super::*;

#[tokio::test]
async fn party_addon_routes_to_same_subgroup_except_sender_like_cpp() {
    let leader = ObjectGuid::create_player(1, 401);
    let same_subgroup = ObjectGuid::create_player(1, 402);
    let other_subgroup = ObjectGuid::create_player(1, 403);
    let (mut host, player_registry, _leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (same_tx, _same_rx) = flume::bounded(8);
    let (other_tx, _other_rx) = flume::bounded(8);
    let (same_command_tx, same_command_rx) = flume::bounded(8);
    let (other_command_tx, other_command_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        same_subgroup,
        broadcast_info_with_command_tx(same_subgroup, same_tx, same_command_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        other_subgroup,
        broadcast_info_with_command_tx(other_subgroup, other_tx, other_command_tx),
        Default::default(),
    );

    let mut group = GroupInfo::new(leader);
    group.convert_to_raid_like_cpp();
    group.add_member(same_subgroup);
    group.add_member(other_subgroup);
    assert!(group.change_member_group_like_cpp(other_subgroup, 1));
    let group_guid = group.group_guid;
    let group_registry = Arc::new(GroupRegistry::default());
    group_registry.register_group_like_cpp(group_guid, group);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_with_policy_like_cpp(chat_addon_packet(
            ChatMsg::Party,
            "ABC",
            "payload",
        ))
        .await;

    let command = expect_addon_command(&same_command_rx);
    assert_eq!(command.prefix, "ABC");
    assert_eq!(chat_slash_cmd(&command.packet_bytes), ChatMsg::Party as u8);
    assert_eq!(chat_language(&command.packet_bytes), LANG_ADDON_LIKE_CPP);
    assert!(other_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn addon_channel_config_blocks_addon_delivery_like_cpp() {
    let leader = ObjectGuid::create_player(1, 411);
    let member = ObjectGuid::create_player(1, 412);
    let (mut host, player_registry, _leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (member_tx, _member_rx) = flume::bounded(8);
    let (member_command_tx, member_command_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        member,
        broadcast_info_with_command_tx(member, member_tx, member_command_tx),
        Default::default(),
    );

    let mut group = GroupInfo::new(leader);
    group.add_member(member);
    let group_guid = group.group_guid;
    let group_registry = Arc::new(GroupRegistry::default());
    group_registry.register_group_like_cpp(group_guid, group);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));
    let chat_policy = ChatPolicyCatalogsLikeCpp {
        addon_channel: false,
        ..ChatPolicyCatalogsLikeCpp::default()
    };

    host.chat_cx_with_policy(&chat_policy)
        .handle_chat_addon_message_with_policy_like_cpp(chat_addon_packet(
            ChatMsg::Party,
            "ABC",
            "payload",
        ))
        .await;

    assert!(member_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn addon_whisper_routes_to_named_registered_target_like_cpp() {
    let sender = ObjectGuid::create_player(1, 421);
    let target = ObjectGuid::create_player(1, 422);
    let (mut host, player_registry, _sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (target_tx, _target_rx) = flume::bounded(8);
    let (target_command_tx, target_command_rx) = flume::bounded(8);
    let mut target_info = broadcast_info_with_command_tx(target, target_tx, target_command_tx);
    target_info.identity.player_name = "Target".to_string();
    player_registry.register_or_replace(target, target_info, Default::default());

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_whisper_with_policy_like_cpp(chat_addon_whisper_packet(
            "Target", "ABC", "payload",
        ))
        .await;

    let command = expect_addon_command(&target_command_rx);
    assert_eq!(command.prefix, "ABC");
    assert_eq!(
        chat_slash_cmd(&command.packet_bytes),
        ChatMsg::Whisper as u8
    );
    assert_eq!(chat_language(&command.packet_bytes), LANG_ADDON_LIKE_CPP);
    assert_eq!(chat_text(&command.packet_bytes), "payload");
}

#[tokio::test]
async fn targeted_addon_whisper_routes_logged_payload_like_cpp() {
    let sender = ObjectGuid::create_player(1, 425);
    let target = ObjectGuid::create_player(1, 426);
    let (mut host, player_registry, _sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (target_tx, _target_rx) = flume::bounded(8);
    let (target_command_tx, target_command_rx) = flume::bounded(8);
    let mut target_info = broadcast_info_with_command_tx(target, target_tx, target_command_tx);
    target_info.identity.player_name = "Target".to_string();
    player_registry.register_or_replace(target, target_info, Default::default());

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_targeted_with_policy_like_cpp(chat_addon_targeted_packet(
            ChatMsg::Whisper,
            "ABC",
            "payload",
            "Target",
            ObjectGuid::EMPTY,
            true,
        ))
        .await;

    let command = expect_addon_command(&target_command_rx);
    assert_eq!(command.prefix, "ABC");
    assert_eq!(
        chat_slash_cmd(&command.packet_bytes),
        ChatMsg::Whisper as u8
    );
    assert_eq!(
        chat_language(&command.packet_bytes),
        LANG_ADDON_LOGGED_LIKE_CPP
    );
    assert_eq!(chat_text(&command.packet_bytes), "payload");
}

#[tokio::test]
async fn targeted_party_addon_uses_group_routing_like_cpp() {
    let leader = ObjectGuid::create_player(1, 427);
    let member = ObjectGuid::create_player(1, 428);
    let (mut host, player_registry, _leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (member_tx, _member_rx) = flume::bounded(8);
    let (member_command_tx, member_command_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        member,
        broadcast_info_with_command_tx(member, member_tx, member_command_tx),
        Default::default(),
    );

    let mut group = GroupInfo::new(leader);
    group.add_member(member);
    let group_guid = group.group_guid;
    let group_registry = Arc::new(GroupRegistry::default());
    group_registry.register_group_like_cpp(group_guid, group);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_targeted_with_policy_like_cpp(chat_addon_targeted_packet(
            ChatMsg::Party,
            "ABC",
            "payload",
            "IgnoredTarget",
            ObjectGuid::EMPTY,
            false,
        ))
        .await;

    let command = expect_addon_command(&member_command_rx);
    assert_eq!(command.prefix, "ABC");
    assert_eq!(chat_slash_cmd(&command.packet_bytes), ChatMsg::Party as u8);
    assert_eq!(chat_language(&command.packet_bytes), LANG_ADDON_LIKE_CPP);
}

#[tokio::test]
async fn addon_whisper_missing_target_sends_notfound_like_cpp() {
    let sender = ObjectGuid::create_player(1, 431);
    let (mut host, _player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_whisper_with_policy_like_cpp(chat_addon_whisper_packet(
            "Missing", "ABC", "payload",
        ))
        .await;

    let notfound = sender_rx.try_recv().expect("notfound packet");
    let mut packet = WorldPacket::from_bytes(&notfound);
    assert_eq!(
        packet.read_uint16().expect("opcode"),
        ServerOpcodes::ChatPlayerNotfound as u16
    );
}

#[tokio::test]
async fn addon_whisper_level_requirement_blocks_delivery_like_cpp() {
    let sender = ObjectGuid::create_player(1, 441);
    let target = ObjectGuid::create_player(1, 442);
    let (mut host, player_registry, _sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (target_tx, _target_rx) = flume::bounded(8);
    let (target_command_tx, target_command_rx) = flume::bounded(8);
    let mut target_info = broadcast_info_with_command_tx(target, target_tx, target_command_tx);
    target_info.identity.player_name = "Target".to_string();
    player_registry.register_or_replace(target, target_info, Default::default());
    host.fixtures.identity.player_level = 1;
    host.config.chat_level_requirements_like_cpp = ChatLevelRequirementsLikeCpp {
        whisper: 2,
        ..ChatLevelRequirementsLikeCpp::default()
    };

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_addon_message_whisper_with_policy_like_cpp(chat_addon_whisper_packet(
            "Target", "ABC", "payload",
        ))
        .await;

    assert!(target_command_rx.try_recv().is_err());
}
