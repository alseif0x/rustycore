// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ 3.4.3 creature spell effect execution (`Spell::DoAllEffectOnTarget`,
//! `Spell::TargetInfo::DoTargetSpellHit`, `Spell::AddUnitTarget` reflection return,
//! `SpellEffectInfo::CalcValue`, armor/resist/absorb/mana-shield/damage-taken mitigation,
//! CC `UnitFlags` sync, and lethal player death admission) shared across `CombatAI`,
//! `TurretAI`, `SmartAI`, and `BossAI`.

use wow_constants::{DeathState, UnitState};
use wow_core::{ObjectGuid, Position, irand_like_cpp, urand_like_cpp};
use wow_data::spell::spell_effect_types;
use wow_data::{DifficultyStore, SpellDurationStore, SpellStore};
use wow_entities::Unit;
use wow_map::{MapKey, MapManager};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellHealLog, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};
use wow_world_core::session::CreatureAggroConfigLikeCpp;
use wow_world_entities::creature_aggro_contracts::{
    CreatureSmartDamagedTargetEventLikeCpp, CreatureSpellTargetHitResultLikeCpp,
};
use wow_world_entities::creature_spell_metadata::creature_ai_effective_spell_info_like_cpp;
use wow_world_entities::creature_spell_publication::{
    CreatureSpellHitInputLikeCpp, evaluate_creature_spell_hit_profile_like_cpp,
    resolve_creature_spell_hit_profile_like_cpp, unit_combat_log_data_for_creature_like_cpp,
    unit_combat_log_data_for_player_like_cpp,
};

use crate::native_player_death::{PendingMapPlayerDeath, admit_map_player_death};
use crate::smart_script_pending_casts::{
    SmartScriptAppliedAuraLikeCpp, apply_smart_cast_aura_to_unit_state_like_cpp,
};

/// C++ `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS` (`SharedDefines.h:593`).
const SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS_LIKE_CPP: u32 = 0x0000_0008;
/// C++ `SPELL_ATTR7_REFLECTION_ONLY_DEFENDS` (`SharedDefines.h:719`).
pub(crate) const SPELL_ATTR7_REFLECTION_ONLY_DEFENDS_LIKE_CPP: u32 = 0x2000_0000;
/// C++ `SPELL_ATTR0_NO_IMMUNITIES` (`SharedDefines.h`).
const SPELL_ATTR0_NO_IMMUNITIES_LIKE_CPP: u32 = 0x2000_0000;
/// C++ `SPELL_ATTR2_NO_SCHOOL_IMMUNITIES` (`SharedDefines.h`).
const SPELL_ATTR2_NO_SCHOOL_IMMUNITIES_LIKE_CPP: u32 = 0x0400_0000;
/// C++ `SPELL_ATTR1_NO_REFLECTION` (`SharedDefines.h`).
const SPELL_ATTR1_NO_REFLECTION_LIKE_CPP: u32 = 0x0000_0080;

pub(crate) use crate::creature_spell_mitigation::{
    CreatureSpellDamageResolutionLikeCpp, apply_creature_spell_damage_mitigation_like_cpp,
};

/// C++ `SpellEffectInfo::CalcValue` (`SpellInfo.cpp:495-561`) for creature casts.
///
/// Exact `effect_base_points` plus `effect_die_sides` roll (`0` -> `+0`, `1` -> `+1`,
/// `> 1` -> `+rand(1..=die_sides)`, `< 0` -> `+rand(die_sides..=1)`), plus weapon damage
/// for `WEAPON_DAMAGE*` / `NORMALIZED_WEAPON_DMG` / `WEAPON_PERCENT_DAMAGE`.
#[must_use]
pub(crate) fn calc_creature_spell_effect_value_like_cpp(
    effect: &wow_data::SpellEffectInfo,
    weapon_min_dmg: u32,
    weapon_max_dmg: u32,
) -> i32 {
    let mut value = i64::from(effect.effect_base_points);
    let die_sides = effect.effect_die_sides;
    if die_sides != 0 {
        if die_sides == 1 {
            value += 1;
        } else {
            let roll = if die_sides > 1 {
                irand_like_cpp(1, die_sides)
            } else {
                irand_like_cpp(die_sides, 1)
            };
            value += i64::from(roll);
        }
    }
    let roll_weapon = || -> i64 {
        let lo = weapon_min_dmg.min(weapon_max_dmg);
        let hi = weapon_min_dmg.max(weapon_max_dmg);
        if hi == 0 {
            0
        } else if lo == hi {
            i64::from(lo)
        } else {
            i64::from(urand_like_cpp(lo, hi))
        }
    };
    match effect.effect {
        spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
        | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
        | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
            value = value.saturating_add(roll_weapon());
        }
        spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE => {
            let pct = value.max(0);
            let weapon = roll_weapon();
            if weapon > 0 {
                value = (weapon.saturating_mul(pct)) / 100;
            }
        }
        _ => {}
    }
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Recompute unit CC `UnitFlags`, `MovementFlag::ROOT`, and `UnitState`
/// (`STUNNED`, `CONFUSED`, `FLEEING`, `ROOT`) from active runtime + applied auras.
pub(crate) fn sync_unit_cc_flags_from_auras_like_cpp(unit: &mut Unit) {
    wow_world_spell::sync_unit_cc_flags_and_states_from_auras_like_cpp(unit, None, None, 0);
}

