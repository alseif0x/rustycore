// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.195 integration tests:
//! - Periodic SpellPower / AP scaling (`PERIODIC_DAMAGE`, `PERIODIC_HEAL`), periodic
//!   crits (`SPELL_ATTR8_PERIODIC_CAN_CRIT`, `SPELL_ATTR2_CANT_CRIT`, wire `crit = true`),
//!   periodic haste (`SpellModOp::Period`, `SPELL_ATTR5_SPELL_HASTE_AFFECTS_PERIODIC`,
//!   `SPELL_ATTR8_MELEE_HASTE_AFFECTS_PERIODIC`, `SPELL_ATTR5_EXTRA_INITIAL_PERIOD`),
//!   physical DoT armor vs Bleed bypass, AoE avoidance (`229`), `ceil` on
//!   `PERIODIC_DAMAGE_PERCENT`, and `SMSG_SPELL_OR_DAMAGE_IMMUNE` (`is_periodic = true`)
//!   on school-immune / `UNIT_STATE_ISOLATED` ticks.
//! - `PERIODIC_TRIGGER_SPELL` / `PERIODIC_TRIGGER_SPELL_WITH_VALUE` non-empty `HighGuid::Cast`,
//!   `OBS_MOD_POWER` (`% max_power` + `POWER_ALL = 127` + permanent full-power skip),
//!   `PERIODIC_HEALTH_FUNNEL` (never kills caster), `PERIODIC_MANA_LEECH` + Warlock Mana Feed
//!   (`32554`), `POWER_BURN` (`SpellNonMeleeDamageLog` `periodic = true`), and lethal DoT
//!   creature kills via `tick_periodic_auras_and_finalize_kills_like_cpp` (XP + quest credit +
//!   `DeathState::Corpse`).
//! - Map-wide `tick_creature_periodic_auras_on_maps_like_cpp`: creature-cast HoTs, DoTs, and
//!   `OBS_MOD_POWER` broadcast to visible players outside `MapManager`, deduplicated against
//!   online player-cast creature DoTs.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes, SpellModOp, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestObjective, QuestStore, QuestTemplate,
};
use wow_data::spell::{attributes, aura_types, spell_effect_types};
use wow_data::{
    EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
    SpellCategoriesStore, SpellClassOptionsEntry, SpellClassOptionsStore, SpellCooldownsStore,
    SpellDurationEntry, SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellEffectInfo, SpellInfo, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraRef, Creature, CreatureCombatLogStatsLikeCpp,
    MapObjectRecord, Pet, PetType, Player, PlayerQuestStatusRecord,
    RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_map::{ManagedMapKind, MapKey};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, SharedCanonicalMapManager, WorldSession};
