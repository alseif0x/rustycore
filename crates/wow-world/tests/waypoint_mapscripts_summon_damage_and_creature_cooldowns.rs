// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.128 integration tests:
//! 1. `SmartWaypointRunnerLikeCpp::tick_like_cpp` emitting
//!    `SMART_EVENT_MOVEMENTINFORM (34)` with `(WAYPOINT_MOTION_TYPE = 2, point_id)`
//!    alongside `WaypointReached` (`SmartAI.cpp:374-380`, `WaypointMovementGenerator.cpp:272`).
//! 2. 3.4.3 `Map::ScriptsProcess` commands (`MoveTo`, `LoadPath`, `CallScriptToUnit`) and
//!    `SCRIPT_COMMAND_CAST_SPELL` triggered flag (`SF_CASTSPELL_TRIGGERED` ->
//!    `SMARTCAST_TRIGGERED = 0x02`, `MapScripts.cpp:450-463, 695-698, 748-803`).
//! 3. Melee damage scaling (`Creature.cpp:1611-1629`, `StatSystem.cpp:976-1023`), damage
//!    school, and combat-log stats on `summon_temporary_creature_like_cpp`.
//! 4. Boss/SmartAI `SpellCooldowns` per-spell/category cooldown enforcement for all creatures
//!    and controlled/charmed-only GCD enforcement (`Spell.cpp:6713-6721, 8834-8858`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionOutput, SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptRuntime,
    SmartScriptStore, SmartScriptType,
};
use wow_constants::WeaponAttackType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_data::{
    CreatureBaseStatsRecordLikeCpp, CreatureBaseStatsStoreLikeCpp,
    CreatureClassificationHealthRatesLikeCpp, CreatureDifficultyRecordLikeCpp,
    CreatureDifficultyStoreLikeCpp, CreatureModelInfoStoreLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, EventScriptStepLikeCpp, EventScriptStoreLikeCpp,
    ScriptCommandLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
    SpellCategoriesStore, SpellCooldownsEntry, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry,
    SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_entities::{
    Creature, CreatureAiState, CreatureCombatLogStatsLikeCpp, MapObjectRecord,
    MovementGeneratorType, Player,
};
use wow_map::MapManager;
use wow_movement::{WaypointNode, WaypointPath};
use wow_world::clear_scheduled_event_scripts_for_tests_like_cpp;
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SmartScriptTickSummaryLikeCpp,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_creature::{
    CreatureSummonTemplateCatalogsLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTriggeredGameEventLikeCpp, SmartWaypointNodeLikeCpp,
    SmartWaypointPathCatalogLikeCpp, SmartWaypointRunnerLikeCpp,
    execute_smart_pending_casts_at_ms_like_cpp, summon_temporary_creature_like_cpp,
};

fn holder(
    entry: i64,
    event_id: u32,
    event: SmartEventType,
    ep: [u32; 4],
    action: SmartActionType,
    ap: [u32; 6],
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: entry,
        source_type: SmartScriptType::Creature,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [ep[0], ep[1], ep[2], ep[3], 0],
        event_param_string: String::new(),
        action_type: action as u8,
        action_params: [ap[0], ap[1], ap[2], ap[3], ap[4], ap[5], 0],
        target_type: 1,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

fn damage_spell_info(spell_id: i32, base_points: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: base_points,
            ..Default::default()
        }],
    }
}

