// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for `#12` (`[M1/M5]` remaining login and
//! transition presentation):
//! 1. `SMSG_WEATHER` (`0x26A6`) on zone entry, zone dynamic weather, and
//!    `SPELL_AURA_FORCE_WEATHER` (`331`) suppression
//! 2. `SMSG_HOTFIX_CONNECT` delivery via `DataServiceHandlerCxLikeCpp`
//! 3. Login-on-transport passenger re-seat (`transport.passengers()` populated
//!    before any client movement packet arrives, `Player.cpp:17490`)
//! 4. `CinematicSequencesStore` session installation via `install_cinematic_sequences_store`
//! 5. Far-teleport (`HandleMoveWorldportAck`) `SendInitialPacketsBeforeAddToMap`
//!    replay and live physical inventory `ItemCreateData` re-send in `SendInitSelf`

use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::SPELL_AURA_FORCE_WEATHER;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::trait_tree::TraitNodeEntryStore;
use wow_data::{
    CinematicSequencesEntry, CinematicSequencesStore, DifficultyStore, HotfixBlobCache, HotfixId,
    HotfixRecord, HotfixRecordStatus, MapEntry, MapStore, SpellStore, hotfix_locale_mask,
};
use wow_entities::{
    AuraApplicationLikeCpp, INVENTORY_SLOT_BAG_0, Item, ItemCreateInfo, MapObjectRecord, Player,
    Transport,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{HotfixRequest, WEATHER_STATE_FINE, WEATHER_STATE_HEAVY_RAIN};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{WorldSession, install_cinematic_sequences_store};
use wow_world_character::handle_world_port_response_with_catalogs_like_cpp;
use wow_world_core::session::map_admission::{
    PlayerGridLoadOutcomeLikeCpp, PlayerGridLoadResolverLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_lifecycle::DataServiceHandlerCxLikeCpp;
use wow_world_spell::insert_player_visible_aura_like_cpp;

fn make_session() -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_, packet_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let session = WorldSession::new(
        1,
        "PresentationTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );
    (session, send_rx)
}

#[tokio::test]
async fn hotfix_connect_emits_valid_payload_through_realm_path() {
    let (mut session, send_rx) = make_session();
    let mut cache = HotfixBlobCache::new();
    cache.insert_hotfix_blob(0xAABB_CCDD, 42, vec![1, 2, 3, 4]);
    cache.insert_hotfix_record_like_cpp(HotfixRecord {
        table_hash: 0xAABB_CCDD,
        record_id: 42,
        id: HotfixId {
            push_id: 90,
            unique_id: 91,
        },
        status: HotfixRecordStatus::Valid,
        available_locales_mask: hotfix_locale_mask("enUS"),
    });
    let tact_keys = wow_data::TactKeyStore::from_entries([]);

    {
        let hub = SessionHubHostLikeCpp::hub_mut(&mut session);
        let mut cx = DataServiceHandlerCxLikeCpp::new(hub, &cache, &tact_keys);
        cx.handle_hotfix_request(HotfixRequest {
            client_build: 54261,
            data_build: 54261,
            hotfixes: vec![90],
        })
        .await;
    }

    let bytes = send_rx
        .try_recv()
        .expect("SMSG_HOTFIX_CONNECT must be delivered");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::HotfixConnect as u16
    );
}

#[test]
fn zone_weather_sends_packet_respects_dynamic_info_and_force_weather_aura() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 8001);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        map.map_mut()
            .set_zone_weather_like_cpp(12, WEATHER_STATE_HEAVY_RAIN, 0.75);
        map.map_mut()
            .set_zone_weather_like_cpp(14, WEATHER_STATE_FINE, 0.0);

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        player.unit_mut().world_mut().set_active(true);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
    }
    session.set_state(SessionState::LoggedIn);

    // 1. Zone without ZoneDynamicInfo sends nothing (C++ Map.cpp:3833).
    assert!(
        !SessionHubHostLikeCpp::hub_ref(&session).send_zone_weather_for_current_map_like_cpp(999)
    );
    assert!(send_rx.try_recv().is_err());

    // 2. Zone 12 with Heavy Rain sends exact SMSG_WEATHER (0x26A6).
    assert!(
        SessionHubHostLikeCpp::hub_ref(&session).send_zone_weather_for_current_map_like_cpp(12)
    );
    let bytes = send_rx.try_recv().expect("SMSG_WEATHER packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::Weather as u16
    );
    assert_eq!(&bytes[2..6], &WEATHER_STATE_HEAVY_RAIN.to_le_bytes());
    assert_eq!(&bytes[6..10], &0.75_f32.to_le_bytes());

    // 3. Player with SPELL_AURA_FORCE_WEATHER (331) suppresses zone weather (Map.cpp:3853).
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        55555,
        SpellInfo {
            spell_id: 55555,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_FORCE_WEATHER),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA,
                effect_aura: SPELL_AURA_FORCE_WEATHER,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));
    assert!(insert_player_visible_aura_like_cpp(
        &mut session,
        AuraApplicationLikeCpp {
            spell_id: 55555,
            difficulty_id: 0,
            caster_guid: player_guid,
            slot: 0,
            duration_total: 30_000,
            duration_remaining: 30_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        },
    ));
    assert!(
        !SessionHubHostLikeCpp::hub_ref(&session).send_zone_weather_for_current_map_like_cpp(12),
        "SPELL_AURA_FORCE_WEATHER must suppress Map::SendZoneWeather"
    );
    assert!(send_rx.try_recv().is_err());
}

