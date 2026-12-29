// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused regression tests for live real-client (`WowClassic.exe 3.4.3.54261`)
//! parity fixes uncovered during deep gameplay QA:
//! 1. Creature chat `SenderName` resolving `creature_template.name` via `summon_templates`.
//! 2. `CMSG_REQUEST_STABLED_PETS` publishing `ActivePlayerData::PetStable` and
//!    `CMSG_CLOSE_INTERACTION` clearing `StableMaster`.
//! 3. `CMSG_MOVE_TELEPORT_ACK` loading the destination grid on same-map near teleports.
//! 4. `.cheat taxi on` honored in `SendTaxiMenu` and `HandleActivateTaxiOpcode`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, NPCFlags1, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureBaseStatsStoreLikeCpp, CreatureClassificationHealthRatesLikeCpp,
    CreatureDifficultyStoreLikeCpp, CreatureModelInfoStoreLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    CreatureTemplateMountEntryLikeCpp, CreatureTemplateMountModelLikeCpp,
    CreatureTemplateMountStoreLikeCpp, Db2Position3, TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
    TaxiNetworkCatalogLikeCpp, TaxiNodesDb2Entry, TaxiNodesDb2Store, TaxiPathEntry,
    TaxiPathNodeEntry, TaxiPathNodeStore, TaxiPathStore,
};
use wow_entities::{Creature, MapObjectRecord, PetStableInfo, PetType, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{ERR_TAXINOTVISITED_LIKE_CPP, ERR_TAXIOK_LIKE_CPP};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    PlayerGridLoadOutcomeLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
    install_taxi_network_catalog,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{CreatureSummonTemplateCatalogsLikeCpp, CreatureTextCatalogsLikeCpp};
use wow_world_entities::UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP;

fn pos3(x: f32, y: f32, z: f32) -> Db2Position3 {
    Db2Position3 { x, y, z }
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn new_session_with_player(
    player_guid: ObjectGuid,
    map_id: u16,
    pos: Position,
    class_id: u8,
    money: u64,
) -> (
    WorldSession,
    Arc<Mutex<MapManager>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_pkt_tx, pkt_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        9,
        "DeepQaTester".into(),
        3,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), 0);

        let mut player = Player::new(Some(9), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), 0)
            .unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(1); // Human (Alliance)
        player.unit_mut().set_class(class_id);
        player.unit_mut().set_faction(1); // Human faction template
        player.unit_mut().set_max_health(10_000);
        player.unit_mut().set_health(10_000);
        player.set_money(money);
        player.unit_mut().subsystems_mut().control.unit_moved_by_me = Some(player_guid);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 0,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    session.set_state(SessionState::LoggedIn);
    (session, manager, send_rx)
}

fn spawn_npc(
    session: &mut WorldSession,
    manager: &Arc<Mutex<MapManager>>,
    map_id: u16,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    npc_flags: u32,
) {
    let mut mgr = manager.lock().unwrap();
    let map = mgr.find_map_mut(u32::from(map_id), 0).unwrap();
    let mut npc = Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(guid);
    npc.unit_mut().world_mut().object_mut().set_entry(entry);
    npc.unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), 0)
        .unwrap();
    npc.unit_mut().world_mut().relocate(pos);
    npc.unit_mut().world_mut().object_mut().add_to_world();
    npc.unit_mut().set_max_health(500);
    npc.unit_mut().set_health(500);
    npc.unit_mut().set_faction(35); // Friendly
    npc.ai_ownership_mut().npc_flags = npc_flags;
    map.map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
        .unwrap();
    drop(mgr);
    SessionHubHostLikeCpp::core_mut(session)
        .client_visible_guids_like_cpp
        .insert(guid);
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
            out.push((opcode, bytes[2..].to_vec()));
        }
    }
    out
}

