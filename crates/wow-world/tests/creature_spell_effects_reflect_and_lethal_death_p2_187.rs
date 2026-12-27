// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.187 integration tests:
//! - Live `CombatAI`/`TurretAI` creature spell effect execution (damage with armor/resist/
//!   damage-taken/absorb/mana-shield mitigation, heal, aura + CC `UnitFlags`, and
//!   `Spell::GetSpellCastDataAmmo` projectile/ammo wire on `SMSG_SPELL_START`/`SMSG_SPELL_GO`).
//! - Live Spell Reflection return (`Spell.cpp:2480-2494, 2703-2708`) back onto the casting
//!   creature without double-reflection, plus `SPELL_ATTR7_REFLECTION_ONLY_DEFENDS`.
//! - Live `SmartAI`/`BossAI` hit table (Ice Block immunity, Spell Reflect return, mitigation,
//!   positivity, and lethal player `DeathState::JustDied` transition).
//! - Lethal `CombatAI` spell native death admission (`MapPlayerCombatCall::NativeDeath`) and
//!   lethal periodic DoT native player death (`tick_periodic_auras_like_cpp` -> `DeathState::Corpse`).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, atomic::AtomicBool};
use std::time::Instant;

use wow_constants::{DeathState, ServerOpcodes, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{aura_types, spell_effect_types};
use wow_data::{
    ItemAppearanceEntry, ItemAppearanceStore, ItemModifiedAppearanceEntry,
    ItemModifiedAppearanceStore, ItemRecord, ItemStore, SpellDurationEntry, SpellDurationStore,
    SpellHitMetadataLikeCpp, SpellInfo, SpellMiscStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraSubsystem, PhaseShift, Player, VisibleItemValues,
};
use wow_map::MapKey;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    AdmittedCreatureExecutionMapLikeCpp, AdmittedCreatureExecutionObjectLikeCpp,
    CreatureAggroConfigLikeCpp, CreatureSpellTickOutcomeLikeCpp, SharedCanonicalMapManager,
    WorldSession,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    SmartScriptPendingCastLikeCpp, append_executed_smart_cast_deliveries_like_cpp,
    execute_smart_pending_casts_at_ms_like_cpp, run_creature_spell_phase_on_manager_like_cpp,
};
use wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;
use wow_world_spell::tick_periodic_auras_like_cpp;
use wow_world_test_support::creature_ai::{
    add_canonical_creature_spell_test_pair_like_cpp, creature_ai_spell_test_config_like_cpp,
    creature_ai_test_spell_info_like_cpp, represented_creature_spell_test_attributes_like_cpp,
    spell_misc_entry_like_cpp,
};
use wow_world_test_support::map_objects::{shared_map_manager, test_creature_guid};

fn build_spell_config(
    spell: SpellInfo,
    school_mask: u8,
    defense_type: i8,
    attributes: [u32; 15],
    aggro: bool,
) -> CreatureAggroConfigLikeCpp {
    let spell_id = spell.spell_id;
    let spell_id_u32 = u32::try_from(spell_id).unwrap();
    let mut config = creature_ai_spell_test_config_like_cpp(spell.clone(), aggro, 30.0);
    let spell_store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
    spell_store.insert_spell_misc_attributes_like_cpp(spell_id, attributes);
    spell_store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        spell_id,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type,
            spell_mechanic: 0,
            school_mask,
            effect_mechanics: spell
                .effects()
                .iter()
                .map(|e| (e.effect_index, e.effect_mechanic))
                .collect(),
        },
    );
    let mut misc = spell_misc_entry_like_cpp(99_001, spell_id_u32, 71);
    misc.attributes = attributes.map(|a| a as i32);
    if aggro {
        misc.attributes[0] |= wow_data::spell::attributes::SPELL_ATTR0_PASSIVE as i32;
    }
    config.spell_misc_store = Some(Arc::new(SpellMiscStore::from_entries([misc])));
    config.spell_duration_store = Some(Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 10,
            duration: 4_000,
            duration_per_level: 0,
            max_duration: 4_000,
        },
    ])));
    config
}

