// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#56` (`CMSG_AREA_TRIGGER` cross-map
//! corpse check, `Map::PlayerCannotEnter` -> `RaidGroupOnly` / `TransferAborted`,
//! corpse resurrection on denied entry, and `TELE_TO_NOT_LEAVE_TRANSPORT`)
//! compiled WITHOUT `cfg(test)` or `test-fixtures`.

use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::area_trigger::{AreaTriggerData, AreaTriggerTeleport, TriggerShape};
use wow_data::map::{MAP_INSTANCE, MAP_RAID};
use wow_data::{
    AreaTriggerDb2Entry, AreaTriggerDb2Store, AreaTriggerStore, Db2Position3, DifficultyEntry,
    DifficultyStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
};
use wow_entities::{MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::RAID_GROUP_ERR_ONLY_LIKE_CPP;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

const TRIGGER_TO_RAID: u32 = 9001;
const TRIGGER_TO_DUNGEON: u32 = 9002;
const MAP_WORLD: u32 = 0;
const MAP_RAID_ID: u32 = 631; // Icecrown Citadel (raid)
const MAP_DUNGEON_ID: u32 = 574; // Utgarde Keep (dungeon)
const MAP_CHILD_DUNGEON_ID: u32 = 575; // Child map whose parent is MAP_DUNGEON_ID

fn area_trigger_packet(trigger_id: u32, entered: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(trigger_id);
    pkt.write_bit(entered);
    pkt.write_bit(true); // FromClient
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

struct AreaTriggerFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
}

impl AreaTriggerFixture {
    fn new(alive: bool, corpse_map_id: Option<u32>, include_dungeon_difficulty: bool) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            42,
            "AreaTriggerTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 8001);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(MAP_WORLD, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(MAP_WORLD, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.set_inventory_slot_count(16);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
            if alive {
                player.unit_mut().set_death_state(DeathState::Alive);
                player.unit_mut().set_health(100);
            } else {
                player.unit_mut().set_death_state(DeathState::Dead);
                player.unit_mut().set_health(0);
            }
            if let Some(corpse_map) = corpse_map_id {
                player.resurrection_state_mut_like_cpp().corpse_location =
                    Some((corpse_map, Position::new(50.0, 50.0, 0.0, 0.0)));
            }
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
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

        session.set_map_store(Arc::new(MapStore::from_entries([
            MapEntry {
                id: MAP_WORLD,
                instance_type: 0,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            MapEntry {
                id: MAP_RAID_ID,
                instance_type: MAP_RAID,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            MapEntry {
                id: MAP_DUNGEON_ID,
                instance_type: MAP_INSTANCE,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            MapEntry {
                id: MAP_CHILD_DUNGEON_ID,
                instance_type: MAP_INSTANCE,
                expansion_id: 2,
                parent_map_id: MAP_DUNGEON_ID as i16,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
        ])));

        let mut difficulties = vec![DifficultyEntry {
            id: 3, // 10-player normal raid
            instance_type: MAP_RAID as u8,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }];
        let mut map_diffs = vec![MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: MAP_RAID_ID,
            difficulty_id: 3,
            lock_id: 0,
            reset_interval: 0,
            max_players: 10,
            flags: 0,
        }];
        if include_dungeon_difficulty {
            difficulties.push(DifficultyEntry {
                id: 1, // Normal dungeon
                instance_type: MAP_INSTANCE as u8,
                flags: 0,
                fallback_difficulty_id: 0,
                toggle_difficulty_id: 0,
            });
            map_diffs.push(MapDifficultyEntry {
                id: 2,
                message: String::new(),
                map_id: MAP_DUNGEON_ID,
                difficulty_id: 1,
                lock_id: 0,
                reset_interval: 0,
                max_players: 5,
                flags: 0,
            });
        }
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries(difficulties)));
        session.set_map_difficulty_store(Arc::new(MapDifficultyStore::from_entries(map_diffs)));
        assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));

        let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
        let mut dest_store = AreaTriggerStore::new();
        dest_store.insert(AreaTriggerData {
            trigger_id: TRIGGER_TO_RAID,
            map_id: MAP_WORLD as u16,
            pos: Position::new(10.0, 10.0, 0.0, 0.0),
            shape: TriggerShape::Sphere,
            radius: 20.0,
            extents: [0.0; 3],
            height: 20.0,
            yaw: 0.0,
            vertices: Vec::new(),
            teleport: Some(AreaTriggerTeleport {
                id: TRIGGER_TO_RAID,
                target_map: MAP_RAID_ID,
                target_position: Position::new(100.0, 100.0, 10.0, 0.0),
            }),
        });
        dest_store.insert(AreaTriggerData {
            trigger_id: TRIGGER_TO_DUNGEON,
            map_id: MAP_WORLD as u16,
            pos: Position::new(10.0, 10.0, 0.0, 0.0),
            shape: TriggerShape::Sphere,
            radius: 20.0,
            extents: [0.0; 3],
            height: 20.0,
            yaw: 0.0,
            vertices: Vec::new(),
            teleport: Some(AreaTriggerTeleport {
                id: TRIGGER_TO_DUNGEON,
                target_map: MAP_DUNGEON_ID,
                target_position: Position::new(200.0, 200.0, 10.0, 0.0),
            }),
        });
        let db2 = AreaTriggerDb2Store::from_entries([
            AreaTriggerDb2Entry {
                id: TRIGGER_TO_RAID,
                message: String::new(),
                pos: Db2Position3 {
                    x: 10.0,
                    y: 10.0,
                    z: 0.0,
                },
                continent_id: MAP_WORLD as i16,
                phase_use_flags: 0,
                phase_id: 0,
                phase_group_id: 0,
                radius: 20.0,
                box_length: 0.0,
                box_width: 0.0,
                box_height: 0.0,
                box_yaw: 0.0,
                shape_type: 0,
                shape_id: 0,
                area_trigger_action_set_id: 0,
                flags: 0,
            },
            AreaTriggerDb2Entry {
                id: TRIGGER_TO_DUNGEON,
                message: String::new(),
                pos: Db2Position3 {
                    x: 10.0,
                    y: 10.0,
                    z: 0.0,
                },
                continent_id: MAP_WORLD as i16,
                phase_use_flags: 0,
                phase_id: 0,
                phase_group_id: 0,
                radius: 20.0,
                box_length: 0.0,
                box_width: 0.0,
                box_height: 0.0,
                box_yaw: 0.0,
                shape_type: 0,
                shape_id: 0,
                area_trigger_action_set_id: 0,
                flags: 0,
            },
        ]);
        let mut area_triggers = (*catalogs.area_triggers).clone();
        area_triggers.destinations = Arc::new(dest_store);
        area_triggers.db2 = Arc::new(db2);
        catalogs.area_triggers = Arc::new(area_triggers);

        Self {
            session,
            catalogs,
            manager,
            send_rx,
            player_guid,
        }
    }

    fn with_player<R>(&self, f: impl FnOnce(&Player) -> R) -> R {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(MAP_WORLD, 0).unwrap();
        f(map.map().get_typed_player(self.player_guid).unwrap())
    }

    async fn dispatch_area_trigger(
        &mut self,
        trigger_id: u32,
        entered: bool,
    ) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
        while self.send_rx.try_recv().is_ok() {}
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == ClientOpcodes::AreaTrigger)
            .expect("CMSG_AREA_TRIGGER must be registered");
        (entry.handler)(
            &mut self.session,
            &self.catalogs,
            area_trigger_packet(trigger_id, entered),
        )
        .await;
        let mut out = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            let op = WorldPacket::from_bytes(&bytes).server_opcode();
            out.push((op, bytes));
        }
        out
    }
}