#[test]
fn creature_text_resolves_template_name_without_explicit_map_override() {
    let mut tpl = CreatureTemplateLifecycleRecordLikeCpp::default();
    tpl.entry = 3518;
    tpl.name = "Thomas Miller".to_string();

    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.summon_templates = Some(CreatureSummonTemplateCatalogsLikeCpp {
        template_store: Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([tpl])),
        difficulty_store: Arc::new(CreatureDifficultyStoreLikeCpp::default()),
        base_stats_store: Arc::new(CreatureBaseStatsStoreLikeCpp::default()),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        model_info_store: Arc::new(CreatureModelInfoStoreLikeCpp::default()),
        equipment_store: None,
        addon_store: None,
        chr_classes_store: None,
        power_type_store: None,
    });

    // Without explicit creature_names map (production update_loop / SmartAI path),
    // resolve from creature_template.name instead of "Creature 3518".
    assert_eq!(
        catalogs.resolve_creature_name_like_cpp(3518, None),
        "Thomas Miller"
    );
    // Explicit override map still wins when present.
    let overrides = HashMap::from([(3518u32, "Custom Baker".to_string())]);
    assert_eq!(
        catalogs.resolve_creature_name_like_cpp(3518, Some(&overrides)),
        "Custom Baker"
    );
    // Missing template falls back cleanly to "Creature {entry}".
    assert_eq!(
        catalogs.resolve_creature_name_like_cpp(99_999, None),
        "Creature 99999"
    );
}

