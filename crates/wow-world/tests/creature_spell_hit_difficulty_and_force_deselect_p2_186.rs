// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.186 production-linked integration tests:
//! 1. Full creature `WorldObject::SpellHitResult` parity (`Object.cpp:2527-2670`,
//!    `Unit.cpp:2500-2637`): Magic spell hit/miss (unlocking Fireball/Frostbolt),
//!    school immunity (`SpellMissReason::Immune` without RNG draw), `SpellReflect`
//!    (`SpellMissReason::Reflect` + charge drop + `REFLECTION_ONLY_DEFENDS` ->
//!    `SpellMissReason::Deflect`), and front-arc Melee Dodge/Parry/Block vs
//!    casting suppression serialized on `SMSG_SPELL_GO`.
//! 2. Heroic Dungeon (`difficulty_id = 2`) creature cast metadata resolution
//!    (`effects`, `cast_time_ms`, and `power_costs` along `Difficulty.db2` fallback
//!    chain), plus fail-closed guard when difficulty metadata is missing.
//! 3. Live `Spell::EffectForceDeselect` (`93`, `SpellEffects.cpp:3722-3755`)
//!    hostile visible fanout (`SMSG_BREAK_TARGET` + `SMSG_CLEAR_TARGET` on
//!    `CONNECTION_TYPE_INSTANCE` outside `MapManager`) + duel-opponent inclusion
//!    + attacking-pet `AttackStop` while leaving wild threat-list creatures intact.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, PhaseFlags, PowerType, ServerOpcodes, SpellState, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_FORCE_DESELECT, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::{
    DifficultyEntry, DifficultyStore, DisableMgrLikeCpp, MapEntry, MapStore, SpellCastTimesEntry,
    SpellCastTimesStore, SpellCooldownsStore, SpellDurationEntry, SpellDurationStore,
    SpellEffectInfo, SpellHitMetadataLikeCpp, SpellInfo, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyEntry, SpellPowerDifficultyStore, SpellPowerEntry, SpellPowerStore,
    SpellStore, SpellXSpellVisualEntry, SpellXSpellVisualStore,
};
use wow_entities::{
    AppliedAuraRef, Creature, CurrentSpellRef, CurrentSpellSlot, MapObjectRecord, Pet, PetType,
    Player, PlayerEffectiveCombatStatsLikeCpp, SpellCastMetadata,
};
use wow_map::{ManagedMapKind, MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellMissReason, SpellTargetData};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_core::runtime_plan::RecipientRule;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{CreatureAggroConfigLikeCpp, SessionHubHostLikeCpp, SessionState};
use wow_world_creature::canonical_creatures::all_canonical_creatures_selection_like_cpp;
use wow_world_creature::run_creature_spell_phase_on_manager_like_cpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTickOutcomeLikeCpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;
use wow_world_test_support::creature_ai::{
    creature_ai_spell_test_config_like_cpp, decode_creature_spell_wire_header_like_cpp,
};

const SPELL_ATTR0_IS_ABILITY: u32 = 0x0000_0010;
const SPELL_ATTR7_NO_ATTACK_MISS: u32 = 0x0200_0000;
const SPELL_ATTR7_REFLECTION_ONLY_DEFENDS: u32 = 0x2000_0000;
const DURATION_INDEX_PERMANENT_AGGRO: u16 = 21;

fn school_damage_spell(spell_id: i32, cast_time_ms: u32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
        effect_base_points: 100,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 100,
            implicit_target_1: 6, // TARGET_UNIT_TARGET_ENEMY
            ..Default::default()
        }],
    }
}

fn spell_misc_row(
    id: u32,
    spell_id: u32,
    difficulty_id: u8,
    casting_time_index: u16,
    school_mask: u8,
    attrs: [u32; 15],
) -> SpellMiscEntry {
    let mut signed_attrs = [0_i32; 15];
    for (dst, src) in signed_attrs.iter_mut().zip(attrs.iter()) {
        *dst = *src as i32;
    }
    SpellMiscEntry {
        id,
        attributes: signed_attrs,
        difficulty_id,
        casting_time_index,
        duration_index: DURATION_INDEX_PERMANENT_AGGRO,
        range_index: 71,
        school_mask,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id,
    }
}

