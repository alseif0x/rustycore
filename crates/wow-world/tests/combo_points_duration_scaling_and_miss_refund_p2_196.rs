// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.196 integration tests:
//! 1. Combo-point builder (`SPELL_EFFECT_ADD_COMBO_POINTS` + `SMSG_POWER_UPDATE` + cap 5),
//!    zero-CP finisher rejection (`SMSG_CAST_FAILED` `NoPower`), direct damage (`Eviscerate`),
//!    weapon damage (`Maim`/`Deadly Throw`), and periodic DoT (`Rupture`) `EffectPointsPerResource`
//!    scaling across `TakePower` + `WorldObject::CalcSpellDuration` (`Duration..MaxDuration`)
//!    for Rupture & Slice and Dice.
//! 2. `WorldObject::ModSpellDuration` (`232`/`234` mechanic duration mods, `245`/`246` dispel
//!    duration mods taking `min(always, not_stack)`, `SPELL_ATTR7_NO_TARGET_DURATION_MOD`,
//!    positive-buff immunity to negative mods, `SpellModOp::Duration`, & Alchemy Mixology `53042`).
//! 3. `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` (`SpellModOp::PowerCostOnMiss` 80% Energy refund),
//!    missed builder `0`-CP guard, non-discounted miss negative check, and duel-end ComboPoint
//!    reset (`Player.cpp:7639-7640` + `SMSG_POWER_UPDATE`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellModOp, WeaponAttackType};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::character_progression::{PowerTypeEntry, PowerTypeStore};
use wow_data::spell::{attributes, aura_types, dispel_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesEntry, SpellCategoriesStore, SpellClassOptionsEntry, SpellClassOptionsStore,
    SpellCooldownsStore, SpellDurationEntry, SpellDurationStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellGroupRowLikeCpp, SpellGroupStoreLikeCpp, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerEntry, SpellPowerStore,
    SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraRef, Creature, CreatureCombatLogStatsLikeCpp,
    MapObjectRecord, Player, PlayerDuelInfoLikeCpp, PlayerDuelStateLikeCpp,
    RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_social::SessionSocialLimits;
use wow_world_spell::{
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
    tick_periodic_auras_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_SINISTER_STRIKE: i32 = 96_101;
const SPELL_EVISCERATE: i32 = 96_102;
const SPELL_RUPTURE: i32 = 96_103;
const SPELL_SLICE_AND_DICE: i32 = 96_104;
const SPELL_WEAPON_FINISHER: i32 = 96_105;

const SPELL_STUN_DEBUFF: i32 = 96_201;
const SPELL_STUN_NO_MOD: i32 = 96_202;
const SPELL_MAGIC_DEBUFF: i32 = 96_203;
const SPELL_MAGIC_BUFF: i32 = 96_204;
const SPELL_ELIXIR_BUFF: i32 = 96_205;
const SPELL_ELIXIR_RECIPE: i32 = 96_206;
const SPELL_MIXOLOGY_AURA: i32 = 53_042;
const SPELL_DUR_MOD_TALENT: i32 = 96_207;

const SPELL_DISCOUNTED_BUILDER: i32 = 96_301;
const SPELL_NON_DISCOUNTED_STRIKE: i32 = 96_302;
const SPELL_MISS_REFUND_PASSIVE: i32 = 96_303;
const SPELL_SCHOOL_IMMUNE_BUFF: i32 = 96_304;

const MECHANIC_STUN: i32 = 12;
const AFLAG_POSITIVE: u32 = 0x0100;
const AFLAG_NEGATIVE: u32 = 0x0010;
const AFLAG_DURATION: u32 = 0x0004;

struct P2196Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
    class_opts: Arc<SpellClassOptionsStore>,
    power_types: Arc<PowerTypeStore>,
    spell_groups: Arc<SpellGroupStoreLikeCpp>,
}

fn spawn_rogue(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(15_000);
    u.set_health(15_000);
    u.set_power_index(PowerType::Energy, Some(0));
    u.set_power_index(PowerType::ComboPoints, Some(1));
    u.set_max_power(PowerType::Energy, 100);
    u.set_power(PowerType::Energy, 100);
    u.set_max_power(PowerType::ComboPoints, 5);
    u.set_power(PowerType::ComboPoints, 0);
    u.set_weapon_damage(WeaponAttackType::BaseAttack, 50.0, 50.0);
    u.set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2000);
    u.set_death_state(DeathState::Alive);
    u.set_faction(1);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    let handle = guard
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    guard
        .attach_player_like_cpp(handle, MapKey::new(0, 0), pos)
        .unwrap();
    handle
}