#[tokio::test]
async fn request_stabled_pets_publishes_pet_stable_and_close_interaction_clears_master() {
    let player_guid = ObjectGuid::create_player(1, 24);
    let erma_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 6749, 941);
    let wrong_npc_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 352, 985);
    let pos = Position::new(-9465.0, 45.0, 56.9, 0.0);

    let (mut session, manager, send_rx) = new_session_with_player(player_guid, 0, pos, 3, 50_000);
    spawn_npc(
        &mut session,
        &manager,
        0,
        erma_guid,
        6749,
        Position::new(-9466.0, 48.1, 57.0, 0.0),
        NPCFlags1::STABLE_MASTER.bits(),
    );

    // Populate canonical Player PetStable with 1 active Hunter pet, 1 stabled Hunter pet,
    // and 1 non-Hunter summon pet (which C++ excludes from ActivePlayerData::PetStable).
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
        let stable = &mut player.gameplay_state_mut().pet_lifecycle.stable;
        stable.active_pets = vec![
            Some(PetStableInfo {
                name: "TrackWolf".to_string(),
                pet_number: 101,
                creature_id: 299,
                display_id: 1177,
                level: 80,
                pet_type: PetType::Hunter,
                ..PetStableInfo::default()
            }),
            Some(PetStableInfo {
                name: "ImpIgnored".to_string(),
                pet_number: 103,
                creature_id: 416,
                display_id: 4449,
                level: 80,
                pet_type: PetType::Summon,
                ..PetStableInfo::default()
            }),
        ];
        stable.stabled_pets = vec![Some(PetStableInfo {
            name: "TrackCat".to_string(),
            pet_number: 102,
            creature_id: 681,
            display_id: 320,
            level: 80,
            pet_type: PetType::Hunter,
            ..PetStableInfo::default()
        })];
    });

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let mut req = WorldPacket::new_empty();
    req.write_packed_guid(&erma_guid);

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::RequestStabledPets,
        req,
    )
    .await;

    // Canonical Player state records Erma as active StableMaster.
    let active_master = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|player| player.gameplay_state().pet_lifecycle.stable_master);
    assert_eq!(active_master, Some(erma_guid));

    // SMSG_UPDATE_OBJECT carries ActivePlayerData::PetStable with TrackWolf & TrackCat
    // (and excludes non-hunter ImpIgnored).
    let pkts = drain_packets(&send_rx);
    let update_payload = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
        .map(|(_, payload)| payload)
        .expect("RequestStabledPets must publish ActivePlayerData::PetStable UpdateObject");
    assert!(
        update_payload
            .windows(b"TrackWolf".len())
            .any(|w| w == b"TrackWolf"),
        "PetStable update must include active Hunter pet TrackWolf"
    );
    assert!(
        update_payload
            .windows(b"TrackCat".len())
            .any(|w| w == b"TrackCat"),
        "PetStable update must include stabled Hunter pet TrackCat"
    );
    assert!(
        !update_payload
            .windows(b"ImpIgnored".len())
            .any(|w| w == b"ImpIgnored"),
        "PetStable update must exclude non-Hunter pets like C++ Player::_LoadPetStable"
    );
    // Verify 3.4.3.54261 ActivePlayerData::PetStable VALUES wire framing:
    // NumStableSlots(200) + flushed PetStable.has_value() byte (0x80) +
    // byte-aligned StableInfo header ([0xE0, 0x00, 0x00, 0x00, 0x58] for mask=7, len=2) +
    // StablePetInfo (no PetSlot; PetNumber..ExperienceLevel, PetFlags, PetLoyalty, Name) + Erma.
    let mut expected_pet_stable_section = Vec::new();
    expected_pet_stable_section.push(200u8); // NumStableSlots
    expected_pet_stable_section.push(0x80u8); // flushed PetStable.has_value()
    expected_pet_stable_section.extend_from_slice(&[0xE0, 0x00, 0x00, 0x00, 0x58]);
    expected_pet_stable_section.push(0xFF);
    expected_pet_stable_section.extend_from_slice(&101u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&299u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&1177u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&80u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&[0x01, 0x00, 9]);
    expected_pet_stable_section.extend_from_slice(b"TrackWolf");
    expected_pet_stable_section.push(0xFF);
    expected_pet_stable_section.extend_from_slice(&102u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&681u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&320u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&80u32.to_le_bytes());
    expected_pet_stable_section.extend_from_slice(&[0x02, 0x00, 8]);
    expected_pet_stable_section.extend_from_slice(b"TrackCat");
    let mut erma_packed = WorldPacket::new_empty();
    erma_packed.write_packed_guid(&erma_guid);
    expected_pet_stable_section.extend_from_slice(erma_packed.data());
    assert!(
        update_payload
            .windows(expected_pet_stable_section.len())
            .any(|w| w == expected_pet_stable_section.as_slice()),
        "RequestStabledPets UpdateObject must match 3.4.3.54261 PetStable wire layout"
    );

    // Negative: CloseInteraction for an unrelated NPC must not clear StableMaster.
    let mut wrong_close = WorldPacket::new_empty();
    wrong_close.write_packed_guid(&wrong_npc_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CloseInteraction,
        wrong_close,
    )
    .await;
    assert_eq!(
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| p.gameplay_state().pet_lifecycle.stable_master),
        Some(erma_guid)
    );
    assert!(drain_packets(&send_rx).is_empty());

    // Positive: CloseInteraction for Erma clears StableMaster and emits clearing UpdateObject.
    let mut close = WorldPacket::new_empty();
    close.write_packed_guid(&erma_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::CloseInteraction,
        close,
    )
    .await;
    assert_eq!(
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| p.gameplay_state().pet_lifecycle.stable_master),
        Some(ObjectGuid::EMPTY)
    );
    let close_pkts = drain_packets(&send_rx);
    let close_update_payload = close_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
        .map(|(_, payload)| payload)
        .expect("CloseInteraction matching StableMaster must publish clearing UpdateObject");
    assert!(
        close_update_payload
            .windows(4)
            .any(|w| w == [0x80, 0xA0, 0x00, 0x00]),
        "CloseInteraction PetStable update must flush has_value(0x80) before mask(0xA0) + empty GUID"
    );
}

