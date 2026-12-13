// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-session chat and channel handler unit tests migrated out of
//! `wow-world` (`#1441` T2b).

use std::sync::Arc;

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;
use wow_entities::AuraApplicationLikeCpp as AuraApplication;
use wow_packet::WorldPacket;
use wow_packet::packets::chat::{
    ChatMsg, ChatRegisterAddonPrefixes, MAX_CHANNEL_NAME_STR_LIKE_CPP,
};
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{SendAddonIfRegisteredLikeCppCommand, SessionCommand};
use wow_world_core::session::{
    ChatPolicyCatalogsLikeCpp, PLAYER_FLAGS_AFK_LIKE_CPP, PLAYER_FLAGS_DND_LIKE_CPP,
    SharedCanonicalMapManager,
};
use wow_world_core::session_policy::{
    ChatFloodConfigLikeCpp, ChatLevelRequirementsLikeCpp, ChatListenRangesLikeCpp,
};

use crate::test_host_support::SocialTestHost;
use crate::{
    GM_SILENCE_AURA_LIKE_CPP, LANG_ADDON_LIKE_CPP, LANG_ADDON_LOGGED_LIKE_CPP,
    LANG_UNIVERSAL_LIKE_CPP,
};

const LANG_COMMON_LIKE_CPP: i32 = 7;

fn chat_message_packet(opcode: ClientOpcodes, text: &str) -> WorldPacket {
    chat_message_packet_with_language(opcode, LANG_COMMON_LIKE_CPP, text)
}

fn chat_message_packet_with_language(
    opcode: ClientOpcodes,
    language: i32,
    text: &str,
) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_uint16(opcode as u16);
    writer.write_int32(language);
    writer.write_bits(text.len() as u32, 11);
    writer.write_bit(false);
    writer.write_string(text);

    let mut reader = WorldPacket::from_bytes(writer.data());
    reader.skip_opcode();
    reader
}

fn chat_channel_message_packet(target: &str, text: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_int32(LANG_COMMON_LIKE_CPP);
    writer.write_packed_guid(&ObjectGuid::EMPTY);
    writer.write_bits(target.len() as u32, 9);
    writer.write_bits(text.len() as u32, 11);
    writer.write_bit(false);
    writer.write_string(target);
    writer.write_string(text);
    WorldPacket::from_bytes(writer.data())
}

fn chat_addon_packet(msg_type: ChatMsg, prefix: &str, text: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_bits(prefix.len() as u32, 5);
    writer.write_bits(text.len() as u32, 8);
    writer.write_bit(false);
    writer.write_int32(msg_type as i32);
    writer.write_string(prefix);
    writer.write_string(text);
    WorldPacket::from_bytes(writer.data())
}

fn chat_addon_targeted_packet(
    msg_type: ChatMsg,
    prefix: &str,
    text: &str,
    target: &str,
    channel_guid: ObjectGuid,
    is_logged: bool,
) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_bits(target.len() as u32, 9);
    writer.write_bits(prefix.len() as u32, 5);
    writer.write_bits(text.len() as u32, 8);
    writer.write_bit(is_logged);
    writer.write_int32(msg_type as i32);
    writer.write_string(prefix);
    writer.write_string(text);
    writer.write_packed_guid(&channel_guid);
    writer.write_string(target);
    WorldPacket::from_bytes(writer.data())
}

fn chat_addon_whisper_packet(target: &str, prefix: &str, message: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_bits(target.len() as u32, 9);
    writer.write_bits(prefix.len() as u32, 5);
    writer.write_bits(message.len() as u32, 8);
    writer.write_string(target);
    writer.write_string(prefix);
    writer.write_string(message);
    WorldPacket::from_bytes(writer.data())
}

fn chat_whisper_packet(target: &str, text: &str) -> WorldPacket {
    chat_whisper_packet_with_language(target, LANG_COMMON_LIKE_CPP, text)
}

fn chat_whisper_packet_with_language(target: &str, language: i32, text: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_int32(language);
    writer.write_bits(target.len() as u32, 9);
    writer.write_bits(text.len() as u32, 11);
    writer.write_string(target);
    writer.write_string(text);
    WorldPacket::from_bytes(writer.data())
}

fn chat_away_packet(text: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_bits(text.len() as u32, 11);
    writer.write_string(text);
    WorldPacket::from_bytes(writer.data())
}

fn chat_emote_packet(text: &str) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_bits(text.len() as u32, 11);
    writer.write_string(text);
    WorldPacket::from_bytes(writer.data())
}