use wow_world_application::tick_periodic_auras_and_finalize_kills_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, tick_creature_periodic_auras_on_maps_like_cpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::{
    MECHANIC_BLEED_LIKE_CPP, POWER_ALL_LIKE_CPP, execute_server_triggered_spell_like_cpp,
    tick_periodic_auras_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const SPELL_SP_CRIT_DOT: i32 = 95_101;
const SPELL_CANT_CRIT_DOT: i32 = 95_102;
const SPELL_HASTED_SPELL_DOT: i32 = 95_103;
const SPELL_HASTED_MELEE_DOT: i32 = 95_104;
const SPELL_EXTRA_INIT_DOT: i32 = 95_105;
const SPELL_PERIOD_MOD_TALENT: i32 = 95_106;
const SPELL_PHYS_ARMOR_DOT: i32 = 95_107;
const SPELL_BLEED_DOT: i32 = 95_108;
const SPELL_AOE_DOT: i32 = 95_109;
const SPELL_AOE_AVOID_BUFF: i32 = 95_110;
const SPELL_PCT_CEIL_DOT: i32 = 95_111;
const SPELL_SP_HOT: i32 = 95_112;
const SPELL_SCHOOL_IMMUNE_BUFF: i32 = 95_113;

const SPELL_TRIGGER_AURA: i32 = 95_201;
const SPELL_TRIGGER_WITH_VAL_AURA: i32 = 95_202;
const SPELL_TRIGGERED_HEAL: i32 = 95_203;
const SPELL_OBS_MOD_POWER_MANA: i32 = 95_204;
const SPELL_OBS_MOD_POWER_ALL: i32 = 95_205;
const SPELL_HEALTH_FUNNEL: i32 = 95_206;
const SPELL_DRAIN_MANA_WARLOCK: i32 = 95_207;
const SPELL_POWER_BURN: i32 = 95_208;
const SPELL_LETHAL_DOT: i32 = 95_209;
const SPELL_CREATURE_HOT: i32 = 95_210;
const SPELL_CREATURE_DOT: i32 = 95_211;
const QUEST_KILL_DOT: u32 = 95_901;
const MOB_ENTRY_DOT: u32 = 95_801;

const AFLAG_POSITIVE: u32 = 0x0100;
const AFLAG_NEGATIVE: u32 = 0x0010;
const AFLAG_DURATION: u32 = 0x0004;

struct P2195Stores {
    spell: Arc<SpellStore>,
    misc: Arc<SpellMiscStore>,
    duration: Arc<SpellDurationStore>,
    class_opts: Arc<SpellClassOptionsStore>,
}

fn spawn_player(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    pos: Position,
    level: u8,
) -> wow_map::PlayerHandle {
    let mut player = Player::new(Some(1), false);
    let u = player.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(level);
    u.set_max_health(10_000);
    u.set_health(10_000);
    u.set_power_index(PowerType::Mana, Some(0));
    u.set_power_index(PowerType::Rage, Some(1));
    u.set_max_power(PowerType::Mana, 2_000);
    u.set_power(PowerType::Mana, 1_000);
    u.set_max_power(PowerType::Rage, 1_000);
    u.set_power(PowerType::Rage, 100);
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

fn spawn_creature(
    canonical: &SharedCanonicalMapManager,
    guid: ObjectGuid,
    entry: u32,
    pos: Position,
    max_hp: u64,
    hp: u64,
    armor: i32,
) {
    let mut creature = Creature::new(false);
    creature.set_combat_log_stats_like_cpp(CreatureCombatLogStatsLikeCpp {
        armor,
        ..Default::default()
    });
    let u = creature.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(entry);
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(70);
    u.set_max_health(max_hp);
    u.set_health(hp);
    u.set_power_index(PowerType::Mana, Some(0));
    u.set_max_power(PowerType::Mana, 1_000);
    u.set_power(PowerType::Mana, 500);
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
    effect_mask: u32,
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
        effect_mask,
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
        let applied = AppliedAuraRef::new(spell_id as u32, caster_guid, slot, effect_mask);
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
fn mk_eff(
    idx: u32,
    effect: u32,
    aura: i32,
    bp: i32,
    m1: i32,
    mech: i32,
    amplitude: f32,
    trigger: i32,
    ap_coeff: f32,
    class_mask: [u32; 4],
) -> SpellEffectInfo {
    SpellEffectInfo {
        effect_index: idx,
        effect,
        effect_aura: aura,
        effect_base_points: bp,
        effect_mechanic: mech,
        effect_amplitude: amplitude,
        effect_die_sides: 0,
        effect_bonus_coefficient_from_ap: ap_coeff,
        effect_spell_class_mask: class_mask,
        effect_misc_value_1: m1,
        effect_misc_value_2: 0,
        effect_trigger_spell: trigger,
        effect_radius_index_1: 0,
        position_facing: 0.0,
        chain_targets: 0,
        implicit_target_1: 0,
        implicit_target_2: 0,
        polarity_metadata: None,
    }
}

fn mk_spell(id: i32, bonus_coeff: f32, effects: Vec<SpellEffectInfo>) -> SpellInfo {
    let first_eff = effects.first().map_or(0, |e| e.effect);
    let first_bp = effects.first().map_or(0, |e| e.effect_base_points);
    let first_aura = effects.first().map(|e| e.effect_aura).filter(|&a| a != 0);
    SpellInfo {
        spell_id: id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: first_eff,
        effect_base_points: first_bp,
        effect_bonus_coefficient: bonus_coeff,
        aura_type: first_aura,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    }
}

fn build_stores() -> P2195Stores {
    use aura_types as at;
    use spell_effect_types::SPELL_EFFECT_APPLY_AURA as AA;
    let spells = vec![
        mk_spell(
            SPELL_SP_CRIT_DOT,
            0.5,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                100,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CANT_CRIT_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                100,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_HASTED_SPELL_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                50,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_HASTED_MELEE_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                50,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_EXTRA_INIT_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                25,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_PERIOD_MOD_TALENT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_ADD_FLAT_MODIFIER,
                -500,
                SpellModOp::Period as i32,
                0,
                0.0,
                0,
                0.0,
                [0x01, 0, 0, 0],
            )],
        ),
        mk_spell(
            SPELL_PHYS_ARMOR_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                200,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_BLEED_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                200,
                0,
                MECHANIC_BLEED_LIKE_CPP as i32,
                0.0,
                0,
                0.1,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_AOE_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                100,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_AOE_AVOID_BUFF,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE,
                -50,
                0x7F,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_PCT_CEIL_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE_PERCENT,
                10,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_SP_HOT,
            0.5,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_HEAL,
                100,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_SCHOOL_IMMUNE_BUFF,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_SCHOOL_IMMUNITY,
                0,
                0x20,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_TRIGGER_AURA,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_TRIGGER_SPELL,
                0,
                0,
                0,
                0.0,
                SPELL_TRIGGERED_HEAL,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_TRIGGER_WITH_VAL_AURA,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE,
                77,
                0,
                0,
                0.0,
                SPELL_TRIGGERED_HEAL,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_TRIGGERED_HEAL,
            0.0,
            vec![mk_eff(
                0,
                spell_effect_types::SPELL_EFFECT_HEAL,
                0,
                30,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_OBS_MOD_POWER_MANA,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_OBS_MOD_POWER,
                5,
                PowerType::Mana as i32,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_OBS_MOD_POWER_ALL,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_OBS_MOD_POWER,
                10,
                POWER_ALL_LIKE_CPP,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_HEALTH_FUNNEL,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_HEALTH_FUNNEL,
                100,
                0,
                0,
                2.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_DRAIN_MANA_WARLOCK,
            0.0,
            vec![
                mk_eff(
                    0,
                    AA,
                    at::SPELL_AURA_PERIODIC_MANA_LEECH,
                    120,
                    PowerType::Mana as i32,
                    0,
                    1.0,
                    0,
                    0.0,
                    [0; 4],
                ),
                mk_eff(1, AA, at::SPELL_AURA_DUMMY, 50, 0, 0, 0.0, 0, 0.0, [0; 4]),
            ],
        ),
        mk_spell(
            SPELL_POWER_BURN,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_POWER_BURN,
                100,
                PowerType::Mana as i32,
                0,
                1.5,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_LETHAL_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                500,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CREATURE_HOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_HEAL,
                150,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
        mk_spell(
            SPELL_CREATURE_DOT,
            0.0,
            vec![mk_eff(
                0,
                AA,
                at::SPELL_AURA_PERIODIC_DAMAGE,
                300,
                0,
                0,
                0.0,
                0,
                0.0,
                [0; 4],
            )],
        ),
    ];

    let mut db2_effects = Vec::new();
    let mut next_id = 1u32;
    for s in &spells {
        let period = match s.spell_id {
            SPELL_HASTED_SPELL_DOT | SPELL_HASTED_MELEE_DOT => 2_000,
            _ => 1_000,
        };
        for e in &s.effects {
            db2_effects.push(SpellEffectDb2Entry {
                id: next_id,
                spell_id: s.spell_id as u32,
                difficulty_id: 0,
                effect_index: e.effect_index as i32,
                effect: e.effect,
                effect_aura: e.effect_aura as i16,
                effect_amplitude: e.effect_amplitude,
                effect_attributes: 0,
                effect_aura_period: period,
                effect_bonus_coefficient: s.effect_bonus_coefficient,
                effect_chain_amplitude: 1.0,
                effect_chain_targets: 0,
                effect_item_type: 0,
                effect_mechanic: e.effect_mechanic,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: e.effect_trigger_spell,
                bonus_coefficient_from_ap: e.effect_bonus_coefficient_from_ap,
                pvp_multiplier: 1.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_base_points: e.effect_base_points,
                effect_die_sides: 0,
                effect_misc_value: [e.effect_misc_value_1, e.effect_misc_value_2],
                effect_radius_index: [0, 0],
                effect_spell_class_mask: e.effect_spell_class_mask,
                implicit_target: [0, 0],
            });
            next_id += 1;
        }
    }

    let mk_misc = |id: u32, sid: i32, attrs: [i32; 15], school_mask: u8| SpellMiscEntry {
        id,
        spell_id: sid as u32,
        attributes: attrs,
        duration_index: 1,
        school_mask,
        ..Default::default()
    };
    let mut crit_attrs = [0i32; 15];
    crit_attrs[8] = attributes::SPELL_ATTR8_PERIODIC_CAN_CRIT as i32;
    let mut cant_crit_attrs = crit_attrs;
    cant_crit_attrs[2] = attributes::SPELL_ATTR2_CANT_CRIT as i32;
    let mut spell_haste_attrs = [0i32; 15];
    spell_haste_attrs[5] = attributes::SPELL_ATTR5_SPELL_HASTE_AFFECTS_PERIODIC as i32;
    let mut melee_haste_attrs = [0i32; 15];
    melee_haste_attrs[8] = attributes::SPELL_ATTR8_MELEE_HASTE_AFFECTS_PERIODIC as i32;
    let mut extra_init_attrs = [0i32; 15];
    extra_init_attrs[5] = attributes::SPELL_ATTR5_EXTRA_INITIAL_PERIOD as i32;
    let mut aoe_attrs = [0i32; 15];
    aoe_attrs[5] = attributes::SPELL_ATTR5_TREAT_AS_AREA_EFFECT as i32;

    let misc_entries = vec![
        mk_misc(1, SPELL_SP_CRIT_DOT, crit_attrs, 0x20),
        mk_misc(2, SPELL_CANT_CRIT_DOT, cant_crit_attrs, 0x20),
        mk_misc(3, SPELL_HASTED_SPELL_DOT, spell_haste_attrs, 0x20),
        mk_misc(4, SPELL_HASTED_MELEE_DOT, melee_haste_attrs, 0x01),
        mk_misc(5, SPELL_EXTRA_INIT_DOT, extra_init_attrs, 0x20),
        mk_misc(6, SPELL_PHYS_ARMOR_DOT, [0; 15], 0x01),
        mk_misc(7, SPELL_BLEED_DOT, [0; 15], 0x01),
        mk_misc(8, SPELL_AOE_DOT, aoe_attrs, 0x04),
        mk_misc(9, SPELL_PCT_CEIL_DOT, [0; 15], 0x20),
        mk_misc(10, SPELL_SP_HOT, crit_attrs, 0x08),
        mk_misc(11, SPELL_DRAIN_MANA_WARLOCK, [0; 15], 0x20),
        mk_misc(12, SPELL_POWER_BURN, [0; 15], 0x20),
        mk_misc(13, SPELL_LETHAL_DOT, [0; 15], 0x20),
        mk_misc(14, SPELL_CREATURE_HOT, [0; 15], 0x08),
        mk_misc(15, SPELL_CREATURE_DOT, [0; 15], 0x20),
    ];

    let mut base = SpellStore::new();
    for s in spells {
        base.insert(s.spell_id, s);
    }
    let spell = Arc::new(base.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            SpellMiscStore::from_entries(misc_entries.clone()),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let duration = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 6_000,
        duration_per_level: 0,
        max_duration: 6_000,
    }]));
    let class_opts = Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_HASTED_SPELL_DOT,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: SPELL_PERIOD_MOD_TALENT,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: SPELL_DRAIN_MANA_WARLOCK,
            modal_next_spell: 0,
            spell_class_set: 5,
            spell_class_mask: [0x0000_0010, 0, 0, 0],
        },
    ]));
    P2195Stores {
        spell,
        misc: Arc::new(SpellMiscStore::from_entries(misc_entries)),
        duration,
        class_opts,
    }
}