#[test]
fn cinematic_sequences_store_installs_into_session_catalogs() {
    let (mut session, _) = make_session();
    assert!(
        SessionHubHostLikeCpp::hub_ref(&session)
            .catalogs
            .cinematic_sequences_store
            .is_none()
    );
    let store = Arc::new(CinematicSequencesStore::from_entries([
        CinematicSequencesEntry {
            id: 81,
            sound_id: 555,
            camera: [10, 0, 0, 0, 0, 0, 0, 0],
        },
    ]));
    install_cinematic_sequences_store(&mut session, store);
    let installed = SessionHubHostLikeCpp::hub_ref(&session)
        .catalogs
        .cinematic_sequences_store
        .as_ref()
        .expect("CinematicSequencesStore must be installed");
    assert_eq!(installed.get(81).unwrap().camera[0], 10);
}

#[test]
fn transport_passenger_reseats_on_canonical_map_before_movement() {
    let (mut session, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 8002);
    let transport_guid = ObjectGuid::create_transport(HighGuid::Transport, 176231);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);

        let mut transport = Transport::new();
        transport
            .game_object_mut()
            .world_mut()
            .object_mut()
            .create(transport_guid);
        transport
            .game_object_mut()
            .world_mut()
            .object_mut()
            .set_entry(176231);
        let _ = transport.game_object_mut().world_mut().set_map(0, 0);
        transport
            .game_object_mut()
            .world_mut()
            .relocate(Position::new(100.0, 200.0, 10.0, 0.0));
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(
                MapObjectRecord::new_transport(transport).unwrap(),
            )
            .unwrap();

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(100.0, 200.0, 10.0, 0.0));
        player.unit_mut().world_mut().set_active(true);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
    }
    session.set_state(SessionState::LoggedIn);

    let outcome = SessionHubHostLikeCpp::hub_ref(&session)
        .reconcile_player_transport_membership_like_cpp(player_guid, Some(transport_guid));
    assert_eq!(
        outcome,
        wow_world_core::session::MovementTransportMembershipLikeCpp::Attached(transport_guid)
    );
    let mgr = manager.lock().unwrap();
    let map = mgr.find_map(0, 0).unwrap().map();
    let transport = map
        .get_typed_transport_like_cpp(transport_guid)
        .expect("canonical transport");
    assert!(
        transport.passengers().contains(&player_guid),
        "player must be seated in transport.passengers() at login before any movement packet"
    );
}