fn spawn_creature(canonical: &SharedCanonicalMapManager, guid: ObjectGuid, pos: Position, hp: u64) {
    let mut creature = Creature::new(false);
    creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
        armor: 0,
        ..Default::default()
    });
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(96_801);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(hp);
    u.set_health(hp);
    u.set_death_state(DeathState::Alive);
    u.set_faction(14);
    u.world_mut().object_mut().add_to_world();
    let mut guard = canonical.lock().unwrap();
    guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn insert_unit_aura(
    canonical: &SharedCanonicalMapManager,
    target_guid: ObjectGuid,
    slot: u8,
    spell_id: i32,
    caster_guid: ObjectGuid,
    is_positive: bool,
    duration_ms: i32,
    aura_type: Option<i32>,
    amount: i32,
    misc_value: i32,
) {
    let mut guard = canonical.lock().unwrap();
    let map = guard.find_map_mut(0, 0).unwrap().map_mut();
    let unit = if target_guid.is_player() {
        map.get_typed_player_mut(target_guid).unwrap().unit_mut()
    } else {
        map.get_typed_creature_mut(target_guid).unwrap().unit_mut()
    };
    let flags = if is_positive {
        AFLAG_POSITIVE
    } else {
        AFLAG_NEGATIVE
    } | if duration_ms > 0 { AFLAG_DURATION } else { 0 };
    let auras = &mut unit.subsystems_mut().auras;
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: 1,
        aura_flags: flags,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: amount,
        represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
            effect_index: 0,
            amount,
        }],
        represented_misc_value: Some(misc_value),
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
    if let Some(at) = aura_type {
        let applied = AppliedAuraRef::new(spell_id as u32, caster_guid, slot, 1);
        auras.register_applied_aura(applied, None, 0, 0);
        auras
            .applied_aura_types
            .entry(at)
            .or_default()
            .push(applied);
        auras.applied_aura_amounts.insert(applied, amount);
        auras.applied_aura_misc_values.insert(applied, misc_value);
    }
    auras.set_visible(slot, AuraRef::new(spell_id as u32, caster_guid));
}

#[allow(clippy::too_many_arguments)]
fn db2_eff(
    id: u32,
    spell_id: i32,
    effect_index: i32,
    effect: u32,
    aura: i16,
    bp: i32,
    ppr: f32,
    period: i32,
    mech: i32,
    misc0: i32,
    trigger: i32,
    implicit0: i16,
    class_mask: [u32; 4],
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        difficulty_id: 0,
        effect_index,
        effect,
        effect_amplitude: 0.0,
        effect_attributes: 0,
        effect_aura: aura,
        effect_aura_period: period,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_die_sides: 0,
        effect_item_type: 0,
        effect_mechanic: mech,
        effect_points_per_resource: ppr,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: trigger,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_misc_value: [misc0, 0],
        effect_radius_index: [0, 0],
        effect_spell_class_mask: class_mask,
        implicit_target: [implicit0, 0],
        spell_id: spell_id as u32,
    }
}

fn db2_misc(
    id: u32,
    spell_id: i32,
    attrs: [i32; 15],
    dur_idx: u16,
    school_mask: u8,
) -> SpellMiscEntry {
    SpellMiscEntry {
        id,
        attributes: attrs,
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: dur_idx,
        range_index: 0,
        school_mask,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    }
}

fn db2_power(
    id: u32,
    spell_id: i32,
    order: u8,
    pt: i8,
    mana_cost: i32,
    opt_cost: u32,
) -> SpellPowerEntry {
    SpellPowerEntry {
        id,
        order_index: order,
        mana_cost,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_display_id: 0,
        alt_power_bar_id: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        power_type: pt,
        required_aura_spell_id: 0,
        optional_cost: opt_cost,
        spell_id: spell_id as u32,
    }
}