fn attach_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    player_guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    stores: &P2195Stores,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (send_tx, send_rx) = flume::bounded(512);
    let (realm_tx, _realm_rx) = flume::bounded(32);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        1,
        "Tester".into(),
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

    registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Tester",
                player_guid.counter() as u32,
                0,
                0,
                1,
                9,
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

fn drain_frames(rx: &flume::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn opcode_of(frame: &[u8]) -> u16 {
    if frame.len() >= 2 {
        u16::from_le_bytes([frame[0], frame[1]])
    } else {
        0
    }
}

fn read_periodic_log_effect(bytes: &[u8]) -> (ObjectGuid, i32, i32, i32, i32, bool) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::SpellPeriodicAuraLog as u16
    );
    let target = pkt.read_packed_guid().unwrap();
    let _caster = pkt.read_packed_guid().unwrap();
    let spell_id = pkt.read_int32().unwrap();
    assert!(pkt.read_uint32().unwrap() >= 1);
    let _has_log = pkt.read_bit().unwrap();
    pkt.reset_bits();
    let effect = pkt.read_int32().unwrap();
    let amount = pkt.read_int32().unwrap();
    let _orig = pkt.read_int32().unwrap();
    let _over = pkt.read_int32().unwrap();
    let school_or_power = pkt.read_int32().unwrap();
    let _abs = pkt.read_int32().unwrap();
    let _res = pkt.read_int32().unwrap();
    let _supporters = pkt.read_uint32().unwrap();
    let crit = pkt.read_bit().unwrap();
    (target, spell_id, effect, amount, school_or_power, crit)
}

fn read_spell_go_cast_id(bytes: &[u8]) -> (i32, ObjectGuid) {
    let mut pkt = wow_packet::WorldPacket::from_bytes(bytes);
    assert_eq!(pkt.read_uint16().unwrap(), ServerOpcodes::SpellGo as u16);
    let _caster = pkt.read_packed_guid().unwrap();
    let _caster_unit = pkt.read_packed_guid().unwrap();
    let cast_id = pkt.read_packed_guid().unwrap();
    let _orig_cast_id = pkt.read_packed_guid().unwrap();
    let spell_id = pkt.read_int32().unwrap();
    (spell_id, cast_id)
}

fn triggered_meta() -> SpellCastMetadata {
    SpellCastMetadata {
        from_client: false,
        trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
        ..Default::default()
    }
}

mod creature_tick;
mod scaling_and_haste;
