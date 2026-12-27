// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for C++ 3.4.3 `LFGMgr::TeleportPlayer`
//! (`LFGMgr.cpp:1357-1440`), `SetBattlegroundEntryPoint`, `TeleportToBGEntryPoint`,
//! `AreaTriggerStore::map_entrance_trigger_like_cpp` fallback, and fellow-member
//! entry override (`P2.116`).

use std::sync::{Arc, Mutex};

use wow_constants::{ServerOpcodes, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_COMMON, MAP_INSTANCE};
use wow_data::quest::QuestStore;
use wow_data::{
    AreaTriggerData, AreaTriggerStore, AreaTriggerTeleport, DifficultyEntry, DifficultyStore,
    LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore,
    MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore, TriggerShape,
};
use wow_entities::{MapObjectRecord, Player};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_social::group::{GroupRegistry, PendingInvites};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_entities::PlayerTeleportHostLikeCpp;
use wow_world_instances::{
    execute_lfg_teleport_on_host_like_cpp, handle_df_teleport_on_host_like_cpp,
};

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn make_map_store() -> Arc<MapStore> {
    let mk = |id, instance_type| MapEntry {
        id,
        instance_type,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    };
    Arc::new(MapStore::from_entries([
        mk(571, MAP_COMMON),   // Northrend
        mk(574, MAP_INSTANCE), // Utgarde Keep
        mk(576, MAP_INSTANCE), // The Nexus
    ]))
}

fn make_dungeon_store(
    entries: &[(u32, i16, Option<(f32, f32, f32, f32)>)],
) -> LfgDungeonStoreLikeCpp {
    let db2 =
        LfgDungeonsStore::from_entries(entries.iter().map(|&(id, map_id, _)| LfgDungeonsEntry {
            id,
            name: format!("Dungeon {id}"),
            description: String::new(),
            min_level: 70,
            max_level: 80,
            type_id: 1,
            subtype: 0,
            faction: 0,
            icon_texture_file_id: 0,
            rewards_bg_texture_file_id: 0,
            popup_bg_texture_file_id: 0,
            expansion_level: 2,
            map_id,
            difficulty_id: 1,
            min_gear: 0.0,
            group_id: 0,
            order_index: 0,
            required_player_condition_id: 0,
            target_level: 80,
            target_level_min: 70,
            target_level_max: 80,
            random_id: 0,
            scenario_id: 0,
            final_encounter_id: 0,
            count_tank: 1,
            count_healer: 1,
            count_damage: 3,
            min_count_tank: 1,
            min_count_healer: 1,
            min_count_damage: 3,
            bonus_reputation_amount: 0,
            mentor_item_level: 0,
            mentor_char_level: 0,
            flags: [0; 2],
        }));
    let map_diff = MapDifficultyStore::from_entries(entries.iter().enumerate().map(
        |(idx, &(_, map_id, _))| MapDifficultyEntry {
            id: (idx + 1) as u32,
            message: String::new(),
            map_id: map_id as u32,
            difficulty_id: 1,
            lock_id: 0,
            reset_interval: 0,
            max_players: 5,
            flags: 0,
        },
    ));
    let templates: Vec<LfgDungeonTemplateRowLikeCpp> = entries
        .iter()
        .filter_map(|&(dungeon_id, _, pos)| {
            let (position_x, position_y, position_z, orientation) = pos?;
            Some(LfgDungeonTemplateRowLikeCpp {
                dungeon_id,
                position_x,
                position_y,
                position_z,
                orientation,
                required_item_level: 0,
            })
        })
        .collect();
    LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        templates,
        [],
        &QuestStore::default(),
    )
    .store
}

fn spawn_player(
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    map_id: u32,
    instance_id: u32,
    pos: Position,
) -> wow_map::PlayerHandle {
    let mut guard = manager.lock().unwrap();
    let map = guard.create_world_map(map_id, instance_id);
    let mut player = Player::new(Some(1), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    player.unit_mut().world_mut().relocate(pos);
    player.unit_mut().world_mut().set_active(true);
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_level(80);
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
        .unwrap();
    guard.adopt_active_player_like_cpp(guid).unwrap()
}

fn make_session(
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    map_id: u16,
    manager: Arc<Mutex<MapManager>>,
    groups: Arc<GroupRegistry>,
    maps: Arc<MapStore>,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "Hero".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(manager);
    session.set_group_registry(groups, Arc::new(PendingInvites::new()));
    session.set_map_store(maps);
    {
        let cats = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cats.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
            id: 1,
            instance_type: 1,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }])));
        cats.maps.difficulty_store = Some(Arc::new(MapDifficultyStore::from_entries([
            MapDifficultyEntry {
                id: 1,
                message: String::new(),
                map_id: 574,
                difficulty_id: 1,
                lock_id: 0,
                reset_interval: 0,
                max_players: 5,
                flags: 0,
            },
            MapDifficultyEntry {
                id: 2,
                message: String::new(),
                map_id: 576,
                difficulty_id: 1,
                lock_id: 0,
                reset_interval: 0,
                max_players: 5,
                flags: 0,
            },
        ])));
    }
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    session.set_state(SessionState::LoggedIn);
    (session, srx)
}