fn run_spell_tick(
    canonical: &SharedCanonicalMapManager,
    creature_guid: ObjectGuid,
    config: &CreatureAggroConfigLikeCpp,
) -> CreatureSpellTickOutcomeLikeCpp {
    let mut guard = canonical.lock().unwrap();
    let maps = vec![AdmittedCreatureExecutionMapLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
    }];
    let selection = vec![AdmittedCreatureExecutionObjectLikeCpp {
        map_id: 0,
        instance_id: 0,
        incarnation: 0,
        creature_guid,
        record_identity: 0,
    }];
    let mut outcome = CreatureSpellTickOutcomeLikeCpp::default();
    run_creature_spell_phase_on_manager_like_cpp(
        &mut guard,
        &maps,
        &selection,
        config,
        &mut outcome,
    );
    outcome
}

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

#[test]
fn combat_ai_damage_mitigation_stun_aura_and_ranged_ammo_like_cpp() {
    let canonical = shared_map_manager();
    let creature_guid = test_creature_guid(98_101);
    let victim_guid = ObjectGuid::create_player(1, 98_102);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, creature_guid, victim_guid);

    // 1. Fire damage (120) against player with -25% damage-taken (87) and 50 Fire absorb (69) -> 40 net dmg.
    let fire_spell_id = 77_101_i32;
    let mut fire_spell = creature_ai_test_spell_info_like_cpp(fire_spell_id, 6, 0);
    fire_spell.effect_base_points = 120;
    fire_spell.effects[0].effect_base_points = 120;
    let mut attrs = represented_creature_spell_test_attributes_like_cpp(true);
    attrs[3] |= 0x0004_0000; // SPELL_ATTR3_ALWAYS_HIT
    let config = build_spell_config(fire_spell, 0x04, 1, attrs, true);

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let caster = map.get_typed_creature_mut(creature_guid).unwrap();
        caster.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        caster.set_spell(0, fire_spell_id as u32);
        caster.unit_mut().set_level(80);
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        caster.enter_combat(victim_guid);

        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.register_applied_aura_effect_like_cpp(
            AppliedAuraRef::new(99_010, victim_guid, 1, 1),
            aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            -25,
            0x04,
        );
        auras.register_applied_aura_effect_like_cpp(
            AppliedAuraRef::new(99_011, victim_guid, 2, 1),
            aura_types::SPELL_AURA_SCHOOL_ABSORB,
            50,
            0x04,
        );
    }

    let out = run_spell_tick(&canonical, creature_guid, &config);
    assert_eq!(out.spell_hits, 1, "{out:?}");
    assert_eq!(out.damaged_targets.len(), 1);
    assert_eq!(out.damaged_targets[0].damage, 40);
    assert!(
        out.plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellNonMeleeDamageLog as u16),
        "expected SMSG_SPELL_NON_MELEE_DAMAGE_LOG"
    );
    let hp_after = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(victim_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_after, 960);

    // 2. CombatAI SPELL_EFFECT_APPLY_AURA (Stun 12) sets UnitFlags::STUNNED and emits SMSG_AURA_UPDATE.
    let stun_spell_id = 77_102_i32;
    let mut stun_spell = creature_ai_test_spell_info_like_cpp(stun_spell_id, 6, 0);
    stun_spell.effect_type = spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    stun_spell.aura_type = Some(aura_types::SPELL_AURA_MOD_STUN);
    stun_spell.effects[0].effect = spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    stun_spell.effects[0].effect_aura = aura_types::SPELL_AURA_MOD_STUN;
    stun_spell.effects[0].effect_base_points = 0;
    let mut stun_config = build_spell_config(stun_spell, 0x01, 1, attrs, true);
    Arc::get_mut(stun_config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_duration_index_like_cpp(stun_spell_id, 0, 10);

    let stun_caster = test_creature_guid(98_103);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, stun_caster, victim_guid);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let caster = map.get_typed_creature_mut(stun_caster).unwrap();
        caster.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        caster.set_spell(0, stun_spell_id as u32);
        caster.unit_mut().set_level(80);
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        caster.enter_combat(victim_guid);
    }
    let stun_out = run_spell_tick(&canonical, stun_caster, &stun_config);
    assert_eq!(stun_out.spell_hits, 1, "{stun_out:?}");
    assert!(
        stun_out
            .plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::AuraUpdate as u16),
        "expected SMSG_AURA_UPDATE"
    );
    let stunned = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(victim_guid)
        .unwrap()
        .unit()
        .unit_flags_like_cpp()
        .contains(UnitFlags::STUNNED);
    assert!(stunned, "SPELL_AURA_MOD_STUN must sync UnitFlags::STUNNED");

    // 3. Ranged TurretAI non-instant projectile cast with virtual Bow resolves 5996 / INVTYPE_AMMO (24).
    let bow_spell_id = 77_103_i32;
    let mut bow_spell = creature_ai_test_spell_info_like_cpp(bow_spell_id, 6, 0);
    bow_spell.cast_time_ms = 1_500;
    bow_spell.effect_base_points = 80;
    bow_spell.effects[0].effect_base_points = 80;
    let mut bow_attrs = attrs;
    bow_attrs[0] |= 0x0000_0002; // SPELL_ATTR0_USES_RANGED_SLOT
    let mut bow_config = build_spell_config(bow_spell, 0x01, 3, bow_attrs, false);
    bow_config.item_store = Some(Arc::new(ItemStore::from_records([ItemRecord {
        id: 50_001,
        class_id: 2,
        subclass_id: 2, // BOW
        material: 0,
        inventory_type: 15,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }])));
    bow_config.item_modified_appearance_store =
        Some(Arc::new(ItemModifiedAppearanceStore::from_entries([
            ItemModifiedAppearanceEntry {
                id: 1,
                item_id: 50_001,
                item_appearance_modifier_id: 0,
                item_appearance_id: 100,
                order_index: 0,
                transmog_source_type_enum: 0,
            },
        ])));
    bow_config.item_appearance_store = Some(Arc::new(ItemAppearanceStore::from_entries([
        ItemAppearanceEntry {
            id: 100,
            display_type: 0,
            item_display_info_id: 9_876,
            default_icon_file_data_id: 0,
            ui_order: 0,
        },
    ])));

    let archer_guid = test_creature_guid(98_104);
    let target_guid = ObjectGuid::create_player(1, 98_105);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, archer_guid, target_guid);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let archer = map.get_typed_creature_mut(archer_guid).unwrap();
        archer.set_ai_identity_names_runtime_like_cpp("TurretAI", String::new());
        archer.set_spell(0, bow_spell_id as u32);
        archer
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        archer.unit_mut().set_virtual_item(
            2,
            Some(VisibleItemValues {
                item_id: 50_001,
                item_appearance_mod_id: 0,
                item_visual: 0,
            }),
        );
        archer.enter_combat(target_guid);
        archer.ai_ownership_mut().last_swing_ms = 0;
        archer.ai_ownership_mut().swing_timer_ms = 0;
        let player = map.get_typed_player_mut(target_guid).unwrap();
        player.unit_mut().set_max_health(500);
        player.unit_mut().set_health(500);
    }

    let start_out = run_spell_tick(&canonical, archer_guid, &bow_config);
    assert_eq!(
        start_out.spell_projectiles_unrepresented, 0,
        "{start_out:?}"
    );
    assert_eq!(start_out.canonical_cast_preconditions_passed, 1);
    assert_eq!(
        opcode_of(&start_out.plan.events[0].packet_bytes),
        ServerOpcodes::SpellStart as u16
    );
    // Verify pending cast carries resolved arrow ammo (5996, INVTYPE_AMMO = 24) and CAST_FLAG_PROJECTILE.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let archer = map.get_typed_creature_mut(archer_guid).unwrap();
        let pending = archer
            .active_creature_noninstant_cast_like_cpp()
            .expect("expected pending non-instant projectile cast");
        assert_eq!(pending.ammo_display_id, Some(5996));
        assert_eq!(pending.ammo_inventory_type, Some(24));
        assert_ne!(pending.spell_go_cast_flags & 0x20, 0);
        let now_ms = archer.runtime_elapsed_ms_like_cpp();
        archer
            .runtime_like_cpp_mut()
            .set_runtime_elapsed_ms_like_cpp(now_ms.saturating_add(2_000));
    }
    let finish_out = run_spell_tick(&canonical, archer_guid, &bow_config);
    assert_eq!(finish_out.spell_hits, 1, "{finish_out:?}");
    let hp_after_shot = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(target_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(hp_after_shot, 420);
}