#[tokio::test]
async fn area_trigger_cross_map_ghost_without_corpse_in_target_sends_no_corpse() {
    let mut fx = AreaTriggerFixture::new(false, Some(MAP_WORLD), true);
    let packets = fx.dispatch_area_trigger(TRIGGER_TO_DUNGEON, true).await;
    assert!(
        packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::AreaTriggerNoCorpse)),
        "ghost with corpse on another map must receive SMSG_AREA_TRIGGER_NO_CORPSE: {:?}",
        packets.iter().map(|(op, _)| *op).collect::<Vec<_>>()
    );
    assert!(
        !packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::TransferPending)),
        "ghost rejected by AreaTriggerNoCorpse must not teleport"
    );
}

#[tokio::test]
async fn area_trigger_cross_map_ghost_with_corpse_in_child_map_passes_corpse_check() {
    let mut fx = AreaTriggerFixture::new(false, Some(MAP_CHILD_DUNGEON_ID), true);
    let packets = fx.dispatch_area_trigger(TRIGGER_TO_DUNGEON, true).await;
    assert!(
        !packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::AreaTriggerNoCorpse)),
        "ghost with corpse in child map whose parent reaches target_map must not get AreaTriggerNoCorpse"
    );
    assert!(
        packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::TransferPending)),
        "eligible ghost entering dungeon via parent chain must start TransferPending: {:?}",
        packets.iter().map(|(op, _)| *op).collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn area_trigger_cross_map_raid_without_raid_group_sends_raid_group_only_not_transfer_aborted()
{
    let mut fx = AreaTriggerFixture::new(true, None, true);
    let packets = fx.dispatch_area_trigger(TRIGGER_TO_RAID, true).await;
    let raid_only = packets
        .iter()
        .find(|(op, _)| *op == Some(ServerOpcodes::RaidGroupOnly))
        .expect("raid entrance without raid group must send SMSG_RAID_GROUP_ONLY");
    let mut pkt = WorldPacket::from_bytes(&raid_only.1);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::RaidGroupOnly as u16
    );
    assert_eq!(pkt.read_int32().unwrap(), 0);
    assert_eq!(pkt.read_uint32().unwrap(), RAID_GROUP_ERR_ONLY_LIKE_CPP);
    assert!(
        !packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::TransferAborted)),
        "TRANSFER_ABORT_NEED_GROUP must not also send SMSG_TRANSFER_ABORTED"
    );
}

#[tokio::test]
async fn area_trigger_cross_map_denied_entry_resurrects_ghost_with_corpse_in_target_map() {
    let mut fx = AreaTriggerFixture::new(false, Some(MAP_DUNGEON_ID), false);
    let packets = fx.dispatch_area_trigger(TRIGGER_TO_DUNGEON, true).await;
    assert!(
        packets
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::TransferAborted)),
        "missing difficulty must send SMSG_TRANSFER_ABORTED: {:?}",
        packets.iter().map(|(op, _)| *op).collect::<Vec<_>>()
    );
    let (death_state, health, corpse_loc) = fx.with_player(|p| {
        (
            p.unit().death_state(),
            p.unit().data().health,
            p.resurrection_state_like_cpp().corpse_location,
        )
    });
    assert_eq!(death_state, DeathState::Alive);
    assert_eq!(health, 50);
    assert_eq!(corpse_loc, None);
}