fn spell_power_row(id: u32, spell_id: u32, mana_cost: i32) -> SpellPowerEntry {
    SpellPowerEntry {
        id,
        order_index: 0,
        mana_cost,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_display_id: 0,
        alt_power_bar_id: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        power_type: PowerType::Mana as i8,
        required_aura_spell_id: 0,
        optional_cost: 0,
        spell_id,
    }
}

fn spawn_front_facing_pair(
    map_id: u32,
    instance_id: u32,
    difficulty_id: u8,
    creature_counter: i64,
    player_counter: i64,
    spell_id: u32,
    mana: i32,
) -> (MapManager, ObjectGuid, ObjectGuid) {
    let mut manager = MapManager::new(300_000, 10);
    let kind = if difficulty_id == 0 {
        ManagedMapKind::World
    } else {
        ManagedMapKind::Dungeon {
            has_reset_schedule: false,
        }
    };
    let _ = manager.create_map_entry(map_id, instance_id, difficulty_id, kind);
    let creature_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        map_id as u16,
        instance_id,
        92_186,
        creature_counter,
    );
    let victim_guid = ObjectGuid::create_player(1, player_counter);

    // Player at (12, 10) facing -X (PI) directly AT creature at (10, 10).
    let mut player = Player::new(Some(1), false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(victim_guid);
    player
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    player
        .unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 10.0, 0.0, std::f32::consts::PI));
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_faction(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(10_000);
    player.unit_mut().set_health(10_000);
    player.unit_mut().set_death_state(DeathState::Alive);
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    player.unit_mut().world_mut().object_mut().add_to_world();
    let handle = manager
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    manager
        .attach_player_like_cpp(
            handle,
            MapKey::new(map_id, instance_id),
            Position::new(12.0, 10.0, 0.0, std::f32::consts::PI),
        )
        .unwrap();

    let mut creature = Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
    creature
        .unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().set_level(80);
    creature.set_faction(14);
    creature.unit_mut().set_max_health(5_000);
    creature.unit_mut().set_health(5_000);
    creature.set_power_type(PowerType::Mana);
    creature.unit_mut().set_max_power(PowerType::Mana, mana);
    creature.unit_mut().set_power(PowerType::Mana, mana);
    creature
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    creature
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_cast_log_aura_authority_inert_like_cpp(true);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    creature.set_ai_identity_names_runtime_like_cpp("TurretAI", "");
    creature.set_spell(0, spell_id);
    creature.enter_combat(victim_guid);
    creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .add_threat(victim_guid, 100.0);
    creature.ai_ownership_mut().last_swing_ms = 0;
    creature.ai_ownership_mut().swing_timer_ms = 0;
    manager
        .find_map_mut(map_id, instance_id)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();

    (manager, creature_guid, victim_guid)
}

fn build_single_spell_config(
    spell: SpellInfo,
    defense_type: i8,
    school_mask: u8,
    attrs: [u32; 15],
) -> CreatureAggroConfigLikeCpp {
    let sid = spell.spell_id;
    let sid_u32 = sid as u32;
    let mut config = creature_ai_spell_test_config_like_cpp(spell.clone(), false, 30.0);
    let mut store = SpellStore::new();
    store.insert(sid, spell);
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(sid, 0, attrs);
    store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        sid,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type,
            spell_mechanic: 0,
            school_mask,
            effect_mechanics: [(0_u32, 0_i32)].into_iter().collect(),
        },
    );
    config.spell_store = Some(Arc::new(store));
    config.spell_misc_store = Some(Arc::new(SpellMiscStore::from_entries([spell_misc_row(
        95_001,
        sid_u32,
        0,
        1,
        school_mask,
        attrs,
    )])));
    config.spell_x_spell_visual_store = Some(Arc::new(SpellXSpellVisualStore::from_entries([
        SpellXSpellVisualEntry {
            id: 95_002,
            difficulty_id: 0,
            spell_visual_id: 88_186,
            probability: 1.0,
            caster_unit_condition_id: 0,
            caster_player_condition_id: 0,
            viewer_unit_condition_id: 0,
            viewer_player_condition_id: 0,
            spell_icon_file_id: 0,
            active_icon_file_id: 0,
            flags: 0,
            priority: 0,
            spell_id: sid_u32,
        },
    ])));
    config.spell_cooldowns_store = Some(Arc::new(SpellCooldownsStore::from_entries([])));
    config.spell_duration_store = Some(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: u32::from(DURATION_INDEX_PERMANENT_AGGRO),
            duration: -1,
            duration_per_level: 0,
            max_duration: -1,
        },
    ])));
    config.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    config.disable_mgr = Some(Arc::new(DisableMgrLikeCpp::default()));
    config.map_store = Some(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: wow_data::map::MAP_COMMON,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    config
}