#[test]
fn creature_spell_reflect_returns_damage_to_caster_without_double_reflect_like_cpp() {
    let canonical = shared_map_manager();
    let caster_guid = test_creature_guid(98_201);
    let victim_guid = ObjectGuid::create_player(1, 98_202);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, caster_guid, victim_guid);

    let bolt_id = 77_201_i32;
    let mut bolt = creature_ai_test_spell_info_like_cpp(bolt_id, 6, 0);
    bolt.effect_base_points = 500;
    bolt.effects[0].effect_base_points = 500;
    let attrs = represented_creature_spell_test_attributes_like_cpp(true);
    let config = build_spell_config(bolt.clone(), 0x04, 1, attrs, true);

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let caster = map.get_typed_creature_mut(caster_guid).unwrap();
        caster.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        caster.set_spell(0, bolt_id as u32);
        caster.unit_mut().set_max_health(400);
        caster.unit_mut().set_health(400);
        caster.enter_combat(victim_guid);
        // Even if the caster carries 100% Spell Reflect, C++ `canReflect=false` prevents re-reflection.
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(99_200, caster_guid, 1, 1),
                aura_types::SPELL_AURA_REFLECT_SPELLS,
                100,
                0,
            );
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);

        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(23_920, victim_guid, 1, 1),
                aura_types::SPELL_AURA_REFLECT_SPELLS,
                100,
                0,
            );
    }

    let out = run_spell_tick(&canonical, caster_guid, &config);
    assert_eq!(out.spell_hits, 0, "{out:?}");
    assert_eq!(out.spell_misses, 1);
    assert!(
        out.plan
            .events
            .iter()
            .any(|ev| opcode_of(&ev.packet_bytes) == ServerOpcodes::SpellNonMeleeDamageLog as u16),
        "reflected hit must emit SMSG_SPELL_NON_MELEE_DAMAGE_LOG targeting caster"
    );

    let (player_hp, reflect_remaining, caster_hp, caster_state) = {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let p = map.get_typed_player(victim_guid).unwrap();
        let c = map.get_typed_creature(caster_guid).unwrap();
        (
            p.unit().data().health,
            p.unit()
                .subsystems()
                .auras
                .spell_reflect_chance_like_cpp(0x04),
            c.current_health(),
            c.unit().death_state(),
        )
    };
    assert_eq!(player_hp, 1_000, "player must take 0 damage on reflect");
    assert_eq!(reflect_remaining, 0, "reflect charge must be consumed");
    assert_eq!(
        caster_hp, 0,
        "lethal reflected spell must kill casting creature"
    );
    assert_eq!(caster_state, DeathState::JustDied);
}