fn build_stores() -> P2196Stores {
    use aura_types as at;
    use spell_effect_types as et;
    let cp_pt = PowerType::ComboPoints as i8;
    let en_pt = PowerType::Energy as i8;

    let db2_effects = vec![
        // Sinister Strike: adds 1 CP
        db2_eff(
            1,
            SPELL_SINISTER_STRIKE,
            0,
            et::SPELL_EFFECT_ADD_COMBO_POINTS,
            0,
            1,
            0.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Eviscerate: base 100 + 60 per CP (direct damage)
        db2_eff(
            2,
            SPELL_EVISCERATE,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            100,
            60.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Rupture: base 50 + 25 per CP periodic damage every 2000ms, duration 6000..16000
        db2_eff(
            3,
            SPELL_RUPTURE,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_PERIODIC_DAMAGE as i16,
            50,
            25.0,
            2000,
            15,
            0,
            0,
            6,
            [0; 4],
        ),
        // Slice and Dice: positive haste self buff, duration 9000..21000
        db2_eff(
            4,
            SPELL_SLICE_AND_DICE,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_MELEE_HASTE as i16,
            40,
            0.0,
            0,
            0,
            0,
            0,
            1,
            [0; 4],
        ),
        // Weapon finisher: WEAPON_DAMAGE base 20 + 40 per CP
        db2_eff(
            5,
            SPELL_WEAPON_FINISHER,
            0,
            et::SPELL_EFFECT_WEAPON_DAMAGE,
            0,
            20,
            40.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Stun debuff (negative, mechanic STUN = 12, duration 10_000ms)
        db2_eff(
            6,
            SPELL_STUN_DEBUFF,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_STUN as i16,
            0,
            0.0,
            0,
            MECHANIC_STUN,
            0,
            0,
            6,
            [0; 4],
        ),
        // Stun debuff with SPELL_ATTR7_NO_TARGET_DURATION_MOD
        db2_eff(
            7,
            SPELL_STUN_NO_MOD,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_STUN as i16,
            0,
            0.0,
            0,
            MECHANIC_STUN,
            0,
            0,
            6,
            [0; 4],
        ),
        // Magic debuff (dispel = Magic = 1, duration 8_000ms)
        db2_eff(
            8,
            SPELL_MAGIC_DEBUFF,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_DECREASE_SPEED as i16,
            -30,
            0.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Magic positive buff (dispel = Magic = 1, duration 8_000ms)
        db2_eff(
            9,
            SPELL_MAGIC_BUFF,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_STAT as i16,
            20,
            0.0,
            0,
            0,
            0,
            0,
            1,
            [0; 4],
        ),
        // Battle Elixir (SPELLFAMILY_POTION = 13, group 1, duration 30_000ms, trigger_spell = SPELL_ELIXIR_RECIPE)
        db2_eff(
            10,
            SPELL_ELIXIR_BUFF,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_MOD_STAT as i16,
            45,
            0.0,
            0,
            0,
            0,
            SPELL_ELIXIR_RECIPE,
            1,
            [0; 4],
        ),
        // Talent aura: +2000ms SpellModOp::Duration for SPELL_SLICE_AND_DICE
        db2_eff(
            11,
            SPELL_DUR_MOD_TALENT,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_ADD_FLAT_MODIFIER as i16,
            2_000,
            0.0,
            0,
            0,
            SpellModOp::Duration as i32,
            0,
            1,
            [0x01, 0, 0, 0],
        ),
        // Discounted melee builder: school damage + ADD_COMBO_POINTS (costs 40 Energy)
        db2_eff(
            12,
            SPELL_DISCOUNTED_BUILDER,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            50,
            0.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        db2_eff(
            13,
            SPELL_DISCOUNTED_BUILDER,
            1,
            et::SPELL_EFFECT_ADD_COMBO_POINTS,
            0,
            1,
            0.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Non-discounted strike: school damage (costs 40 Energy, no DISCOUNT_POWER_ON_MISS)
        db2_eff(
            14,
            SPELL_NON_DISCOUNTED_STRIKE,
            0,
            et::SPELL_EFFECT_SCHOOL_DAMAGE,
            0,
            50,
            0.0,
            0,
            0,
            0,
            0,
            6,
            [0; 4],
        ),
        // Passive -80% SpellModOp::PowerCostOnMiss for family 8 mask 0x02
        db2_eff(
            15,
            SPELL_MISS_REFUND_PASSIVE,
            0,
            et::SPELL_EFFECT_APPLY_AURA,
            at::SPELL_AURA_ADD_PCT_MODIFIER as i16,
            -80,
            0.0,
            0,
            0,
            SpellModOp::PowerCostOnMiss as i32,
            0,
            1,
            [0x02, 0, 0, 0],
        ),
    ];

    let mut no_target_dur_attrs = [0i32; 15];
    no_target_dur_attrs[7] = attributes::SPELL_ATTR7_NO_TARGET_DURATION_MOD as i32;
    let mut discount_miss_attrs = [0i32; 15];
    discount_miss_attrs[1] = attributes::SPELL_ATTR1_DISCOUNT_POWER_ON_MISS as i32;
    let mut cant_crit_attrs = [0i32; 15];
    cant_crit_attrs[2] = attributes::SPELL_ATTR2_CANT_CRIT as i32;

    let misc_entries = vec![
        db2_misc(1, SPELL_SINISTER_STRIKE, [0; 15], 0, 0x01),
        db2_misc(2, SPELL_EVISCERATE, cant_crit_attrs, 0, 0x01),
        db2_misc(3, SPELL_RUPTURE, cant_crit_attrs, 1, 0x01),
        db2_misc(4, SPELL_SLICE_AND_DICE, [0; 15], 2, 0x01),
        db2_misc(5, SPELL_WEAPON_FINISHER, cant_crit_attrs, 0, 0x01),
        db2_misc(6, SPELL_STUN_DEBUFF, [0; 15], 3, 0x01),
        db2_misc(7, SPELL_STUN_NO_MOD, no_target_dur_attrs, 3, 0x01),
        db2_misc(8, SPELL_MAGIC_DEBUFF, [0; 15], 4, 0x04),
        db2_misc(9, SPELL_MAGIC_BUFF, [0; 15], 4, 0x04),
        db2_misc(10, SPELL_ELIXIR_BUFF, [0; 15], 5, 0x01),
        db2_misc(11, SPELL_DISCOUNTED_BUILDER, discount_miss_attrs, 0, 0x04),
        db2_misc(12, SPELL_NON_DISCOUNTED_STRIKE, [0; 15], 0, 0x04),
        db2_misc(13, SPELL_MIXOLOGY_AURA, [0; 15], 0, 0x01),
        db2_misc(14, SPELL_DUR_MOD_TALENT, [0; 15], 0, 0x01),
        db2_misc(15, SPELL_MISS_REFUND_PASSIVE, [0; 15], 0, 0x01),
        db2_misc(16, SPELL_SCHOOL_IMMUNE_BUFF, [0; 15], 0, 0x01),
        db2_misc(17, 96_901, [0; 15], 0, 0x01),
        db2_misc(18, 96_902, [0; 15], 0, 0x01),
        db2_misc(19, 96_903, [0; 15], 0, 0x01),
        db2_misc(20, 96_904, [0; 15], 0, 0x01),
        db2_misc(21, 96_905, [0; 15], 0, 0x01),
    ];

    let categories = vec![
        SpellCategoriesEntry {
            id: 1,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: dispel_types::DISPEL_MAGIC as i8,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
            spell_id: SPELL_MAGIC_DEBUFF as u32,
        },
        SpellCategoriesEntry {
            id: 2,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: dispel_types::DISPEL_MAGIC as i8,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
            spell_id: SPELL_MAGIC_BUFF as u32,
        },
    ];

    let power_entries = vec![
        db2_power(1, SPELL_EVISCERATE, 0, cp_pt, 1, 4),
        db2_power(2, SPELL_RUPTURE, 0, cp_pt, 1, 4),
        db2_power(3, SPELL_SLICE_AND_DICE, 0, cp_pt, 1, 4),
        db2_power(4, SPELL_WEAPON_FINISHER, 0, cp_pt, 1, 4),
        db2_power(5, SPELL_DISCOUNTED_BUILDER, 0, en_pt, 40, 0),
        db2_power(6, SPELL_NON_DISCOUNTED_STRIKE, 0, en_pt, 40, 0),
    ];

    let all_spell_ids = [
        SPELL_SINISTER_STRIKE,
        SPELL_EVISCERATE,
        SPELL_RUPTURE,
        SPELL_SLICE_AND_DICE,
        SPELL_WEAPON_FINISHER,
        SPELL_STUN_DEBUFF,
        SPELL_STUN_NO_MOD,
        SPELL_MAGIC_DEBUFF,
        SPELL_MAGIC_BUFF,
        SPELL_ELIXIR_BUFF,
        SPELL_ELIXIR_RECIPE,
        SPELL_MIXOLOGY_AURA,
        SPELL_DUR_MOD_TALENT,
        SPELL_DISCOUNTED_BUILDER,
        SPELL_NON_DISCOUNTED_STRIKE,
        SPELL_MISS_REFUND_PASSIVE,
        SPELL_SCHOOL_IMMUNE_BUFF,
        96_901,
        96_902,
        96_903,
        96_904,
        96_905,
    ];
    let mut base = wow_world_test_support::spell_catalog::canonical_spell_store(
        all_spell_ids.iter().map(|&sid| (sid as u32, 0u8)),
    );
    for sid in all_spell_ids {
        base.insert(
            sid,
            wow_data::SpellInfo {
                spell_id: sid,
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
                effects: Vec::new(),
            },
        );
    }
    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries(power_entries),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration = Arc::new(SpellDurationStore::from_entries([
        SpellDurationEntry {
            id: 1,
            duration: 6_000,
            duration_per_level: 0,
            max_duration: 16_000,
        },
        SpellDurationEntry {
            id: 2,
            duration: 9_000,
            duration_per_level: 0,
            max_duration: 21_000,
        },
        SpellDurationEntry {
            id: 3,
            duration: 10_000,
            duration_per_level: 0,
            max_duration: 10_000,
        },
        SpellDurationEntry {
            id: 4,
            duration: 8_000,
            duration_per_level: 0,
            max_duration: 8_000,
        },
        SpellDurationEntry {
            id: 5,
            duration: 30_000,
            duration_per_level: 0,
            max_duration: 30_000,
        },
    ]));
    let class_opts = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_SLICE_AND_DICE,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_DUR_MOD_TALENT,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_ELIXIR_BUFF,
            modal_next_spell: 0,
            spell_class_set: 13,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: SPELL_DISCOUNTED_BUILDER,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0x02, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: SPELL_NON_DISCOUNTED_STRIKE,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0x02, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 6,
            spell_id: SPELL_MISS_REFUND_PASSIVE,
            modal_next_spell: 0,
            spell_class_set: 8,
            spell_class_mask: [0x02, 0, 0, 0],
        },
    ]));
    let power_types = Arc::new(PowerTypeStore::from_entries([
        PowerTypeEntry {
            id: 1,
            name_global_string_tag: "COMBO_POINTS".into(),
            cost_global_string_tag: String::new(),
            power_type_enum: cp_pt,
            min_power: 0,
            max_base_power: 5,
            center_power: 0,
            default_power: 0,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 0.0,
            regen_combat: 0.0,
            flags: 0,
        },
        PowerTypeEntry {
            id: 2,
            name_global_string_tag: "ENERGY".into(),
            cost_global_string_tag: String::new(),
            power_type_enum: en_pt,
            min_power: 0,
            max_base_power: 100,
            center_power: 0,
            default_power: 100,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 10.0,
            regen_combat: 10.0,
            flags: 0,
        },
    ]));
    let spell_groups = Arc::new(
        SpellGroupStoreLikeCpp::from_rows_like_cpp(
            [SpellGroupRowLikeCpp {
                group_id: 1,
                spell_id: SPELL_ELIXIR_BUFF,
            }],
            |id| spell.get(id as i32).is_some(),
            |_| 1,
        )
        .store,
    );

    P2196Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
        class_opts,
        power_types,
        spell_groups,
    }
}

fn attach_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    stores: &P2196Stores,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (send_tx, send_rx) = flume::bounded(512);
    let (realm_tx, _realm_rx) = flume::bounded(32);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Rogue".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.spell_store = Some(Arc::clone(&stores.spell));
    cat.spell_catalogs.spell_misc_store = Some(Arc::clone(&stores.misc));
    cat.spell_catalogs.spell_duration_store = Some(Arc::clone(&stores.duration));
    cat.spell_catalogs
        .set_spell_class_options_store(Arc::clone(&stores.class_opts));
    cat.spell_catalogs.spell_group_store = Some(Arc::clone(&stores.spell_groups));
    cat.power_type_store = Some(Arc::clone(&stores.power_types));

    registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Rogue",
                player_guid.counter() as u32,
                0,
                0,
                1,
                4,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::new(0.0, 0.0, 0.0, 0.0),
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    (session, send_rx)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw));
        }
    }
    out
}