#[test]
fn smart_waypoint_arrival_emits_movement_inform_with_waypoint_motion_type_2() {
    let mut catalog = SmartWaypointPathCatalogLikeCpp::new();
    catalog.insert_path_like_cpp(
        77,
        vec![SmartWaypointNodeLikeCpp {
            point_id: 3,
            position: Position::new(1.0, 0.0, 0.0, 0.0),
            delay_ms: 0,
        }],
    );

    // Rule 1 expects WAYPOINT_MOTION_TYPE (2), point 3 -> MUST fire.
    // Rule 2 expects POINT_MOTION_TYPE (8), point 3 -> MUST NOT fire.
    let store = SmartScriptStore::from_rows(vec![
        holder(
            128_001,
            0,
            SmartEventType::MovementInform,
            [2, 3, 0, 0],
            SmartActionType::Talk,
            [11, 0, 0, 0, 0, 0],
        ),
        holder(
            128_001,
            1,
            SmartEventType::MovementInform,
            [8, 3, 0, 0],
            SmartActionType::Talk,
            [99, 0, 0, 0, 0, 0],
        ),
    ]);
    let mut runtime = SmartScriptRuntime::new(store.get_script_for_creature(128_001, 0), 1);
    let mut runner = SmartWaypointRunnerLikeCpp::default();
    runner.start_path_like_cpp(77, true, false, 0, 0);

    let outcome = runner.tick_like_cpp(
        Position::new(0.0, 0.0, 0.0, 0.0),
        7.0,
        1_000,
        &catalog,
        &mut runtime,
        Some(&store),
    );
    assert_eq!(outcome.reached_points, vec![3]);
    assert!(
        outcome
            .emitted_actions
            .iter()
            .any(|a| matches!(a, SmartActionOutput::Talk { group_id: 11, .. })),
        "WAYPOINT_MOTION_TYPE (2) MovementInform must fire on waypoint arrival"
    );
    assert!(
        !outcome
            .emitted_actions
            .iter()
            .any(|a| matches!(a, SmartActionOutput::Talk { group_id: 99, .. })),
        "POINT_MOTION_TYPE (8) rule must NOT match waypoint arrival"
    );
}