fn run_spell_tick(
    manager: &mut MapManager,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureSpellTickOutcomeLikeCpp {
    let (maps, selection) = all_canonical_creatures_selection_like_cpp(manager);
    let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
    run_creature_spell_phase_on_manager_like_cpp(manager, &maps, &selection, config, &mut outcome);
    outcome
}

fn decode_go_header(
    outcome: &CreatureSpellTickOutcomeLikeCpp,
) -> wow_world_test_support::creature_ai::CreatureSpellWireHeaderLikeCpp {
    let ev = outcome
        .plan
        .events
        .first()
        .expect("expected spell cast event");
    let go_bytes = match &ev.recipients {
        RecipientRule::NearbyVisibleDurableSpellCast {
            basic_go_packet_bytes,
            ..
        } => basic_go_packet_bytes.as_slice(),
        _ => ev.packet_bytes.as_slice(),
    };
    decode_creature_spell_wire_header_like_cpp(go_bytes)
}

#[test]
fn p2_186_creature_magic_spell_hit_school_immunity_and_spell_reflect_like_cpp() {
    let spell_id = 71_860_i32;
    let mut attrs = [0_u32; 15];
    attrs[7] = SPELL_ATTR7_NO_ATTACK_MISS;
    let config = build_single_spell_config(school_damage_spell(spell_id, 0), 1, 0x04, attrs);

    // 1. Magic spell succeeds live even with creature directly in front of player.
    {
        let (mut manager, _, victim_guid) =
            spawn_front_facing_pair(0, 0, 0, 1, 101, spell_id as u32, 1_000);
        let hit = run_spell_tick(&mut manager, &config);
        assert_eq!(
            hit.casts_ready, 1,
            "magic spell must not fail closed: {hit:?}"
        );
        assert_eq!(hit.spell_hits, 1);
        let go = decode_go_header(&hit);
        assert_eq!(go.hit_targets, vec![victim_guid]);
        assert!(go.miss_targets.is_empty());
    }

    // 2. School Immunity (Fire = 0x04) produces Immediate(Immune) without consuming RNG.
    {
        let (mut manager, _, victim_guid) =
            spawn_front_facing_pair(0, 0, 0, 2, 102, spell_id as u32, 1_000);
        let imm_ref = AppliedAuraRef::new(45_438, victim_guid, 0, 1);
        manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(imm_ref, 39, 0, 0x04);
        let immune = run_spell_tick(&mut manager, &config);
        assert_eq!(immune.casts_ready, 1, "immune outcome: {immune:?}");
        assert_eq!(immune.spell_misses, 1);
        assert_eq!(
            decode_go_header(&immune).miss_targets,
            vec![(victim_guid, SpellMissReason::Immune as u8)]
        );
    }

    // 3. Spell Reflect (aura 28, 100%) produces SpellMissReason::Reflect and consumes the charge.
    {
        let (mut manager, _, victim_guid) =
            spawn_front_facing_pair(0, 0, 0, 3, 103, spell_id as u32, 1_000);
        let reflect_ref = AppliedAuraRef::new(23_920, victim_guid, 1, 1);
        manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(reflect_ref, 28, 100, 0);
        let reflected = run_spell_tick(&mut manager, &config);
        assert_eq!(reflected.casts_ready, 1, "reflect outcome: {reflected:?}");
        assert_eq!(reflected.spell_misses, 1);
        assert_eq!(
            decode_go_header(&reflected).miss_targets,
            vec![(victim_guid, SpellMissReason::Reflect as u8)]
        );
        assert!(
            !manager
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(victim_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .has_aura_type_like_cpp(28),
            "reflect aura charge must be consumed on trigger"
        );
    }

    // 4. SPELL_ATTR7_REFLECTION_ONLY_DEFENDS reports SpellMissReason::Deflect instead of Reflect.
    {
        let mut deflect_attrs = attrs;
        deflect_attrs[7] |= SPELL_ATTR7_REFLECTION_ONLY_DEFENDS;
        let deflect_cfg =
            build_single_spell_config(school_damage_spell(spell_id, 0), 1, 0x04, deflect_attrs);
        let (mut manager, _, victim_guid) =
            spawn_front_facing_pair(0, 0, 0, 4, 104, spell_id as u32, 1_000);
        let reflect_ref = AppliedAuraRef::new(23_920, victim_guid, 2, 1);
        manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(reflect_ref, 28, 100, 0);
        let deflected = run_spell_tick(&mut manager, &deflect_cfg);
        assert_eq!(
            decode_go_header(&deflected).miss_targets,
            vec![(victim_guid, SpellMissReason::Deflect as u8)]
        );
    }
}

#[test]
fn p2_186_creature_melee_front_arc_avoidance_and_casting_suppression_like_cpp() {
    let spell_id = 71_861_i32;
    let mut attrs = [0_u32; 15];
    attrs[0] = SPELL_ATTR0_IS_ABILITY;
    attrs[7] = SPELL_ATTR7_NO_ATTACK_MISS;
    let config = build_single_spell_config(school_damage_spell(spell_id, 0), 2, 0x01, attrs);

    for (idx, (stats, expected_reason)) in [
        (
            PlayerEffectiveCombatStatsLikeCpp {
                dodge_pct: 100.0,
                ..Default::default()
            },
            SpellMissReason::Dodge,
        ),
        (
            PlayerEffectiveCombatStatsLikeCpp {
                parry_pct: 100.0,
                ..Default::default()
            },
            SpellMissReason::Parry,
        ),
        (
            PlayerEffectiveCombatStatsLikeCpp {
                block_pct: 100.0,
                ..Default::default()
            },
            SpellMissReason::Block,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let (mut manager, _, victim_guid) = spawn_front_facing_pair(
            0,
            0,
            0,
            10 + idx as i64,
            110 + idx as i64,
            spell_id as u32,
            1_000,
        );
        manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap()
            .replace_effective_combat_stats_like_cpp(stats);
        let outcome = run_spell_tick(&mut manager, &config);
        assert_eq!(outcome.casts_ready, 1);
        assert_eq!(outcome.spell_misses, 1);
        assert_eq!(
            decode_go_header(&outcome).miss_targets,
            vec![(victim_guid, expected_reason as u8)]
        );
    }

    // While player is casting, dodge/parry/block are suppressed and the strike hits.
    {
        let (mut manager, _, victim_guid) =
            spawn_front_facing_pair(0, 0, 0, 20, 120, spell_id as u32, 1_000);
        let map = manager.find_map_mut(0, 0).unwrap().map_mut();
        let victim = map.get_typed_player_mut(victim_guid).unwrap();
        victim.replace_effective_combat_stats_like_cpp(PlayerEffectiveCombatStatsLikeCpp {
            dodge_pct: 100.0,
            parry_pct: 100.0,
            block_pct: 100.0,
            ..Default::default()
        });
        victim.unit_mut().set_current_cast_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef::new(133, Some(victim_guid), None).with_state(SpellState::Preparing),
        );
        let hit_while_casting = run_spell_tick(&mut manager, &config);
        assert_eq!(hit_while_casting.spell_hits, 1);
        assert_eq!(
            decode_go_header(&hit_while_casting).hit_targets,
            vec![victim_guid]
        );
    }
}

#[test]
fn p2_186_heroic_difficulty_creature_spell_resolves_cast_time_power_and_effects_like_cpp() {
    let spell_id = 71_862_i32;
    let sid_u32 = spell_id as u32;
    let map_id = 574_u32;
    let instance_id = 42_u32;
    let (mut manager, creature_guid, victim_guid) =
        spawn_front_facing_pair(map_id, instance_id, 2, 30, 130, sid_u32, 500);

    let mut attrs = [0_u32; 15];
    attrs[7] = SPELL_ATTR7_NO_ATTACK_MISS;
    let misc_store = SpellMiscStore::from_entries([
        spell_misc_row(96_001, sid_u32, 0, 1, 0x04, attrs),
        spell_misc_row(96_002, sid_u32, 2, 2, 0x04, attrs),
    ]);
    let cast_times = SpellCastTimesStore::from_entries([
        SpellCastTimesEntry {
            id: 1,
            base: 0,
            per_level: 0,
            minimum: 0,
        },
        SpellCastTimesEntry {
            id: 2,
            base: 2_000,
            per_level: 0,
            minimum: 2_000,
        },
    ]);
    let power_store = SpellPowerStore::from_entries([
        spell_power_row(96_101, sid_u32, 10),
        spell_power_row(96_102, sid_u32, 150),
    ]);
    let power_diff_store = SpellPowerDifficultyStore::from_entries([SpellPowerDifficultyEntry {
        id: 96_102,
        difficulty_id: 2,
        order_index: 0,
    }]);

    let mut store = SpellStore::new();
    store.insert(spell_id, school_damage_spell(spell_id, 0));
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(spell_id, 0, attrs);
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(spell_id, 2, attrs);
    store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        spell_id,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type: 1,
            spell_mechanic: 0,
            school_mask: 0x04,
            effect_mechanics: [(0_u32, 0_i32)].into_iter().collect(),
        },
    );
    store.apply_db2_cast_times_like_cpp(&misc_store, &cast_times);
    store.apply_db2_power_costs_like_cpp(&power_store, &power_diff_store);

    let mut config = build_single_spell_config(school_damage_spell(spell_id, 0), 1, 0x04, attrs);
    config.spell_store = Some(Arc::new(store));
    config.spell_misc_store = Some(Arc::new(misc_store));
    config.map_store = Some(Arc::new(MapStore::from_entries([MapEntry {
        id: map_id,
        instance_type: wow_data::map::MAP_INSTANCE,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    config.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([
        DifficultyEntry {
            id: 1,
            instance_type: 1,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 2,
        },
        DifficultyEntry {
            id: 2,
            instance_type: 1,
            flags: 1,
            fallback_difficulty_id: 1,
            toggle_difficulty_id: 1,
        },
    ])));

    // First tick: Heroic override applies 2000ms cast time -> SMSG_SPELL_START, UnitState::CASTING, mana still 500.
    let start_out = run_spell_tick(&mut manager, &config);
    assert_eq!(start_out.spell_effects_unrepresented, 0, "{start_out:?}");
    assert_eq!(start_out.casts_ready, 1);
    assert_eq!(
        u16::from_le_bytes([
            start_out.plan.events[0].packet_bytes[0],
            start_out.plan.events[0].packet_bytes[1],
        ]),
        ServerOpcodes::SpellStart as u16
    );
    {
        let caster = manager
            .find_map(map_id, instance_id)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap();
        assert!(caster.unit().has_unit_state(UnitState::CASTING.bits()));
        assert_eq!(
            caster
                .active_creature_noninstant_cast_like_cpp()
                .unwrap()
                .cast_time_ms,
            2_000
        );
        assert_eq!(caster.unit().get_power(PowerType::Mana), 500);
    }

    // Advance 2500ms: cast finishes, deducts Heroic 150 mana (not Normal 10), and emits SMSG_SPELL_GO hitting victim!
    manager
        .find_map_mut(map_id, instance_id)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(creature_guid, |c| c.advance_runtime_clock_like_cpp(2_500));
    let done_out = run_spell_tick(&mut manager, &config);
    assert_eq!(done_out.spell_hits, 1);
    assert_eq!(decode_go_header(&done_out).hit_targets, vec![victim_guid]);
    assert_eq!(
        manager
            .find_map(map_id, instance_id)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .get_power(PowerType::Mana),
        350,
        "Heroic SpellPowerDifficulty cost (150) must be deducted"
    );

    // Negative check: missing DifficultyStore (no Difficulty.db2 authority) fails closed cleanly.
    config.difficulty_store = None;
    manager
        .find_map_mut(map_id, instance_id)
        .unwrap()
        .map_mut()
        .get_typed_creature_mut(creature_guid)
        .unwrap()
        .ai_ownership_mut()
        .last_swing_ms = 0;
    let broken_out = run_spell_tick(&mut manager, &config);
    assert_eq!(broken_out.spell_effects_unrepresented, 1);
}

#[allow(clippy::too_many_arguments)]
fn register_player_on_map_and_registry(
    manager: &mut MapManager,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    pos: Position,
    faction_id: u32,
    phase_id: Option<u32>,
    visible_to_client: &[ObjectGuid],
    duel_opponent: Option<ObjectGuid>,
) -> (PlayerHandle, flume::Receiver<Vec<u8>>) {
    let mut player = Player::new(Some(1), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_faction(faction_id);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        if let Some(pid) = phase_id {
            u.world_mut()
                .phase_shift_mut()
                .add_phase_like_cpp(pid, PhaseFlags::NONE, 1);
        }
        u.world_mut().object_mut().add_to_world();
    }
    if let Some(opp) = duel_opponent {
        player.set_duel_opponent_in_progress_like_cpp(opp);
    }
    let handle = manager
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    manager
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();

    let (send_tx, send_rx) = flume::bounded(32);
    let (cmd_tx, _cmd_rx) = flume::bounded(8);
    let (phase_tx, _phase_rx) = flume::bounded(8);
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    for &vg in visible_to_client {
        visible.insert(vg);
    }
    let name = format!("P{}", guid.counter());
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                &name,
                guid.counter() as u32,
                0,
                0,
                1,
                4,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: send_tx,
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );
    (handle, send_rx)
}

fn drain_opcodes_and_guids(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, ObjectGuid)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        let mut pkt = WorldPacket::from_bytes(&bytes);
        let op = pkt.read_uint16().expect("opcode");
        let guid = pkt.read_packed_guid().expect("guid");
        out.push((op, guid));
    }
    out
}