async fn cast_client_spell(
    session: &mut WorldSession,
    item_gen: &ObjectGuidGenerator,
    spawns: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    target_guid: ObjectGuid,
    cast_seq: i64,
) {
    let cast_id =
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, spell_id as u32, cast_seq);
    let metadata = SpellCastMetadata {
        from_client: true,
        ..Default::default()
    };
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        item_gen,
        spawns,
        spell_id,
        target_guid,
        cast_id,
        SpellCastVisual::default(),
        SpellTargetData {
            unit: target_guid,
            ..Default::default()
        },
        metadata,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn p2_196_combo_builders_finishers_periodic_scaling_and_calc_duration() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let player_guid = ObjectGuid::create_player(1, 9601);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 96_801, 9601);
    let handle = spawn_rogue(&canonical, player_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        mob_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        10_000,
    );
    let (mut session, send_rx) =
        attach_session(&canonical, &registry, player_guid, handle, &stores);

    let read_cp = || {
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .get_power(PowerType::ComboPoints)
    };
    let read_mob_hp = || {
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap()
            .unit()
            .data()
            .health
    };

    // 1. Negative: casting Eviscerate with 0 CP fails with SMSG_CAST_FAILED and deals 0 damage.
    drain_opcodes(&send_rx);
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_EVISCERATE,
        mob_guid,
        1,
    )
    .await;
    let pkts = drain_opcodes(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::CastFailed as u16),
        "0-CP finisher must emit CastFailed"
    );
    assert_eq!(read_mob_hp(), 10_000);

    // 2. Positive: Sinister Strike builds CP 1..5, caps at 5, emits PowerUpdate per real gain.
    for i in 1..=6 {
        drain_opcodes(&send_rx);
        cast_client_spell(
            &mut session,
            &item_gen,
            &spawns,
            SPELL_SINISTER_STRIKE,
            mob_guid,
            10 + i,
        )
        .await;
        let expected_cp = (i as i32).min(5);
        let pkts = drain_opcodes(&send_rx);
        assert_eq!(
            read_cp(),
            expected_cp,
            "pkts={:?}",
            pkts.iter().map(|(op, _)| op).collect::<Vec<_>>()
        );
        let power_updates = pkts
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::PowerUpdate as u16)
            .count();
        if i <= 5 {
            assert_eq!(power_updates, 1, "CP increment {i} must emit PowerUpdate");
        } else {
            assert_eq!(
                power_updates, 0,
                "capped CP=5 must not spam duplicate PowerUpdate"
            );
        }
    }

    // 3. Positive: 5-CP Eviscerate consumes 5 -> 0 CP and deals 100 + 60 * 5 = 400 damage.
    let hp_before = read_mob_hp();
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_EVISCERATE,
        mob_guid,
        20,
    )
    .await;
    assert_eq!(read_cp(), 0, "Eviscerate must debit all 5 combo points");
    assert_eq!(
        hp_before - read_mob_hp(),
        400,
        "5-CP Eviscerate must scale by EffectPointsPerResource (100 + 60 * 5)"
    );

    // 4. Positive: 3-CP Rupture interpolates duration 6000 + (10000/5)*3 = 12000ms AND
    // ticks at combo-scaled 50 + 25*3 = 125 damage per tick!
    for i in 1..=3 {
        cast_client_spell(
            &mut session,
            &item_gen,
            &spawns,
            SPELL_SINISTER_STRIKE,
            mob_guid,
            30 + i,
        )
        .await;
    }
    assert_eq!(read_cp(), 3);
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_RUPTURE,
        mob_guid,
        35,
    )
    .await;
    assert_eq!(read_cp(), 0);
    let rupture_dur = {
        let guard = canonical.lock().unwrap();
        let mob = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(mob_guid)
            .unwrap();
        mob.unit()
            .subsystems()
            .auras
            .loaded_aura_state_like_cpp(AuraRef::new(SPELL_RUPTURE as u32, player_guid))
            .expect("Rupture aura must be applied")
            .max_duration_ms
    };
    assert_eq!(
        rupture_dur, 12_000,
        "3-CP Rupture duration must interpolate to 12000ms"
    );
    let hp_before_dot = read_mob_hp();
    tick_periodic_auras_like_cpp(&mut session, 2_000, &item_gen, &spawns).await;
    assert_eq!(
        hp_before_dot - read_mob_hp(),
        125,
        "3-CP Rupture tick must deal scaled 50 + 25*3 = 125"
    );

    // 5. Positive: 5-CP Slice and Dice interpolates duration to max 21000ms, and with
    // SpellModOp::Duration (+2000ms) talent reaches 23000ms!
    for i in 1..=5 {
        cast_client_spell(
            &mut session,
            &item_gen,
            &spawns,
            SPELL_SINISTER_STRIKE,
            mob_guid,
            40 + i,
        )
        .await;
    }
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_SLICE_AND_DICE,
        player_guid,
        46,
    )
    .await;
    let snd_dur = {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_SLICE_AND_DICE)
            .expect("Slice and Dice must be applied")
            .duration_total
    };
    assert_eq!(snd_dur, 21_000);

    // Apply +2000ms SpellModOp::Duration talent and cast 1-CP Slice and Dice -> 9000 + 2400 + 2000 = 13400ms.
    insert_unit_aura(
        &canonical,
        player_guid,
        50,
        SPELL_DUR_MOD_TALENT,
        player_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_ADD_FLAT_MODIFIER),
        2_000,
        SpellModOp::Duration as i32,
    );
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_SINISTER_STRIKE,
        mob_guid,
        47,
    )
    .await;
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_SLICE_AND_DICE,
        player_guid,
        48,
    )
    .await;
    let snd_mod_dur = {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        p.unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == SPELL_SLICE_AND_DICE)
            .unwrap()
            .duration_total
    };
    assert_eq!(
        snd_mod_dur, 13_400,
        "1-CP Slice and Dice + 2000ms Duration spellmod"
    );

    // 6. Positive: 2-CP Weapon finisher (weapon 50 + flat 20 + 40*2 = 150).
    for i in 1..=2 {
        cast_client_spell(
            &mut session,
            &item_gen,
            &spawns,
            SPELL_SINISTER_STRIKE,
            mob_guid,
            50 + i,
        )
        .await;
    }
    let hp_before_wpn = read_mob_hp();
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_WEAPON_FINISHER,
        mob_guid,
        55,
    )
    .await;
    assert_eq!(read_cp(), 0);
    assert_eq!(
        hp_before_wpn - read_mob_hp(),
        150,
        "2-CP weapon finisher must add 20 + 40*2 to 50 weapon dmg"
    );
}