/// Evaluate C++ `Spell::AddUnitTarget` reflection return (`Spell.cpp:2480-2494`):
/// re-runs `WorldObject::SpellHitResult` against the casting creature with
/// `canReflect = false` (`victim_reflect_chance_pct = 0`) so a reflected spell can
/// NEVER reflect a second time.
pub(crate) fn evaluate_reflected_spell_hit_on_creature_like_cpp(
    caster: &wow_entities::Creature,
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> CreatureSpellTargetHitResultLikeCpp {
    let Some(store) = spell_store else {
        return CreatureSpellTargetHitResultLikeCpp::Hit;
    };
    let attributes = store
        .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        .unwrap_or([0; 15]);
    if attributes[7] & SPELL_ATTR7_REFLECTION_ONLY_DEFENDS_LIKE_CPP != 0 {
        return CreatureSpellTargetHitResultLikeCpp::Deflect;
    }
    let school_mask = store
        .school_mask_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        .map_or(1_u32, |m| u32::from(m.max(1)));
    let caster_auras = &caster.unit().subsystems().auras;
    let ignores_all_immunities = attributes[0] & SPELL_ATTR0_NO_IMMUNITIES_LIKE_CPP != 0;
    let ignores_school_immunities = attributes[2] & SPELL_ATTR2_NO_SCHOOL_IMMUNITIES_LIKE_CPP != 0;
    if !ignores_all_immunities
        && !ignores_school_immunities
        && (caster_auras.aura_school_mask_like_cpp(39) & school_mask) != 0
    {
        return CreatureSpellTargetHitResultLikeCpp::Immune;
    }

    let Some(metadata) =
        store.hit_metadata_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
    else {
        return CreatureSpellTargetHitResultLikeCpp::Hit;
    };
    let Some(spell) = store.get(spell_id) else {
        return CreatureSpellTargetHitResultLikeCpp::Hit;
    };
    let active_effects: Vec<&wow_data::SpellEffectInfo> = spell
        .effects()
        .iter()
        .filter(|e| e.effect != 0 && !spell_effect_types::is_cpp_null_or_unused_noop(e.effect))
        .collect();
    let active_indices: Vec<u32> = active_effects.iter().map(|e| e.effect_index).collect();
    let has_only_damage = !active_effects.is_empty()
        && active_effects.iter().all(|e| {
            matches!(
                e.effect,
                spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
            )
        });
    let input = CreatureSpellHitInputLikeCpp {
        metadata: &metadata,
        active_effect_indices: &active_indices,
        attributes,
        has_only_damage_effects: has_only_damage,
        self_cast: false,
        caster_level: caster.unit().data().level,
        victim_level: caster.unit().data().level,
        victim_is_player: false,
        victim_is_alive: caster.is_alive(),
        victim_in_front: true,
        victim_is_casting: false,
        victim_is_controlled: false,
        victim_ignore_hit_direction: true,
        victim_school_immunity_mask: caster_auras.aura_school_mask_like_cpp(39),
        victim_damage_immunity_mask: caster_auras.aura_school_mask_like_cpp(40),
        // C++ `Spell::AddUnitTarget(..., /*canReflect=*/false)`: reflected spells never re-reflect.
        victim_reflect_chance_pct: 0,
        victim_deflect_spells_pct: caster_auras.total_aura_modifier_like_cpp(287),
        victim_dodge_pct: 0.0,
        victim_parry_pct: 0.0,
        victim_block_pct: 0.0,
    };
    let Some(profile) = evaluate_creature_spell_hit_profile_like_cpp(&input) else {
        return CreatureSpellTargetHitResultLikeCpp::Hit;
    };
    let roll = profile
        .requires_roll_like_cpp()
        .then(|| urand_like_cpp(0, 9_999));
    resolve_creature_spell_hit_profile_like_cpp(profile, roll)
        .unwrap_or(CreatureSpellTargetHitResultLikeCpp::Hit)
}

/// Evaluate C++ `WorldObject::SpellHitResult` for a hostile SmartAI / BossAI cast
/// against a canonical `Player` or `Creature` target.
///
/// Honors Ice Block / Divine Shield (`SPELL_AURA_SCHOOL_IMMUNITY` `39`,
/// `SPELL_AURA_DAMAGE_IMMUNITY` `40`), `SPELL_AURA_REFLECT_SPELLS` (`74`) /
/// `SPELL_AURA_REFLECT_SPELLS_SCHOOL` (`163`), `SPELL_AURA_DEFLECT_SPELLS` (`287`),
/// and full `WorldObject::SpellHitResult` avoidance when `SpellStore` hit metadata is
/// present (while still honoring immunity & spell reflection even on lightweight
/// `SpellInfo`-only spells without `SpellMisc` rows).
#[allow(clippy::too_many_arguments)]
pub(crate) fn evaluate_smart_cast_hit_result_like_cpp(
    caster_level: i32,
    caster_pos: Position,
    victim_unit: &Unit,
    victim_is_player: bool,
    victim_stats: Option<wow_entities::PlayerEffectiveCombatStatsLikeCpp>,
    spell_id: i32,
    difficulty_id: u8,
    school_mask: u32,
    has_only_damage_effects: bool,
    spell_store: Option<&SpellStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> (CreatureSpellTargetHitResultLikeCpp, bool) {
    let auras = &victim_unit.subsystems().auras;
    let attributes = spell_store
        .and_then(|s| {
            s.misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        })
        .unwrap_or([0; 15]);
    let ignores_all_immunities = attributes[0] & SPELL_ATTR0_NO_IMMUNITIES_LIKE_CPP != 0;
    let ignores_school_immunities = attributes[2] & SPELL_ATTR2_NO_SCHOOL_IMMUNITIES_LIKE_CPP != 0;
    let no_reflection = attributes[1] & SPELL_ATTR1_NO_REFLECTION_LIKE_CPP != 0;
    let reflect_only_defends = attributes[7] & SPELL_ATTR7_REFLECTION_ONLY_DEFENDS_LIKE_CPP != 0;

    if !ignores_all_immunities {
        if !ignores_school_immunities && (auras.aura_school_mask_like_cpp(39) & school_mask) != 0 {
            return (CreatureSpellTargetHitResultLikeCpp::Immune, false);
        }
        if has_only_damage_effects && (auras.aura_school_mask_like_cpp(40) & school_mask) != 0 {
            return (CreatureSpellTargetHitResultLikeCpp::Immune, false);
        }
    }

    if let Some(store) = spell_store
        && let Some(metadata) =
            store.hit_metadata_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        && let Some(spell) = store.get(spell_id)
    {
        let active_indices: Vec<u32> = spell
            .effects()
            .iter()
            .filter(|e| e.effect != 0 && !spell_effect_types::is_cpp_null_or_unused_noop(e.effect))
            .map(|e| e.effect_index)
            .collect();
        let victim_in_front = victim_unit
            .world()
            .position()
            .has_in_arc(&caster_pos, std::f32::consts::PI);
        let victim_is_casting = victim_unit
            .current_spell(wow_entities::CurrentSpellSlot::Generic)
            .is_some()
            || victim_unit
                .current_spell(wow_entities::CurrentSpellSlot::Channeled)
                .is_some();
        let victim_is_controlled = victim_unit.has_unit_state(
            UnitState::STUNNED.bits() | UnitState::CONFUSED.bits() | UnitState::FLEEING.bits(),
        ) || victim_unit.subsystems().control.charmer_guid.is_some();
        let stats = victim_stats.unwrap_or_default();
        let input = CreatureSpellHitInputLikeCpp {
            metadata: &metadata,
            active_effect_indices: &active_indices,
            attributes,
            has_only_damage_effects,
            self_cast: false,
            caster_level,
            victim_level: victim_unit.data().level,
            victim_is_player,
            victim_is_alive: victim_unit.is_alive(),
            victim_in_front,
            victim_is_casting,
            victim_is_controlled,
            victim_ignore_hit_direction: auras.has_aura_type_like_cpp(288),
            victim_school_immunity_mask: auras.aura_school_mask_like_cpp(39),
            victim_damage_immunity_mask: auras.aura_school_mask_like_cpp(40),
            victim_reflect_chance_pct: auras.spell_reflect_chance_like_cpp(school_mask),
            victim_deflect_spells_pct: auras.total_aura_modifier_like_cpp(287),
            victim_dodge_pct: stats.dodge_pct,
            victim_parry_pct: stats.parry_pct,
            victim_block_pct: stats.block_pct,
        };
        if let Some(profile) = evaluate_creature_spell_hit_profile_like_cpp(&input) {
            let roll = profile
                .requires_roll_like_cpp()
                .then(|| urand_like_cpp(0, 9_999));
            if let Some(res) = resolve_creature_spell_hit_profile_like_cpp(profile, roll) {
                return (res, profile.reflected_by_aura_like_cpp());
            }
        }
    }

    // Fallback when spell has no hydrated `SpellHitMetadata` (e.g. lightweight SmartAI/BossAI
    // spell rows): still enforce active `SPELL_AURA_REFLECT_SPELLS` (`74`) / `163`.
    if !no_reflection {
        let reflect_pct = auras
            .spell_reflect_chance_like_cpp(school_mask)
            .clamp(0, 100);
        if reflect_pct > 0 {
            let roll = irand_like_cpp(0, 99);
            if roll < reflect_pct {
                let res = if reflect_only_defends {
                    CreatureSpellTargetHitResultLikeCpp::Deflect
                } else {
                    CreatureSpellTargetHitResultLikeCpp::Reflect
                };
                return (res, true);
            }
        }
    }

    (CreatureSpellTargetHitResultLikeCpp::Hit, false)
}

/// Push a `NearbyVisibleDurable` `RuntimeEvent` for a creature spell effect packet.
fn push_nearby_spell_effect_event_like_cpp(
    plan: &mut RuntimePlan,
    source_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    source_position: Position,
    visibility_range: f32,
    packet_bytes: Vec<u8>,
) {
    plan.events.push(RuntimeEvent {
        source_guid,
        recipients: RecipientRule::NearbyVisibleDurable {
            source_guid,
            map_id,
            instance_id,
            source_position,
            range: visibility_range,
            required_3d: false,
        },
        packet_bytes,
    });
}

/// Execute C++ `Spell::DoAllEffectOnTarget` + `Spell::TargetInfo::DoTargetSpellHit`
/// for a committed `CombatAI` / `TurretAI` creature spell (`Hit` or `Reflect` return).
///
/// Mutates canonical target HP/auras/CC flags, handles Spell Reflection return back
/// onto the casting creature (`canReflect = false`), emits `SMSG_SPELL_NON_MELEE_DAMAGE_LOG`,
/// `SMSG_SPELL_HEAL_LOG`, `SMSG_AURA_UPDATE`, and `SMSG_HEALTH_UPDATE` / `UpdateObject`
/// VALUES updates onto `plan`, records `damaged_targets` for `SMART_EVENT_DAMAGED_TARGET`,
/// and admits `PendingMapPlayerDeath` on lethal player hits (or sets `DeathState::JustDied`
/// in synchronous unit-test mode).
#[allow(clippy::too_many_arguments)]
pub fn execute_creature_spell_effects_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    spell_x_spell_visual_id: u32,
    cast_id: ObjectGuid,
    hit_result: CreatureSpellTargetHitResultLikeCpp,
    source_position: Position,
    visibility_range: f32,
    config: &CreatureAggroConfigLikeCpp,
    plan: &mut RuntimePlan,
    damaged_targets: &mut Vec<CreatureSmartDamagedTargetEventLikeCpp>,
    mut pending_deaths: Option<&mut Vec<Result<PendingMapPlayerDeath, &'static str>>>,
) {
    let reflected = hit_result == CreatureSpellTargetHitResultLikeCpp::Reflect;
    if !matches!(
        hit_result,
        CreatureSpellTargetHitResultLikeCpp::Hit | CreatureSpellTargetHitResultLikeCpp::Reflect
    ) {
        return;
    }
    let Some(spell_store) = config.spell_store.as_deref() else {
        return;
    };
    let Some(base_spell) = spell_store.get(spell_id) else {
        return;
    };
    let effective_spell =
        creature_ai_effective_spell_info_like_cpp(base_spell, difficulty_id, config);
    let attributes = spell_store
        .misc_attributes_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            config.difficulty_store.as_deref(),
        )
        .unwrap_or([0; 15]);
    if reflected && (attributes[7] & SPELL_ATTR7_REFLECTION_ONLY_DEFENDS_LIKE_CPP != 0) {
        return;
    }

    let school_mask = spell_store
        .school_mask_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            config.difficulty_store.as_deref(),
        )
        .filter(|&mask| mask != 0)
        .unwrap_or(0x01);
    let school_mask_u32 = u32::from(school_mask);
    let ignore_dmg_taken_mods =
        (attributes[4] & SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS_LIKE_CPP) != 0;

    // Resolve caster level, weapon damage range, and (if reflected) reflection hit outcome.
    let (caster_level, weapon_min_dmg, weapon_max_dmg, reflect_hit_ok) = {
        let Some(managed) = manager.find_map(u32::from(map_id), instance_id) else {
            return;
        };
        let Some(caster) = managed.map().get_typed_creature(caster_guid) else {
            return;
        };
        let reflect_ok = if reflected {
            evaluate_reflected_spell_hit_on_creature_like_cpp(
                caster,
                spell_id,
                difficulty_id,
                Some(spell_store),
                config.difficulty_store.as_deref(),
            ) == CreatureSpellTargetHitResultLikeCpp::Hit
        } else {
            true
        };
        (
            caster.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
            caster.ai_ownership().min_damage,
            caster.ai_ownership().max_damage,
            reflect_ok,
        )
    };
    if reflected && !reflect_hit_ok {
        return;
    }

    let effective_target_guid = crate::melee_damage_shield::redirect_spell_target_like_cpp(
        manager,
        (map_id, instance_id, caster_guid, target_guid, reflected),
        (&effective_spell, config, plan),
    );

    let mut damage_raw = 0u32;
    let mut heal_raw = 0u32;
    let mut mechanic_mask = 0u32;
    let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
    let mut has_unit_area_aura = false;
    let mut script_actions: Vec<wow_world_spell::spell_scripts::ScriptActionLikeCpp> = Vec::new();
    let script_store = config.spell_script_names_store.as_deref();
    for eff in effective_spell.effects() {
        if let Ok(mech) = u32::try_from(eff.effect_mechanic)
            && mech > 0
            && mech < 32
        {
            mechanic_mask |= 1u32 << mech;
        }
        let mut eff_prevented = false;
        let mut eff_val_override: Option<i32> = None;
        if let Some(store) = script_store
            && let Some(managed) = manager.find_map(u32::from(map_id), instance_id)
        {
            use wow_world_spell::spell_scripts::{
                SpellHookKindLikeCpp as Hk, run_map_effect_hit_hook_like_cpp,
            };
            let idx_u8 = eff.effect_index.min(u32::from(u8::MAX)) as u8;
            let mut cur_val = eff.effect_base_points;
            for hk in [Hk::EffectLaunchTarget, Hk::EffectHit, Hk::EffectHitTarget] {
                let out = run_map_effect_hit_hook_like_cpp(
                    managed.map(),
                    map_id,
                    Some(store),
                    hk,
                    spell_id,
                    idx_u8,
                    caster_guid,
                    effective_target_guid,
                    cur_val,
                    cur_val,
                    cur_val,
                );
                eff_prevented |= out.prevent_default_effect;
                if out.effect_value != cur_val {
                    cur_val = out.effect_value;
                    eff_val_override = Some(cur_val);
                } else if out.hit_damage != cur_val {
                    cur_val = out.hit_damage;
                    eff_val_override = Some(cur_val);
                } else if out.hit_heal != cur_val {
                    cur_val = out.hit_heal;
                    eff_val_override = Some(cur_val);
                }
                script_actions.extend(out.actions);
            }
        }
        if eff_prevented {
            continue;
        }
        match eff.effect {
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
            | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
            | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
            | spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
            | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                let val = eff_val_override.unwrap_or_else(|| {
                    calc_creature_spell_effect_value_like_cpp(eff, weapon_min_dmg, weapon_max_dmg)
                });
                if val > 0 {
                    damage_raw = damage_raw.saturating_add(val as u32);
                }
            }
            spell_effect_types::SPELL_EFFECT_HEAL
            | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                if !reflected {
                    let val = eff_val_override
                        .unwrap_or_else(|| calc_creature_spell_effect_value_like_cpp(eff, 0, 0));
                    if val > 0 {
                        heal_raw = heal_raw.saturating_add(val as u32);
                    }
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                let base_val = eff_val_override
                    .unwrap_or_else(|| calc_creature_spell_effect_value_like_cpp(eff, 0, 0));
                let val = if let Some(store) = script_store
                    && let Some(managed) = manager.find_map(u32::from(map_id), instance_id)
                {
                    wow_world_spell::spell_scripts::run_map_aura_calc_amount_hook_like_cpp(
                        managed.map(),
                        map_id,
                        Some(store),
                        spell_id,
                        eff.effect_index.min(u32::from(u8::MAX)) as u8,
                        caster_guid,
                        effective_target_guid,
                        base_val,
                    )
                } else {
                    base_val
                };
                aura_effects.push((
                    eff.effect_index,
                    eff.effect_aura,
                    val,
                    eff.effect_misc_value_1,
                ));
            }
            e if spell_effect_types::is_unit_area_aura_effect_like_cpp(e) => {
                has_unit_area_aura = true;
            }
            _ => {}
        }
    }

    let aura_duration_ms = if aura_effects.is_empty() && !has_unit_area_aura {
        -1
    } else {
        resolve_aura_duration_ms_like_cpp(
            spell_id,
            difficulty_id,
            Some(spell_store),
            config.spell_duration_store.as_deref(),
            config.difficulty_store.as_deref(),
        )
    };
    if has_unit_area_aura && !reflected {
        let _ = crate::creature_area_aura_tick::register_creature_owned_unit_area_aura_like_cpp(
            manager,
            map_id,
            instance_id,
            effective_target_guid,
            caster_guid,
            cast_id,
            spell_id,
            difficulty_id,
            spell_x_spell_visual_id,
            aura_duration_ms,
            attributes,
            &effective_spell,
            config,
        );
    }
    crate::creature_spell_dispel::execute_creature_spell_dispel_effects_on_map_like_cpp(
        manager,
        map_id,
        instance_id,
        caster_guid,
        effective_target_guid,
        spell_id,
        difficulty_id,
        reflected,
        &effective_spell,
        spell_store,
        source_position,
        visibility_range,
        config,
        plan,
        &mut pending_deaths,
    );
    let aura_is_positive = wow_data::represented_spell_is_positive_like_cpp(&effective_spell);

    let mut damage_res = CreatureSpellDamageResolutionLikeCpp::default();
    let mut damage_applied = 0u32;
    let mut damage_overkill = 0u32;
    let mut heal_applied = 0u32;
    let mut applied_aura: Option<SmartScriptAppliedAuraLikeCpp> = None;
    let mut damage_broken_slots: Vec<u8> = Vec::new();
    let mut target_health_after: Option<u64> = None;
    let mut target_values_update: Option<Vec<u8>> = None;
    let mut heal_target_log = None;
    let mut lethal_player_victim = false;

    if effective_target_guid.is_player() {
        if let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id)
            && let Some(player) = managed
                .map_mut()
                .get_typed_player_mut(effective_target_guid)
            && player.unit().is_alive()
        {
            if damage_raw > 0 {
                let stats = *player.effective_combat_stats_like_cpp();
                damage_res = apply_creature_spell_damage_mitigation_like_cpp(
                    player.unit_mut(),
                    stats.armor,
                    stats.resistances,
                    caster_level,
                    school_mask_u32,
                    mechanic_mask,
                    ignore_dmg_taken_mods,
                    damage_raw,
                );
                let cur_hp = player.unit().data().health;
                let final_dmg = u64::from(damage_res.final_damage);
                damage_overkill = final_dmg.saturating_sub(cur_hp).min(u64::from(u32::MAX)) as u32;
                if final_dmg >= cur_hp && cur_hp > 0 {
                    damage_applied = cur_hp.min(u64::from(u32::MAX)) as u32;
                    lethal_player_victim = true;
                    if pending_deaths.is_none() {
                        // Synchronous unit-test path without an async native-death callback:
                        // transition cleanly to `DeathState::JustDied` at 0 HP so the player
                        // never remains alive with 0 HP.
                        player.unit_mut().set_health(0);
                        player.unit_mut().set_death_state(DeathState::JustDied);
                        target_health_after = Some(0);
                    }
                } else if final_dmg > 0 {
                    let next = cur_hp.saturating_sub(final_dmg);
                    damage_applied = final_dmg.min(u64::from(u32::MAX)) as u32;
                    player.unit_mut().set_health(next);
                    target_health_after = Some(next);
                }
                if !lethal_player_victim && (final_dmg > 0 || damage_res.absorbed > 0) {
                    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
                    let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                        player.unit_mut(),
                        true,
                        Some(spell_store),
                        config.difficulty_store.as_deref(),
                        None,
                        difficulty_id,
                        Some(spell_id),
                        true,
                        final_dmg > 0,
                        true,
                        now_ms,
                    );
                    if !broken.is_empty() {
                        damage_broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                        sync_unit_cc_flags_from_auras_like_cpp(player.unit_mut());
                    }
                }
            }
            if heal_raw > 0 && !lethal_player_victim && player.unit().is_alive() {
                let cur_hp = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur_hp.saturating_add(u64::from(heal_raw)).min(max_hp);
                heal_applied = (next - cur_hp).min(u64::from(u32::MAX)) as u32;
                player.unit_mut().set_health(next);
                target_health_after = Some(next);
                heal_target_log = Some(unit_combat_log_data_for_player_like_cpp(player));
            }
            if !aura_effects.is_empty() && !lethal_player_victim && player.unit().is_alive() {
                let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
                let dr = wow_world_spell::resolve_and_advance_diminishing_on_unit_like_cpp(
                    &mut player.unit_mut().subsystems_mut().auras,
                    true,
                    0,
                    false,
                    &effective_spell,
                    aura_duration_ms,
                    now_ms,
                    difficulty_id,
                    config.difficulty_store.as_deref(),
                    None,
                );
                if !dr.immune && dr.duration_ms != 0 {
                    applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                        &mut player.unit_mut().subsystems_mut().auras,
                        caster_guid,
                        effective_target_guid,
                        cast_id,
                        spell_id,
                        difficulty_id,
                        u16::from(caster_level),
                        dr.duration_ms,
                        aura_is_positive,
                        &aura_effects,
                    );
                    if dr.group != wow_entities::DIMINISHING_NONE {
                        player
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .apply_diminishing_aura(dr.group, true, now_ms);
                    }
                    sync_unit_cc_flags_from_auras_like_cpp(player.unit_mut());
                }
            }
        }
        // Admit lethal native player death BEFORE zeroing HP when running under the
        // async `native_combat.rs` loop (which awaits `MapPlayerCombatCall::NativeDeath`
        // strictly outside the `MapManager` lock).
        if lethal_player_victim && let Some(deaths) = pending_deaths.as_deref_mut() {
            deaths.push(admit_map_player_death(
                manager,
                MapKey::new(u32::from(map_id), instance_id),
                effective_target_guid,
                caster_guid,
                true,
            ));
        }
    } else if effective_target_guid.is_any_type_creature()
        && let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id)
        && let Some(creature) = managed
            .map_mut()
            .get_typed_creature_mut(effective_target_guid)
        && creature.is_alive()
    {
        if damage_raw > 0 {
            let armor = creature.combat_log_stats_like_cpp().armor;
            damage_res = apply_creature_spell_damage_mitigation_like_cpp(
                creature.unit_mut(),
                armor,
                [0; 7],
                caster_level,
                school_mask_u32,
                mechanic_mask,
                ignore_dmg_taken_mods,
                damage_raw,
            );
            let cur_hp = creature.current_health();
            let final_dmg = damage_res.final_damage;
            damage_overkill = u64::from(final_dmg)
                .saturating_sub(cur_hp)
                .min(u64::from(u32::MAX)) as u32;
            let died = if final_dmg > 0 {
                creature.take_damage_before_death_state_like_cpp(final_dmg)
            } else {
                false
            };
            let after_hp = creature.current_health();
            damage_applied = cur_hp.saturating_sub(after_hp).min(u64::from(u32::MAX)) as u32;
            if died {
                creature.unit_mut().set_death_state(DeathState::JustDied);
                creature.combat_stop();
            } else if final_dmg > 0 || damage_res.absorbed > 0 {
                let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
                let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                    creature.unit_mut(),
                    false,
                    Some(spell_store),
                    config.difficulty_store.as_deref(),
                    None,
                    difficulty_id,
                    Some(spell_id),
                    true,
                    final_dmg > 0,
                    true,
                    now_ms,
                );
                if !broken.is_empty() {
                    damage_broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                    sync_unit_cc_flags_from_auras_like_cpp(creature.unit_mut());
                }
            }
            target_values_update = unit_values_update_to_update_object(
                effective_target_guid,
                map_id,
                &creature.unit().values_update(),
            )
            .map(|pkt| pkt.to_bytes());
        }
        let is_totem_target = creature.is_totem_unit_type_like_cpp();
        if heal_raw > 0
            && creature.is_alive()
            && !(is_totem_target
                && effective_spell.effects().iter().any(|e| {
                    e.effect == spell_effect_types::SPELL_EFFECT_HEAL
                        && wow_world_spell::totem_is_immuned_to_spell_effect_like_cpp(
                            &effective_spell,
                            e,
                        )
                }))
        {
            let cur_hp = creature.current_health();
            let max_hp = creature.max_health();
            let next = cur_hp.saturating_add(u64::from(heal_raw)).min(max_hp);
            heal_applied = (next - cur_hp).min(u64::from(u32::MAX)) as u32;
            creature.unit_mut().set_health(next);
            heal_target_log = Some(unit_combat_log_data_for_creature_like_cpp(creature));
            target_values_update = unit_values_update_to_update_object(
                effective_target_guid,
                map_id,
                &creature.unit().values_update(),
            )
            .map(|pkt| pkt.to_bytes());
        }
        let totem_aura_immune = is_totem_target
            && effective_spell
                .effects()
                .iter()
                .filter(|e| e.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA)
                .all(|e| {
                    wow_world_spell::totem_is_immuned_to_spell_effect_like_cpp(&effective_spell, e)
                });
        if !aura_effects.is_empty() && creature.is_alive() && !totem_aura_immune {
            applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                &mut creature.unit_mut().subsystems_mut().auras,
                caster_guid,
                effective_target_guid,
                cast_id,
                spell_id,
                difficulty_id,
                u16::from(caster_level),
                aura_duration_ms,
                aura_is_positive,
                &aura_effects,
            );
            sync_unit_cc_flags_from_auras_like_cpp(creature.unit_mut());
        }
    }

    if applied_aura.is_some()
        && let Some(store) = script_store
        && let Some(managed) = manager.find_map(u32::from(map_id), instance_id)
    {
        use wow_world_spell::spell_scripts::{
            AuraHookKindLikeCpp as Hk, run_map_aura_lifecycle_hook_like_cpp,
        };
        for &(eff_idx, _, amt, _) in &aura_effects {
            for hk in [Hk::OnEffectApply, Hk::AfterEffectApply] {
                let out = run_map_aura_lifecycle_hook_like_cpp(
                    managed.map(),
                    map_id,
                    Some(store),
                    hk,
                    spell_id,
                    eff_idx.min(u32::from(u8::MAX)) as u8,
                    caster_guid,
                    effective_target_guid,
                    amt,
                    1,
                    0,
                );
                script_actions.extend(out.actions);
            }
        }
    }
    if !script_actions.is_empty() {
        let _ = wow_world_spell::spell_scripts::flush_script_actions_for_creature_map_like_cpp(
            manager,
            map_id,
            instance_id,
            script_actions,
        );
    }

    // Emit follow-up combat log, aura, and health update packets onto `plan`.
    if !damage_broken_slots.is_empty() {
        let clear_pkt = wow_packet::packets::misc::AuraUpdate {
            unit_guid: effective_target_guid,
            update_all: false,
            auras: damage_broken_slots
                .into_iter()
                .map(|slot| AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                })
                .collect(),
        };
        push_nearby_spell_effect_event_like_cpp(
            plan,
            effective_target_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            clear_pkt.to_bytes(),
        );
    }
    if damage_raw > 0 {
        let dmg_pkt = SpellNonMeleeDamageLog {
            target: effective_target_guid,
            caster: caster_guid,
            cast_id,
            spell_id,
            visual_id: spell_x_spell_visual_id as i32,
            damage: damage_res.final_damage.min(i32::MAX as u32) as i32,
            original_damage: damage_res.original_damage.min(i32::MAX as u32) as i32,
            overkill: if damage_overkill > 0 {
                damage_overkill.min(i32::MAX as u32) as i32
            } else {
                -1
            },
            school_mask,
            absorbed: damage_res.absorbed.min(i32::MAX as u32) as i32,
            resisted: damage_res.resisted.min(i32::MAX as u32) as i32,
            shield_block: 0,
            periodic: false,
            flags: 0,
        };
        push_nearby_spell_effect_event_like_cpp(
            plan,
            caster_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            dmg_pkt.to_bytes(),
        );
        if damage_applied > 0 {
            damaged_targets.push(CreatureSmartDamagedTargetEventLikeCpp {
                map_id,
                instance_id,
                attacker_guid: caster_guid,
                victim_guid: effective_target_guid,
                damage: damage_applied,
            });
        }
    }
    if heal_raw > 0 {
        let heal_pkt = SpellHealLog {
            target: effective_target_guid,
            caster: caster_guid,
            spell_id,
            health: heal_raw.min(i32::MAX as u32) as i32,
            original_heal: heal_raw.min(i32::MAX as u32) as i32,
            over_heal: heal_raw.saturating_sub(heal_applied).min(i32::MAX as u32) as i32,
            absorbed: 0,
            crit: false,
        };
        let bytes = if let Some(log_data) = heal_target_log.as_ref() {
            heal_pkt.to_full_log_bytes_like_cpp(log_data)
        } else {
            heal_pkt.to_bytes()
        };
        push_nearby_spell_effect_event_like_cpp(
            plan,
            caster_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            bytes,
        );
    }
    if let Some(health_after) = target_health_after {
        plan.events.push(RuntimeEvent {
            source_guid: effective_target_guid,
            recipients: RecipientRule::ExplicitPlayer(effective_target_guid),
            packet_bytes: HealthUpdate {
                guid: effective_target_guid,
                health: health_after.min(i64::MAX as u64) as i64,
            }
            .to_bytes(),
        });
    }
    if let Some(update_bytes) = target_values_update {
        push_nearby_spell_effect_event_like_cpp(
            plan,
            effective_target_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            update_bytes,
        );
    }
    if let Some(aura) = applied_aura {
        let aura_pkt = AuraUpdate {
            unit_guid: aura.target_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot: aura.slot,
                aura_data: Some(AuraDataInfoLikeCpp {
                    cast_id,
                    spell_id,
                    spell_visual_id: spell_x_spell_visual_id as i32,
                    flags: aura.aura_flags,
                    active_flags: aura.effect_mask,
                    caster_guid,
                    cast_level: aura.cast_level,
                    applications: aura.stack_count,
                    duration_ms: (aura.duration_ms >= 0).then_some(aura.duration_ms),
                    remaining_ms: (aura.duration_ms >= 0).then_some(aura.duration_ms),
                    points: aura.points,
                }),
            }],
        };
        push_nearby_spell_effect_event_like_cpp(
            plan,
            aura.target_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            aura_pkt.to_bytes(),
        );
    }
}

/// Resolve C++ `SpellDuration.db2` duration in ms (`-1` when absent or permanent).
#[must_use]
pub(crate) fn resolve_aura_duration_ms_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> i32 {
    spell_store
        .and_then(|s| {
            s.duration_index_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        })
        .filter(|&idx| idx != 0)
        .and_then(|idx| spell_duration_store.and_then(|ds| ds.get(u32::from(idx))))
        .map_or(-1, |entry| entry.duration)
}