#[tokio::test]
async fn p2_186_force_deselect_fanout_and_pet_attack_stop_on_canonical_map_like_cpp() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    manager.lock().unwrap().create_world_map(0, 0);

    let caster_guid = ObjectGuid::create_player(1, 501);
    let hostile_vis_guid = ObjectGuid::create_player(1, 502);
    let friendly_vis_guid = ObjectGuid::create_player(1, 503);
    let hostile_hidden_guid = ObjectGuid::create_player(1, 504);
    let hostile_phased_guid = ObjectGuid::create_player(1, 505);
    let hostile_far_guid = ObjectGuid::create_player(1, 506);
    let duel_friend_guid = ObjectGuid::create_player(1, 507);

    let origin = Position::new(100.0, 100.0, 0.0, 0.0);
    let near = Position::new(105.0, 100.0, 0.0, 0.0);
    let far = Position::new(500.0, 100.0, 0.0, 0.0);

    let (caster_handle, hv_rx, fv_rx, hh_rx, hp_rx, hf_rx, df_rx) = {
        let mut mg = manager.lock().unwrap();
        let (caster_handle, _) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            caster_guid,
            origin,
            1,
            None,
            &[],
            Some(duel_friend_guid),
        );
        let (_, hv_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            hostile_vis_guid,
            near,
            2,
            None,
            &[caster_guid],
            None,
        );
        let (_, fv_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            friendly_vis_guid,
            near,
            1,
            None,
            &[caster_guid],
            None,
        );
        let (_, hh_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            hostile_hidden_guid,
            near,
            2,
            None,
            &[],
            None,
        );
        let (_, hp_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            hostile_phased_guid,
            near,
            2,
            Some(200),
            &[caster_guid],
            None,
        );
        let (_, hf_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            hostile_far_guid,
            far,
            2,
            None,
            &[caster_guid],
            None,
        );
        let (_, df_rx) = register_player_on_map_and_registry(
            &mut mg,
            &registry,
            duel_friend_guid,
            near,
            1,
            None,
            &[caster_guid],
            Some(caster_guid),
        );

        let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 416, 601);
        let mut pet = Pet::new(hostile_vis_guid, PetType::Summon);
        {
            let c = pet.creature_mut();
            c.unit_mut().world_mut().object_mut().create(pet_guid);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut().world_mut().relocate(near);
            c.unit_mut().set_death_state(DeathState::Alive);
            c.unit_mut().set_attacking(Some(caster_guid));
            c.enter_combat(caster_guid);
            c.unit_mut().world_mut().object_mut().add_to_world();
        }
        let wild_guid =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_199, 602);
        let mut wild = Creature::new(false);
        wild.unit_mut().world_mut().object_mut().create(wild_guid);
        wild.unit_mut().world_mut().set_map(0, 0).unwrap();
        wild.unit_mut().world_mut().relocate(near);
        wild.unit_mut().set_death_state(DeathState::Alive);
        wild.unit_mut().set_attacking(Some(caster_guid));
        wild.enter_combat(caster_guid);
        wild.unit_mut().world_mut().object_mut().add_to_world();

        let map = mg.find_map_mut(0, 0).unwrap().map_mut();
        map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        map.insert_map_object_record(MapObjectRecord::new_creature(wild).unwrap())
            .unwrap();

        (caster_handle, hv_rx, fv_rx, hh_rx, hp_rx, hf_rx, df_rx)
    };

    let (send_tx, send_rx) = flume::bounded(32);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        501,
        "Vanisher".to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(caster_guid);
        core.player_handle_like_cpp = Some(caster_handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);

    session.set_faction_template_store(Arc::new(FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: 1,
            faction: 1,
            flags: 0,
            faction_group: 0x02,
            friend_group: 0x02,
            enemy_group: 0x04,
            enemies: [0; 8],
            friend: [0; 8],
        },
        FactionTemplateEntry {
            id: 2,
            faction: 2,
            flags: 0,
            faction_group: 0x04,
            friend_group: 0x04,
            enemy_group: 0x02,
            enemies: [0; 8],
            friend: [0; 8],
        },
    ])));

    let spell_id = 1_856_i32;
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        spell_id,
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_FORCE_DESELECT,
                ..Default::default()
            }],
        },
    );
    session.set_spell_store(Arc::new(spell_store));
    session.set_creature_spawn_catalogs_like_cpp(Arc::new(
        CreatureSpawnCatalogsLikeCpp::empty_like_cpp(),
    ));

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1_000);
    let spawn_catalogs = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, 1);
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        &item_gen,
        &spawn_catalogs,
        spell_id,
        caster_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData::default(),
        SpellCastMetadata {
            from_client: true,
            ..Default::default()
        },
    )
    .await
    .expect("live ForceDeselect spell should succeed");

    let mut caster_ops = Vec::new();
    while let Ok(bytes) = send_rx.try_recv() {
        caster_ops.push(u16::from_le_bytes([bytes[0], bytes[1]]));
    }
    assert_eq!(caster_ops, vec![ServerOpcodes::SpellGo as u16]);

    let expected = vec![
        (ServerOpcodes::BreakTarget as u16, caster_guid),
        (ServerOpcodes::ClearTarget as u16, caster_guid),
    ];
    assert_eq!(drain_opcodes_and_guids(&hv_rx), expected);
    assert_eq!(drain_opcodes_and_guids(&df_rx), expected);
    assert!(drain_opcodes_and_guids(&fv_rx).is_empty());
    assert!(drain_opcodes_and_guids(&hh_rx).is_empty());
    assert!(drain_opcodes_and_guids(&hp_rx).is_empty());
    assert!(drain_opcodes_and_guids(&hf_rx).is_empty());

    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 416, 601);
    let wild_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 92_199, 602);
    let mg = manager.lock().unwrap();
    let map = mg.find_map(0, 0).unwrap().map();
    assert_eq!(
        map.get_typed_pet(pet_guid)
            .unwrap()
            .creature()
            .unit()
            .attacking(),
        None,
        "attacking player pet must stop attacking on ForceDeselect"
    );
    assert_eq!(
        map.get_typed_creature(wild_guid)
            .unwrap()
            .unit()
            .attacking(),
        Some(caster_guid),
        "wild threat-list creature must not be stopped by the non-threat-list pet branch"
    );
}