#[test]
fn map_scripts_execute_move_to_load_path_call_script_to_unit_and_triggered_cast() {
    clear_scheduled_event_scripts_for_tests_like_cpp();

    const MAP_ID: u16 = 0;
    const INSTANCE_ID: u32 = 128_100;
    const EVENT_MAIN: u32 = 128_501;
    const EVENT_CHAINED: u32 = 128_502;
    const PATH_VALID: u32 = 128_601;
    const SPELL_ON_CD: u32 = 128_701;

    let player_guid = ObjectGuid::create_player(1, 128_101);
    let source_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_11, 128_102);
    let peer_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_12, 128_103);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(MAP_ID), INSTANCE_ID);

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(5.0, 5.0, 0.0, 0.0));
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut src = Creature::new(false);
        src.unit_mut().world_mut().object_mut().create(source_guid);
        src.unit_mut().world_mut().object_mut().set_entry(128_11);
        src.set_spawn_id(128_201);
        src.unit_mut()
            .world_mut()
            .set_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap();
        src.unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 10.0, 0.0, 1.25));
        src.unit_mut().set_level(80);
        src.unit_mut().set_max_health(10_000);
        src.unit_mut().set_health(10_000);
        src.set_ai_identity_runtime(128_11, 14, 0, 0);
        // Pre-arm cooldown on SPELL_ON_CD so ONLY triggered cast (0x02) bypasses it.
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
        let _ = src
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .start_cooldown(now_ms, SPELL_ON_CD, 0, 60_000, 0, 0, false);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(src).unwrap())
            .unwrap();

        let mut peer = Creature::new(false);
        peer.unit_mut().world_mut().object_mut().create(peer_guid);
        peer.unit_mut().world_mut().object_mut().set_entry(128_12);
        peer.set_spawn_id(128_202);
        peer.unit_mut()
            .world_mut()
            .set_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap();
        peer.unit_mut()
            .world_mut()
            .relocate(Position::new(15.0, 15.0, 0.0, 0.5));
        peer.unit_mut().set_level(80);
        peer.unit_mut().set_max_health(10_000);
        peer.unit_mut().set_health(10_000);
        peer.set_ai_identity_runtime(128_12, 14, 0, 0);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(peer).unwrap())
            .unwrap();
    }

    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        vec![
            // MoveTo preserves orientation (1.25) while relocating to (30, 40, 2).
            EventScriptStepLikeCpp {
                event_id: EVENT_MAIN,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::MoveTo,
                datalong: 0,
                datalong2: 0,
                dataint: 0,
                x: 30.0,
                y: 40.0,
                z: 2.0,
                o: 0.0,
            },
            // LoadPath starts PATH_VALID (repeatable = true).
            EventScriptStepLikeCpp {
                event_id: EVENT_MAIN,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::LoadPath,
                datalong: PATH_VALID,
                datalong2: 1,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            // CallScriptToUnit -> peer spawn_id 128_202 runs EVENT_CHAINED (script_type = 2).
            EventScriptStepLikeCpp {
                event_id: EVENT_MAIN,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CallScriptToUnit,
                datalong: 128_202,
                datalong2: EVENT_CHAINED,
                dataint: 2,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            // Non-triggered CastSpell (dataint = 0): blocked by active cooldown on source_guid!
            EventScriptStepLikeCpp {
                event_id: EVENT_MAIN,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CastSpell,
                datalong: SPELL_ON_CD,
                datalong2: 0, // source -> target (player_guid)
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            // Triggered CastSpell (dataint = 1 -> SMARTCAST_TRIGGERED = 0x02): bypasses cooldown!
            EventScriptStepLikeCpp {
                event_id: EVENT_MAIN,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CastSpell,
                datalong: SPELL_ON_CD,
                datalong2: 0,
                dataint: 1,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            // Chained script on peer_guid: update display ID to 54321.
            EventScriptStepLikeCpp {
                event_id: EVENT_CHAINED,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::Model,
                datalong: 54321,
                datalong2: 0,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ],
        Vec::new(),
    ));

    let mut spell_store =
        wow_world_test_support::spell_catalog::canonical_spell_store([(SPELL_ON_CD, 0)]);
    spell_store.insert(
        SPELL_ON_CD as i32,
        damage_spell_info(SPELL_ON_CD as i32, 250),
    );
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries([SpellMiscEntry {
                id: 1,
                spell_id: SPELL_ON_CD,
                difficulty_id: 0,
                range_index: 1,
                school_mask: 1,
                ..Default::default()
            }]),
            SpellEffectDb2Store::from_entries([SpellEffectDb2Entry {
                id: 1,
                spell_id: SPELL_ON_CD,
                difficulty_id: 0,
                effect_index: 0,
                effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_aura: 0,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura_period: 0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: 0,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 1.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_base_points: 250,
                effect_die_sides: 0,
                effect_misc_value: [0; 2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [6, 0],
            }]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([SpellCooldownsEntry {
                id: 1,
                spell_id: SPELL_ON_CD,
                difficulty_id: 0,
                category_recovery_time: 0,
                recovery_time: 60_000,
                start_recovery_time: 0,
            }]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let mut paths = BTreeMap::new();
    paths.insert(
        PATH_VALID,
        WaypointPath::new(
            PATH_VALID,
            vec![
                WaypointNode::new(1, 30.0, 40.0, 2.0),
                WaypointNode::new(2, 35.0, 45.0, 2.0),
            ],
        ),
    );

    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_spell_store_like_cpp(spell_store)
        .with_waypoint_paths_like_cpp(Arc::new(paths))
        .with_event_scripts_like_cpp(event_scripts);
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: MAP_ID,
            instance_id: INSTANCE_ID,
            event_id: EVENT_MAIN,
            source_guid: Some(source_guid),
            target_guid: Some(player_guid),
        });
    let mut dirty = Vec::new();
    let _ = hook(
        &catalogs,
        &manager,
        &Vec::new,
        &|_| None,
        None,
        0,
        Some(&summary),
        &mut dirty,
    );

    // Tick 1 checks: MoveTo, LoadPath, and ONLY the triggered CastSpell (250 dmg -> 4_750 HP) fired.
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(MAP_ID), INSTANCE_ID).unwrap().map();
        let src = map.get_typed_creature(source_guid).unwrap();
        let pos = src.position();
        assert!((pos.x - 30.0).abs() < 1e-3 && (pos.y - 40.0).abs() < 1e-3);
        assert!(
            (pos.orientation - 1.25).abs() < 1e-3,
            "MoveTo preserves orientation"
        );
        assert_eq!(src.waypoint_path_id_like_cpp(), PATH_VALID);
        assert_eq!(src.default_movement_type(), MovementGeneratorType::Waypoint);
        assert_eq!(src.state(), CreatureAiState::WalkingWaypoint);
        assert!(src.active_waypoint_generator_like_cpp().is_some());

        let player_hp = map
            .get_typed_player(player_guid)
            .unwrap()
            .unit()
            .data()
            .health;
        assert_eq!(
            player_hp, 4_750,
            "non-triggered cast must be blocked by CD; triggered cast (0x02) must hit once for 250"
        );
        // CallScriptToUnit queued peer's script for next ScriptsProcess tick (not yet executed).
        let peer_display = map
            .get_typed_creature(peer_guid)
            .unwrap()
            .unit()
            .data()
            .display_id;
        assert_ne!(peer_display, 54321);
    }

    // Tick 2: ScriptsProcess executes queued CallScriptToUnit step on peer_guid!
    let _ = hook(
        &catalogs,
        &manager,
        &Vec::new,
        &|_| None,
        None,
        50,
        None,
        &mut dirty,
    );
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(MAP_ID), INSTANCE_ID).unwrap().map();
        assert_eq!(
            map.get_typed_creature(peer_guid)
                .unwrap()
                .unit()
                .data()
                .display_id,
            54321,
            "CallScriptToUnit must execute scheduled event script on target creature"
        );
    }
}