#[test]
fn smart_ai_boss_cast_honors_ice_block_reflect_mitigation_and_lethal_player_death_like_cpp() {
    let canonical = shared_map_manager();
    let boss_guid = test_creature_guid(98_301);
    let victim_guid = ObjectGuid::create_player(1, 98_302);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, boss_guid, victim_guid);

    let shadow_bolt_id = 77_301_u32;
    let mut shadow_bolt = creature_ai_test_spell_info_like_cpp(shadow_bolt_id as i32, 6, 0);
    shadow_bolt.effect_base_points = 300;
    shadow_bolt.effects[0].effect_base_points = 300;
    let mut spell_store = SpellStore::new();
    spell_store.insert(shadow_bolt_id as i32, shadow_bolt);
    spell_store.insert_spell_misc_attributes_like_cpp(shadow_bolt_id as i32, [0; 15]);
    spell_store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        shadow_bolt_id as i32,
        0,
        SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type: 1,
            spell_mechanic: 0,
            school_mask: 0x20, // Shadow
            effect_mechanics: BTreeMap::from([(0, 0)]),
        },
    );

    let pending = vec![SmartScriptPendingCastLikeCpp {
        map_id: 0,
        instance_id: 0,
        caster_guid: boss_guid,
        spell_id: shadow_bolt_id,
        cast_flags: 0x02, // SMARTCAST_TRIGGERED
        self_cast: false,
        invoker_cast: true,
        invoker_guid: Some(victim_guid),
    }];

    // 1. Ice Block (SPELL_AURA_SCHOOL_IMMUNITY 39) blocks boss Shadow Bolt completely.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let boss = map.get_typed_creature_mut(boss_guid).unwrap();
        boss.unit_mut().set_max_health(5_000);
        boss.unit_mut().set_health(5_000);
        boss.unit_mut().set_level(83);
        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(45_438, victim_guid, 1, 1),
                aura_types::SPELL_AURA_SCHOOL_IMMUNITY,
                0,
                0x7f,
            );
        let res = execute_smart_pending_casts_at_ms_like_cpp(
            &mut guard,
            &pending,
            Some(&spell_store),
            None,
            None,
            1_000,
        );
        assert_eq!(res.len(), 1);
        assert_eq!(
            res[0].hit_result,
            CreatureSpellTargetHitResultLikeCpp::Immune
        );
        assert_eq!(res[0].damage_applied, 0);
        assert_eq!(
            guard
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(victim_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            1_000
        );
    }

    // 2. Spell Reflection reflects boss Shadow Bolt back onto boss for 300 damage.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().subsystems_mut().auras = AuraSubsystem::default();
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(23_920, victim_guid, 1, 1),
                aura_types::SPELL_AURA_REFLECT_SPELLS,
                100,
                0,
            );
        let res = execute_smart_pending_casts_at_ms_like_cpp(
            &mut guard,
            &pending,
            Some(&spell_store),
            None,
            None,
            2_000,
        );
        assert_eq!(res.len(), 1);
        assert_eq!(
            res[0].hit_result,
            CreatureSpellTargetHitResultLikeCpp::Reflect
        );
        assert_eq!(res[0].damage_applied, 0);
        assert_eq!(res[0].reflected_damage_applied, 300);
        assert_eq!(
            guard
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(boss_guid)
                .unwrap()
                .current_health(),
            4_700
        );
    }

    // 3. Unshielded low-HP player (200 HP) dies cleanly -> DeathState::JustDied + HealthUpdate delivery.
    let executed = {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().subsystems_mut().auras = AuraSubsystem::default();
        player.unit_mut().set_health(200);
        let res = execute_smart_pending_casts_at_ms_like_cpp(
            &mut guard,
            &pending,
            Some(&spell_store),
            None,
            None,
            3_000,
        );
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].hit_result, CreatureSpellTargetHitResultLikeCpp::Hit);
        assert!(res[0].target_killed);
        assert_eq!(res[0].damage_applied, 200);
        assert_eq!(res[0].damage_overkill, 100);
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap();
        assert_eq!(p.unit().data().health, 0);
        assert_eq!(p.unit().death_state(), DeathState::JustDied);
        res
    };

    let registry = PlayerRegistry::new();
    let (send_tx, _send_rx) = flume::bounded(32);
    let (cmd_tx, _cmd_rx) = flume::bounded(8);
    let (phase_tx, _phase_rx) = flume::bounded(8);
    let visible = SharedClientVisibleGuidsLikeCpp::default();
    visible.insert(boss_guid);
    visible.insert(victim_guid);
    registry.register_or_replace(
        victim_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "BossVictim",
                1,
                0,
                0,
                1,
                4,
                0,
                2,
                "enUS",
                None,
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::new(11.0, 10.0, 0.0, 0.0),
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
    let recipients = registry.creature_text_recipients(|_| None);
    let phases = HashMap::from([(victim_guid, PhaseShift::default())]);
    let mut deliveries = Vec::new();
    append_executed_smart_cast_deliveries_like_cpp(
        &executed,
        &recipients,
        &phases,
        None,
        None,
        &mut deliveries,
    );
    assert!(
        deliveries
            .iter()
            .any(|d| opcode_of(&d.packet_bytes) == ServerOpcodes::HealthUpdate as u16),
        "expected SMSG_HEALTH_UPDATE delivery to damaged/killed player"
    );
}

