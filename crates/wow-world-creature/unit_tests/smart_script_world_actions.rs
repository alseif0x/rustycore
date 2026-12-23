// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use crate::{
    SmartScriptPendingCastLikeCpp, execute_smart_pending_casts_like_cpp,
    summon_temporary_creature_like_cpp,
};
use wow_ai::SmartTargetType;
use wow_data::spell::spell_effect_types;
use wow_data::{SpellEffectInfo, SpellInfo, SpellStore};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerQuestStatusRecord};

fn make_creature(guid: ObjectGuid, entry: u32, pos: Position) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_max_health(1000);
    c.unit_mut().set_health(1000);
    c.set_faction(14);
    c
}

#[test]
fn summon_creature_kill_unit_and_pending_cast_execute_on_canonical_map() {
    let mut mgr = MapManager::new(300_000, 10);
    let map = mgr.create_world_map(0, 0);
    let summoner_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 1);
    let victim_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1002, 2);
    let player_guid = ObjectGuid::create_player(0, 77);

    let summoner = make_creature(summoner_guid, 1001, Position::new(10.0, 20.0, 0.0, 0.0));
    let victim = make_creature(victim_guid, 1002, Position::new(15.0, 20.0, 0.0, 0.0));
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
        .unwrap();
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(victim).unwrap())
        .unwrap();

    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // 1. SummonCreature spawns a new creature at target position and attacks invoker.
    let summon_action = SmartActionOutput::SummonCreature {
        entry: 2005,
        summon_type: 1,
        duration_ms: 15_000,
        attack_invoker: true,
        flags: 0,
        target: SmartTargetSpec {
            target_type: SmartTargetType::Position,
            params: [0; 4],
            position: Position::new(12.0, 22.0, 0.0, 1.0),
            invoker: Some(player_guid),
            stored: Vec::new(),
        },
    };
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            summoner_guid,
            summon_action,
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, 1);

    // 2. Non-self KillUnit kills the targeted creature on the map.
    let kill_action = SmartActionOutput::KillUnit {
        target: SmartTargetSpec {
            target_type: SmartTargetType::Stored,
            params: [0; 4],
            position: Position::default(),
            invoker: None,
            stored: vec![victim_guid],
        },
    };
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            summoner_guid,
            kill_action,
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(
        !mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(victim_guid)
            .unwrap()
            .is_alive()
    );

    // 3. Pending cast applies direct heal onto self when injured.
    let _ = mgr
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(summoner_guid, |c| {
            c.unit_mut().set_health(400);
        });
    let mut spell_store = SpellStore::new();
    let heal_spell = SpellInfo {
        spell_id: 2061,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: spell_effect_types::SPELL_EFFECT_HEAL,
        effect_base_points: 250,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: spell_effect_types::SPELL_EFFECT_HEAL,
            effect_base_points: 250,
            ..Default::default()
        }],
    };
    spell_store.insert(2061, heal_spell);
    let casts = execute_smart_pending_casts_like_cpp(
        &mut mgr,
        &[SmartScriptPendingCastLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: summoner_guid,
            spell_id: 2061,
            cast_flags: 0,
            self_cast: true,
            invoker_cast: false,
            invoker_guid: None,
        }],
        Some(&spell_store),
        None,
        None,
    );
    assert_eq!(casts.len(), 1);
    assert_eq!(casts[0].heal_applied, 250);
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(summoner_guid)
            .unwrap()
            .current_health(),
        650
    );
}