#[tokio::test]
async fn move_teleport_ack_loads_destination_grid_for_same_map_near_teleport() {
    let player_guid = ObjectGuid::create_player(1, 24);
    let goldshire_pos = Position::new(-9465.0, 45.0, 56.9, 0.0);
    let stormwind_roost = Position::new(-8835.3, 490.4, 109.7, 1.5);

    let (mut session, _manager, _send_rx) =
        new_session_with_player(player_guid, 0, goldshire_pos, 3, 50_000);

    let loaded_calls: Arc<Mutex<Vec<(u16, Option<u32>, Position)>>> =
        Arc::new(Mutex::new(Vec::new()));
    let calls_ref = Arc::clone(&loaded_calls);
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.player_grid_loader = Arc::new(move |map_id, instance_id, pos| {
        calls_ref.lock().unwrap().push((map_id, instance_id, pos));
        PlayerGridLoadOutcomeLikeCpp {
            grid_loaded_now: true,
            creature_records_added: 114,
            ..PlayerGridLoadOutcomeLikeCpp::default()
        }
    });

    // Negative: unprompted MoveTeleportAck (not teleporting near) must not load any grid.
    let mut spurious = WorldPacket::new_empty();
    spurious.write_packed_guid(&player_guid);
    spurious.write_int32(0);
    spurious.write_int32(100);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::MoveTeleportAck,
        spurious,
    )
    .await;
    assert!(loaded_calls.lock().unwrap().is_empty());

    // Initiate same-map near teleport across grid boundary (Goldshire -> Stormwind Roost).
    assert!(
        wow_world_entities::teleport_to_with_options_checked(&mut session, 0, stormwind_roost, 0)
            .await
    );

    // Positive: accepted MoveTeleportAck loads the destination grid at stormwind_roost.
    let mut ack = WorldPacket::new_empty();
    ack.write_packed_guid(&player_guid);
    ack.write_int32(0);
    ack.write_int32(250);
    dispatch(&mut session, &catalogs, ClientOpcodes::MoveTeleportAck, ack).await;

    let calls = loaded_calls.lock().unwrap();
    assert_eq!(
        calls.len(),
        1,
        "Accepted near teleport must load destination grid once"
    );
    assert_eq!(calls[0].0, 0);
    assert!((calls[0].2.x - stormwind_roost.x).abs() < 0.01);
    assert!((calls[0].2.y - stormwind_roost.y).abs() < 0.01);
}