#[tokio::test]
async fn lfg_teleport_worldport_captures_entry_point_clears_taxi_and_returns_on_exit() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let groups = Arc::new(GroupRegistry::new());
    let maps = make_map_store();

    let pguid = ObjectGuid::create_player(1, 116_001);
    let open_pos = Position::new(5800.0, 620.0, 647.0, 1.25);
    let handle = spawn_player(&manager, pguid, 571, 0, open_pos);

    // Put player on an active taxi flight so `SetBattlegroundEntryPoint` captures the
    // taxi path and `FinishTaxiFlight` clears the active flight before worldport.
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut()
                .taxi
                .replace_destinations_like_cpp(vec![101, 202]);
            p.unit_mut()
                .set_unit_flags_like_cpp(UnitFlags::ON_TAXI | UnitFlags::REMOVE_CLIENT_CONTROL);
        })
        .unwrap();

    // Dungeon 202 (Utgarde Keep, map 574) has (0,0,0) coords -> AreaTrigger entrance fallback.
    let dungeons = make_dungeon_store(&[
        (202, 574, None),
        (225, 576, Some((150.0, -20.0, -16.0, 3.14))),
    ]);
    let uk_entry = dungeons.get(202).unwrap().entry_like_cpp();
    let nexus_entry = dungeons.get(225).unwrap().entry_like_cpp();

    let entrance_pos = Position::new(156.0, -86.0, 12.5, 0.5);
    let mut area_triggers = AreaTriggerStore::new();
    area_triggers.insert(AreaTriggerData {
        trigger_id: 4745,
        map_id: 571,
        pos: Position::ZERO,
        shape: TriggerShape::Sphere,
        radius: 5.0,
        extents: [0.0; 3],
        height: 0.0,
        yaw: 0.0,
        vertices: Vec::new(),
        teleport: Some(AreaTriggerTeleport {
            id: 4745,
            target_map: 574,
            target_position: entrance_pos,
        }),
    });

    groups
        .make_or_update_lfg_group_like_cpp(7001, &[(pguid, 2)], 1, uk_entry)
        .expect("lfg group");

    let (mut session, rx) = make_session(
        pguid,
        handle,
        571,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&maps),
    );

    // 1. Entry from Northrend (571) into Utgarde Keep (574) via AreaTrigger fallback.
    assert!(
        execute_lfg_teleport_on_host_like_cpp(
            &mut session,
            Some(&dungeons),
            Some(&area_triggers),
            false,
            true,
        )
        .await
    );
    assert_eq!(session.state(), SessionState::Transfer);
    assert_eq!(
        session.pending_teleport_like_cpp(),
        Some((574, entrance_pos))
    );
    let pkts = drain_opcodes(&rx);
    assert!(
        pkts.iter()
            .any(|&(op, _)| op == ServerOpcodes::TransferPending as u16)
    );
    assert!(
        pkts.iter()
            .any(|&(op, _)| op == ServerOpcodes::SuspendToken as u16)
    );

    // Verify `SetBattlegroundEntryPoint` captured Northrend + taxi path AND `FinishTaxiFlight` cleared taxi.
    let (captured_ep, taxi_empty, on_taxi) = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            (
                p.gameplay_state().bg_entry_point,
                p.gameplay_state().taxi.destinations_like_cpp().is_empty(),
                p.unit().unit_flags_like_cpp().contains(UnitFlags::ON_TAXI),
            )
        })
        .unwrap();
    let ep = captured_ep.expect("bg_entry_point captured");
    assert_eq!(ep.map_id, 571);
    assert_eq!(ep.position, open_pos);
    assert_eq!(ep.taxi_path, [101, 202]);
    assert!(taxi_empty && !on_taxi);

    // 2. Simulate arrival inside Utgarde Keep (map 574) -> chaining into The Nexus (576)
    //    must preserve the original Northrend return point (`!IsDungeon()` check).
    {
        let mut g = manager.lock().unwrap();
        g.create_world_map(574, 1);
        g.attach_player_like_cpp(handle, MapKey::new(574, 1), entrance_pos)
            .unwrap();
    }
    session.set_pending_teleport_like_cpp(None);
    SessionHubHostLikeCpp::core_mut(&mut session).current_map_id = 574;
    session.set_state(SessionState::LoggedIn);

    // Already on map 574 -> teleport IN denied with NO_RETURN_LOCATION (6).
    assert!(
        !execute_lfg_teleport_on_host_like_cpp(
            &mut session,
            Some(&dungeons),
            Some(&area_triggers),
            false,
            true,
        )
        .await
    );
    let denied = drain_opcodes(&rx);
    assert!(denied.iter().any(|&(op, ref b)| {
        op == ServerOpcodes::LfgTeleportDenied as u16
            && WorldPacket::from_bytes(b).read_bits(4).unwrap() == 6
    }));

    // Switch LFG group to Nexus (576) and chain-teleport from dungeon 574 -> 576.
    groups
        .make_or_update_lfg_group_like_cpp(7002, &[(pguid, 2)], 1, nexus_entry)
        .expect("nexus lfg group");
    assert!(
        execute_lfg_teleport_on_host_like_cpp(
            &mut session,
            Some(&dungeons),
            Some(&area_triggers),
            false,
            true,
        )
        .await
    );
    assert_eq!(
        session.pending_teleport_like_cpp(),
        Some((576, Position::new(150.0, -20.0, -16.0, 3.14)))
    );
    let _ = drain_opcodes(&rx);
    let preserved_ep = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.gameplay_state().bg_entry_point)
        .unwrap()
        .expect("original Northrend entry point preserved");
    assert_eq!(preserved_ep.map_id, 571);
    assert_eq!(preserved_ep.position, open_pos);

    // 3. Arrive inside The Nexus (576) -> `CMSG_DF_TELEPORT(teleport_out = true)` returns to Northrend (571).
    {
        let mut g = manager.lock().unwrap();
        g.create_world_map(576, 2);
        g.attach_player_like_cpp(
            handle,
            MapKey::new(576, 2),
            Position::new(150.0, -20.0, -16.0, 3.14),
        )
        .unwrap();
    }
    session.set_pending_teleport_like_cpp(None);
    SessionHubHostLikeCpp::core_mut(&mut session).current_map_id = 576;
    session.set_state(SessionState::LoggedIn);

    let mut tp_out_pkt = WorldPacket::new_empty();
    tp_out_pkt.write_bit(true);
    tp_out_pkt.flush_bits();
    handle_df_teleport_on_host_like_cpp(
        &mut session,
        Some(&dungeons),
        Some(&area_triggers),
        tp_out_pkt,
    )
    .await;
    assert_eq!(session.state(), SessionState::Transfer);
    assert_eq!(session.pending_teleport_like_cpp(), Some((571, open_pos)));
    let out_pkts = drain_opcodes(&rx);
    assert!(
        out_pkts
            .iter()
            .any(|&(op, _)| op == ServerOpcodes::TransferPending as u16)
    );
    assert!(
        out_pkts
            .iter()
            .any(|&(op, _)| op == ServerOpcodes::SuspendToken as u16)
    );
}