#[tokio::test]
async fn lethal_periodic_dot_triggers_native_player_death_unless_absorbed_like_cpp() {
    let canonical = shared_map_manager();
    let player_guid = ObjectGuid::create_player(1, 98_400);
    let caster_guid = test_creature_guid(98_401);
    let pos = Position::new(10.0, 10.0, 0.0, 0.0);
    add_canonical_creature_spell_test_pair_like_cpp(
        &canonical,
        caster_guid,
        ObjectGuid::create_player(1, 98_499),
    );
    let player_handle = {
        let mut guard = canonical.lock().unwrap();
        let mut player = Player::new(Some(1), false);
        {
            let u = player.unit_mut();
            u.world_mut().object_mut().create(player_guid);
            u.world_mut().set_map(0, 0).unwrap();
            u.world_mut().relocate(pos);
            u.set_level(80);
            u.set_max_health(100);
            u.set_health(100);
            u.set_death_state(DeathState::Alive);
            u.world_mut().object_mut().add_to_world();
        }
        let handle = guard
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        guard
            .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
            .unwrap();
        handle
    };

    let (send_tx, _send_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        98_400,
        "DotVictim".to_string(),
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
    session.set_canonical_map_manager(Arc::clone(&canonical));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(player_handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);

    let dot_spell_id = 77_401_i32;
    let misc_entries = vec![
        wow_data::SpellMiscEntry {
            id: 1,
            school_mask: 0x20,
            spell_id: dot_spell_id as u32,
            ..Default::default()
        },
        wow_data::SpellMiscEntry {
            id: 2,
            school_mask: 0x02,
            spell_id: 17,
            ..Default::default()
        },
    ];
    fn db2_aura_effect(
        id: u32,
        spell_id: u32,
        aura: i32,
        period: i32,
        base_points: i32,
        misc0: i32,
    ) -> wow_data::SpellEffectDb2Entry {
        wow_data::SpellEffectDb2Entry {
            id,
            difficulty_id: 0,
            effect_index: 0,
            effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_amplitude: period as f32,
            effect_attributes: 0,
            effect_aura: aura as i16,
            effect_aura_period: period,
            effect_base_points: base_points,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
            effect_chain_targets: 0,
            effect_die_sides: 0,
            effect_item_type: 0,
            effect_mechanic: 0,
            effect_points_per_resource: 0.0,
            effect_pos_facing: 0.0,
            effect_real_points_per_level: 0.0,
            effect_trigger_spell: 0,
            bonus_coefficient_from_ap: 0.0,
            pvp_multiplier: 0.0,
            coefficient: 0.0,
            variance: 0.0,
            resource_coefficient: 0.0,
            group_size_base_points_coefficient: 0.0,
            effect_misc_value: [misc0, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [0; 2],
            spell_id,
        }
    }
    let effect_entries = vec![
        db2_aura_effect(
            1,
            dot_spell_id as u32,
            aura_types::SPELL_AURA_PERIODIC_DAMAGE,
            1_000,
            150,
            0,
        ),
        db2_aura_effect(2, 17, aura_types::SPELL_AURA_SCHOOL_ABSORB, 0, 200, 0x20),
    ];
    let core_stores = wow_data::EffectiveCoreSpellDb2StoresLikeCpp::new(
        wow_data::SpellCategoriesStore::from_entries([]),
        SpellMiscStore::from_entries(misc_entries),
        wow_data::SpellEffectDb2Store::from_entries(effect_entries),
        wow_data::SpellShapeshiftStore::from_entries([]),
        wow_data::SpellInterruptsStore::from_entries([]),
        wow_data::SpellCastTimesStore::from_entries([]),
        wow_data::SpellCooldownsStore::from_entries([]),
        wow_data::SpellCastingRequirementsStore::from_entries([]),
        wow_data::SpellPowerStore::from_entries([]),
        wow_data::SpellPowerDifficultyStore::from_entries([]),
    );
    let spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (dot_spell_id as u32, 0),
        (17, 0),
    ])
    .hydrate_effective_core_db2_like_cpp(core_stores);
    session.set_spell_store(Arc::new(spell_store));
    session.set_difficulty_store(Arc::new(wow_data::DifficultyStore::from_entries([])));
    let class_opt = |id, spell_id| wow_data::SpellClassOptionsEntry {
        id,
        spell_id,
        modal_next_spell: 0,
        spell_class_set: 0,
        spell_class_mask: [0; 4],
    };
    session.set_spell_class_options_store(Arc::new(
        wow_data::SpellClassOptionsStore::from_entries([
            class_opt(1, dot_spell_id),
            class_opt(2, 17),
        ]),
    ));
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_spell_area_store(Arc::new(wow_data::SpellAreaStoreLikeCpp::default()));
    session.set_quest_store(Arc::new(wow_data::quest::QuestStore::default()));
    session.set_player_registry(Arc::new(PlayerRegistry::new()));
    session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(wow_data::SpellXSpellVisualStore::from_entries(
            [],
        ))),
        ..Default::default()
    });

    // Install DoT + 200-capacity Shadow absorb shield on a 100 HP player -> absorbed tick keeps player alive.
    SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|player| {
        let mut spells = player.spell_runtime_like_cpp().clone();
        spells.set_row_authority_like_cpp(true, true);
        player.replace_spell_runtime_like_cpp(spells);
        player
            .gameplay_state_mut()
            .quests
            .set_status_authority_complete_like_cpp(true);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
        player.unit_mut().set_death_state(DeathState::Alive);
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.set_persisted_player_aura_authority_complete_like_cpp(true);
        let mk_app =
            |spell_id, caster_guid, slot, dur, flags, amount, misc| AuraApplicationLikeCpp {
                spell_id,
                difficulty_id: 0,
                caster_guid,
                slot,
                duration_total: dur,
                duration_remaining: dur,
                stack_count: 1,
                aura_flags: flags,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: amount,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: misc,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            };
        auras.insert_runtime_application_like_cpp(mk_app(
            dot_spell_id,
            caster_guid,
            0,
            6_000,
            0x10,
            150,
            None,
        ));
        auras.insert_runtime_application_like_cpp(mk_app(
            17,
            player_guid,
            1,
            30_000,
            0x0100,
            200,
            Some(0x20),
        ));
        auras.register_applied_aura_effect_like_cpp(
            AppliedAuraRef::new(17, player_guid, 1, 1),
            aura_types::SPELL_AURA_SCHOOL_ABSORB,
            200,
            0x20,
        );
    });

    let item_gen = wow_core::ObjectGuidGenerator::new(wow_core::guid::HighGuid::Item, 1);
    let spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;

    let (hp_after_absorb, state_after_absorb) = SessionHubHostLikeCpp::core(&session)
        .canonical_player_snapshot_like_cpp(|p| (p.unit().data().health, p.unit().death_state()))
        .unwrap();
    assert_eq!(
        hp_after_absorb, 100,
        "absorb shield must prevent lethal DoT"
    );
    assert_eq!(state_after_absorb, DeathState::Alive);

    // Next tick drains remaining 50 shield -> 100 net damage against 100 HP -> native death!
    tick_periodic_auras_like_cpp(&mut session, 1_000, &item_gen, &spawns).await;
    let (hp_after_lethal, state_after_lethal, auras_after, op_after) =
        SessionHubHostLikeCpp::core(&session)
            .canonical_player_snapshot_like_cpp(|p| {
                (
                    p.unit().data().health,
                    p.unit().death_state(),
                    p.unit().subsystems().auras.applied_auras.clone(),
                    p.native_death_operation_snapshot(),
                )
            })
            .unwrap();
    assert_eq!(
        hp_after_lethal, 0,
        "state={state_after_lethal:?} auras={auras_after:?} op={op_after:?}"
    );
    assert_ne!(
        state_after_lethal,
        DeathState::Alive,
        "lethal periodic DoT must transition player out of DeathState::Alive (got {state_after_lethal:?})"
    );
}