#[tokio::test]
async fn taxi_cheat_reveals_all_reachable_nodes_and_bypasses_not_visited_gate() {
    let player_guid = ObjectGuid::create_player(1, 24);
    let fm_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 352, 985);
    let pos = Position::new(1.0, 1.0, 10.0, 0.0);

    let (mut session, manager, send_rx) = new_session_with_player(player_guid, 0, pos, 3, 50_000);
    spawn_npc(
        &mut session,
        &manager,
        0,
        fm_guid,
        352,
        Position::new(0.0, 0.0, 10.0, 0.0),
        UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP,
    );

    let nodes = TaxiNodesDb2Store::from_entries([
        TaxiNodesDb2Entry {
            id: 2,
            name: "Stormwind".into(),
            pos: pos3(0.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 1,
            flags: TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            facing: 0.0,
            mount_creature_id: [0, 541],
        },
        TaxiNodesDb2Entry {
            id: 6,
            name: "Ironforge".into(),
            pos: pos3(100.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 5,
            flags: TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            facing: 0.0,
            mount_creature_id: [0, 541],
        },
    ]);
    let paths = TaxiPathStore::from_entries([TaxiPathEntry {
        id: 10,
        from_taxi_node: 2,
        to_taxi_node: 6,
        cost: 500,
    }]);
    let path_nodes = TaxiPathNodeStore::from_entries([
        TaxiPathNodeEntry {
            id: 1,
            loc: pos3(0.0, 0.0, 10.0),
            path_id: 10,
            node_index: 0,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 2,
            loc: pos3(100.0, 0.0, 10.0),
            path_id: 10,
            node_index: 1,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
    ]);
    let taxi_catalog = Arc::new(TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(
        &nodes,
        &paths,
        &path_nodes,
    ));
    install_taxi_network_catalog(&mut session, taxi_catalog);
    session.set_creature_template_mount_store(Arc::new(
        CreatureTemplateMountStoreLikeCpp::from_entries([CreatureTemplateMountEntryLikeCpp {
            entry: 541,
            vehicle_id: 0,
            models: vec![CreatureTemplateMountModelLikeCpp {
                display_id: 1149,
                display_scale: 1.0,
                probability: 1.0,
            }],
        }]),
    ));

    // Player knows only Stormwind (node 2), NOT Ironforge (node 6).
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
        player
            .gameplay_state_mut()
            .taxi
            .set_taximask_node_like_cpp(2);
    });

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Without `.cheat taxi on`, ShowTaxiNodes contains only node 2 (bit 1 -> 0x02),
    // and ActivateTaxi to node 6 fails with ERR_TAXINOTVISITED.
    let mut query = WorldPacket::new_empty();
    query.write_packed_guid(&fm_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::TaxiQueryAvailableNodes,
        query,
    )
    .await;
    let pkts = drain_packets(&send_rx);
    let show_no_cheat = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ShowTaxiNodes as u16)
        .map(|(_, payload)| payload)
        .expect("ShowTaxiNodes expected");
    let mut r = WorldPacket::from_bytes(show_no_cheat);
    assert!(r.read_bit().unwrap());
    r.reset_bits();
    let land_blocks = r.read_uint32().unwrap() as usize;
    let _use_blocks = r.read_uint32().unwrap() as usize;
    let _guid = r.read_packed_guid().unwrap();
    assert_eq!(r.read_uint32().unwrap(), 2);
    let land_mask_no_cheat = r.read_bytes(land_blocks * 8).unwrap();
    assert_eq!(
        land_mask_no_cheat[0], 0x02,
        "Only Stormwind bit 1 should be set without cheat"
    );

    let mut act_fail = WorldPacket::new_empty();
    act_fail.write_packed_guid(&fm_guid);
    act_fail.write_uint32(6);
    act_fail.write_uint32(0);
    act_fail.write_uint32(0);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ActivateTaxi,
        act_fail,
    )
    .await;
    let fail_pkts = drain_packets(&send_rx);
    let (_, reply_bytes) = fail_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ActivateTaxiReply as u16)
        .expect("ActivateTaxiReply expected");
    let mut rr = WorldPacket::from_bytes(reply_bytes);
    assert_eq!(rr.read_bits(4).unwrap() as u8, ERR_TAXINOTVISITED_LIKE_CPP);

    // Enable `.cheat taxi on` (`Player::isTaxiCheater() == true`).
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|player| {
        player.gameplay_state_mut().gm_cheats.taxi = true;
    });

    // ShowTaxiNodes now includes both Stormwind (bit 1 = 0x02) and Ironforge (bit 5 = 0x20).
    let mut query2 = WorldPacket::new_empty();
    query2.write_packed_guid(&fm_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::TaxiQueryAvailableNodes,
        query2,
    )
    .await;
    let pkts2 = drain_packets(&send_rx);
    let show_cheat = pkts2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ShowTaxiNodes as u16)
        .map(|(_, payload)| payload)
        .expect("ShowTaxiNodes expected with taxi cheat");
    let mut r2 = WorldPacket::from_bytes(show_cheat);
    assert!(r2.read_bit().unwrap());
    r2.reset_bits();
    let land_blocks2 = r2.read_uint32().unwrap() as usize;
    let _use_blocks2 = r2.read_uint32().unwrap() as usize;
    let _guid2 = r2.read_packed_guid().unwrap();
    assert_eq!(r2.read_uint32().unwrap(), 2);
    let land_mask_cheat = r2.read_bytes(land_blocks2 * 8).unwrap();
    assert_eq!(
        land_mask_cheat[0],
        0x02 | 0x20,
        "Taxi cheat must reveal all reachable nodes (Stormwind + Ironforge)"
    );

    // ActivateTaxi to unvisited Ironforge (node 6) now succeeds with ERR_TAXIOK.
    let mut act_ok = WorldPacket::new_empty();
    act_ok.write_packed_guid(&fm_guid);
    act_ok.write_uint32(6);
    act_ok.write_uint32(0);
    act_ok.write_uint32(0);
    dispatch(&mut session, &catalogs, ClientOpcodes::ActivateTaxi, act_ok).await;
    let ok_pkts = drain_packets(&send_rx);
    let (_, ok_reply_bytes) = ok_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ActivateTaxiReply as u16)
        .expect("ActivateTaxiReply expected with taxi cheat");
    let mut rr2 = WorldPacket::from_bytes(ok_reply_bytes);
    assert_eq!(rr2.read_bits(4).unwrap() as u8, ERR_TAXIOK_LIKE_CPP);
}