#[tokio::test]
async fn p2_196_mod_spell_duration_mechanic_dispel_no_mod_and_mixology() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let player_guid = ObjectGuid::create_player(1, 9602);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 96_801, 9602);
    let handle = spawn_rogue(&canonical, player_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        mob_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        10_000,
    );
    let (mut session, _send_rx) =
        attach_session(&canonical, &registry, player_guid, handle, &stores);

    // Put both stacking (-15%) and non-stacking (-30%) STUN duration mods + both Magic dispel
    // duration mods (-10% always, -25% not_stack) on the creature target.
    insert_unit_aura(
        &canonical,
        mob_guid,
        10,
        96_901,
        mob_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_MECHANIC_DURATION_MOD),
        -15,
        MECHANIC_STUN,
    );
    insert_unit_aura(
        &canonical,
        mob_guid,
        11,
        96_902,
        mob_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_MECHANIC_DURATION_MOD_NOT_STACK),
        -30,
        MECHANIC_STUN,
    );
    insert_unit_aura(
        &canonical,
        mob_guid,
        12,
        96_903,
        mob_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL),
        -10,
        dispel_types::DISPEL_MAGIC as i32,
    );
    insert_unit_aura(
        &canonical,
        mob_guid,
        13,
        96_904,
        mob_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK),
        -25,
        dispel_types::DISPEL_MAGIC as i32,
    );

    // 1. Negative stun debuff (10s) reduced by min(-15%, -30%) = -30% -> 7000ms (not -45%).
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_STUN_DEBUFF,
        mob_guid,
        60,
    )
    .await;
    let stun_dur = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .loaded_aura_state_like_cpp(AuraRef::new(SPELL_STUN_DEBUFF as u32, player_guid))
        .unwrap()
        .max_duration_ms;
    assert_eq!(
        stun_dur, 7_000,
        "ModSpellDuration must pick min(-15, -30) = -30%"
    );

    // 2. SPELL_ATTR7_NO_TARGET_DURATION_MOD bypasses mechanic duration reduction -> full 10000ms.
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_STUN_NO_MOD,
        mob_guid,
        61,
    )
    .await;
    let no_mod_dur = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .loaded_aura_state_like_cpp(AuraRef::new(SPELL_STUN_NO_MOD as u32, player_guid))
        .unwrap()
        .max_duration_ms;
    assert_eq!(
        no_mod_dur, 10_000,
        "SPELL_ATTR7_NO_TARGET_DURATION_MOD must keep full 10000ms"
    );

    // 3. Negative Magic debuff (8s) reduced by min(-10%, -25%) = -25% -> 6000ms.
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_MAGIC_DEBUFF,
        mob_guid,
        62,
    )
    .await;
    let magic_debuff_dur = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(mob_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .loaded_aura_state_like_cpp(AuraRef::new(SPELL_MAGIC_DEBUFF as u32, player_guid))
        .unwrap()
        .max_duration_ms;
    assert_eq!(
        magic_debuff_dur, 6_000,
        "Magic debuff must be reduced by min(-10, -25) = -25%"
    );

    // 4. Positive Magic buff on player with -25% Magic dispel duration mod keeps full 8000ms.
    insert_unit_aura(
        &canonical,
        player_guid,
        20,
        96_905,
        player_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK),
        -25,
        dispel_types::DISPEL_MAGIC as i32,
    );
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_MAGIC_BUFF,
        player_guid,
        63,
    )
    .await;
    let magic_buff_dur = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .find(|a| a.spell_id == SPELL_MAGIC_BUFF)
        .unwrap()
        .duration_total;
    assert_eq!(
        magic_buff_dur, 8_000,
        "positive buff must not be reduced by negative duration mods"
    );

    // 5. Alchemy Mixology (53042) + known recipe doubles Battle Elixir duration 30000 -> 60000ms.
    insert_unit_aura(
        &canonical,
        player_guid,
        21,
        SPELL_MIXOLOGY_AURA,
        player_guid,
        true,
        -1,
        None,
        0,
        0,
    );
    wow_world_spell::set_known_spells_like_cpp(&mut session, vec![SPELL_ELIXIR_RECIPE]);
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_ELIXIR_BUFF,
        player_guid,
        64,
    )
    .await;
    let elixir_dur = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(player_guid)
        .unwrap()
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .find(|a| a.spell_id == SPELL_ELIXIR_BUFF)
        .unwrap()
        .duration_total;
    assert_eq!(
        elixir_dur, 60_000,
        "Mixology 53042 + known recipe must double elixir duration"
    );
}