#[test]
fn quest_event_happens_and_fail_quest_mutate_canonical_player() {
    let mut mgr = MapManager::new(300_000, 10);
    let _ = mgr.create_world_map(0, 0);
    let player_guid = ObjectGuid::create_player(0, 88);
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, 1001, 5);

    let mut player = Player::new(None, false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    player.gameplay_state_mut().quests.insert_status_like_cpp(
        501,
        PlayerQuestStatusRecord {
            quest_id: 501,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: Vec::new(),
            slot: 0,
        },
    );
    player.gameplay_state_mut().quests.insert_status_like_cpp(
        502,
        PlayerQuestStatusRecord {
            quest_id: 502,
            status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
            explored: false,
            accept_time_secs: 0,
            end_time_secs: 0,
            objective_counts: vec![0],
            slot: 1,
        },
    );
    let handle = mgr
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    mgr.attach_player_like_cpp(
        handle,
        wow_map::MapKey {
            map_id: 0,
            instance_id: 0,
        },
        Position::new(10.0, 20.0, 0.0, 0.0),
    )
    .unwrap();

    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        params: [0; 4],
        position: Position::default(),
        invoker: Some(player_guid),
        stored: Vec::new(),
    };

    // Complete quest 501 via CallAreaExploredOrEventHappens.
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            npc_guid,
            SmartActionOutput::CallAreaExploredOrEventHappens {
                quest_id: 501,
                group: false,
                target: target.clone(),
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    // Fail quest 502 via FailQuest.
    assert!(
        execute_world_smart_action_like_cpp(
            &mut mgr,
            &mut state,
            0,
            0,
            npc_guid,
            SmartActionOutput::FailQuest {
                quest_id: 502,
                target,
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );

    let p = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap();
    let q501 = p.gameplay_state().quests.status_like_cpp(501).unwrap();
    assert_eq!(q501.status, QUEST_STATUS_COMPLETE_LIKE_CPP);
    assert!(q501.explored);
    let q502 = p.gameplay_state().quests.status_like_cpp(502).unwrap();
    assert_eq!(q502.status, QUEST_STATUS_FAILED_LIKE_CPP);
}

#[test]
fn p2_83_smart_actions_move_offset_random_pause_ranged_and_equipment_match_cpp() {
    use std::sync::Arc;
    use wow_ai::{SmartActionType, SmartScriptHolder, SmartScriptStore, SmartScriptType};
    use wow_data::{
        CreatureEquipmentInfoLikeCpp, CreatureEquipmentItemLikeCpp, CreatureEquipmentStoreLikeCpp,
    };
    use wow_entities::{MovementGeneratorType, VisibleItemValues};

    let mut mgr = MapManager::new(300_000, 10);
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, 3001, 10);
    let other_guid = ObjectGuid::create_creature_like_cpp(0, 0, 3002, 11);
    let victim_guid = ObjectGuid::create_player(0, 91);

    let mut npc = make_creature(
        npc_guid,
        3001,
        Position::new(10.0, 20.0, 5.0, std::f32::consts::FRAC_PI_2),
    );
    npc.unit_mut().set_attacking(Some(victim_guid));
    let other = make_creature(other_guid, 3002, Position::new(0.0, 0.0, 0.0, 0.0));
    {
        let map = mgr.create_world_map(0, 0);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(npc).unwrap())
            .unwrap();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(other).unwrap())
            .unwrap();
    }

    let eq_store = Arc::new(CreatureEquipmentStoreLikeCpp::from_entries([(
        3001,
        2,
        CreatureEquipmentInfoLikeCpp {
            items: [
                CreatureEquipmentItemLikeCpp {
                    item_id: 1111,
                    appearance_mod_id: 1,
                    item_visual: 2,
                },
                CreatureEquipmentItemLikeCpp {
                    item_id: 2222,
                    appearance_mod_id: 0,
                    item_visual: 0,
                },
                CreatureEquipmentItemLikeCpp {
                    item_id: 3333,
                    appearance_mod_id: 3,
                    item_visual: 4,
                },
            ],
        },
    )]));
    let dummy_row = |entry: i64| SmartScriptHolder {
        entry_or_guid: entry,
        source_type: SmartScriptType::Creature,
        event_id: 1,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::AiInit as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::None as u8,
        action_params: [0; 7],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let script_store = SmartScriptStore::from_rows(vec![dummy_row(3001), dummy_row(3002)]);
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_equipment_store_like_cpp(eq_store);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };

    // 1. MoveOffset: facing +Y (PI/2), tx=+3 (right -> +X), ty=+4 (forward -> +Y), tz=+1.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::MoveOffset {
            point_id: 5,
            offset: [3.0, 4.0, 1.0],
            while_charmed: false,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let p = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc_guid)
        .unwrap()
        .position();
    assert!((p.x - 13.0).abs() < 1e-4 && (p.y - 24.0).abs() < 1e-4 && (p.z - 6.0).abs() < 1e-4);

    // Charmed skipped unless while_charmed is true.
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(npc_guid, |c| {
            c.unit_mut()
                .subsystems_mut()
                .control
                .set_charmer(victim_guid, true);
        });
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::MoveOffset {
            point_id: 6,
            offset: [0.0, 10.0, 0.0],
            while_charmed: false,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        (mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .position()
            .y
            - 24.0)
            .abs()
            < 1e-4
    );
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::MoveOffset {
            point_id: 7,
            offset: [0.0, 10.0, 0.0],
            while_charmed: true,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        (mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .position()
            .y
            - 34.0)
            .abs()
            < 1e-4
    );

    // 2. RandomMove: distance > 0 sets Random + wander_radius; distance == 0 sets Idle; empty target falls back to self.
    let empty_target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        ..self_target.clone()
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::RandomMove {
            distance: 12,
            target: empty_target,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap();
        assert_eq!(c.default_movement_type(), MovementGeneratorType::Random);
        assert!((c.ai_ownership().wander_radius - 12.0).abs() < 1e-4);
    }
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::RandomMove {
            distance: 0,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .default_movement_type(),
        MovementGeneratorType::Idle
    );

    // 3. PauseMovement: slot >= 2 rejected; slot 0 pauses default slot; slot 1 fails without active generator then succeeds after chase.
    let m_before = summary.state_mutations;
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::PauseMovement {
            movement_slot: 2,
            pause_timer_ms: 1000,
            force: false,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m_before);
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::PauseMovement {
            movement_slot: 0,
            pause_timer_ms: 1500,
            force: true,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m_before + 1);

    // 4. SetRangedMovement: skipped without SmartAI runtime; installs ChaseRange + ChaseAngle once runtime exists.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::SetRangedMovement {
            distance: 20,
            angle_deg: 90,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .runtime_like_cpp()
            .active_chase_generator
            .is_none()
    );

    state.ensure_runtime((0, 0, npc_guid), 3001, 10, &script_store);
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::SetRangedMovement {
            distance: 20,
            angle_deg: 90,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap();
        let chase = c
            .runtime_like_cpp()
            .active_chase_generator
            .as_ref()
            .expect("chase");
        assert_eq!(chase.target(), Some(victim_guid));
        assert!((chase.range().unwrap().max_tolerance - 20.0).abs() < 1e-4);
        assert!((chase.angle().unwrap().relative_angle - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
    }

    // 5. Equip: direct slots with mask 0b101 leaves slot 1 untouched; entry=2 pulls from equipment_store; missing breaks loop.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::Equip {
            entry: 0,
            mask: 0b101,
            slots: [10, 20, 30],
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let v = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .unit()
            .data()
            .virtual_items;
        assert_eq!(v[0].item_id, 10);
        assert_eq!(v[1].item_id, 0);
        assert_eq!(v[2].item_id, 30);
    }
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::Equip {
            entry: 2,
            mask: 0,
            slots: [0; 3],
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap();
        assert_eq!(c.equipment_id(), 2);
        assert_eq!(
            c.unit().data().virtual_items[0],
            VisibleItemValues {
                item_id: 1111,
                item_appearance_mod_id: 1,
                item_visual: 2
            }
        );
        assert_eq!(c.unit().data().virtual_items[1].item_id, 2222);
    }
    // Missing template on first target (`other_guid`, entry 3002) breaks loop without touching `npc_guid`.
    let both = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        stored: vec![other_guid, npc_guid],
        ..self_target.clone()
    };
    let m_eq = summary.state_mutations;
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::Equip {
            entry: 2,
            mask: 0,
            slots: [0; 3],
            target: both,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m_eq);

    // 6. LoadEquipment: id=0 force=false is noop; id=0 force=true clears virtual items and equipment_id.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::LoadEquipment {
            id: 0,
            force: false,
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap()
            .equipment_id(),
        2
    );
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_guid,
        SmartActionOutput::LoadEquipment {
            id: 0,
            force: true,
            target: self_target,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap();
        assert_eq!(c.equipment_id(), 0);
        assert_eq!(
            c.unit().data().virtual_items,
            [VisibleItemValues::default(); 3]
        );
    }
}

