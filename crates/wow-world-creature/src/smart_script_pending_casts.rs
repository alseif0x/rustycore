// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Deferred SmartAI and boss encounter spell cast execution on canonical map
//! entities, split from `smart_script_world_actions.rs` (`L7` / `L15`).

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_constants::DeathState;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_data::{DifficultyStore, SpellDurationStore, SpellStore};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraCastProvenanceLikeCpp, AuraSubsystem, PhaseShift,
    RepresentedAuraEffectAmountLikeCpp,
};
use wow_map::MapManager;
use wow_packet::packets::spell::SpellCastLogData;
use wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;
use wow_world_entities::creature_spell_publication::{
    unit_combat_log_data_for_creature_like_cpp, unit_combat_log_data_for_player_like_cpp,
};
use wow_world_spell::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp;

pub use crate::smart_script_cast_dispatch::append_executed_smart_cast_deliveries_like_cpp;
use crate::smart_script_runtime::SmartScriptPendingCastLikeCpp;

static NEXT_SMART_CAST_GUID_COUNTER: AtomicI64 = AtomicI64::new(1);

pub(crate) fn next_smart_cast_guid_like_cpp(
    realm_id: u16,
    map_id: u16,
    spell_id: i32,
) -> ObjectGuid {
    let counter = NEXT_SMART_CAST_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
    represented_spell_cast_guid_for_map_like_cpp(realm_id, map_id, spell_id, counter)
}

/// C++ `CAST_FLAG_PENDING` (`SpellDefines.h`), matching `Spell::SendSpellStart`.
pub(crate) const SMART_CAST_START_FLAGS_LIKE_CPP: u32 = 0x0000_0002;
/// C++ `CAST_FLAG_UNKNOWN_9` (`SpellDefines.h`), matching `creature_ai_spell_go_cast_flags_like_cpp`.
pub(crate) const SMART_CAST_GO_FLAGS_LIKE_CPP: u32 = 0x0000_0100;
/// C++ `SpellAuraDefines.h` `AURA_FLAGS` bits matching `aura_state.rs`.
const AFLAG_NOCASTER_LIKE_CPP: u32 = 0x0000_0001;
const AFLAG_DURATION_LIKE_CPP: u32 = 0x0000_0004;
const AFLAG_SCALABLE_LIKE_CPP: u32 = 0x0000_0008;
const AFLAG_NEGATIVE_LIKE_CPP: u32 = 0x0000_0010;
const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;
/// C++ `SPELL_SCHOOL_MASK_NORMAL` (`SharedDefines.h:329`).
const SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP: u8 = 0x01;

/// Canonical runtime aura application recorded by `execute_smart_pending_casts_like_cpp`
/// for `SMSG_AURA_UPDATE` broadcast outside `MapManager` lock (`SpellAuras.cpp:69-161, 229-304`).
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptAppliedAuraLikeCpp {
    pub target_guid: ObjectGuid,
    pub slot: u8,
    pub cast_level: u16,
    pub aura_flags: u16,
    pub effect_mask: u32,
    pub duration_ms: i32,
    pub stack_count: u8,
    pub points: Vec<f32>,
}

