use crate::session::SessionCore;
use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_packet::packets::combat::AttackStart;
use wow_packet::packets::party::{SendRaidTargetUpdateAll, SendRaidTargetUpdateSingle};

fn session_core_with_separate_sockets() -> (
    SessionCore,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (instance_tx, instance_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (_input_tx, input_rx) = flume::bounded(1);
    let (command_tx, command_rx) = flume::bounded(1);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "RawPacketRouting".into(),
        0,
        2,
        2,
        54261,
        "enUS".into(),
        command_tx,
        command_rx,
        wow_session::SessionConnection::new(instance_tx, input_rx),
        Vec::new(),
    );
    core.install_realm_send_channel_for_test(realm_tx);
    (core, instance_rx, realm_rx)
}

#[test]
fn send_raw_packet_routes_realm_and_instance_opcodes_like_cpp() {
    let (core, instance_rx, realm_rx) = session_core_with_separate_sockets();
    let player = ObjectGuid::create_player(1, 42);
    let target = ObjectGuid::create_player(1, 99);

    let chat_bytes = ChatPkt {
        msg_type: ChatMsg::Say,
        language: 7,
        sender_guid: player,
        sender_name: "Alice".to_string(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: "Hello realm".to_string(),
        virtual_realm: 1,
    }
    .to_bytes();
    let raid_all_bytes = SendRaidTargetUpdateAll {
        party_index: 0,
        target_icons: vec![(0, target)],
    }
    .to_bytes();
    let raid_single_bytes = SendRaidTargetUpdateSingle {
        party_index: 0,
        target,
        changed_by: player,
        symbol: 0,
    }
    .to_bytes();
    let attack_start_bytes = AttackStart {
        attacker: player,
        victim: target,
    }
    .to_bytes();
    let update_object_frame = (ServerOpcodes::UpdateObject as u16).to_le_bytes().to_vec();

    core.send_raw_packet(&chat_bytes);
    core.send_raw_packet(&raid_all_bytes);
    core.send_raw_packet(&raid_single_bytes);
    core.send_raw_packet(&attack_start_bytes);
    core.send_raw_packet(&update_object_frame);

    let realm_opcodes: Vec<u16> = realm_rx
        .try_iter()
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();
    let instance_opcodes: Vec<u16> = instance_rx
        .try_iter()
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect();

    assert_eq!(
        realm_opcodes,
        vec![
            ServerOpcodes::Chat as u16,
            ServerOpcodes::SendRaidTargetUpdateAll as u16,
            ServerOpcodes::SendRaidTargetUpdateSingle as u16,
        ]
    );
    assert_eq!(
        instance_opcodes,
        vec![
            ServerOpcodes::AttackStart as u16,
            ServerOpcodes::UpdateObject as u16,
        ]
    );
}

#[test]
fn send_raw_packet_falls_back_to_instance_for_short_or_sentinel_frames() {
    let (core, instance_rx, realm_rx) = session_core_with_separate_sockets();

    core.send_raw_packet(&[0x33]);
    core.send_raw_packet(&(ServerOpcodes::None as u16).to_le_bytes());

    assert!(realm_rx.try_recv().is_err());
    assert_eq!(
        instance_rx.try_iter().collect::<Vec<_>>(),
        vec![vec![0x33], vec![0x00, 0x00]]
    );
}