#[test]
fn summon_temporary_creature_scales_melee_damage_school_and_combat_log_stats() {
    let mut manager = MapManager::new(300_000, 10);
    let map = manager.create_world_map(0, 128_200);
    let summoner_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_30, 128_301);
    let mut summoner = Creature::new(false);
    summoner
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(summoner_guid);
    summoner.unit_mut().world_mut().set_map(0, 128_200).unwrap();
    summoner
        .unit_mut()
        .world_mut()
        .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
        .unwrap();

    let mut scaled_tpl = CreatureTemplateLifecycleRecordLikeCpp::default();
    scaled_tpl.entry = 128_401;
    scaled_tpl.unit_class = 1;
    scaled_tpl.base_variance = 1.2;
    scaled_tpl.damage_school = 2; // Fire

    let mut zero_tpl = CreatureTemplateLifecycleRecordLikeCpp::default();
    zero_tpl.entry = 128_402;
    zero_tpl.unit_class = 2;
    zero_tpl.damage_school = 0;

    let mut diff_scaled = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    diff_scaled.entry = 128_401;
    diff_scaled.difficulty_id = 0;
    diff_scaled.min_level = 80;
    diff_scaled.max_level = 80;
    diff_scaled.damage_modifier = 2.0;
    diff_scaled.armor_modifier = 1.5;
    diff_scaled.health_scaling_expansion = 2;

    let mut diff_zero = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    diff_zero.entry = 128_402;
    diff_zero.difficulty_id = 0;
    diff_zero.min_level = 10;
    diff_zero.max_level = 10;
    diff_zero.damage_modifier = 1.0;

    let mut stats_80 = CreatureBaseStatsRecordLikeCpp::default();
    stats_80.base_damage = [0.0, 0.0, 100.0];
    stats_80.attack_power = 280; // 280 / 14 * 1.2 = 24.0
    stats_80.ranged_attack_power = 140;
    stats_80.base_armor = 1_000; // ceil(1000 * 1.5) = 1500

    let catalogs = CreatureSummonTemplateCatalogsLikeCpp {
        template_store: Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            scaled_tpl, zero_tpl,
        ])),
        difficulty_store: Arc::new(CreatureDifficultyStoreLikeCpp::from_records(
            [diff_scaled, diff_zero],
            |_| 1.0,
        )),
        base_stats_store: Arc::new(CreatureBaseStatsStoreLikeCpp::from_records([(
            80, 1, stats_80,
        )])),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        model_info_store: Arc::new(CreatureModelInfoStoreLikeCpp::default()),
        equipment_store: None,
        addon_store: None,
        chr_classes_store: None,
        power_type_store: None,
    };

    let scaled_guid = summon_temporary_creature_like_cpp(
        &mut manager,
        0,
        128_200,
        summoner_guid,
        128_401,
        Some(Position::new(2.0, 2.0, 0.0, 0.0)),
        0,
        false,
        None,
        Some(&catalogs),
    )
    .expect("scaled summon created");

    let zero_guid = summon_temporary_creature_like_cpp(
        &mut manager,
        0,
        128_200,
        summoner_guid,
        128_402,
        Some(Position::new(4.0, 2.0, 0.0, 0.0)),
        0,
        false,
        None,
        Some(&catalogs),
    )
    .expect("zero-stats summon created");

    let map_ref = manager.find_map(0, 128_200).unwrap().map();
    let scaled = map_ref.get_typed_creature(scaled_guid).unwrap();
    // C++ `StatSystem.cpp:1015-1022`:
    // min = (100 + 280/14 * 1.2) * 2.0 = (100 + 24) * 2.0 = 248.0
    // max = (150 + 280/14 * 1.2) * 2.0 = (150 + 24) * 2.0 = 348.0
    let [wmin, wmax] = scaled.unit().weapon_damage(WeaponAttackType::BaseAttack);
    assert!((wmin - 248.0).abs() < 1e-3, "min={wmin}");
    assert!((wmax - 348.0).abs() < 1e-3, "max={wmax}");
    assert_eq!(scaled.ai_ownership().min_damage, 248);
    assert_eq!(scaled.ai_ownership().max_damage, 348);
    assert_eq!(scaled.melee_damage_school_like_cpp(), 2);
    assert_eq!(
        scaled.combat_log_stats_like_cpp(),
        CreatureCombatLogStatsLikeCpp {
            attack_power: 280,
            ranged_attack_power: 140,
            spell_power: 0,
            armor: 1_500,
        }
    );

    // Zero base_damage/attack_power fixture must NOT overwrite default melee damage with 0..0.
    let zero_c = map_ref.get_typed_creature(zero_guid).unwrap();
    assert!(
        zero_c.ai_ownership().max_damage > 0,
        "fixture without base_damage preserves default melee damage"
    );
}