/// Outcome of executing one `SmartScriptPendingCastLikeCpp` entry on the canonical map.
#[derive(Debug, Clone, PartialEq)]
pub struct SmartScriptExecutedCastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub cast_id: ObjectGuid,
    pub spell_id: u32,
    pub hit_result: CreatureSpellTargetHitResultLikeCpp,
    pub damage_applied: u32,
    pub damage_raw: u32,
    pub damage_overkill: u32,
    pub damage_absorbed: u32,
    pub damage_resisted: u32,
    pub reflected_damage_applied: u32,
    pub reflected_damage_raw: u32,
    pub reflected_damage_overkill: u32,
    pub reflected_applied_aura: Option<SmartScriptAppliedAuraLikeCpp>,
    pub target_killed: bool,
    pub school_mask: u8,
    pub heal_applied: u32,
    pub heal_raw: u32,
    pub heal_overheal: u32,
    pub caster_position: Position,
    pub caster_phase: PhaseShift,
    pub cast_time_ms: u32,
    pub visibility_range: f32,
    pub map_difficulty_id: u8,
    pub caster_log_data: SpellCastLogData,
    pub target_log_data: Option<SpellCastLogData>,
    pub applied_aura: Option<SmartScriptAppliedAuraLikeCpp>,
    /// Effect indices carrying `SPELL_EFFECT_DUMMY` (`3`) or `SPELL_EFFECT_SCRIPT_EFFECT` (`77`)
    /// for C++ `Map::ScriptsStart(sSpellScripts, spellId | (effIndex << 24), caster, target)`
    /// (`SpellEffects.cpp:573, 3137`).
    pub triggered_spell_script_effects: Vec<u8>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_cast_aura_to_unit_state_like_cpp(
    auras: &mut AuraSubsystem,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    cast_level: u16,
    duration_ms: i32,
    is_positive: bool,
    aura_effects: &[(u32, i32, i32, i32)],
) -> Option<SmartScriptAppliedAuraLikeCpp> {
    if aura_effects.is_empty() {
        return None;
    }
    let spell_id_u32 = u32::try_from(spell_id).ok();
    let existing_slot = auras
        .runtime_applications_like_cpp()
        .iter()
        .find(|(_, app)| app.spell_id == spell_id && app.caster_guid == caster_guid)
        .map(|(&slot, _)| slot)
        .or_else(|| {
            spell_id_u32.and_then(|id| {
                auras
                    .visible_auras
                    .iter()
                    .find(|(_, aura_ref)| {
                        aura_ref.spell_id == id && aura_ref.caster_guid == caster_guid
                    })
                    .map(|(&slot, _)| slot)
            })
        });
    let slot = match existing_slot {
        Some(s) => s,
        None => (0u8..=254).find(|s| {
            !auras.runtime_applications_like_cpp().contains_key(s)
                && !auras.visible_auras.contains_key(s)
        })?,
    };
    let prior_provenance = auras.aura_cast_provenance_like_cpp(slot);
    let mut effect_mask = 0u32;
    let mut represented_effect_amounts = Vec::with_capacity(aura_effects.len());
    let mut points = Vec::with_capacity(aura_effects.len());
    let mut has_nonzero_points = false;
    for &(eff_idx, _, base_points, _) in aura_effects {
        if eff_idx < 32 {
            effect_mask |= 1u32 << eff_idx;
            represented_effect_amounts.push(RepresentedAuraEffectAmountLikeCpp {
                effect_index: eff_idx as u8,
                amount: base_points,
            });
            if base_points != 0 {
                has_nonzero_points = true;
            }
            points.push(base_points as f32);
        }
    }
    if effect_mask == 0 {
        return None;
    }
    let mut flags = if is_positive {
        AFLAG_POSITIVE_LIKE_CPP
    } else {
        AFLAG_NEGATIVE_LIKE_CPP
    };
    if target_guid == caster_guid {
        flags |= AFLAG_NOCASTER_LIKE_CPP;
    }
    if duration_ms >= 0 {
        flags |= AFLAG_DURATION_LIKE_CPP;
    }
    if has_nonzero_points {
        flags |= AFLAG_SCALABLE_LIKE_CPP;
    }
    let (first_amount, first_misc) = aura_effects
        .first()
        .map_or((0, None), |&(_, _, amt, misc)| (amt, Some(misc)));
    let app = AuraApplicationLikeCpp {
        spell_id,
        difficulty_id,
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
        represented_amount: first_amount,
        represented_effect_amounts,
        represented_misc_value: first_misc,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };
    auras.insert_runtime_application_like_cpp(app);
    // Preserve/establish canonical cast provenance on the slot so subsequent
    // `SMSG_AURA_UPDATE` full snapshots (e.g. creature visibility creation after
    // addon + SmartAI respawn cast) never publish an empty `CastID` or zeroed
    // `SpellXSpellVisualID`.
    auras.set_aura_cast_provenance_like_cpp(
        slot,
        AuraCastProvenanceLikeCpp {
            cast_id: if cast_id.is_empty() {
                prior_provenance.cast_id
            } else {
                cast_id
            },
            spell_visual_id: prior_provenance.spell_visual_id,
            caster_level: Some(cast_level.min(u16::from(u8::MAX)) as u8),
        },
    );
    for &(eff_idx, aura_type, base_points, misc1) in aura_effects {
        if eff_idx < 32 {
            let applied_ref =
                AppliedAuraRef::new(spell_id as u32, caster_guid, slot, 1u32 << eff_idx);
            auras.register_applied_aura_effect_like_cpp(applied_ref, aura_type, base_points, misc1);
        }
    }
    Some(SmartScriptAppliedAuraLikeCpp {
        target_guid,
        slot,
        cast_level,
        aura_flags: flags as u16,
        effect_mask,
        duration_ms,
        stack_count: 1,
        points: if has_nonzero_points {
            points
        } else {
            Vec::new()
        },
    })
}