#[test]
fn unit_and_active_player_scalar_block_parent_bits_serialize_on_wire() {
    use wow_constants::UnitFlags;
    use wow_entities::{
        ACTIVE_PLAYER_DATA_NUM_BACKPACK_SLOTS_BIT, ACTIVE_PLAYER_DATA_WATCHED_FACTION_INDEX_BIT,
        Player, UNIT_DATA_FLAGS_BIT, UNIT_DATA_MODS_PARENT_BIT, UNIT_DATA_PARENT_BIT,
        UNIT_DATA_STAND_STATE_PARENT_BIT, UNIT_DATA_WILD_BATTLE_PET_LEVEL_BIT, Unit,
    };
    use wow_packet::ServerPacket;
    use wow_packet::packets::update::{UnitDataValuesDeltaUpdate, UpdateObject};

    const UNIT_DATA_MOUNT_DISPLAY_ID_BIT: usize = 51;
    const UNIT_DATA_MOD_CASTING_SPEED_BIT: usize = 65;

    // 1. Block-32 UnitData scalar setters (MountDisplayID + UnitFlags) used by Taxi flight:
    let mut unit = Unit::new(true);
    unit.clear_unit_data_changes();
    let taxi_flags = UnitFlags::ON_TAXI | UnitFlags::STUNNED;
    unit.set_mount_display_id(1149);
    unit.set_unit_flags_like_cpp(taxi_flags);

    let mask = unit.unit_data_changes_mask();
    assert!(
        mask.is_set(UNIT_DATA_STAND_STATE_PARENT_BIT),
        "Block-32 parent bit (32) must be set for MountDisplayID and Flags"
    );
    assert!(!mask.is_set(UNIT_DATA_PARENT_BIT));
    assert!(mask.is_set(UNIT_DATA_MOUNT_DISPLAY_ID_BIT));
    assert!(mask.is_set(UNIT_DATA_FLAGS_BIT));

    // Verify wire serialization actually writes MountDisplayID (1149) and Flags.
    let update = unit.values_update().unit_data.expect("unit_data expected");
    let mut delta = UnitDataValuesDeltaUpdate::default();
    let blocks = update.mask.blocks();
    for (idx, word) in blocks.iter().enumerate() {
        if idx < delta.unit_data_mask.len() {
            delta.unit_data_mask[idx] = *word;
        }
    }
    delta.flags = update.values.flags;
    delta.mount_display_id = update.values.mount_display_id;
    let pkt = UpdateObject::unit_values_update(ObjectGuid::create_player(1, 24), 0, delta);
    let mut wire = WorldPacket::new_empty();
    pkt.write(&mut wire);
    let bytes = wire.data();
    assert!(
        bytes.windows(4).any(|w| w == 1149i32.to_le_bytes()),
        "SMSG_UPDATE_OBJECT must serialize MountDisplayID=1149 on wire"
    );
    assert!(
        bytes
            .windows(4)
            .any(|w| w == taxi_flags.bits().to_le_bytes()),
        "SMSG_UPDATE_OBJECT must serialize UNIT_FLAG_TAXI_FLIGHT on wire"
    );

    // 2. Block-64 (ModCastingSpeed) & Block-96 (WildBattlePetLevel) scalar setters:
    unit.clear_unit_data_changes();
    unit.set_mod_casting_speed_like_cpp(0.85);
    assert!(
        unit.unit_data_changes_mask()
            .is_set(UNIT_DATA_MODS_PARENT_BIT)
    );
    assert!(
        unit.unit_data_changes_mask()
            .is_set(UNIT_DATA_MOD_CASTING_SPEED_BIT)
    );
    assert!(!unit.unit_data_changes_mask().is_set(UNIT_DATA_PARENT_BIT));

    unit.clear_unit_data_changes();
    unit.set_wild_battle_pet_level_like_cpp(25);
    assert!(unit.unit_data_changes_mask().is_set(96));
    assert!(
        unit.unit_data_changes_mask()
            .is_set(UNIT_DATA_WILD_BATTLE_PET_LEVEL_BIT)
    );
    assert!(!unit.unit_data_changes_mask().is_set(UNIT_DATA_PARENT_BIT));

    // 3. ActivePlayerData higher scalar sections: WatchedFactionIndex (70/92) & NumBackpackSlots (102/104).
    let mut player = Player::new(Some(1), false);
    player.clear_data_changes();
    player.set_watched_faction_index_like_cpp(42);
    assert!(player.active_player_data_changes_mask().is_set(70));
    assert!(
        player
            .active_player_data_changes_mask()
            .is_set(ACTIVE_PLAYER_DATA_WATCHED_FACTION_INDEX_BIT)
    );
    assert!(!player.active_player_data_changes_mask().is_set(0));

    player.clear_data_changes();
    player.set_inventory_slot_count(20);
    assert!(player.active_player_data_changes_mask().is_set(102));
    assert!(
        player
            .active_player_data_changes_mask()
            .is_set(ACTIVE_PLAYER_DATA_NUM_BACKPACK_SLOTS_BIT)
    );
    assert!(!player.active_player_data_changes_mask().is_set(0));
}