#[tokio::test]
async fn lfg_teleport_from_make_new_group_prefers_fellow_member_in_dungeon_and_denies_missing_map()
{
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let groups = Arc::new(GroupRegistry::new());
    let maps = make_map_store();

    let joiner = ObjectGuid::create_player(1, 116_010);
    let veteran = ObjectGuid::create_player(1, 116_011);
    let joiner_h = spawn_player(
        &manager,
        joiner,
        571,
        0,
        Position::new(100.0, 200.0, 30.0, 0.0),
    );
    let veteran_pos = Position::new(310.0, -45.0, 22.0, 2.1);
    let _veteran_h = spawn_player(&manager, veteran, 574, 1, veteran_pos);

    let dungeons = make_dungeon_store(&[
        (202, 574, Some((156.0, -86.0, 12.5, 0.5))),
        // Unmapped dungeon 999 (map 999 not in MapStore) -> TeleportTo fails -> LfgTeleportDenied(6).
        (999, 999, Some((10.0, 20.0, 30.0, 0.0))),
    ]);
    let uk_entry = dungeons.get(202).unwrap().entry_like_cpp();
    let missing_entry = dungeons.get(999).unwrap().entry_like_cpp();

    groups
        .make_or_update_lfg_group_like_cpp(7010, &[(veteran, 2), (joiner, 8)], 1, uk_entry)
        .expect("lfg group");

    let (mut session, rx) = make_session(
        joiner,
        joiner_h,
        571,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&maps),
    );

    // `!from_opcode` (MakeNewGroup) copies fellow member's position inside map 574.
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut session, Some(&dungeons), None, false, false)
            .await
    );
    assert_eq!(
        session.pending_teleport_like_cpp(),
        Some((574, veteran_pos))
    );
    let _ = drain_opcodes(&rx);

    // Missing target map in MapStore -> TeleportTo returns false -> LfgTeleportDenied(6).
    {
        let mut g = manager.lock().unwrap();
        g.attach_player_like_cpp(
            joiner_h,
            MapKey::new(571, 0),
            Position::new(100.0, 200.0, 30.0, 0.0),
        )
        .unwrap();
    }
    session.set_pending_teleport_like_cpp(None);
    session.set_state(SessionState::LoggedIn);
    groups
        .make_or_update_lfg_group_like_cpp(7011, &[(joiner, 8)], 1, missing_entry)
        .expect("missing map group");
    assert!(
        !execute_lfg_teleport_on_host_like_cpp(&mut session, Some(&dungeons), None, false, true)
            .await
    );
    assert_eq!(session.state(), SessionState::LoggedIn);
    let denied = drain_opcodes(&rx);
    assert!(denied.iter().any(|&(op, ref b)| {
        op == ServerOpcodes::LfgTeleportDenied as u16
            && WorldPacket::from_bytes(b).read_bits(4).unwrap() == 6
    }));
}
