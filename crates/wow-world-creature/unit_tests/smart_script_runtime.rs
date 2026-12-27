// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartScriptHolder, SmartScriptType, SmartTargetType, smart_event_flags,
};
use wow_constants::ChatMsg;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureTextEntryLikeCpp, CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp,
    SoundKitPlayTypeLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, ReactState};
use wow_map::MapManager;
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, CreatureAttackStopLikeCppCommand,
};

use super::*;
use crate::admitted_creature_execution::{
    CreatureExecutionAdmissionLikeCpp, CreatureExecutionOwnerLikeCpp,
};

fn make_holder(
    entry_or_guid: i64,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    action_type: SmartActionType,
    action_params: [u32; 7],
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid,
        source_type,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params,
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params,
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

fn setup_map_and_creature(entry: u32, spawn_id: u64) -> (SharedCanonicalMapManager, ObjectGuid) {
    let mut mgr = MapManager::new(300_000, 10);
    let map = mgr.create_world_map(0, 0);
    let guid = ObjectGuid::create_creature_like_cpp(0, 0, entry, spawn_id as i64);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 20.0, 0.0, 0.0));
    creature.set_spawn_id(spawn_id);
    creature.unit_mut().set_max_health(1000);
    creature.unit_mut().set_health(1000);
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
    (Arc::new(Mutex::new(mgr)), guid)
}

fn empty_admitted_outcome(
    diff_ms: u32,
    creature_guid: ObjectGuid,
) -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
    let mut out = AdmittedCreatureCombatPhasesOutcomeLikeCpp::refused_like_cpp(
        CreatureExecutionAdmissionLikeCpp::Admitted,
        CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
    );
    out.admitted_diff_ms = diff_ms;
    out.admitted_creatures = vec![(0, 0, creature_guid)];
    out
}