#[test]
fn player_create_object_serializes_active_player_pet_stable_like_cpp() {
    use wow_entities::MAX_PET_STABLES;
    use wow_packet::ServerPacket;
    use wow_packet::packets::update::{
        PlayerCombatStats, StableInfoValuesUpdate, StablePetInfoValuesUpdate, UpdateObject,
    };

    let player_guid = ObjectGuid::create_player(1, 24);
    let mut pkt = UpdateObject::create_player_with_party_type(
        player_guid,
        1,
        3,
        0,
        80,
        49,
        &Position::new(-9465.0, 45.0, 56.9, 0.0),
        0,
        12,
        true,
        [(0, 0, 0); 19],
        [ObjectGuid::EMPTY; 141],
        PlayerCombatStats::default(),
        Vec::new(),
        500_000,
        Vec::new(),
        [0, 0],
    );
    let mut baseline_wire = WorldPacket::new_empty();
    pkt.write(&mut baseline_wire);

    pkt.set_player_pet_stable_like_cpp(
        Some(StableInfoValuesUpdate {
            stable_info_mask: 0x07,
            pets: vec![
                StablePetInfoValuesUpdate {
                    stable_pet_mask: 0xFF,
                    pet_number: 101,
                    creature_id: 299,
                    display_id: 1177,
                    experience_level: 80,
                    name: "TrackWolf".to_string(),
                    pet_flags: 0x01,
                    pet_loyalty: 0,
                },
                StablePetInfoValuesUpdate {
                    stable_pet_mask: 0xFF,
                    pet_number: 102,
                    creature_id: 681,
                    display_id: 320,
                    experience_level: 80,
                    name: "TrackCat".to_string(),
                    pet_flags: 0x02,
                    pet_loyalty: 0,
                },
            ],
            pets_update_mask: None,
            stable_master: ObjectGuid::EMPTY,
        }),
        MAX_PET_STABLES as u8,
    );

    let mut with_stable_wire = WorldPacket::new_empty();
    pkt.write(&mut with_stable_wire);
    let bytes = with_stable_wire.data();
    let mut expected_create_stable = Vec::new();
    expected_create_stable.extend_from_slice(&2u32.to_le_bytes()); // Pets.len
    expected_create_stable.extend_from_slice(&[0x00, 0x00]); // StableMaster = EMPTY
    expected_create_stable.extend_from_slice(&101u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&299u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&1177u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&80u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&[0x01, 0x00, 9]);
    expected_create_stable.extend_from_slice(b"TrackWolf");
    expected_create_stable.extend_from_slice(&102u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&681u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&320u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&80u32.to_le_bytes());
    expected_create_stable.extend_from_slice(&[0x02, 0x00, 8]);
    expected_create_stable.extend_from_slice(b"TrackCat");
    assert_eq!(
        bytes.len() - baseline_wire.data().len(),
        expected_create_stable.len(),
        "CreateObject with PetStable must add exact 3.4.3.54261 StableInfo::ReadCreate bytes"
    );
    assert!(
        bytes
            .windows(expected_create_stable.len())
            .any(|w| w == expected_create_stable.as_slice()),
        "CreateObject PetStable payload must match 3.4.3.54261 StableInfo::ReadCreate layout"
    );
}