#[test]
fn creature_pending_casts_enforce_cooldowns_for_all_and_gcd_only_for_controlled_creatures() {
    const SPELL_A: u32 = 128_801; // rec=5000, cat=42 (cat_rec=8000), gcd=1500 (start_rec_cat=133)
    const SPELL_B: u32 = 128_802; // rec=0,    cat=0,                 gcd=1500 (start_rec_cat=133)
    const SPELL_C: u32 = 128_803; // rec=0,    cat=42 (cat_rec=8000), gcd=0

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_A, 0),
        (SPELL_B, 0),
        (SPELL_C, 0),
    ]);
    for sid in [SPELL_A, SPELL_B, SPELL_C] {
        spell_store.insert(sid as i32, damage_spell_info(sid as i32, 100));
    }
    let spell_store =
        spell_store.hydrate_effective_core_db2_like_cpp(EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                SpellCategoriesEntry {
                    id: 1,
                    spell_id: SPELL_A,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 133,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 2,
                    spell_id: SPELL_B,
                    difficulty_id: 0,
                    category: 0,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 133,
                    charge_category: 0,
                },
                SpellCategoriesEntry {
                    id: 3,
                    spell_id: SPELL_C,
                    difficulty_id: 0,
                    category: 42,
                    defense_type: 0,
                    dispel_type: 0,
                    mechanic: 0,
                    prevention_type: 0,
                    start_recovery_category: 0,
                    charge_category: 0,
                },
            ]),
            SpellMiscStore::from_entries([
                SpellMiscEntry {
                    id: 1,
                    spell_id: SPELL_A,
                    difficulty_id: 0,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 2,
                    spell_id: SPELL_B,
                    difficulty_id: 0,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
                SpellMiscEntry {
                    id: 3,
                    spell_id: SPELL_C,
                    difficulty_id: 0,
                    range_index: 1,
                    school_mask: 1,
                    ..Default::default()
                },
            ]),
            SpellEffectDb2Store::from_entries([]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([
                SpellCooldownsEntry {
                    id: 1,
                    spell_id: SPELL_A,
                    difficulty_id: 0,
                    category_recovery_time: 8_000,
                    recovery_time: 5_000,
                    start_recovery_time: 1_500,
                },
                SpellCooldownsEntry {
                    id: 2,
                    spell_id: SPELL_B,
                    difficulty_id: 0,
                    category_recovery_time: 0,
                    recovery_time: 0,
                    start_recovery_time: 1_500,
                },
                SpellCooldownsEntry {
                    id: 3,
                    spell_id: SPELL_C,
                    difficulty_id: 0,
                    category_recovery_time: 8_000,
                    recovery_time: 0,
                    start_recovery_time: 0,
                },
            ]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ));
    let difficulties = DifficultyStore::from_entries([]);

    let boss_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_81, 128_801);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_82, 128_802);
    let victim_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 128_83, 128_803);

    let mut manager = MapManager::new(300_000, 10);
    {
        let map = manager.create_world_map(0, 128_300);
        let mk = |guid: ObjectGuid, controlled: bool| {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(guid);
            c.unit_mut().world_mut().set_map(0, 128_300).unwrap();
            c.unit_mut()
                .world_mut()
                .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
            c.unit_mut().set_level(80);
            c.unit_mut().set_max_health(100_000);
            c.unit_mut().set_health(100_000);
            if controlled {
                c.unit_mut().subsystems_mut().control.controlled_by_player = true;
            }
            c
        };
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(
                MapObjectRecord::new_creature(mk(boss_guid, false)).unwrap(),
            )
            .unwrap();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(
                MapObjectRecord::new_creature(mk(pet_guid, true)).unwrap(),
            )
            .unwrap();
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(
                MapObjectRecord::new_creature(mk(victim_guid, false)).unwrap(),
            )
            .unwrap();
    }

    let make_cast =
        |caster_guid: ObjectGuid, spell_id: u32, cast_flags: u32| SmartScriptPendingCastLikeCpp {
            map_id: 0,
            instance_id: 128_300,
            caster_guid,
            spell_id,
            cast_flags,
            self_cast: false,
            invoker_cast: true,
            invoker_guid: Some(victim_guid),
        };

    // --- Uncontrolled boss NPC ---
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_A, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            10_000,
        )
        .len(),
        1
    );
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_B, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            10_500,
        )
        .len(),
        1,
        "uncontrolled NPCs have no GCD (Spell.cpp:8834-8841)"
    );
    assert!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_A, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            12_000,
        )
        .is_empty()
    );
    assert!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_C, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            12_000,
        )
        .is_empty()
    );
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_A, 0x02)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            12_000,
        )
        .len(),
        1
    );
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(boss_guid, SPELL_A, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            18_001,
        )
        .len(),
        1
    );

    // --- Controlled creature (pet / charmed unit) ---
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(pet_guid, SPELL_A, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            20_000,
        )
        .len(),
        1
    );
    assert!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(pet_guid, SPELL_B, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            20_500,
        )
        .is_empty(),
        "controlled creature must respect GCD (Spell.cpp:6719-6721, 8834-8858)"
    );
    assert_eq!(
        execute_smart_pending_casts_at_ms_like_cpp(
            &mut manager,
            &[make_cast(pet_guid, SPELL_B, 0)],
            Some(&spell_store),
            None,
            Some(&difficulties),
            21_501,
        )
        .len(),
        1
    );
}