fn chat_register_addon_prefixes_packet(prefixes: &[&str]) -> WorldPacket {
    let mut writer = WorldPacket::new_empty();
    writer.write_uint32(prefixes.len() as u32);
    for prefix in prefixes {
        writer.write_bits(prefix.len() as u32, 5);
        writer.flush_bits();
        writer.write_string(prefix);
    }
    WorldPacket::from_bytes(writer.data())
}

fn chat_slash_cmd(bytes: &[u8]) -> u8 {
    let mut packet = WorldPacket::from_bytes(bytes);
    packet.skip_opcode();
    packet.read_uint8().expect("chat slash command")
}

fn chat_language(bytes: &[u8]) -> u32 {
    let mut packet = WorldPacket::from_bytes(bytes);
    packet.skip_opcode();
    let _ = packet.read_uint8().expect("chat slash command");
    packet.read_uint32().expect("chat language")
}

fn chat_text(bytes: &[u8]) -> String {
    let mut packet = WorldPacket::from_bytes(bytes);
    packet.skip_opcode();
    let _ = packet.read_uint8().expect("chat slash command");
    let _ = packet.read_uint32().expect("chat language");
    let _ = packet.read_packed_guid().expect("sender guid");
    let _ = packet.read_packed_guid().expect("sender guild guid");
    let _ = packet.read_packed_guid().expect("sender account guid");
    let _ = packet.read_packed_guid().expect("target guid");
    let _ = packet.read_uint32().expect("target virtual realm");
    let _ = packet.read_uint32().expect("sender virtual realm");
    let _ = packet.read_int32().expect("achievement id");
    let _ = packet.read_float().expect("display time");
    let _ = packet.read_int32().expect("spell id");
    let sender_len = packet.read_bits(11).expect("sender len") as usize;
    let target_len = packet.read_bits(11).expect("target len") as usize;
    let prefix_len = packet.read_bits(5).expect("prefix len") as usize;
    let channel_len = packet.read_bits(7).expect("channel len") as usize;
    let text_len = packet.read_bits(12).expect("text len") as usize;
    let _ = packet.read_bits(15).expect("chat flags");
    let _ = packet.read_bit().expect("hide chat log");
    let _ = packet.read_bit().expect("fake sender");
    let _ = packet.read_bit().expect("unused 801");
    let _ = packet.read_bit().expect("channel guid");
    packet.flush_bits();
    let _ = packet.read_string(sender_len).expect("sender name");
    let _ = packet.read_string(target_len).expect("target name");
    let _ = packet.read_string(prefix_len).expect("prefix");
    let _ = packet.read_string(channel_len).expect("channel");
    packet.read_string(text_len).expect("text")
}

fn print_notification_text(bytes: &[u8]) -> String {
    let mut packet = WorldPacket::from_bytes(bytes);
    assert_eq!(
        packet.read_uint16().expect("opcode"),
        ServerOpcodes::PrintNotification as u16
    );
    let text_len = packet.read_bits(12).expect("notify text len") as usize;
    let text = packet.read_string(text_len).expect("notify text");
    assert!(packet.is_empty());
    text
}

fn mute_host_for_seconds_like_cpp(host: &mut SocialTestHost, seconds: u64) {
    let mute_until = wow_core::GameTime::now().as_secs().saturating_add(seconds) as i64;
    host.core.account_state.mute_time_like_cpp = mute_until;
}

fn broadcast_info(
    guid: ObjectGuid,
    send_tx: flume::Sender<Vec<u8>>,
) -> PlayerSessionRegistrationLikeCpp {
    let (command_tx, _command_rx) = flume::bounded(8);
    broadcast_info_with_command_tx(guid, send_tx, command_tx)
}

fn broadcast_info_at(
    guid: ObjectGuid,
    send_tx: flume::Sender<Vec<u8>>,
    position: wow_core::Position,
) -> PlayerSessionRegistrationLikeCpp {
    let mut info = broadcast_info(guid, send_tx);
    info.placement.position = position;
    info
}

