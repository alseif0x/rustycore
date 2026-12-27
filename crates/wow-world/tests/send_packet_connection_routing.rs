// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dual-connection routing regressions for C++ `WorldSession::SendPacket`
//! (`WorldSession.cpp:228-249` + `Opcodes.cpp`).

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::WorldPacket;
use wow_packet::packets::auth::ResumeComms;
use wow_packet::packets::gossip::GossipMessage;
use wow_packet::packets::quest::QuestGiverQuestComplete;
use wow_packet::packets::update::UpdateObject;
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::session::SessionHubHostLikeCpp;

#[test]
fn send_packet_routes_realm_and_instance_opcodes_like_cpp() {
    let (_pkt_tx, pkt_rx) = flume::unbounded::<WorldPacket>();
    let (inst_tx, inst_rx) = flume::unbounded::<Vec<u8>>();
    let (realm_tx, realm_rx) = flume::unbounded::<Vec<u8>>();
    let mut session = WorldSession::new(
        1,
        "Tester".to_string(),
        0,
        2,
        2,
        54261,
        Vec::new(),
        "enUS".to_string(),
        pkt_rx,
        inst_tx,
        build_dispatch_table(),
    );
    SessionHubHostLikeCpp::core_mut(&mut session).install_realm_send_channel_for_test(realm_tx);

    // CONNECTION_TYPE_REALM opcodes route to realm_rx even through send_packet.
    assert!(session.send_packet(&GossipMessage::empty(ObjectGuid::EMPTY, 1, 1)));
    assert!(session.send_packet(&QuestGiverQuestComplete {
        quest_id: 11644,
        xp: 0,
        money: 0,
        skill_line_id: 0,
        skill_points: 0,
        use_quest_reward_currency: false,
    }));
    // CONNECTION_TYPE_INSTANCE opcodes stay on inst_rx.
    assert!(session.send_packet(&UpdateObject {
        map_id: 571,
        num_updates: 0,
        destroy_guids: Vec::new(),
        out_of_range_guids: Vec::new(),
        blocks: Vec::new(),
    }));
    // Explicit per-packet CONNECTION_TYPE_INSTANCE override (CharacterHandler.cpp:1036).
    assert!(SessionHubHostLikeCpp::core(&session).send_packet_instance_like_cpp(&ResumeComms));

    let realm_ops: Vec<_> = realm_rx
        .try_iter()
        .map(|b| WorldPacket::from_bytes(&b).server_opcode())
        .collect();
    let inst_ops: Vec<_> = inst_rx
        .try_iter()
        .map(|b| WorldPacket::from_bytes(&b).server_opcode())
        .collect();
    assert_eq!(
        realm_ops,
        vec![
            Some(ServerOpcodes::GossipMessage),
            Some(ServerOpcodes::QuestGiverQuestComplete),
        ]
    );
    assert_eq!(
        inst_ops,
        vec![
            Some(ServerOpcodes::UpdateObject),
            Some(ServerOpcodes::ResumeComms),
        ]
    );
}
