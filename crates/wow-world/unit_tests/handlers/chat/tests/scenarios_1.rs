//! Chat handlers World-composition regression scenarios (`send_text_emote` and
//! `dispatch_packet` process-policy borrow). Single-session chat handler tests
//! live in `wow-world-social/unit_tests/chat_tests/`.

use super::*;
use crate::handlers::test_support::session_helpers::text_emote;

#[tokio::test]
async fn send_text_emote_uses_cpp_configured_text_emote_range_like_cpp() {
    let sender = ObjectGuid::create_player(1, 343);
    let nearby = ObjectGuid::create_player(1, 344);
    let far = ObjectGuid::create_player(1, 345);
    let (mut session, player_registry, _sender_rx) = session_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (nearby_command_tx, nearby_command_rx) = flume::bounded(8);
    let (far_tx, far_rx) = flume::bounded(8);
    let (far_command_tx, far_command_rx) = flume::bounded(8);
    session.set_chat_listen_ranges_like_cpp(ChatListenRangesLikeCpp {
        say: 25.0,
        text_emote: 40.0,
        yell: 300.0,
    });
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at_with_command_tx(
            nearby,
            nearby_tx,
            nearby_command_tx,
            wow_core::Position::new(30.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    player_registry.register_or_replace(
        far,
        broadcast_info_at_with_command_tx(
            far,
            far_tx,
            far_command_tx,
            wow_core::Position::new(41.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    set_emotes_text_entries(
        &mut session,
        [emotes_text_entry(66, EMOTE_STATE_SIT_LIKE_CPP as u16)],
    );

    text_emote(&mut session, text_emote_packet(66, 7)).await;

    let nearby_text_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(
        text_emote_fields(&nearby_text_command.packet_bytes),
        (66, 7)
    );
    assert!(nearby_rx.try_recv().is_err());
    assert!(far_rx.try_recv().is_err());
    assert!(nearby_command_rx.try_recv().is_err());
    assert!(far_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn send_text_emote_filters_visible_map_instance_like_cpp() {
    let sender = ObjectGuid::create_player(1, 346);
    let target = ObjectGuid::create_player(1, 347);
    let nearby = ObjectGuid::create_player(1, 348);
    let other_instance = ObjectGuid::create_player(1, 349);
    let not_in_world = ObjectGuid::create_player(1, 350);
    let (mut session, player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    let (target_tx, target_rx) = flume::bounded(8);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (nearby_command_tx, nearby_command_rx) = flume::bounded(8);
    let (other_instance_tx, other_instance_rx) = flume::bounded(8);
    let (other_instance_command_tx, other_instance_command_rx) = flume::bounded(8);
    let (not_in_world_tx, not_in_world_rx) = flume::bounded(8);
    let (not_in_world_command_tx, not_in_world_command_rx) = flume::bounded(8);
    session.set_chat_listen_ranges_like_cpp(ChatListenRangesLikeCpp {
        say: 25.0,
        text_emote: 40.0,
        yell: 300.0,
    });
    player_registry.register_or_replace(
        target,
        broadcast_info_at(
            target,
            target_tx,
            wow_core::Position::new(60.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at_with_command_tx(
            nearby,
            nearby_tx,
            nearby_command_tx,
            wow_core::Position::new(20.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    let mut other_instance_info = broadcast_info_at_with_command_tx(
        other_instance,
        other_instance_tx,
        other_instance_command_tx,
        wow_core::Position::new(20.0, 0.0, 0.0, 0.0),
    );
    other_instance_info.placement.instance_id = 1;
    player_registry.register_or_replace(other_instance, other_instance_info, Default::default());
    let mut not_in_world_info = broadcast_info_at_with_command_tx(
        not_in_world,
        not_in_world_tx,
        not_in_world_command_tx,
        wow_core::Position::new(20.0, 0.0, 0.0, 0.0),
    );
    not_in_world_info.placement.is_in_world = false;
    player_registry.register_or_replace(not_in_world, not_in_world_info, Default::default());
    set_emotes_text_entries(
        &mut session,
        [emotes_text_entry(66, EMOTE_STATE_SIT_LIKE_CPP as u16)],
    );

    text_emote(&mut session, text_emote_packet_with_target(target, 66, 7)).await;

    assert_eq!(
        text_emote_fields_with_target(&sender_rx.try_recv().expect("sender text emote")),
        (66, 7, target)
    );
    let nearby_text_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(
        text_emote_fields_with_target(&nearby_text_command.packet_bytes),
        (66, 7, target)
    );
    assert!(nearby_rx.try_recv().is_err());
    assert!(target_rx.try_recv().is_err());
    assert!(other_instance_rx.try_recv().is_err());
    assert!(not_in_world_rx.try_recv().is_err());
    assert!(nearby_command_rx.try_recv().is_err());
    assert!(other_instance_command_rx.try_recv().is_err());
    assert!(not_in_world_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn send_text_emote_requires_cpp_emotes_text_entry_like_cpp() {
    let sender = ObjectGuid::create_player(1, 351);
    let nearby = ObjectGuid::create_player(1, 352);
    let (mut session, player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info(nearby, nearby_tx),
        Default::default(),
    );
    set_emotes_text_entries(&mut session, Vec::<wow_data::EmotesTextEntry>::new());

    text_emote(&mut session, text_emote_packet(66, 7)).await;

    assert!(sender_rx.try_recv().is_err());
    assert!(nearby_rx.try_recv().is_err());
}

#[tokio::test]
async fn send_text_emote_translates_emotes_text_and_uses_cpp_order_and_ranges_like_cpp() {
    let sender = ObjectGuid::create_player(1, 348);
    let nearby = ObjectGuid::create_player(1, 349);
    let far = ObjectGuid::create_player(1, 350);
    let (mut session, player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (nearby_command_tx, nearby_command_rx) = flume::bounded(8);
    let (far_tx, far_rx) = flume::bounded(8);
    let (far_command_tx, far_command_rx) = flume::bounded(8);
    session.set_chat_listen_ranges_like_cpp(ChatListenRangesLikeCpp {
        say: 25.0,
        text_emote: 40.0,
        yell: 300.0,
    });
    player_registry.register_or_replace(
        nearby,
        broadcast_info_at_with_command_tx(
            nearby,
            nearby_tx,
            nearby_command_tx,
            wow_core::Position::new(30.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    player_registry.register_or_replace(
        far,
        broadcast_info_at_with_command_tx(
            far,
            far_tx,
            far_command_tx,
            wow_core::Position::new(60.0, 0.0, 0.0, 0.0),
        ),
        Default::default(),
    );
    set_emotes_text_entries(&mut session, [emotes_text_entry(66, 3)]);

    text_emote(
        &mut session,
        text_emote_packet_with_visuals(66, 7, &[101, 202], 9),
    )
    .await;

    assert_eq!(
        emote_message_fields(&sender_rx.try_recv().expect("sender anim emote")),
        (3, Vec::new(), 9)
    );
    assert_eq!(
        text_emote_fields(&sender_rx.try_recv().expect("sender text emote")),
        (66, 7)
    );
    let nearby_anim_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(
        emote_message_fields(&nearby_anim_command.packet_bytes),
        (3, Vec::new(), 9)
    );
    let nearby_text_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(
        text_emote_fields(&nearby_text_command.packet_bytes),
        (66, 7)
    );
    let far_anim_command = expect_send_if_visible_command(&far_command_rx);
    assert_eq!(
        emote_message_fields(&far_anim_command.packet_bytes),
        (3, Vec::new(), 9)
    );
    assert!(nearby_rx.try_recv().is_err());
    assert!(far_rx.try_recv().is_err());
    assert!(nearby_command_rx.try_recv().is_err());
    assert!(far_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn send_text_emote_keeps_spell_visual_kits_only_for_cpp_mount_special_like_cpp() {
    let sender = ObjectGuid::create_player(1, 351);
    let (mut session, _player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    set_emotes_text_entries(&mut session, [emotes_text_entry(77, 555)]);
    set_emotes_entries(
        &mut session,
        [emotes_entry(555, ANIM_MOUNT_SPECIAL_LIKE_CPP)],
    );

    text_emote(
        &mut session,
        text_emote_packet_with_visuals(77, 8, &[11, 22], 4),
    )
    .await;

    assert_eq!(
        emote_message_fields(&sender_rx.try_recv().expect("sender anim emote")),
        (555, vec![11, 22], 4)
    );
    assert_eq!(
        text_emote_fields(&sender_rx.try_recv().expect("sender text emote")),
        (77, 8)
    );
}

#[tokio::test]
async fn send_text_emote_fake_death_skips_animation_but_keeps_text_like_cpp() {
    let sender = ObjectGuid::create_player(1, 352);
    let (mut session, player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    let canonical = bind_canonical_player_like_cpp(&player_registry, sender, |player| {
        player.unit_mut().add_unit_state(UnitState::DIED.bits());
    });
    session.set_canonical_map_manager(canonical);
    set_emotes_text_entries(&mut session, [emotes_text_entry(66, 3)]);

    text_emote(&mut session, text_emote_packet(66, 7)).await;

    assert_eq!(
        text_emote_fields(&sender_rx.try_recv().expect("sender text emote")),
        (66, 7)
    );
    assert!(sender_rx.try_recv().is_err());
}

#[tokio::test]
async fn send_text_emote_dance_publishes_emote_state_update_like_cpp() {
    let sender = ObjectGuid::create_player(1, 353);
    let nearby = ObjectGuid::create_player(1, 354);
    let (mut session, player_registry, sender_rx) = session_for_chat_routing_like_cpp(sender);
    let (nearby_tx, nearby_rx) = flume::bounded(8);
    let (nearby_command_tx, nearby_command_rx) = flume::bounded(8);
    player_registry.register_or_replace(
        nearby,
        broadcast_info_with_command_tx(nearby, nearby_tx, nearby_command_tx),
        Default::default(),
    );
    set_emotes_text_entries(
        &mut session,
        [emotes_text_entry(34, EMOTE_STATE_DANCE_LIKE_CPP as u16)],
    );

    text_emote(&mut session, text_emote_packet(34, -1)).await;

    let mut sender_update =
        wow_packet::WorldPacket::from_bytes(&sender_rx.try_recv().expect("sender update"));
    assert_eq!(
        sender_update.read_uint16().expect("sender update opcode"),
        wow_constants::ServerOpcodes::UpdateObject as u16
    );
    assert_eq!(
        text_emote_fields(&sender_rx.try_recv().expect("sender text emote")),
        (34, -1)
    );
    assert!(sender_rx.try_recv().is_err());

    let nearby_update_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(nearby_update_command.source_guid, sender);
    assert_eq!(nearby_update_command.map_id, 571);
    assert_eq!(nearby_update_command.instance_id, 0);
    let mut nearby_update =
        wow_packet::WorldPacket::from_bytes(&nearby_update_command.packet_bytes);
    assert_eq!(
        nearby_update.read_uint16().expect("nearby update opcode"),
        wow_constants::ServerOpcodes::UpdateObject as u16
    );
    let nearby_text_command = expect_send_if_visible_command(&nearby_command_rx);
    assert_eq!(nearby_text_command.source_guid, sender);
    assert_eq!(nearby_text_command.map_id, 571);
    assert_eq!(nearby_text_command.instance_id, 0);
    assert_eq!(
        text_emote_fields(&nearby_text_command.packet_bytes),
        (34, -1)
    );
    assert!(nearby_rx.try_recv().is_err());
    assert!(nearby_command_rx.try_recv().is_err());
}

#[tokio::test]
async fn chat_dispatch_borrows_process_policy_instead_of_session_copy_like_cpp() {
    let sender = ObjectGuid::create_player(1, 355);
    let (mut session, _, sender_rx) = session_for_chat_routing_like_cpp(sender);
    session.set_state(crate::session::SessionState::LoggedIn);
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp {
        chat_policy: Arc::new(ChatPolicyCatalogsLikeCpp {
            strict_link_checking_kick: true,
            ..ChatPolicyCatalogsLikeCpp::default()
        }),
        ..crate::session::SessionHandlerCatalogsLikeCpp::default()
    };
    let text = "forged |x control";
    let mut writer = wow_packet::WorldPacket::new_empty();
    writer.write_uint16(ClientOpcodes::ChatMessageSay as u16);
    writer.write_int32(LANG_COMMON_LIKE_CPP);
    writer.write_bits(text.len() as u32, 11);
    writer.write_bit(false);
    writer.write_string(text);

    session
        .dispatch_packet(
            &catalogs,
            wow_packet::WorldPacket::from_bytes(writer.data()),
        )
        .await;

    assert!(sender_rx.try_recv().is_err());
    assert!(session.is_disconnecting());
}
