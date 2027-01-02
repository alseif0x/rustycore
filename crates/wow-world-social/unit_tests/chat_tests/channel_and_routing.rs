// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session chat channel, addon-prefix, and routing handler tests
//! migrated out of `wow-world` (`#1441` T2b).

use super::*;

#[tokio::test]
async fn unregister_all_addon_prefixes_preserves_filter_flag_like_cpp() {
    let (mut host, _send_rx) = SocialTestHost::new();
    host.social
        .set_addon_filter_for_test_like_cpp(vec!["ABC".to_string()], true);
    assert!(host.social.is_addon_registered_like_cpp("ABC"));

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_unregister_all_addon_prefixes(WorldPacket::from_bytes(&[]))
        .await;

    assert!(
        host.social
            .registered_addon_prefixes_for_test_like_cpp()
            .is_empty()
    );
    assert!(host.social.addon_message_filter_enabled_for_test_like_cpp());
    assert!(!host.social.is_addon_registered_like_cpp("ABC"));
}

#[tokio::test]
async fn chat_join_channel_invalid_custom_name_sends_notice_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.write_bit(false);
    pkt.write_bits(4, 7);
    pkt.write_bits(0, 7);
    pkt.write_string("1bad");
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_join_channel(pkt)
        .await;

    let bytes = send_rx.try_recv().expect("channel notify packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::ChannelNotify as u16
    );
    let mut payload = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(
        payload.read_bits(6).unwrap() as u8,
        wow_packet::packets::chat::CHAT_INVALID_NAME_NOTICE_LIKE_CPP
    );
    assert_eq!(payload.read_bits(7).unwrap(), 4);
}

#[tokio::test]
async fn chat_join_channel_too_long_custom_name_sends_notice_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let channel_name = "A".repeat(MAX_CHANNEL_NAME_STR_LIKE_CPP + 1);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.write_bit(false);
    pkt.write_bits(channel_name.len() as u32, 7);
    pkt.write_bits(0, 7);
    pkt.write_string(&channel_name);
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_join_channel(pkt)
        .await;

    let bytes = send_rx.try_recv().expect("channel notify packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::ChannelNotify as u16
    );
    let mut payload = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(
        payload.read_bits(6).unwrap() as u8,
        wow_packet::packets::chat::CHAT_INVALID_NAME_NOTICE_LIKE_CPP
    );
    assert_eq!(payload.read_bits(7).unwrap(), channel_name.len() as u32);
}