#[tokio::test]
async fn p2_196_discount_power_on_miss_missed_cp_guard_and_duel_end_cp_clear() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let stores = build_stores();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let player_guid = ObjectGuid::create_player(1, 9603);
    let opp_guid = ObjectGuid::create_player(1, 9604);
    let mob_guid = ObjectGuid::create_creature_like_cpp(1, 0, 96_801, 9603);
    let handle = spawn_rogue(&canonical, player_guid, Position::new(0.0, 0.0, 0.0, 0.0));
    let _opp_handle = spawn_rogue(&canonical, opp_guid, Position::new(3.0, 0.0, 0.0, 0.0));
    spawn_creature(
        &canonical,
        mob_guid,
        Position::new(2.0, 0.0, 0.0, 0.0),
        10_000,
    );
    let (mut session, send_rx) =
        attach_session(&canonical, &registry, player_guid, handle, &stores);

    // Make creature school-immune to Fire (0x04) so casts miss (`SpellMissLog(Immune)`).
    insert_unit_aura(
        &canonical,
        mob_guid,
        5,
        SPELL_SCHOOL_IMMUNE_BUFF,
        mob_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_SCHOOL_IMMUNITY),
        1,
        0x04,
    );
    // Give player the -80% PowerCostOnMiss passive aura.
    insert_unit_aura(
        &canonical,
        player_guid,
        5,
        SPELL_MISS_REFUND_PASSIVE,
        player_guid,
        true,
        -1,
        Some(aura_types::SPELL_AURA_ADD_PCT_MODIFIER),
        -80,
        SpellModOp::PowerCostOnMiss as i32,
    );

    let read_energy_cp = || {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        (
            p.get_power(PowerType::Energy),
            p.get_power(PowerType::ComboPoints),
        )
    };

    // 1. Positive: missed SPELL_DISCOUNTED_BUILDER (cost 40 Energy, -80% on miss -> net cost 8)
    // refunds 32 Energy (100 -> 92), emits PowerUpdate, AND grants 0 CP due to miss!
    drain_opcodes(&send_rx);
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_DISCOUNTED_BUILDER,
        mob_guid,
        70,
    )
    .await;
    let (energy, cp) = read_energy_cp();
    assert_eq!(
        energy, 92,
        "DISCOUNT_POWER_ON_MISS with -80% PowerCostOnMiss must refund 32/40 Energy"
    );
    assert_eq!(cp, 0, "missed builder must NOT grant combo points");
    let pkts = drain_opcodes(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellMissLog as u16)
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PowerUpdate as u16)
    );

    // 2. Negative: missed spell WITHOUT SPELL_ATTR1_DISCOUNT_POWER_ON_MISS keeps full 40 Energy debit (92 -> 52).
    cast_client_spell(
        &mut session,
        &item_gen,
        &spawns,
        SPELL_NON_DISCOUNTED_STRIKE,
        mob_guid,
        71,
    )
    .await;
    assert_eq!(
        read_energy_cp().0,
        52,
        "non-discounted miss must NOT refund Energy"
    );

    // 3. Duel end clears ComboPoints on both participants (`Player.cpp:7639-7640`) and sends PowerUpdate.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let p1 = map.get_typed_player_mut(player_guid).unwrap();
        p1.unit_mut().set_power(PowerType::ComboPoints, 4);
        p1.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: opp_guid,
            state: PlayerDuelStateLikeCpp::InProgress,
        }));
        let p2 = map.get_typed_player_mut(opp_guid).unwrap();
        p2.unit_mut().set_power(PowerType::ComboPoints, 3);
        p2.set_duel_info_like_cpp(Some(PlayerDuelInfoLikeCpp {
            opponent: player_guid,
            state: PlayerDuelStateLikeCpp::InProgress,
        }));
    }
    drain_opcodes(&send_rx);
    let mut social = SessionSocialLimits::default();
    assert!(social.handle_duel_cancelled_like_cpp(&mut session.hub_mut()));
    assert_eq!(
        read_energy_cp().1,
        0,
        "duel end must reset player ComboPoints to 0"
    );
    let opp_cp = canonical
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(opp_guid)
        .unwrap()
        .get_power(PowerType::ComboPoints);
    assert_eq!(opp_cp, 0, "duel end must reset opponent ComboPoints to 0");
    let pkts = drain_opcodes(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PowerUpdate as u16),
        "duel end CP reset must emit PowerUpdate"
    );
}
