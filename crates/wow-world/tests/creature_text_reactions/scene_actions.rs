// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! End-to-end delivery tests for `SMART_ACTION_SCENE_PLAY` (`129`) and
//! `SMART_ACTION_SCENE_CANCEL` (`130`) (`L7` / `#48`).

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_data::{
    Db2IdStore, SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp,
};
use wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand;
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
};

use super::*;

#[test]
fn smart_scene_play_and_cancel_deliver_instance_packets_and_validate_package() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9501),
        "Viewer",
        "enUS",
        1,
        0,
        Position::new(4.0, 5.0, 6.0, 1.5),
        0,
        0,
        false,
    );
    let p2 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9502),
        "Other",
        "enUS",
        1,
        0,
        Position::new(2.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let c_guid = ObjectGuid::create_creature_like_cpp(0, 0, 99_501, 99_501);
    {
        let mut mgr = manager.lock().unwrap();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(c_guid);
        c.unit_mut().world_mut().object_mut().set_entry(99_501);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().relocate(Position::new(1.0, 0.0, 0.0, 0.0));
        mgr.create_world_map(0, 0)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }
    let row = |id: u32, act: SmartActionType, scene_id: u32| SmartScriptHolder {
        entry_or_guid: 99_501,
        source_type: SmartScriptType::Creature,
        event_id: id,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::Aggro as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: act as u8,
        action_params: [scene_id, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::ActionInvoker as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        row(1, SmartActionType::ScenePlay, 77),   // valid -> instance 1
        row(2, SmartActionType::ScenePlay, 78),   // missing SceneScriptPackage -> ignored
        row(3, SmartActionType::ScenePlay, 999),  // missing template -> ignored
        row(4, SmartActionType::ScenePlay, 77),   // valid -> instance 2
        row(5, SmartActionType::SceneCancel, 77), // cancels 1 and 2
    ]));
    let mut interner = ScriptNameInternerLikeCpp::default();
    let templates = Arc::new(
        SceneTemplateStoreLikeCpp::from_rows_like_cpp(
            [
                SceneTemplateRowLikeCpp {
                    scene_id: 77,
                    flags: 0x0A,
                    script_package_id: 500,
                    encrypted: 1,
                    script_name: String::new(),
                },
                SceneTemplateRowLikeCpp {
                    scene_id: 78,
                    flags: 0,
                    script_package_id: 501,
                    encrypted: 0,
                    script_name: String::new(),
                },
            ],
            &mut interner,
        )
        .store,
    );
    let packages = Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [500]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_scene_stores_like_cpp(templates, packages);

    let out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: vec![(0, 0, c_guid)],
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
            attacker_guid: c_guid,
            victim_guid: p1.guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        }],
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    };
    let summary =
        run_admitted_creature_smart_scripts_like_cpp(&out, &catalogs, &manager, &registry, |_| None, None);
    assert_eq!(summary.packets_delivered, 4);
    assert!(drain_packets(&p2.send_rx).is_empty());

    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 4);
    assert_eq!(pkts[0].0, ServerOpcodes::PlayScene as u16);
    assert_eq!(pkts[1].0, ServerOpcodes::PlayScene as u16);
    assert_eq!(pkts[2].0, ServerOpcodes::CancelScene as u16);
    assert_eq!(pkts[3].0, ServerOpcodes::CancelScene as u16);

    let mut p_play = WorldPacket::from_bytes(&pkts[0].1);
    assert_eq!(p_play.read_int32().unwrap(), 77);
    assert_eq!(p_play.read_uint32().unwrap(), 0x0A);
    assert_eq!(p_play.read_uint32().unwrap(), 1);
    assert_eq!(p_play.read_int32().unwrap(), 500);
    let _transport = p_play.read_packed_guid().unwrap();
    assert_eq!(p_play.read_float().unwrap(), 4.0);
    assert_eq!(p_play.read_float().unwrap(), 5.0);
    assert_eq!(p_play.read_float().unwrap(), 6.0);
    assert_eq!(p_play.read_float().unwrap(), 1.5);
    assert!(p_play.read_bit().unwrap());

    let mut p_play2 = WorldPacket::from_bytes(&pkts[1].1);
    let _ = (p_play2.read_int32(), p_play2.read_uint32());
    assert_eq!(p_play2.read_uint32().unwrap(), 2);

    assert_eq!(WorldPacket::from_bytes(&pkts[2].1).read_int32().unwrap(), 1);
    assert_eq!(WorldPacket::from_bytes(&pkts[3].1).read_int32().unwrap(), 2);
    let active_after = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(ObjectGuid::create_player(1, 9501))
        .unwrap()
        .gameplay_state()
        .scenes
        .active_count_like_cpp();
    assert_eq!(active_after, 0);
}