#[test]
fn p2_86_phase_group_cross_cast_and_trigger_game_event() {
    use std::sync::Arc;
    use wow_data::{PhaseEntry, PhaseGroupStore, PhaseStore, PhaseXPhaseGroupEntry};
    use wow_entities::{AppliedAuraRef, CurrentSpellRef, CurrentSpellSlot, GameObject};

    let mut mgr = MapManager::new(300_000, 10);
    let map = mgr.create_world_map(0, 0);
    let src_guid = ObjectGuid::create_creature_like_cpp(0, 0, 4001, 1);
    let caster_guid = ObjectGuid::create_creature_like_cpp(0, 0, 4002, 2);
    let target_guid = ObjectGuid::create_creature_like_cpp(0, 0, 4003, 3);
    let player_guid = ObjectGuid::create_player(0, 99);
    let go_guid = ObjectGuid::create_gameobject_like_cpp(0, 0, 5001, 4);

    let mut caster = make_creature(caster_guid, 4002, Position::new(2.0, 0.0, 0.0, 0.0));
    caster.unit_mut().subsystems_mut().spells.set_current_spell(
        CurrentSpellSlot::Generic,
        CurrentSpellRef::new(9001, Some(caster_guid), None).with_cast_time_ms(2_000),
    );
    let mut target_npc = make_creature(target_guid, 4003, Position::new(4.0, 0.0, 0.0, 0.0));
    target_npc
        .unit_mut()
        .subsystems_mut()
        .auras
        .applied_auras
        .push(AppliedAuraRef::new(5555, src_guid, 0, 1));
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(go_guid);
    go.world_mut().object_mut().set_entry(5001);
    go.world_mut().set_map(0, 0).unwrap();
    go.world_mut().relocate(Position::new(3.0, 0.0, 0.0, 0.0));

    map.map_mut()
        .add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_creature(make_creature(
                src_guid,
                4001,
                Position::new(0.0, 0.0, 0.0, 0.0),
            ))
            .unwrap(),
        )
        .unwrap();
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(caster).unwrap())
        .unwrap();
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(target_npc).unwrap())
        .unwrap();
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();

    let phase_store = Arc::new(PhaseStore::from_entries([
        PhaseEntry { id: 170, flags: 0 },
        PhaseEntry { id: 171, flags: 0 },
    ]));
    let phase_group_store = Arc::new(PhaseGroupStore::from_entries(
        &phase_store,
        [
            PhaseXPhaseGroupEntry {
                id: 1,
                phase_id: 170,
                phase_group_id: 42,
            },
            PhaseXPhaseGroupEntry {
                id: 2,
                phase_id: 171,
                phase_group_id: 42,
            },
        ],
    ));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_phase_stores_like_cpp(phase_store, phase_group_store);
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let go_dist = SmartTargetSpec {
        target_type: SmartTargetType::GameObjectDistance,
        params: [5001, 10, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: Some(player_guid),
        stored: Vec::new(),
    };

    // 1. SetIngamePhaseId supports GameObjectDistance.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 169,
            apply: true,
            target: go_dist.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .world()
            .phase_shift()
            .has_phase_like_cpp(169)
    );

    // 2. SetIngamePhaseGroup adds & removes all phases in group 42.
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id: 42,
            apply: true,
            target: go_dist.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let ps = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .world()
            .phase_shift();
        assert!(ps.has_phase_like_cpp(170) && ps.has_phase_like_cpp(171));
    }
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::SetIngamePhaseGroup {
            phase_group_id: 42,
            apply: false,
            target: go_dist,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let ps = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .world()
            .phase_shift();
        assert!(!ps.has_phase_like_cpp(170) && !ps.has_phase_like_cpp(171));
    }

    // 3. CrossCast (P2.177): skips target_guid (already has aura 5555), skips non-unit
    // GameObject caster (even when spawned on map), accepts both in-world Player and Creature
    // casters, interrupts each caster's generic spell once (0x01), and queues casts onto src_guid.
    {
        let mut p = Player::new(Some(player_guid.counter() as u64), false);
        p.unit_mut().world_mut().object_mut().create(player_guid);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
    }
    let casters = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        stored: vec![go_guid, player_guid, caster_guid],
        ..self_target.clone()
    };
    let targets = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        stored: vec![target_guid, src_guid],
        ..self_target.clone()
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::CrossCast {
            spell_id: 5555,
            cast_flags: 0x21,
            caster_target: casters,
            target: targets,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.pending_casts.len(), 2);
    assert_eq!(summary.pending_casts[0].caster_guid, player_guid);
    assert_eq!(summary.pending_casts[0].invoker_guid, Some(src_guid));
    assert_eq!(summary.pending_casts[1].caster_guid, caster_guid);
    assert_eq!(summary.pending_casts[1].invoker_guid, Some(src_guid));
    assert!(summary.pending_casts[1].invoker_cast && !summary.pending_casts[1].self_cast);
    assert!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(caster_guid)
            .unwrap()
            .unit()
            .current_spell(CurrentSpellSlot::Generic)
            .is_none()
    );

    // 4. TriggerGameEvent swaps source/target based on use_sai_target_as_source and skips event_id=0.
    let invoker_target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        ..self_target
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::TriggerGameEvent {
            event_id: 0,
            use_sai_target_as_source: true,
            target: invoker_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::TriggerGameEvent {
            event_id: 777,
            use_sai_target_as_source: true,
            target: invoker_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        src_guid,
        SmartActionOutput::TriggerGameEvent {
            event_id: 778,
            use_sai_target_as_source: false,
            target: invoker_target,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.triggered_game_events.len(), 2);
    assert_eq!(
        (
            summary.triggered_game_events[0].source_guid,
            summary.triggered_game_events[0].target_guid
        ),
        (Some(player_guid), Some(src_guid))
    );
    assert_eq!(
        (
            summary.triggered_game_events[1].source_guid,
            summary.triggered_game_events[1].target_guid
        ),
        (Some(src_guid), Some(player_guid))
    );
}

#[test]
fn p2_89_closest_waypoint_activate_taxi_and_phase_flags_sync() {
    use crate::smart_script_go_and_world_actions::SmartScriptPendingPlayerActionLikeCpp;
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use wow_ai::{SmartActionType, SmartScriptHolder, SmartScriptStore, SmartScriptType};
    use wow_data::phase::PHASE_ENTRY_FLAG_PERSONAL;
    use wow_data::{PhaseEntry, PhaseStore};
    use wow_entities::{CreatureAiState, MovementGeneratorType};
    use wow_movement::{WaypointNode, WaypointPath};

    let mut mgr = MapManager::new(300_000, 10);
    let npc_a = ObjectGuid::create_creature_like_cpp(0, 0, 8901, 1);
    let npc_no_ai = ObjectGuid::create_creature_like_cpp(0, 0, 8902, 2);
    let npc_far = ObjectGuid::create_creature_like_cpp(0, 0, 8903, 3);
    let player_guid = ObjectGuid::create_player(0, 8904);

    let mut ca = make_creature(npc_a, 8901, Position::new(0.0, 0.0, 10.0, 0.0));
    ca.unit_mut().set_combat_reach(2.0);
    ca.set_ai_state(CreatureAiState::WalkingWaypoint);
    let cb = make_creature(npc_no_ai, 8902, Position::new(0.0, 0.0, 0.0, 0.0));
    let mut cc = make_creature(npc_far, 8903, Position::new(0.0, 0.0, 100.0, 0.0));
    cc.unit_mut().set_combat_reach(2.0);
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
        .relocate(Position::new(1.0, 0.0, 10.0, 0.0));

    {
        let map = mgr.create_world_map(0, 0);
        for rec in [
            MapObjectRecord::new_creature(ca).unwrap(),
            MapObjectRecord::new_creature(cb).unwrap(),
            MapObjectRecord::new_creature(cc).unwrap(),
            MapObjectRecord::new_player(player).unwrap(),
        ] {
            map.map_mut()
                .add_map_object_record_to_map_like_cpp(rec)
                .unwrap();
        }
    }

    let mut paths = BTreeMap::new();
    // Path 10 is directly below npc_a (3D dist 10, minus reach 2 = 8; 2D would be 0).
    paths.insert(
        10,
        WaypointPath::new(10, vec![WaypointNode::new(1, 0.0, 0.0, 0.0)]),
    );
    // Path 20 & 30: exact dist 6 and 9; path 25 ties path 20 at exact dist 6.
    paths.insert(
        20,
        WaypointPath::new(20, vec![WaypointNode::new(1, 6.0, 0.0, 10.0)]),
    );
    paths.insert(
        25,
        WaypointPath::new(25, vec![WaypointNode::new(1, 0.0, 6.0, 10.0)]),
    );
    paths.insert(
        30,
        WaypointPath::new(30, vec![WaypointNode::new(1, 0.0, 9.0, 10.0)]),
    );
    paths.insert(40, WaypointPath::new(40, Vec::new()));

    let dummy = |entry: i64| SmartScriptHolder {
        entry_or_guid: entry,
        source_type: SmartScriptType::Creature,
        event_id: 1,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::AiInit as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::None as u8,
        action_params: [0; 7],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let script_store = SmartScriptStore::from_rows(vec![dummy(8901), dummy(8903)]);
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    state.ensure_runtime((0, 0, npc_a), 8901, 1, &script_store);
    state.ensure_runtime((0, 0, npc_far), 8903, 3, &script_store);

    let phase_store = Arc::new(PhaseStore::from_entries([PhaseEntry {
        id: 180,
        flags: PHASE_ENTRY_FLAG_PERSONAL,
    }]));
    let group_store = Arc::new(wow_data::PhaseGroupStore::from_entries(&phase_store, []));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_phase_stores_like_cpp(phase_store, group_store)
        .with_waypoint_paths_like_cpp(Arc::new(paths));
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // 1. StartClosestWaypoint: skips 0/missing/empty and npc_no_ai, uses 3D dist (20 beats 10),
    // keeps strict `<` tie-break (20 beats 25), resets WalkingWaypoint -> Idle, and preserves
    // C++'s outer accumulator so npc_far also receives path 20.
    let stored = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: vec![npc_no_ai, npc_a, npc_far],
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::StartClosestWaypoint {
            path_ids: [0, 99, 40, 10, 20, 25, 30],
            target: stored,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    {
        let map = mgr.find_map(0, 0).unwrap().map();
        let a = map.get_typed_creature(npc_a).unwrap();
        assert_eq!(a.waypoint_path_id_like_cpp(), 20);
        assert_eq!(a.default_movement_type(), MovementGeneratorType::Waypoint);
        assert_eq!(a.state(), CreatureAiState::Idle);
        assert_eq!(
            map.get_typed_creature(npc_no_ai)
                .unwrap()
                .waypoint_path_id_like_cpp(),
            0
        );
        assert_eq!(
            map.get_typed_creature(npc_far)
                .unwrap()
                .waypoint_path_id_like_cpp(),
            20
        );
    }

    // 2. Large combat_reach clamps both path 30 (9) and path 20 (6) to 0.0; strict `<` keeps first (30).
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(npc_a, |c| {
            c.unit_mut().set_combat_reach(10.0);
        });
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: Some(player_guid),
        stored: Vec::new(),
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::StartClosestWaypoint {
            path_ids: [30, 20, 0, 0, 0, 0, 0],
            target: self_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_a)
            .unwrap()
            .waypoint_path_id_like_cpp(),
        30
    );

    // 3. ActivateTaxi skips 0 and queues non-zero taxi_path_id for player invoker.
    let inv_target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        ..self_target
    };
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::ActivateTaxi {
            taxi_path_id: 0,
            target: inv_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::ActivateTaxi {
            taxi_path_id: 584,
            target: inv_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(
        summary.pending_player_actions,
        vec![SmartScriptPendingPlayerActionLikeCpp::ActivateTaxi {
            player_guid,
            taxi_path_id: 584
        }]
    );

    // 4. SetIngamePhaseId applies PHASE_ENTRY_FLAG_PERSONAL & personal_guid; duplicate add is no-op.
    let m_before = summary.state_mutations;
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 180,
            apply: true,
            target: inv_target.clone(),
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m_before + 1);
    {
        let ps = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .world()
            .phase_shift();
        assert!(ps.has_phase_like_cpp(180));
        assert!(ps.has_personal_phase_like_cpp());
        assert_eq!(ps.personal_guid_like_cpp(), player_guid);
    }
    let _ = execute_world_smart_action_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc_a,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 180,
            apply: true,
            target: inv_target,
        },
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m_before + 1);
}