#[tokio::test]
async fn chat_leave_channel_empty_request_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(0);
    pkt.write_bits(0, 7);
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_leave_channel(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_channel_command_without_channel_mgr_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bits(5, 7);
    pkt.write_string("Trade");
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_command(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_channel_player_command_too_long_name_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let player_name = "P".repeat(MAX_CHANNEL_NAME_STR_LIKE_CPP);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bits(5, 7);
    pkt.write_bits(player_name.len() as u32, 9);
    pkt.write_string("Trade");
    pkt.write_string(&player_name);
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_player_command(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_channel_password_without_channel_mgr_is_silent_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bits(5, 7);
    pkt.write_bits(4, 7);
    pkt.write_string("Trade");
    pkt.write_string("pass");
    pkt.reset_read();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_password(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_report_filtered_empty_stub_sends_no_response_like_cpp() {
    let sender = ObjectGuid::create_player(1, 100);
    let (mut host, _registry, send_rx) = host_for_chat_routing_like_cpp(sender);

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_report_filtered(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_report_ignored_notifies_ignored_player_like_cpp() {
    let reporter = ObjectGuid::create_player(1, 101);
    let ignored = ObjectGuid::create_player(1, 102);
    let (mut host, registry, reporter_rx) = host_for_chat_routing_like_cpp(reporter);
    let (ignored_tx, ignored_rx) = flume::bounded(8);
    registry.register_or_replace(
        ignored,
        broadcast_info(ignored, ignored_tx),
        Default::default(),
    );

    let mut writer = WorldPacket::new_empty();
    writer.write_packed_guid(&ignored);
    writer.write_uint8(0);
    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_report_ignored(WorldPacket::from_bytes(writer.data()))
        .await;

    assert_eq!(
        chat_slash_cmd(&ignored_rx.try_recv().expect("ignored notification")),
        ChatMsg::Ignored as u8
    );
    assert!(reporter_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_register_addon_prefixes_accumulates_and_updates_filter_like_cpp() {
    let sender = ObjectGuid::create_player(1, 103);
    let (mut host, _registry, send_rx) = host_for_chat_routing_like_cpp(sender);

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_register_addon_prefixes(chat_register_addon_prefixes_packet(&["ABC", "DEF"]))
        .await;
    assert_eq!(
        host.social.registered_addon_prefixes_for_test_like_cpp(),
        vec!["ABC", "DEF"]
    );
    assert!(host.social.addon_message_filter_enabled_for_test_like_cpp());

    let too_many = vec!["X"; ChatRegisterAddonPrefixes::MAX_PREFIXES - 1];
    host.chat_cx_with_policy(&policy)
        .handle_chat_register_addon_prefixes(chat_register_addon_prefixes_packet(&too_many))
        .await;
    assert_eq!(
        host.social
            .registered_addon_prefixes_for_test_like_cpp()
            .len(),
        ChatRegisterAddonPrefixes::MAX_PREFIXES + 1
    );
    assert!(!host.social.addon_message_filter_enabled_for_test_like_cpp());
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn party_chat_routes_only_to_sender_subgroup_like_cpp() {
    let leader = ObjectGuid::create_player(1, 101);
    let same_subgroup = ObjectGuid::create_player(1, 102);
    let other_subgroup = ObjectGuid::create_player(1, 103);
    let (mut host, player_registry, leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (same_tx, same_rx) = flume::bounded(8);
    let (other_tx, other_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        same_subgroup,
        broadcast_info(same_subgroup, same_tx),
        Default::default(),
    );
    player_registry.register_or_replace(
        other_subgroup,
        broadcast_info(other_subgroup, other_tx),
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
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageParty, "party"),
            ChatMsg::Party,
        )
        .await;

    assert_eq!(
        chat_slash_cmd(&leader_rx.try_recv().expect("leader party echo")),
        ChatMsg::PartyLeader as u8
    );
    assert_eq!(
        chat_slash_cmd(&same_rx.try_recv().expect("same subgroup party chat")),
        ChatMsg::PartyLeader as u8
    );
    assert!(other_rx.try_recv().is_err());
}

#[tokio::test]
async fn raid_chat_routes_to_all_raid_members_like_cpp() {
    let leader = ObjectGuid::create_player(1, 201);
    let member = ObjectGuid::create_player(1, 202);
    let (mut host, player_registry, leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (member_tx, member_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        member,
        broadcast_info(member, member_tx),
        Default::default(),
    );

    let mut group = GroupInfo::new(leader);
    group.convert_to_raid_like_cpp();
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
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageRaid, "raid"),
            ChatMsg::Raid,
        )
        .await;

    assert_eq!(
        chat_slash_cmd(&leader_rx.try_recv().expect("leader raid echo")),
        ChatMsg::RaidLeader as u8
    );
    assert_eq!(
        chat_slash_cmd(&member_rx.try_recv().expect("member raid chat")),
        ChatMsg::RaidLeader as u8
    );
}

#[tokio::test]
async fn raid_warning_in_party_requires_party_raid_warnings_config_like_cpp() {
    let leader = ObjectGuid::create_player(1, 203);
    let member = ObjectGuid::create_player(1, 204);
    let (mut host, player_registry, leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (member_tx, member_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        member,
        broadcast_info(member, member_tx),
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
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageRaidWarning, "blocked"),
            ChatMsg::RaidWarning,
        )
        .await;

    assert!(leader_rx.try_recv().is_err());
    assert!(member_rx.try_recv().is_err());
}

#[tokio::test]
async fn party_raid_warnings_config_allows_party_raid_warning_like_cpp() {
    let leader = ObjectGuid::create_player(1, 205);
    let member = ObjectGuid::create_player(1, 206);
    let (mut host, player_registry, leader_rx) = host_for_chat_routing_like_cpp(leader);
    let (member_tx, member_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        member,
        broadcast_info(member, member_tx),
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
    host.config.party_raid_warnings_like_cpp = true;

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageRaidWarning, "party warning"),
            ChatMsg::RaidWarning,
        )
        .await;

    assert_eq!(
        chat_slash_cmd(&leader_rx.try_recv().expect("leader warning")),
        ChatMsg::RaidWarning as u8
    );
    assert_eq!(
        chat_slash_cmd(&member_rx.try_recv().expect("member warning")),
        ChatMsg::RaidWarning as u8
    );
}

#[tokio::test]
async fn guild_chat_does_not_leak_to_nearby_players_without_guild_registry_like_cpp() {
    let sender = ObjectGuid::create_player(1, 301);
    let nearby = ObjectGuid::create_player(1, 302);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageGuild, "guild"),
            ChatMsg::Guild,
        )
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
    assert!(!host_is_disconnecting(&host));
}

#[tokio::test]
async fn channel_chat_does_not_leak_without_channel_mgr_like_cpp() {
    let sender = ObjectGuid::create_player(1, 321);
    let nearby = ObjectGuid::create_player(1, 322);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_message_with_policy_like_cpp(chat_channel_message_packet(
            "General", "channel",
        ))
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
    assert!(!host_is_disconnecting(&host));
}

#[tokio::test]
async fn update_aadc_status_forces_chat_enabled_like_cpp() {
    let sender = ObjectGuid::create_player(1, 331);
    let (mut host, _player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let mut writer = WorldPacket::new_empty();
    writer.write_bit(true);
    writer.flush_bits();

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_update_aadc_status(WorldPacket::from_bytes(writer.data()))
        .await;

    let bytes = sender_rx.try_recv().expect("AADC status response");
    let mut response = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        response.read_uint16().expect("opcode"),
        ServerOpcodes::UpdateAadcStatusResponse as u16
    );
    assert!(response.read_bit().expect("success"));
    assert!(!response.read_bit().expect("chat disabled"));
    assert!(response.is_empty());
}

#[tokio::test]
async fn say_uses_cpp_configured_listen_range_like_cpp() {
    let sender = ObjectGuid::create_player(1, 335);
    let nearby = ObjectGuid::create_player(1, 336);
    let far = ObjectGuid::create_player(1, 337);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (far_tx, far_rx) = flume::bounded(8);
    let chat_policy = ChatPolicyCatalogsLikeCpp {
        listen_ranges: ChatListenRangesLikeCpp {
            say: 40.0,
            text_emote: 25.0,
            yell: 300.0,
        },
        ..ChatPolicyCatalogsLikeCpp::default()
    };
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at(
            nearby,
            nearby_tx,
            wow_core::Position::new(30.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    player_registry.register_or_replace(
        far,
        broadcast_info_at(far, far_tx, wow_core::Position::new(41.0, 0.0, 0.0, 0.0)),
        Default::default(),
    );

    host.chat_cx_with_policy(&chat_policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageSay, "configured say"),
            ChatMsg::Say,
        )
        .await;

    assert_eq!(
        chat_text(&sender_rx.try_recv().expect("sender say echo")),
        "configured say"
    );
    assert_eq!(
        chat_text(&nearby_rx.try_recv().expect("nearby say")),
        "configured say"
    );
    assert!(far_rx.try_recv().is_err());
}

#[tokio::test]
async fn yell_uses_cpp_configured_listen_range_like_cpp() {
    let sender = ObjectGuid::create_player(1, 338);
    let nearby = ObjectGuid::create_player(1, 339);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    host.config.chat_listen_ranges_like_cpp = ChatListenRangesLikeCpp {
        say: 25.0,
        text_emote: 25.0,
        yell: 20.0,
    };
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at(
            nearby,
            nearby_tx,
            wow_core::Position::new(30.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageYell, "configured yell"),
            ChatMsg::Yell,
        )
        .await;

    assert_eq!(
        chat_text(&sender_rx.try_recv().expect("sender yell echo")),
        "configured yell"
    );
    assert!(nearby_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_emote_uses_cpp_configured_text_emote_range_like_cpp() {
    let sender = ObjectGuid::create_player(1, 340);
    let nearby = ObjectGuid::create_player(1, 341);
    let far = ObjectGuid::create_player(1, 342);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (far_tx, far_rx) = flume::bounded(8);
    host.config.chat_listen_ranges_like_cpp = ChatListenRangesLikeCpp {
        say: 25.0,
        text_emote: 40.0,
        yell: 300.0,
    };
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at(
            nearby,
            nearby_tx,
            wow_core::Position::new(30.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    player_registry.register_or_replace(
        far,
        broadcast_info_at(far, far_tx, wow_core::Position::new(41.0, 0.0, 0.0, 0.0)),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_emote_with_policy_like_cpp(chat_emote_packet("configured emote"))
        .await;

    assert_eq!(
        chat_text(&sender_rx.try_recv().expect("sender emote echo")),
        "configured emote"
    );
    assert_eq!(
        chat_text(&nearby_rx.try_recv().expect("nearby emote")),
        "configured emote"
    );
    assert!(far_rx.try_recv().is_err());
}

#[tokio::test]
async fn emote_client_does_not_publish_noop_clear_like_cpp() {
    let sender = ObjectGuid::create_player(1, 355);
    let (mut host, _player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_emote_like_cpp(WorldPacket::new_empty())
        .await;

    assert_eq!(host.social.player_emote_state_like_cpp(host.hub_ref()), 0);
    assert!(sender_rx.try_recv().is_err());
}

#[tokio::test]
async fn officer_chat_does_not_leak_to_nearby_players_without_guild_registry_like_cpp() {
    let sender = ObjectGuid::create_player(1, 311);
    let nearby = ObjectGuid::create_player(1, 312);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageOfficer, "officer"),
            ChatMsg::Officer,
        )
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
    assert!(!host_is_disconnecting(&host));
}

#[tokio::test]
async fn chat_strict_link_checking_kick_disconnects_on_invalid_link_like_cpp() {
    let sender = ObjectGuid::create_player(1, 353);
    let nearby = ObjectGuid::create_player(1, 354);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );
    let chat_policy = ChatPolicyCatalogsLikeCpp {
        strict_link_checking_kick: true,
        ..ChatPolicyCatalogsLikeCpp::default()
    };

    host.chat_cx_with_policy(&chat_policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageSay, "forged |x control"),
            ChatMsg::Say,
        )
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
    assert!(host_is_disconnecting(&host));
}

#[tokio::test]
async fn chat_message_truncates_at_newline_like_cpp() {
    let sender = ObjectGuid::create_player(1, 331);
    let (mut host, _player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageSay, "visible\nhidden"),
            ChatMsg::Say,
        )
        .await;

    let delivered = sender_rx.try_recv().expect("sender echo");
    assert_eq!(chat_text(&delivered), "visible");
}

#[tokio::test]
async fn chat_with_invalid_hyperlink_control_sequence_is_rejected_like_cpp() {
    let sender = ObjectGuid::create_player(1, 351);
    let nearby = ObjectGuid::create_player(1, 352);
    let (mut host, player_registry, sender_rx) = host_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );

    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_message_with_policy_like_cpp(
            chat_message_packet(ClientOpcodes::ChatMessageSay, "forged |x control"),
            ChatMsg::Say,
        )
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
}

#[tokio::test]
async fn channel_join_say_list_and_leave_route_through_channel_registry_like_cpp() {
    let alice = ObjectGuid::create_player(1, 401);
    let bob = ObjectGuid::create_player(1, 402);
    let (mut host, player_registry, alice_rx) = host_for_chat_routing_like_cpp(alice);
    let (bob_tx, bob_rx) = flume::bounded(16);
    player_registry.register_or_replace(bob, broadcast_info(bob, bob_tx), Default::default());

    let channel_reg = Arc::new(wow_social::channel::ChannelRegistry::new());
    host.core.directory.channel_registry = Some(Arc::clone(&channel_reg));

    // Pre-join Bob directly in the shared channel registry on the same faction (Alliance = 1).
    let _ =
        channel_reg.join_channel_like_cpp(1, 1, 0, 0, "RaidChat", "", bob, "Bob".to_string(), 1);

    // Alice joins "RaidChat" via handler -> receives ChannelNotifyJoined; Bob gets UserlistAdd + ChannelNotify.
    let mut join_pkt = WorldPacket::new_empty();
    join_pkt.write_int32(0);
    join_pkt.write_bit(false);
    join_pkt.write_bit(false);
    join_pkt.write_bits(8, 7);
    join_pkt.write_bits(0, 7);
    join_pkt.write_string("RaidChat");
    join_pkt.reset_read();
    let policy = host.chat_policy();
    host.chat_cx_with_policy(&policy)
        .handle_chat_join_channel(join_pkt)
        .await;
    let joined_bytes = alice_rx.try_recv().expect("alice ChannelNotifyJoined");
    let joined_opcode = u16::from_le_bytes([joined_bytes[0], joined_bytes[1]]);
    assert_eq!(joined_opcode, ServerOpcodes::ChannelNotifyJoined as u16);
    let bob_userlist = bob_rx.try_recv().expect("bob UserlistAdd");
    assert_eq!(
        u16::from_le_bytes([bob_userlist[0], bob_userlist[1]]),
        ServerOpcodes::UserlistAdd as u16
    );
    let bob_notice = bob_rx.try_recv().expect("bob join notice");
    assert_eq!(
        u16::from_le_bytes([bob_notice[0], bob_notice[1]]),
        ServerOpcodes::ChannelNotify as u16
    );

    // Alice sends a message in "RaidChat" -> both Alice and Bob receive ChatPkt.
    let mut say_pkt = WorldPacket::new_empty();
    say_pkt.write_int32(7); // Common
    say_pkt.write_packed_guid(&ObjectGuid::EMPTY);
    say_pkt.write_bits(8, 9);
    say_pkt.write_bits(11, 11);
    say_pkt.write_bit(false);
    say_pkt.flush_bits();
    say_pkt.write_string("RaidChat");
    say_pkt.write_string("pulling now");
    say_pkt.reset_read();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_message_with_policy_like_cpp(say_pkt)
        .await;
    assert_eq!(
        chat_text(&alice_rx.try_recv().expect("alice chat")),
        "pulling now"
    );
    assert_eq!(
        chat_text(&bob_rx.try_recv().expect("bob chat")),
        "pulling now"
    );

    // Alice lists members -> ChannelList.
    let mut list_writer = WorldPacket::new_empty();
    list_writer.write_uint16(ClientOpcodes::ChatChannelList as u16);
    list_writer.write_bits(8, 7);
    list_writer.flush_bits();
    list_writer.write_string("RaidChat");
    let mut list_pkt = WorldPacket::from_bytes(list_writer.data());
    list_pkt.skip_opcode();
    host.chat_cx_with_policy(&policy)
        .handle_chat_channel_command(list_pkt)
        .await;
    let list_bytes = alice_rx.try_recv().expect("alice ChannelList");
    assert_eq!(
        u16::from_le_bytes([list_bytes[0], list_bytes[1]]),
        ServerOpcodes::ChannelList as u16
    );

    // Alice leaves "RaidChat" -> Alice gets ChannelNotifyLeft, Bob gets ChannelNotify + UserlistRemove.
    let mut leave_pkt = WorldPacket::new_empty();
    leave_pkt.write_int32(0);
    leave_pkt.write_bits(8, 7);
    leave_pkt.flush_bits();
    leave_pkt.write_string("RaidChat");
    leave_pkt.reset_read();
    host.chat_cx_with_policy(&policy)
        .handle_chat_leave_channel(leave_pkt)
        .await;
    let left_bytes = alice_rx.try_recv().expect("alice ChannelNotifyLeft");
    assert_eq!(
        u16::from_le_bytes([left_bytes[0], left_bytes[1]]),
        ServerOpcodes::ChannelNotifyLeft as u16
    );
    let bob_remove = bob_rx.try_recv().expect("bob UserlistRemove");
    assert_eq!(
        u16::from_le_bytes([bob_remove[0], bob_remove[1]]),
        ServerOpcodes::UserlistRemove as u16
    );
    let bob_left_notice = bob_rx.try_recv().expect("bob leave notice");
    assert_eq!(
        u16::from_le_bytes([bob_left_notice[0], bob_left_notice[1]]),
        ServerOpcodes::ChannelNotify as u16
    );
}

#[test]
fn broadcast_raw_packet_routes_chat_over_realm_and_instance_opcodes_over_instance() {
    use wow_packet::ServerPacket;
    use wow_packet::packets::chat::ChatPkt;

    let sender_guid = ObjectGuid::create_player(1, 501);
    let listener_guid = ObjectGuid::create_player(1, 502);
    let (mut host, player_registry, _sender_rx) = host_for_chat_routing_like_cpp(sender_guid);
    let (listener_instance_tx, listener_instance_rx) = flume::unbounded();
    let (listener_realm_tx, listener_realm_rx) = flume::unbounded();
    let mut listener_reg = broadcast_info(listener_guid, listener_instance_tx);
    listener_reg.realm_send_tx = listener_realm_tx;
    player_registry.register_or_replace(listener_guid, listener_reg, Default::default());

    let chat_bytes = ChatPkt {
        msg_type: ChatMsg::Say,
        language: 7,
        sender_guid,
        sender_name: "Player501".to_string(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: "Realm chat".to_string(),
        virtual_realm: 1,
    }
    .to_bytes();
    let instance_bytes = wow_packet::packets::combat::AttackStart {
        attacker: sender_guid,
        victim: listener_guid,
    }
    .to_bytes();

    let policy = host.chat_policy();
    let cx = host.chat_cx_with_policy(&policy);
    cx.broadcast_raw_packet(chat_bytes, 25.0);
    cx.broadcast_raw_packet(instance_bytes, 25.0);

    let realm_pkt = listener_realm_rx
        .try_recv()
        .expect("SMSG_CHAT must route over REALM socket");
    assert_eq!(
        u16::from_le_bytes([realm_pkt[0], realm_pkt[1]]),
        ServerOpcodes::Chat as u16
    );
    assert!(
        listener_realm_rx.try_recv().is_err(),
        "INSTANCE opcode must not route over REALM socket"
    );

    let instance_pkt = listener_instance_rx
        .try_recv()
        .expect("INSTANCE opcode must route over INSTANCE socket");
    assert_eq!(
        u16::from_le_bytes([instance_pkt[0], instance_pkt[1]]),
        ServerOpcodes::AttackStart as u16
    );
    assert!(
        listener_instance_rx.try_recv().is_err(),
        "SMSG_CHAT must not route over INSTANCE socket"
    );
}