/// C++ `SMARTCAST_TRIGGERED` (`SmartScriptMgr.h:1613`): bypasses creature cooldown & GCD gates.
const SMARTCAST_TRIGGERED_LIKE_CPP: u32 = 0x02;

/// Execute queued `SmartScriptPendingCastLikeCpp` spells against canonical map
/// creatures/players using `SpellStore` base effects (`SPELL_EFFECT_SCHOOL_DAMAGE`,
/// `SPELL_EFFECT_HEAL`, and `SPELL_EFFECT_APPLY_AURA` `6`), enforcing per-spell/category
/// cooldowns for all creatures and GCD strictly for controlled/charmed creatures
/// (`Spell.cpp:6713-6721, 8834-8858`).
pub fn execute_smart_pending_casts_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    execute_smart_pending_casts_at_ms_like_cpp(
        map_guard,
        pending_casts,
        spell_store,
        spell_duration_store,
        difficulty_store,
        wow_world_core::session::unix_now_ms_like_cpp(),
    )
}

/// Deterministic-clock sibling of [`execute_smart_pending_casts_like_cpp`] taking `now_ms`.
pub fn execute_smart_pending_casts_at_ms_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
    now_ms: u64,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    execute_smart_pending_casts_with_targeting_like_cpp(
        map_guard,
        pending_casts,
        spell_store,
        spell_duration_store,
        difficulty_store,
        None,
        None,
        None,
        now_ms,
    )
}