#[test]
fn smart_script_runtime_executes_spawn_aggro_update_evade_and_death_on_canonical_creature() {
    let entry = 9101;
    let spawn_id = 55001;
    let (manager, guid) = setup_map_and_creature(entry, spawn_id);
    let player_guid = ObjectGuid::create_player(0, 77);

    let texts = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
        [CreatureTextEntryLikeCpp {
            creature_id: entry,
            group_id: 0,
            id: 0,
            text: "For the Horde!".into(),
            chat_type: ChatMsg::MonsterYell,
            language: 0,
            probability: 100.0,
            emote: 0,
            duration: 0,
            sound: 0,
            sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
            broadcast_text_id: 0,
            text_range: CreatureTextRangeLikeCpp::Normal,
        }],
        std::iter::empty(),
        None,
        None,
    ));

    let mut aggro_phase = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        1,
        SmartEventType::Aggro,
        [0; 5],
        SmartActionType::SetEventPhase,
        [1, 0, 0, 0, 0, 0, 0],
    );
    aggro_phase.link = 2;
    let mut aggro_faction = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        2,
        SmartEventType::Link,
        [0; 5],
        SmartActionType::SetFaction,
        [14, 0, 0, 0, 0, 0, 0],
    );
    aggro_faction.event_flags = smart_event_flags::DONT_RESET;

    let mut ic_cast = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        3,
        SmartEventType::UpdateIc,
        [500, 500, 1000, 1000, 0],
        SmartActionType::Cast,
        [133, 0, 0, 0, 0, 0, 0],
    );
    ic_cast.event_phase_mask = 1; // phase 1 only!

    let spawn_react = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        [0; 5],
        SmartActionType::SetReactState,
        [SmartReactState::Defensive as u32, 0, 0, 0, 0, 0, 0],
    );

    let evade_npc_flag = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        4,
        SmartEventType::Evade,
        [0; 5],
        SmartActionType::SetNpcFlag,
        [0x1, 0, 0, 0, 0, 0, 0],
    );

    let store = Arc::new(SmartScriptStore::from_rows(vec![
        spawn_react,
        aggro_phase,
        aggro_faction,
        ic_cast,
        evade_npc_flag,
    ]));

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(store)
        .with_texts_like_cpp(texts);
    let registry = PlayerRegistry::new();

    // 1. Spawn triggers AiInit -> SetReactState(Defensive).
    let mut spawn_outcome = empty_admitted_outcome(0, guid);
    spawn_outcome
        .lifecycle
        .spawned_guids_like_cpp
        .push((0, 0, guid));
    let s1 = run_admitted_creature_smart_scripts_like_cpp(
        &spawn_outcome,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s1.state_mutations, 1);
    {
        let guard = manager.lock().unwrap();
        let c = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap();
        assert_eq!(c.react_state(), ReactState::Defensive);
    }

    // 2. Aggro triggers SetEventPhase(1) + linked SetFaction(14), then UpdateIc(500ms) emits Cast(133).
    {
        let mut guard = manager.lock().unwrap();
        let _ = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(guid, |c| {
                c.unit_mut().set_attacking(Some(player_guid));
            });
    }
    let mut aggro_outcome = empty_admitted_outcome(500, guid);
    aggro_outcome
        .aggro_committed_starts
        .push(CreatureAttackStartLikeCppCommand {
            attacker_guid: guid,
            victim_guid: player_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        });
    let s2 = run_admitted_creature_smart_scripts_like_cpp(
        &aggro_outcome,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s2.pending_casts.len(), 1);
    assert_eq!(s2.pending_casts[0].spell_id, 133);
    assert_eq!(s2.creatures_ticked, 1);
    {
        let guard = manager.lock().unwrap();
        let c = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap();
        assert_eq!(c.faction(), 14);
    }

    // 3. Evade sets NPC flag 0x1 and resets phase back to 0.
    {
        let mut guard = manager.lock().unwrap();
        let _ = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(guid, |c| {
                c.combat_stop();
            });
    }
    let mut evade_outcome = empty_admitted_outcome(100, guid);
    evade_outcome
        .aggro_committed_stops
        .push(CreatureAttackStopLikeCppCommand {
            attacker_guid: guid,
            victim_guid: player_guid,
            map_id: 0,
            instance_id: 0,
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &evade_outcome,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    {
        let guard = manager.lock().unwrap();
        let c = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap();
        assert_eq!(c.npc_flags(), 0x1);
    }
    assert_eq!(
        catalogs
            .smart_runtime_state
            .lock()
            .unwrap()
            .get(0, 0, guid)
            .unwrap()
            .phase(),
        0
    );

    // 4. Death cleans up active runtime instance.
    let mut death_outcome = empty_admitted_outcome(0, guid);
    death_outcome
        .lifecycle
        .died_guids_like_cpp
        .push((0, 0, guid));
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &death_outcome,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(
        catalogs.smart_runtime_state.lock().unwrap().active_count(),
        0
    );
}

#[test]
fn negative_guid_script_overrides_template_entry_in_live_runtime() {
    let entry = 9102;
    let spawn_id = 88002;
    let (manager, guid) = setup_map_and_creature(entry, spawn_id);
    let template_row = make_holder(
        i64::from(entry),
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        [0; 5],
        SmartActionType::SetFaction,
        [35, 0, 0, 0, 0, 0, 0],
    );
    let per_guid_row = make_holder(
        -(spawn_id as i64),
        SmartScriptType::Creature,
        0,
        SmartEventType::AiInit,
        [0; 5],
        SmartActionType::SetFaction,
        [16, 0, 0, 0, 0, 0, 0],
    );
    let store = Arc::new(SmartScriptStore::from_rows(vec![
        template_row,
        per_guid_row,
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store);
    let registry = PlayerRegistry::new();

    let mut outcome = empty_admitted_outcome(0, guid);
    outcome.lifecycle.spawned_guids_like_cpp.push((0, 0, guid));
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &outcome,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let guard = manager.lock().unwrap();
    let c = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap();
    assert_eq!(c.faction(), 16);
}