#[test]
fn p2_90_summon_temporary_creature_applies_template_and_fallbacks() {
    use std::sync::Arc;
    use wow_constants::unit::{UNIT_FLAGS_ALLOWED_LIKE_CPP, UnitFlags};
    use wow_data::{
        CreatureBaseStatsRecordLikeCpp, CreatureBaseStatsStoreLikeCpp,
        CreatureClassificationHealthRatesLikeCpp, CreatureDifficultyRecordLikeCpp,
        CreatureDifficultyStoreLikeCpp, CreatureModelInfoLikeCpp, CreatureModelInfoStoreLikeCpp,
        CreatureTemplateLifecycleModelLikeCpp, CreatureTemplateLifecycleRecordLikeCpp,
        CreatureTemplateLifecycleStoreLikeCpp,
    };

    let mut mgr = MapManager::new(300_000, 10);
    let summoner_guid = ObjectGuid::create_creature_like_cpp(0, 0, 9001, 1);
    mgr.create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_creature(make_creature(
                summoner_guid,
                9001,
                Position::new(0.0, 0.0, 0.0, 0.0),
            ))
            .unwrap(),
        )
        .unwrap();

    let allowed_bit = UnitFlags::IMMUNE_TO_PC.bits();
    let raw_flags = allowed_bit | UnitFlags::NON_ATTACKABLE.bits() | !UNIT_FLAGS_ALLOWED_LIKE_CPP;
    let tmpl_full = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 9010,
        faction: 35,
        unit_class: 8,
        scale: 1.75,
        classification: 1,
        unit_flags: raw_flags,
        regen_health: false,
        models: vec![CreatureTemplateLifecycleModelLikeCpp {
            creature_display_id: 12_345,
            display_scale: 1.0,
            probability: 1.0,
        }],
        ..Default::default()
    };
    let tmpl_zero = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 9011,
        faction: 0,
        unit_class: 1,
        scale: 0.0,
        regen_health: true,
        ..Default::default()
    };
    let template_store = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        tmpl_full, tmpl_zero,
    ]));
    let mut diff_full = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    diff_full.entry = 9010;
    diff_full.difficulty_id = 0;
    diff_full.min_level = 78;
    diff_full.max_level = 80;
    diff_full.health_scaling_expansion = 0;
    diff_full.health_modifier = 2.0;
    let difficulty_store = Arc::new(CreatureDifficultyStoreLikeCpp::from_records(
        [diff_full],
        |_| 1.0,
    ));
    let mut bs = CreatureBaseStatsRecordLikeCpp::default();
    bs.base_health[0] = 500;
    let base_stats_store = Arc::new(CreatureBaseStatsStoreLikeCpp::from_records([
        (78, 8, bs.clone()),
        (79, 8, bs.clone()),
        (80, 8, bs),
    ]));
    let health_rates = CreatureClassificationHealthRatesLikeCpp {
        elite: 1.5,
        ..Default::default()
    };
    let model_info_store = Arc::new(CreatureModelInfoStoreLikeCpp::from_entries([
        CreatureModelInfoLikeCpp {
            display_id: 12_345,
            bounding_radius: 1.25,
            combat_reach: 3.5,
            display_id_other_gender: 0,
            is_trigger: false,
        },
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_summon_template_catalogs_like_cpp(
        template_store,
        difficulty_store,
        base_stats_store,
        health_rates,
        model_info_store,
    );
    let summon_cats = catalogs.summon_templates.as_ref();

    let g_full = summon_temporary_creature_like_cpp(
        &mut mgr,
        0,
        0,
        summoner_guid,
        9010,
        None,
        0,
        false,
        None,
        summon_cats,
    )
    .unwrap();
    let g_zero = summon_temporary_creature_like_cpp(
        &mut mgr,
        0,
        0,
        summoner_guid,
        9011,
        None,
        0,
        false,
        None,
        summon_cats,
    )
    .unwrap();
    let g_missing = summon_temporary_creature_like_cpp(
        &mut mgr,
        0,
        0,
        summoner_guid,
        99_999,
        None,
        0,
        false,
        None,
        summon_cats,
    )
    .unwrap();

    let map = mgr.find_map(0, 0).unwrap().map();
    let c_full = map.get_typed_creature(g_full).unwrap();
    assert_eq!(c_full.faction(), 35);
    assert_eq!(c_full.unit().data().class_id, 8);
    assert!((78..=80).contains(&c_full.level()));
    assert_eq!(c_full.max_health(), 1500);
    assert_eq!(c_full.current_health(), 1500);
    assert_eq!(c_full.display_id(), 12_345);
    assert!((c_full.unit().data().combat_reach - 3.5 * 1.75).abs() < 1e-4);
    assert!((c_full.unit().world().object().scale() - 1.75).abs() < 1e-4);
    assert_eq!(c_full.unit().data().flags, allowed_bit);
    assert!(!c_full.regenerate_health());

    let c_zero = map.get_typed_creature(g_zero).unwrap();
    assert_eq!(c_zero.faction(), 14);
    assert_eq!(c_zero.max_health(), 1000);
    assert!(c_zero.regenerate_health());

    let c_missing = map.get_typed_creature(g_missing).unwrap();
    assert_eq!(c_missing.faction(), 14);
    assert_eq!(c_missing.max_health(), 1000);
}

#[test]
fn smart_cast_aura_preserves_visible_aura_provenance_and_avoids_slot_collision() {
    use wow_entities::{AuraCastProvenanceLikeCpp, AuraRef};

    let mut mgr = MapManager::new(300_000, 10);
    let _ = mgr.create_world_map(0, 0);
    let wolf_guid = ObjectGuid::create_creature_like_cpp(1, 0, 299, 220);
    let initial_cast_id =
        ObjectGuid::create_world_object(wow_core::guid::HighGuid::Cast, 0, 1, 0, 0, 71_764, 1);
    {
        let mut wolf = Creature::new(false);
        wolf.unit_mut().world_mut().object_mut().create(wolf_guid);
        wolf.unit_mut().world_mut().object_mut().set_entry(299);
        wolf.unit_mut().world_mut().set_map(0, 0).unwrap();
        wolf.unit_mut().set_level(1);
        wolf.unit_mut().set_max_health(42);
        wolf.unit_mut().set_health(42);
        let auras = &mut wolf.unit_mut().subsystems_mut().auras;
        auras
            .visible_auras
            .insert(0, AuraRef::new(71_764, wolf_guid));
        auras.set_aura_cast_provenance_like_cpp(
            0,
            AuraCastProvenanceLikeCpp {
                cast_id: initial_cast_id,
                spell_visual_id: 352_845,
                caster_level: Some(1),
            },
        );
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(wolf).unwrap())
            .unwrap();
    }

    let mut spell_store = SpellStore::new();
    for spell_id in [71_764_i32, 71_765_i32] {
        spell_store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(4),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: 4,
                    effect_base_points: 0,
                    ..Default::default()
                }],
            },
        );
    }

    // 1. Re-casting the addon aura via SmartAI refreshes slot 0 and keeps valid CastID + Visual.
    let refresh_casts = execute_smart_pending_casts_like_cpp(
        &mut mgr,
        &[SmartScriptPendingCastLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: wolf_guid,
            spell_id: 71_764,
            cast_flags: 0,
            self_cast: true,
            invoker_cast: false,
            invoker_guid: None,
        }],
        Some(&spell_store),
        None,
        None,
    );
    assert_eq!(refresh_casts.len(), 1);
    assert!(!refresh_casts[0].cast_id.is_empty());
    let applied_refresh = refresh_casts[0]
        .applied_aura
        .as_ref()
        .expect("refreshed aura");
    assert_eq!(applied_refresh.slot, 0);

    // 2. Casting a distinct aura allocates slot 1 rather than colliding on visible_auras[0].
    let other_casts = execute_smart_pending_casts_like_cpp(
        &mut mgr,
        &[SmartScriptPendingCastLikeCpp {
            map_id: 0,
            instance_id: 0,
            caster_guid: wolf_guid,
            spell_id: 71_765,
            cast_flags: 0,
            self_cast: true,
            invoker_cast: false,
            invoker_guid: None,
        }],
        Some(&spell_store),
        None,
        None,
    );
    assert_eq!(other_casts.len(), 1);
    let applied_other = other_casts[0].applied_aura.as_ref().expect("second aura");
    assert_eq!(applied_other.slot, 1);

    let map = mgr.find_map(0, 0).unwrap().map();
    let wolf = map.get_typed_creature(wolf_guid).unwrap();
    let auras = &wolf.unit().subsystems().auras;
    let prov0 = auras.aura_cast_provenance_like_cpp(0);
    assert_eq!(prov0.cast_id, refresh_casts[0].cast_id);
    assert_eq!(prov0.spell_visual_id, 352_845);
    assert_eq!(prov0.caster_level, Some(1));
    let prov1 = auras.aura_cast_provenance_like_cpp(1);
    assert_eq!(prov1.cast_id, other_casts[0].cast_id);
    assert!(!prov1.cast_id.is_empty());
}