/// Full targeting sibling of [`execute_smart_pending_casts_at_ms_like_cpp`] supporting
/// DB2 `SpellRadiusStore`, `SpellTargetRestrictionsStore`, and `FactionTemplateStore`
/// for creature/boss AoE and cone casts (`Spell.cpp:1287-1469`).
#[allow(clippy::too_many_arguments)]
pub fn execute_smart_pending_casts_with_targeting_like_cpp(
    map_guard: &mut MapManager,
    pending_casts: &[SmartScriptPendingCastLikeCpp],
    spell_store: Option<&SpellStore>,
    spell_duration_store: Option<&SpellDurationStore>,
    difficulty_store: Option<&DifficultyStore>,
    spell_radius_store: Option<&wow_data::SpellRadiusStore>,
    spell_target_restrictions_store: Option<&wow_data::SpellTargetRestrictionsStore>,
    faction_template_store: Option<&wow_data::progression_rewards::FactionTemplateStore>,
    now_ms: u64,
) -> Vec<SmartScriptExecutedCastLikeCpp> {
    let mut executed = Vec::new();
    for cast in pending_casts {
        if cast.spell_id == 0 {
            continue;
        }
        let Some(map_entry) = map_guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
        else {
            continue;
        };
        let map_difficulty_id = map_entry.difficulty() as u8;
        let spell_info = spell_store.and_then(|s| s.get(cast.spell_id as i32));
        let is_triggered = (cast.cast_flags & SMARTCAST_TRIGGERED_LIKE_CPP) != 0;
        let (gcd_ms, recovery_ms, category_recovery_ms) = spell_store
            .and_then(|s| {
                s.cooldown_components_at_difficulty_like_cpp(
                    cast.spell_id as i32,
                    map_difficulty_id,
                    difficulty_store,
                )
                .ok()
            })
            .unwrap_or_else(|| {
                spell_info.map_or((0, 0, 0), |info| {
                    (info.cooldown_ms, info.recovery_time_ms, 0)
                })
            });
        let category_id = spell_store
            .and_then(|s| {
                s.category_id_at_difficulty(cast.spell_id, map_difficulty_id, difficulty_store)
                    .ok()
            })
            .unwrap_or(0);
        let start_recovery_category = spell_store
            .and_then(|s| {
                s.start_recovery_category_at_difficulty_like_cpp(
                    cast.spell_id,
                    map_difficulty_id,
                    difficulty_store,
                )
                .ok()
            })
            .unwrap_or(0);
        let Some((
            caster_alive,
            caster_ready,
            can_have_gcd,
            caster_level,
            current_victim,
            caster_position,
            caster_phase,
            visibility_range,
            caster_log_data,
        )) = crate::smart_script_cast_dispatch::resolve_smart_cast_caster_like_cpp(
            map_entry.map(),
            cast.caster_guid,
            cast.spell_id,
            is_triggered,
            category_id,
            start_recovery_category,
            now_ms,
            spell_info,
        )
        else {
            continue;
        };
        if !caster_alive || !caster_ready {
            continue;
        }
        if !is_triggered
            && (recovery_ms > 0
                || category_recovery_ms > 0
                || (can_have_gcd && gcd_ms > 0 && start_recovery_category != 0))
        {
            crate::smart_script_cast_dispatch::record_smart_cast_cooldowns_like_cpp(
                map_entry.map_mut(),
                cast.caster_guid,
                cast.spell_id,
                now_ms,
                recovery_ms,
                category_id,
                category_recovery_ms,
                can_have_gcd,
                gcd_ms,
                start_recovery_category,
            );
        }
        let target_guid = if cast.self_cast {
            cast.caster_guid
        } else if cast.invoker_cast {
            cast.invoker_guid
                .or(current_victim)
                .unwrap_or(cast.caster_guid)
        } else {
            current_victim
                .or(cast.invoker_guid)
                .unwrap_or(cast.caster_guid)
        };
        if cast.caster_guid.is_game_object()
            && !(target_guid.is_creature() || target_guid.is_player())
        {
            // C++ `SmartScript::ProcessAction(SMART_ACTION_CAST)` (`SmartScript.cpp:582`):
            // GameObject casts require a Unit target (`IsUnit(target)`).
            continue;
        }

        let (weapon_min_dmg, weapon_max_dmg) = map_entry
            .map()
            .get_typed_creature(cast.caster_guid)
            .map_or((0, 0), |c| {
                (c.ai_ownership().min_damage, c.ai_ownership().max_damage)
            });
        let mut damage_amt = 0u32;
        let mut heal_amt = 0u32;
        let mut cast_time_ms = 0u32;
        let mut mechanic_mask = 0u32;
        let mut has_only_damage_effects = false;
        let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
        let mut triggered_spell_script_effects: Vec<u8> = Vec::new();
        if let Some(info) = spell_info {
            cast_time_ms = info.cast_time_ms.max(0) as u32;
            let mut active_count = 0usize;
            let mut damage_effect_count = 0usize;
            for eff in info.effects() {
                if eff.effect != 0 && !spell_effect_types::is_cpp_null_or_unused_noop(eff.effect) {
                    active_count += 1;
                }
                if let Ok(mech) = u32::try_from(eff.effect_mechanic)
                    && mech > 0
                    && mech < 32
                {
                    mechanic_mask |= 1u32 << mech;
                }
                match eff.effect {
                    spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
                    | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
                    | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                        damage_effect_count += 1;
                        let val = crate::creature_spell_effects::calc_creature_spell_effect_value_like_cpp(
                            eff,
                            weapon_min_dmg,
                            weapon_max_dmg,
                        );
                        if val > 0 {
                            damage_amt = damage_amt.saturating_add(val as u32);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_HEAL
                    | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                        let val = crate::creature_spell_effects::calc_creature_spell_effect_value_like_cpp(
                            eff, 0, 0,
                        );
                        if val > 0 {
                            heal_amt = heal_amt.saturating_add(val as u32);
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                        let val = crate::creature_spell_effects::calc_creature_spell_effect_value_like_cpp(
                            eff, 0, 0,
                        );
                        aura_effects.push((
                            eff.effect_index,
                            eff.effect_aura,
                            val,
                            eff.effect_misc_value_1,
                        ));
                    }
                    spell_effect_types::SPELL_EFFECT_DUMMY
                    | spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT => {
                        if let Ok(idx) = u8::try_from(eff.effect_index) {
                            triggered_spell_script_effects.push(idx);
                        }
                    }
                    _ => {}
                }
            }
            has_only_damage_effects = active_count > 0 && active_count == damage_effect_count;
        }
        let school_mask = spell_store
            .and_then(|s| {
                s.school_mask_for_difficulty_like_cpp(
                    cast.spell_id as i32,
                    map_difficulty_id,
                    difficulty_store,
                )
            })
            .filter(|&mask| mask != 0)
            .unwrap_or(SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP);
        let school_mask_u32 = u32::from(school_mask);
        let ignore_dmg_taken_mods = spell_store.is_some_and(|s| {
            s.has_attribute_for_difficulty_like_cpp(
                cast.spell_id as i32,
                map_difficulty_id,
                difficulty_store,
                4,
                wow_data::spell::attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS,
            )
        });
        let aura_duration_ms = if aura_effects.is_empty() {
            -1
        } else {
            crate::creature_spell_effects::resolve_aura_duration_ms_like_cpp(
                cast.spell_id as i32,
                map_difficulty_id,
                spell_store,
                spell_duration_store,
                difficulty_store,
            )
        };
        let cast_id = next_smart_cast_guid_like_cpp(
            cast.caster_guid.realm_id(),
            cast.map_id,
            cast.spell_id as i32,
        );
        let resolved_targets =
            crate::creature_spell_area_targets::resolve_creature_smart_cast_targets_like_cpp(
                map_entry.map(),
                cast.caster_guid,
                caster_position,
                target_guid,
                spell_info,
                cast.spell_id,
                map_difficulty_id,
                spell_store,
                difficulty_store,
                spell_radius_store,
                spell_target_restrictions_store,
                faction_template_store,
            );
        let caster_level_u8 = caster_level.clamp(1, u16::from(u8::MAX)) as u8;
        for target_guid in resolved_targets {
            let aura_is_positive = if let Some(info) = spell_info {
                target_guid == cast.caster_guid
                    || (damage_amt == 0
                        && (heal_amt > 0 || wow_data::represented_spell_is_positive_like_cpp(info)))
            } else {
                target_guid == cast.caster_guid || (damage_amt == 0 && heal_amt > 0)
            };
            let is_hostile_external = target_guid != cast.caster_guid
                && (damage_amt > 0 || (!aura_effects.is_empty() && !aura_is_positive));

            let mut hit_result = CreatureSpellTargetHitResultLikeCpp::Hit;
            let mut consumed_reflect_aura = false;
            let mut damage_applied = 0u32;
            let mut damage_final = 0u32;
            let mut damage_overkill = 0u32;
            let mut damage_absorbed = 0u32;
            let mut damage_resisted = 0u32;
            let mut reflected_damage_applied = 0u32;
            let mut reflected_damage_raw = 0u32;
            let mut reflected_damage_overkill = 0u32;
            let mut reflected_applied_aura = None;
            let mut target_killed = false;
            let mut heal_applied = 0u32;
            let mut applied_aura = None;
            let mut target_log_data = None;
            if target_guid.is_creature() {
                let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |target| {
                    if !target.is_alive() {
                        return;
                    }
                    if is_hostile_external {
                        let (res, used_reflect) =
                            crate::creature_spell_effects::evaluate_smart_cast_hit_result_like_cpp(
                                i32::from(caster_level),
                                caster_position,
                                target.unit(),
                                false,
                                None,
                                cast.spell_id as i32,
                                map_difficulty_id,
                                school_mask_u32,
                                has_only_damage_effects,
                                spell_store,
                                difficulty_store,
                            );
                        hit_result = res;
                        consumed_reflect_aura = used_reflect;
                        if consumed_reflect_aura
                            && matches!(
                                hit_result,
                                CreatureSpellTargetHitResultLikeCpp::Reflect
                                    | CreatureSpellTargetHitResultLikeCpp::Deflect
                            )
                        {
                            let _ = target
                                .unit_mut()
                                .subsystems_mut()
                                .auras
                                .consume_one_spell_reflect_charge_like_cpp(school_mask_u32);
                        }
                    }
                    if hit_result == CreatureSpellTargetHitResultLikeCpp::Hit {
                        if damage_amt > 0 {
                            let armor = target.combat_log_stats_like_cpp().armor;
                            let res = crate::creature_spell_effects::apply_creature_spell_damage_mitigation_like_cpp(
                                target.unit_mut(),
                                armor,
                                [0; 7],
                                caster_level_u8,
                                school_mask_u32,
                                mechanic_mask,
                                ignore_dmg_taken_mods,
                                damage_amt,
                            );
                            damage_final = res.final_damage;
                            damage_absorbed = res.absorbed;
                            damage_resisted = res.resisted;
                            let cur = target.current_health();
                            let next = cur.saturating_sub(u64::from(res.final_damage));
                            damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                            damage_overkill = u64::from(res.final_damage)
                                .saturating_sub(cur)
                                .min(u64::from(u32::MAX)) as u32;
                            target.unit_mut().set_health(next);
                            if next == 0 {
                                target_killed = true;
                                target.unit_mut().set_death_state(DeathState::JustDied);
                                target.combat_stop();
                            }
                        }
                        if heal_amt > 0 && target.is_alive() {
                            let cur = target.current_health();
                            let max_hp = target.max_health();
                            let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                            heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                            target.unit_mut().set_health(next);
                        }
                        if !aura_effects.is_empty() && target.is_alive() {
                            applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                                &mut target.unit_mut().subsystems_mut().auras,
                                cast.caster_guid,
                                target_guid,
                                cast_id,
                                cast.spell_id as i32,
                                map_difficulty_id,
                                caster_level,
                                aura_duration_ms,
                                aura_is_positive,
                                &aura_effects,
                            );
                            crate::creature_spell_effects::sync_unit_cc_flags_from_auras_like_cpp(
                                target.unit_mut(),
                            );
                        }
                    }
                    target_log_data = Some(unit_combat_log_data_for_creature_like_cpp(target));
                });
            } else if target_guid.is_player()
                && let Some(player) = map_entry.map_mut().get_typed_player_mut(target_guid)
                && player.unit().is_alive()
            {
                if is_hostile_external {
                    let stats = *player.effective_combat_stats_like_cpp();
                    let (res, used_reflect) =
                        crate::creature_spell_effects::evaluate_smart_cast_hit_result_like_cpp(
                            i32::from(caster_level),
                            caster_position,
                            player.unit(),
                            true,
                            Some(stats),
                            cast.spell_id as i32,
                            map_difficulty_id,
                            school_mask_u32,
                            has_only_damage_effects,
                            spell_store,
                            difficulty_store,
                        );
                    hit_result = res;
                    consumed_reflect_aura = used_reflect;
                    if consumed_reflect_aura
                        && matches!(
                            hit_result,
                            CreatureSpellTargetHitResultLikeCpp::Reflect
                                | CreatureSpellTargetHitResultLikeCpp::Deflect
                        )
                    {
                        let _ = player
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .consume_one_spell_reflect_charge_like_cpp(school_mask_u32);
                    }
                }
                if hit_result == CreatureSpellTargetHitResultLikeCpp::Hit {
                    if damage_amt > 0 {
                        let stats = *player.effective_combat_stats_like_cpp();
                        let res = crate::creature_spell_effects::apply_creature_spell_damage_mitigation_like_cpp(
                        player.unit_mut(),
                        stats.armor,
                        stats.resistances,
                        caster_level_u8,
                        school_mask_u32,
                        mechanic_mask,
                        ignore_dmg_taken_mods,
                        damage_amt,
                    );
                        damage_final = res.final_damage;
                        damage_absorbed = res.absorbed;
                        damage_resisted = res.resisted;
                        let cur = player.unit().data().health;
                        let next = cur.saturating_sub(u64::from(res.final_damage));
                        damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                        damage_overkill = u64::from(res.final_damage)
                            .saturating_sub(cur)
                            .min(u64::from(u32::MAX))
                            as u32;
                        player.unit_mut().set_health(next);
                        if next == 0 && cur > 0 {
                            // Lethal SmartAI / BossAI cast: transition player cleanly to
                            // `DeathState::JustDied` instead of leaving them alive at 0 HP.
                            target_killed = true;
                            player.unit_mut().set_death_state(DeathState::JustDied);
                        }
                    }
                    if heal_amt > 0 && player.unit().is_alive() {
                        let cur = player.unit().data().health;
                        let max_hp = player.unit().data().max_health;
                        let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                        heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                        player.unit_mut().set_health(next);
                    }
                    if !aura_effects.is_empty() && player.unit().is_alive() {
                        applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                            &mut player.unit_mut().subsystems_mut().auras,
                            cast.caster_guid,
                            target_guid,
                            cast_id,
                            cast.spell_id as i32,
                            map_difficulty_id,
                            caster_level,
                            aura_duration_ms,
                            aura_is_positive,
                            &aura_effects,
                        );
                        crate::creature_spell_effects::sync_unit_cc_flags_from_auras_like_cpp(
                            player.unit_mut(),
                        );
                    }
                }
                target_log_data = Some(unit_combat_log_data_for_player_like_cpp(player));
            }

            // Spell Reflection return (`Spell.cpp:2480-2494, 2703-2708`): execute reflected
            // damage & negative aura back onto the casting creature (`canReflect = false`).
            if hit_result == CreatureSpellTargetHitResultLikeCpp::Reflect
                && cast.caster_guid.is_any_type_creature()
            {
                let _ = map_entry
                .map_mut()
                .with_creature_mut_like_cpp(cast.caster_guid, |caster| {
                    if !caster.is_alive() {
                        return;
                    }
                    let reflect_hit = crate::creature_spell_effects::evaluate_reflected_spell_hit_on_creature_like_cpp(
                        caster,
                        cast.spell_id as i32,
                        map_difficulty_id,
                        spell_store,
                        difficulty_store,
                    );
                    if reflect_hit != CreatureSpellTargetHitResultLikeCpp::Hit {
                        return;
                    }
                    if damage_amt > 0 {
                        let armor = caster.combat_log_stats_like_cpp().armor;
                        let res = crate::creature_spell_effects::apply_creature_spell_damage_mitigation_like_cpp(
                            caster.unit_mut(),
                            armor,
                            [0; 7],
                            caster_level_u8,
                            school_mask_u32,
                            mechanic_mask,
                            ignore_dmg_taken_mods,
                            damage_amt,
                        );
                        reflected_damage_raw = res.final_damage;
                        let cur = caster.current_health();
                        let next = cur.saturating_sub(u64::from(res.final_damage));
                        reflected_damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                        reflected_damage_overkill = u64::from(res.final_damage)
                            .saturating_sub(cur)
                            .min(u64::from(u32::MAX)) as u32;
                        caster.unit_mut().set_health(next);
                        if next == 0 {
                            caster.unit_mut().set_death_state(DeathState::JustDied);
                            caster.combat_stop();
                        }
                    }
                    if !aura_effects.is_empty() && caster.is_alive() {
                        reflected_applied_aura = apply_smart_cast_aura_to_unit_state_like_cpp(
                            &mut caster.unit_mut().subsystems_mut().auras,
                            cast.caster_guid,
                            cast.caster_guid,
                            cast_id,
                            cast.spell_id as i32,
                            map_difficulty_id,
                            caster_level,
                            aura_duration_ms,
                            aura_is_positive,
                            &aura_effects,
                        );
                        crate::creature_spell_effects::sync_unit_cc_flags_from_auras_like_cpp(
                            caster.unit_mut(),
                        );
                    }
                });
            }

            executed.push(SmartScriptExecutedCastLikeCpp {
                map_id: cast.map_id,
                instance_id: cast.instance_id,
                caster_guid: cast.caster_guid,
                target_guid,
                cast_id,
                spell_id: cast.spell_id,
                hit_result,
                damage_applied,
                damage_raw: if hit_result == CreatureSpellTargetHitResultLikeCpp::Hit {
                    damage_final
                } else {
                    0
                },
                damage_overkill,
                damage_absorbed,
                damage_resisted,
                reflected_damage_applied,
                reflected_damage_raw,
                reflected_damage_overkill,
                reflected_applied_aura,
                target_killed,
                school_mask,
                heal_applied,
                heal_raw: if hit_result == CreatureSpellTargetHitResultLikeCpp::Hit {
                    heal_amt
                } else {
                    0
                },
                heal_overheal: heal_amt.saturating_sub(heal_applied),
                caster_position,
                caster_phase: caster_phase.clone(),
                cast_time_ms,
                visibility_range,
                map_difficulty_id,
                caster_log_data: caster_log_data.clone(),
                target_log_data,
                applied_aura,
                triggered_spell_script_effects: triggered_spell_script_effects.clone(),
            });
        }
    }
    executed
}