#[tokio::test]
async fn worldport_ack_replays_before_add_packets_and_resends_live_inventory_items() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 8003);
    let item_guid = ObjectGuid::create_item(1, 900_001);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        {
            let dst_map = mgr.create_world_map(0, 0);
            dst_map
                .map_mut()
                .set_zone_weather_like_cpp(12, WEATHER_STATE_HEAVY_RAIN, 0.5);
        }
        let src_map = mgr.create_world_map(571, 0);

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(571, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(5800.0, 600.0, 650.0, 0.0));
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(200);
        player.unit_mut().set_health(200);
        player.unit_mut().set_level(80);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.set_inventory_slot_count(16);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        player
            .gameplay_state_mut()
            .spells
            .mark_trait_authority_complete_like_cpp(true);
        player.gameplay_state_mut().world_local =
            wow_entities::PlayerWorldLocalState::from_represented_parts_like_cpp(
                12, 12, true, false, None, 0, None,
            );

        let mut sword = Item::new(0);
        sword.initialize_created_state(ItemCreateInfo {
            guid: item_guid,
            item_id: 19019,
            context: wow_constants::item::ItemContext::None,
            owner: Some(player_guid),
            max_durability: 120,
            expiration: 0,
            spell_charges: [0; 5],
        });
        sword.set_count(1);
        sword.set_container_guid_and_slot(player_guid, INVENTORY_SLOT_BAG_0);
        sword.set_slot(15); // MainHand
        player
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(sword);

        let teleport_state = player.teleport_state_mut_like_cpp();
        teleport_state.far_pending = true;
        teleport_state.far_destination = Some((0, Position::new(10.0, 20.0, 30.0, 1.0)));

        src_map
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
    }
    session.set_map_store(Arc::new(MapStore::from_entries([
        MapEntry {
            id: 571,
            instance_type: 0,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
    session.set_state(SessionState::Transfer);

    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::default();
    let grid_loader: PlayerGridLoadResolverLikeCpp =
        Arc::new(|_, _, _| PlayerGridLoadOutcomeLikeCpp::default());
    let trait_nodes = TraitNodeEntryStore::from_entries([]);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 100);
    handle_world_port_response_with_catalogs_like_cpp(
        &mut session,
        &spawn_catalogs,
        &grid_loader,
        None,
        &trait_nodes,
        &item_gen,
        WorldPacket::new_empty(),
    )
    .await;

    let pkts: Vec<_> = send_rx.try_iter().collect();
    let opcodes: Vec<u16> = pkts
        .iter()
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .collect();
    let resume_pos = opcodes
        .iter()
        .position(|&op| op == ServerOpcodes::ResumeToken as u16)
        .expect("ResumeToken");
    let known_spells_pos = opcodes
        .iter()
        .position(|&op| op == ServerOpcodes::SendKnownSpells as u16)
        .expect("SendKnownSpells");
    let active_mover_pos = opcodes
        .iter()
        .position(|&op| op == ServerOpcodes::MoveSetActiveMover as u16)
        .expect("MoveSetActiveMover");
    let update_obj_pos = opcodes
        .iter()
        .position(|&op| op == ServerOpcodes::UpdateObject as u16)
        .expect("UpdateObject SendInitSelf");
    assert!(resume_pos < known_spells_pos);
    assert!(known_spells_pos < active_mover_pos);
    assert!(active_mover_pos < update_obj_pos);

    let create_pkt = &pkts[update_obj_pos];
    assert!(
        create_pkt.windows(4).any(|w| w == 19019_i32.to_le_bytes()),
        "SendInitSelf on far teleport must include live physical ItemCreateData blocks"
    );
}