fn broadcast_info_with_command_tx(
    guid: ObjectGuid,
    send_tx: flume::Sender<Vec<u8>>,
    command_tx: flume::Sender<SessionCommand>,
) -> PlayerSessionRegistrationLikeCpp {
    PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
            format!("Player{}", guid.counter()),
            guid.counter() as u32,
            0,
            0,
            1,
            1,
            0,
            2,
            "enUS",
            None,
        ),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 571,
            instance_id: 0,
            position: wow_core::Position::ZERO,
            is_in_world: true,
            level: 80,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: send_tx.clone(),
        send_tx,
        command_tx,
        session_phase_tx: detached_session_phase_rail_like_cpp(),
        durable_creature_runtime_commands_like_cpp: Default::default(),
        client_visible_guids_like_cpp: Default::default(),
        client_visible_transports_like_cpp: Default::default(),
        advanced_combat_logging_enabled_like_cpp: Default::default(),
        visibility_refresh_pending_like_cpp: Default::default(),
    }
}

fn gm_silence_aura(slot: u8) -> AuraApplication {
    AuraApplication {
        spell_id: GM_SILENCE_AURA_LIKE_CPP,
        difficulty_id: 0,
        caster_guid: ObjectGuid::EMPTY,
        slot,
        duration_total: 30_000,
        duration_remaining: 30_000,
        stack_count: 1,
        aura_flags: 0x1,
        effect_mask: 0x1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: std::time::Instant::now(),
    }
}

fn expect_addon_command(
    rx: &flume::Receiver<SessionCommand>,
) -> SendAddonIfRegisteredLikeCppCommand {
    match rx.try_recv().expect("addon command") {
        SessionCommand::SendAddonIfRegisteredLikeCpp(command) => command,
        other => panic!("expected SendAddonIfRegisteredLikeCpp, got {other:?}"),
    }
}

fn host_for_chat_routing_like_cpp(
    sender_guid: ObjectGuid,
) -> (
    SocialTestHost,
    Arc<PlayerRegistry>,
    flume::Receiver<Vec<u8>>,
) {
    let (mut host, send_rx) = SocialTestHost::new();
    let send_tx = host.core.transport.connection.send_tx().clone();
    host.core.player_guid = Some(sender_guid);
    host.fixtures.identity.player_name = Some(format!("Player{}", sender_guid.counter()));
    host.fixtures.identity.player_race = 1;
    host.fixtures.identity.player_class = 1;
    host.fixtures.identity.player_level = 80;
    host.fixtures.identity.player_gender = 0;
    host.hub_mut()
        .set_player_map_position_like_cpp(571, wow_core::Position::ZERO);

    let player_registry = Arc::new(PlayerRegistry::with_canonical_player_fixtures_like_cpp());
    player_registry.register_or_replace(
        sender_guid,
        broadcast_info(sender_guid, send_tx),
        Default::default(),
    );
    host.core.canonical_map_manager = player_registry.canonical_map_manager_like_cpp();
    host.core.player_registry = Some(Arc::clone(&player_registry));
    (host, player_registry, send_rx)
}

fn bind_canonical_player_like_cpp(
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    configure: impl FnOnce(&mut wow_entities::Player),
) -> SharedCanonicalMapManager {
    let canonical = registry
        .fixture_canonical_map_manager_like_cpp()
        .expect("canonical player fixture manager");
    let mut manager = canonical.lock().unwrap();
    let map = manager.create_world_map(571, 0).map_mut();
    if map.get_typed_player(guid).is_none() {
        let mut player = wow_entities::Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(571, 0).unwrap();
        player.unit_mut().world_mut().object_mut().add_to_world();
        map.insert_map_object_record(wow_entities::MapObjectRecord::new_player(player).unwrap())
            .unwrap();
    }
    configure(map.get_typed_player_mut(guid).expect("canonical player"));
    drop(manager);
    canonical
}

fn bind_social_presence_like_cpp(
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    flag: u32,
    message: &str,
) {
    bind_canonical_player_like_cpp(registry, guid, |player| {
        player.set_player_flag(flag);
        player.gameplay_state_mut().social.auto_reply_msg_like_cpp = message.to_string();
    });
}

fn set_host_alive_like_cpp(host: &mut SocialTestHost, alive: bool) {
    host.fixtures.combat.player_alive_like_cpp = alive;
    if !alive {
        host.fixtures.combat.player_health_like_cpp = 0;
    }
}

fn host_is_disconnecting(host: &SocialTestHost) -> bool {
    host.core.state == wow_world_core::session::SessionState::Disconnecting
}

#[path = "chat_tests/addons.rs"]
mod addons;
#[path = "chat_tests/channel_and_routing.rs"]
mod channel_and_routing;
#[path = "chat_tests/policy_and_addons.rs"]
mod policy_and_addons;