#[test]
fn combat_ai_lethal_spell_transitions_player_to_just_died_and_only_defends_reflect_like_cpp() {
    let canonical = shared_map_manager();
    let caster_guid = test_creature_guid(98_501);
    let victim_guid = ObjectGuid::create_player(1, 98_502);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, caster_guid, victim_guid);

    // 1. SPELL_ATTR7_REFLECTION_ONLY_DEFENDS (0x2000_0000) deflects without damaging caster.
    let deflect_spell_id = 77_501_i32;
    let mut deflect_spell = creature_ai_test_spell_info_like_cpp(deflect_spell_id, 6, 0);
    deflect_spell.effect_base_points = 500;
    deflect_spell.effects[0].effect_base_points = 500;
    let mut deflect_attrs = represented_creature_spell_test_attributes_like_cpp(true);
    deflect_attrs[7] |= 0x2000_0000; // SPELL_ATTR7_REFLECTION_ONLY_DEFENDS
    let deflect_config = build_spell_config(deflect_spell, 0x04, 1, deflect_attrs, true);

    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let caster = map.get_typed_creature_mut(caster_guid).unwrap();
        caster.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        caster.set_spell(0, deflect_spell_id as u32);
        caster.unit_mut().set_max_health(500);
        caster.unit_mut().set_health(500);
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        caster.enter_combat(victim_guid);
        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().set_max_health(200);
        player.unit_mut().set_health(200);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(23_920, victim_guid, 1, 1),
                aura_types::SPELL_AURA_REFLECT_SPELLS,
                100,
                0,
            );
    }

    let deflect_out = run_spell_tick(&canonical, caster_guid, &deflect_config);
    assert_eq!(deflect_out.spell_misses, 1, "{deflect_out:?}");
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_creature(caster_guid)
                .unwrap()
                .current_health(),
            500
        );
        assert_eq!(
            map.get_typed_player(victim_guid)
                .unwrap()
                .unit()
                .data()
                .health,
            200
        );
    }

    // 2. Lethal CombatAI spell against 200-HP unshielded player transitions cleanly to DeathState::JustDied.
    let lethal_caster = test_creature_guid(98_503);
    add_canonical_creature_spell_test_pair_like_cpp(&canonical, lethal_caster, victim_guid);
    let lethal_id = 77_502_i32;
    let mut lethal_spell = creature_ai_test_spell_info_like_cpp(lethal_id, 6, 0);
    lethal_spell.effect_base_points = 500;
    lethal_spell.effects[0].effect_base_points = 500;
    let mut lethal_attrs = represented_creature_spell_test_attributes_like_cpp(true);
    lethal_attrs[3] |= 0x0004_0000; // SPELL_ATTR3_ALWAYS_HIT
    let lethal_config = build_spell_config(lethal_spell, 0x04, 1, lethal_attrs, true);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let caster = map.get_typed_creature_mut(lethal_caster).unwrap();
        caster.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
        caster.set_spell(0, lethal_id as u32);
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .set_spell_hit_aura_authority_inert_like_cpp(true);
        caster.enter_combat(victim_guid);
        let player = map.get_typed_player_mut(victim_guid).unwrap();
        player.unit_mut().set_health(200);
    }
    let lethal_out = run_spell_tick(&canonical, lethal_caster, &lethal_config);
    assert_eq!(lethal_out.spell_hits, 1, "{lethal_out:?}");
    let (hp, state) = {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(victim_guid)
            .unwrap();
        (p.unit().data().health, p.unit().death_state())
    };
    assert_eq!(hp, 0);
    assert_eq!(state, DeathState::JustDied);
}
