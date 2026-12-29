// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared live pet spell-cast execution for `CMSG_PET_CAST_SPELL` (`PetHandler.cpp:668-755`)
//! and `CMSG_PET_ACTION` `ACT_ENABLED`/`ACT_DISABLED`/`ACT_PASSIVE` (`PetHandler.cpp:290-404`,
//! Wave P2.158 / #48).
//!
//! Performs all canonical owner/pet/target reads and mutations under ONE `MapManager` lock,
//! then drops the lock before publishing packets (`CONNECTION_TYPE_REALM` for `SMSG_PET_CAST_FAILED`
//! and `SMSG_PET_ACTION_FEEDBACK`; `CONNECTION_TYPE_INSTANCE` for `SMSG_AI_REACTION`,
//! `SMSG_SPELL_PREPARE`, `SMSG_SPELL_START`, `SMSG_SPELL_GO`, `SMSG_SPELL_NON_MELEE_DAMAGE_LOG`,
//! `SMSG_SPELL_HEAL_LOG`, and `SMSG_AURA_UPDATE`).

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_constants::{AiReaction, PowerType, SpellCastResult};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_data::spell::spell_effect_types;
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraSubsystem, RepresentedAuraEffectAmountLikeCpp,
};
use wow_packet::packets::combat::{AIReaction, SpellHealLog, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::pet::{
    PET_ACTION_FEEDBACK_DEAD_LIKE_CPP, PetActionFeedback, PetCastFailed,
};
use wow_packet::packets::spell::{
    SpellCastVisual, SpellGoPkt, SpellPreparePkt, SpellStartPkt, SpellTargetData,
};

use crate::combat_handlers::CombatHandlerCxLikeCpp;

static NEXT_PET_CAST_GUID_COUNTER: AtomicI64 = AtomicI64::new(800_000);

const AFLAG_NOCASTER_LIKE_CPP: u32 = 0x0000_0001;
const AFLAG_DURATION_LIKE_CPP: u32 = 0x0000_0004;
const AFLAG_SCALABLE_LIKE_CPP: u32 = 0x0000_0008;
const AFLAG_NEGATIVE_LIKE_CPP: u32 = 0x0000_0010;
const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;

const TARGET_UNIT_SRC_AREA_ENEMY_LIKE_CPP: u32 = 15;
const TARGET_UNIT_DEST_AREA_ENEMY_LIKE_CPP: u32 = 16;
const TARGET_DEST_DYNOBJ_ENEMY_LIKE_CPP: u32 = 104;
const CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP: u32 = 0x0000_0002;
const CAST_FLAG_PENDING_LIKE_CPP: u32 = 0x0000_0001;
const SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP: u8 = 1;

fn power_type_from_i8_like_cpp(raw: i8) -> Option<PowerType> {
    match raw {
        0 => Some(PowerType::Mana),
        1 => Some(PowerType::Rage),
        2 => Some(PowerType::Focus),
        3 => Some(PowerType::Energy),
        6 => Some(PowerType::RunicPower),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_pet_aura_to_unit_like_cpp(
    auras: &mut AuraSubsystem,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    cast_level: u16,
    duration_ms: i32,
    is_positive: bool,
    aura_effects: &[(u32, i32, i32, i32)],
) -> Option<AuraInfoLikeCpp> {
    if aura_effects.is_empty() {
        return None;
    }
    let existing_slot = auras
        .runtime_applications_like_cpp()
        .iter()
        .find(|(_, app)| app.spell_id == spell_id && app.caster_guid == caster_guid)
        .map(|(&slot, _)| slot);
    let slot = match existing_slot {
        Some(s) => s,
        None => (0u8..=254).find(|s| !auras.runtime_applications_like_cpp().contains_key(s))?,
    };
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
    auras.insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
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
    });
    for &(eff_idx, aura_type, base_points, misc1) in aura_effects {
        if eff_idx < 32 {
            let applied_ref =
                AppliedAuraRef::new(spell_id as u32, caster_guid, slot, 1u32 << eff_idx);
            auras.register_applied_aura_effect_like_cpp(applied_ref, aura_type, base_points, misc1);
        }
    }
    Some(AuraInfoLikeCpp {
        slot,
        aura_data: Some(AuraDataInfoLikeCpp {
            cast_id: ObjectGuid::EMPTY,
            spell_id,
            spell_visual_id: 0,
            flags: flags as u16,
            active_flags: effect_mask,
            caster_guid,
            cast_level,
            applications: 1,
            duration_ms: (duration_ms >= 0).then_some(duration_ms),
            remaining_ms: (duration_ms >= 0).then_some(duration_ms),
            points: if has_nonzero_points {
                points
            } else {
                Vec::new()
            },
        }),
    })
}

enum PetSpellCastOutcomeLikeCpp {
    Silent,
    DeadFeedback,
    Failed {
        cast_id: ObjectGuid,
        reason: SpellCastResult,
    },
    Cast {
        server_cast_id: ObjectGuid,
        target_guid: ObjectGuid,
        cast_time_ms: u32,
        damage_raw: u32,
        damage_overkill: u32,
        school_mask: u8,
        heal_raw: u32,
        heal_overheal: u32,
        applied_aura: Option<AuraInfoLikeCpp>,
    },
}

impl<'a> CombatHandlerCxLikeCpp<'a> {
    /// Execute a live manual pet spell cast (`CMSG_PET_CAST_SPELL` or `CMSG_PET_ACTION` `ACT_*`).
    pub(crate) fn execute_pet_spell_cast_like_cpp(
        &mut self,
        pet_guid: ObjectGuid,
        spell_id: u32,
        requested_target: ObjectGuid,
        client_cast_id: Option<ObjectGuid>,
        from_pet_action: bool,
    ) {
        if pet_guid.is_empty() || spell_id == 0 {
            return;
        }
        if pet_guid.is_creature_or_vehicle() {
            let shared = self.hub.shared();
            let _ = crate::charm_possess_runtime::execute_controlled_creature_spell_cast_with_factions_from_core_like_cpp(
                shared.core,
                shared.catalogs.spell_store().map(AsRef::as_ref),
                shared.catalogs.faction_template_store().map(AsRef::as_ref),
                pet_guid,
                spell_id,
                requested_target,
                client_cast_id,
            );
            return;
        }
        let shared = self.hub.shared();
        let Some(player_guid) = shared.core.player_guid() else {
            return;
        };
        let Some(spell_store) = shared.catalogs.spell_store() else {
            return;
        };
        let Some(spell_info) = spell_store.get(spell_id as i32) else {
            return;
        };
        if spell_store.is_passive_like_cpp(spell_id as i32) {
            return;
        }
        // C++ `PetHandler.cpp:307-311`: `CMSG_PET_ACTION` rejects area-enemy TargetA spells.
        if from_pet_action
            && spell_info.effects().iter().any(|eff| {
                matches!(
                    eff.implicit_target_1,
                    TARGET_UNIT_SRC_AREA_ENEMY_LIKE_CPP
                        | TARGET_UNIT_DEST_AREA_ENEMY_LIKE_CPP
                        | TARGET_DEST_DYNOBJ_ENEMY_LIKE_CPP
                )
            })
        {
            return;
        }

        let difficulty_store = shared.catalogs.difficulty_store().map(AsRef::as_ref);
        let spell_class_options_store = shared
            .catalogs
            .spell_catalogs
            .spell_class_options_store()
            .map(AsRef::as_ref);
        let spell_duration_store = shared
            .catalogs
            .spell_catalogs
            .spell_duration_store
            .as_deref();
        let now_ms = wow_world_core::session::unix_now_ms_like_cpp();

        let outcome = {
            let Some(manager_arc) = shared.core.canonical_map_manager.as_ref() else {
                return;
            };
            let Ok(mut map_guard) = manager_arc.lock() else {
                return;
            };
            let mut found_outcome = PetSpellCastOutcomeLikeCpp::Silent;
            let mut matched_pet = false;

            map_guard.do_for_all_maps_mut(|managed| {
                if matched_pet {
                    return;
                }
                if managed.map().get_typed_pet(pet_guid).is_none() {
                    return;
                }
                matched_pet = true;

                // Ownership check under the same single MapManager lock (no nested lock).
                let owned = managed
                    .map()
                    .get_typed_player(player_guid)
                    .is_some_and(|p| {
                        let ctrl = &p.unit().subsystems().control;
                        ctrl.pet_guid() == pet_guid || ctrl.charmed_guid == Some(pet_guid)
                    })
                    || managed
                        .map()
                        .get_typed_pet(pet_guid)
                        .is_some_and(|pet| pet.owner_guid() == player_guid);
                if !owned {
                    return;
                }

                let map_id = u16::try_from(managed.map_id()).unwrap_or(0);
                let map_difficulty_id = managed.difficulty() as u8;
                let counter = NEXT_PET_CAST_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
                let server_cast_id = ObjectGuid::create_world_object(
                    HighGuid::Cast,
                    0,
                    pet_guid.realm_id(),
                    map_id,
                    0,
                    spell_id,
                    counter,
                );
                let fail_cast_id = client_cast_id.unwrap_or(server_cast_id);

                // Validate alive, known spell, cooldown/GCD, and power cost.
                let (gcd_ms, recovery_ms, category_recovery_ms) = spell_store
                    .cooldown_components_at_difficulty_like_cpp(
                        spell_id as i32,
                        map_difficulty_id,
                        difficulty_store,
                    )
                    .unwrap_or((spell_info.cooldown_ms, spell_info.recovery_time_ms, 0));
                let category_id = spell_store
                    .category_id_at_difficulty(spell_id, map_difficulty_id, difficulty_store)
                    .unwrap_or(0);
                let start_recovery_category = spell_store
                    .start_recovery_category_at_difficulty_like_cpp(
                        spell_id,
                        map_difficulty_id,
                        difficulty_store,
                    )
                    .unwrap_or(0);

                let (
                    pet_alive,
                    pet_knows_spell,
                    cd_blocked,
                    gcd_blocked,
                    power_spend,
                    has_power,
                    pet_level,
                    pet_pos,
                    pet_current_target,
                ) = {
                    let Some(pet) = managed.map().get_typed_pet(pet_guid) else {
                        return;
                    };
                    let creature = pet.creature();
                    let unit = creature.unit();
                    let history = &unit.subsystems().spells.history;
                    let cd_blocked = history.has_cooldown(spell_id, category_id, now_ms);
                    let gcd_blocked = start_recovery_category != 0
                        && history.has_global_cooldown(start_recovery_category, now_ms);
                    let mut power_spend = None;
                    let mut has_power = true;
                    if let Some(cost) = spell_info.power_costs.first()
                        && cost.mana_cost > 0
                        && let Some(pt) = power_type_from_i8_like_cpp(cost.power_type)
                    {
                        if unit.get_power(pt) < cost.mana_cost {
                            has_power = false;
                        } else {
                            power_spend = Some((pt, cost.mana_cost));
                        }
                    }
                    (
                        creature.is_alive(),
                        pet.has_spell(spell_id),
                        cd_blocked,
                        gcd_blocked,
                        power_spend,
                        has_power,
                        u16::from(unit.data().level.max(1) as u8),
                        creature.position(),
                        unit.attacking(),
                    )
                };

                if !pet_alive {
                    found_outcome = if from_pet_action {
                        PetSpellCastOutcomeLikeCpp::DeadFeedback
                    } else {
                        PetSpellCastOutcomeLikeCpp::Failed {
                            cast_id: fail_cast_id,
                            reason: SpellCastResult::CasterDead,
                        }
                    };
                    return;
                }
                if !pet_knows_spell {
                    return;
                }
                if cd_blocked || gcd_blocked {
                    found_outcome = PetSpellCastOutcomeLikeCpp::Failed {
                        cast_id: fail_cast_id,
                        reason: SpellCastResult::NotReady,
                    };
                    return;
                }
                if !has_power {
                    found_outcome = PetSpellCastOutcomeLikeCpp::Failed {
                        cast_id: fail_cast_id,
                        reason: SpellCastResult::NoPower,
                    };
                    return;
                }

                // Compute spell effects (`SCHOOL_DAMAGE`, `HEAL`, `APPLY_AURA`).
                let mut damage_amt = 0u32;
                let mut heal_amt = 0u32;
                let mut aura_effects: Vec<(u32, i32, i32, i32)> = Vec::new();
                for eff in spell_info.effects() {
                    match eff.effect {
                        spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                        | spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                        | spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG => {
                            if let Ok(dmg) = u32::try_from(eff.effect_base_points) {
                                damage_amt = damage_amt.saturating_add(dmg);
                            }
                        }
                        spell_effect_types::SPELL_EFFECT_HEAL
                        | spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL => {
                            if let Ok(heal) = u32::try_from(eff.effect_base_points) {
                                heal_amt = heal_amt.saturating_add(heal);
                            }
                        }
                        spell_effect_types::SPELL_EFFECT_APPLY_AURA => {
                            aura_effects.push((
                                eff.effect_index,
                                eff.effect_aura,
                                eff.effect_base_points,
                                eff.effect_misc_value_1,
                            ));
                        }
                        _ => {}
                    }
                }
                let is_beneficial =
                    damage_amt == 0 && (heal_amt > 0 || requested_target == pet_guid);

                let target_guid = if !requested_target.is_empty() {
                    requested_target
                } else if is_beneficial {
                    pet_guid
                } else if let Some(cur) = pet_current_target {
                    cur
                } else {
                    found_outcome = PetSpellCastOutcomeLikeCpp::Failed {
                        cast_id: fail_cast_id,
                        reason: SpellCastResult::BadTargets,
                    };
                    return;
                };

                // Validate target exists and is alive.
                let target_pos = if target_guid == pet_guid {
                    Some(pet_pos)
                } else if target_guid.is_creature_or_vehicle() {
                    managed
                        .map()
                        .get_typed_creature(target_guid)
                        .filter(|c| c.is_alive())
                        .map(|c| c.position())
                } else if target_guid.is_player() {
                    managed
                        .map()
                        .get_typed_player(target_guid)
                        .filter(|p| p.unit().is_alive())
                        .map(|p| p.unit().world().position())
                } else {
                    None
                };
                let Some(target_pos) = target_pos else {
                    found_outcome = PetSpellCastOutcomeLikeCpp::Failed {
                        cast_id: fail_cast_id,
                        reason: SpellCastResult::BadTargets,
                    };
                    return;
                };

                // C++ `Unit::SpellDamagePctDone` (`Unit.cpp:6759-6764`):
                // Warlock Felhunter Shadow Bite (`SPELLFAMILY_WARLOCK` &&
                // `SpellFamilyFlags[1] & 0x0040_0000`, `IsPet()`) gains +30%
                // damage per active periodic-damage DoT on the victim cast by
                // the pet's owner (`victim->GetDoTsByCaster(GetOwnerGUID())`).
                if damage_amt > 0
                    && is_warlock_shadow_bite_like_cpp(spell_id, spell_class_options_store)
                {
                    let owner_guid = managed
                        .map()
                        .get_typed_pet(pet_guid)
                        .map(|pet| pet.owner_guid())
                        .filter(|guid| !guid.is_empty())
                        .unwrap_or(player_guid);
                    let victim_dots = if target_guid.is_creature_or_vehicle() {
                        managed
                            .map()
                            .get_typed_creature(target_guid)
                            .map_or(0, |c| {
                                unit_dots_by_caster_like_cpp(
                                    &c.unit().subsystems().auras,
                                    owner_guid,
                                    spell_store,
                                )
                            })
                    } else if target_guid.is_player() {
                        managed.map().get_typed_player(target_guid).map_or(0, |p| {
                            unit_dots_by_caster_like_cpp(
                                &p.unit().subsystems().auras,
                                owner_guid,
                                spell_store,
                            )
                        })
                    } else {
                        0
                    };
                    if victim_dots > 0 {
                        let pct =
                            100_u64.saturating_add(30_u64.saturating_mul(u64::from(victim_dots)));
                        damage_amt = (u64::from(damage_amt).saturating_mul(pct) / 100)
                            .min(u64::from(u32::MAX)) as u32;
                    }
                }

                // Mutate pet: deduct power, start CD/GCD, and for `ACT_*` auto-turn & engage target.
                if let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid) {
                    if let Some((pt, cost)) = power_spend {
                        let cur = pet.creature().unit().get_power(pt);
                        pet.creature_mut()
                            .unit_mut()
                            .set_power(pt, cur.saturating_sub(cost));
                    }
                    let history = &mut pet
                        .creature_mut()
                        .unit_mut()
                        .subsystems_mut()
                        .spells
                        .history;
                    if recovery_ms > 0 || category_recovery_ms > 0 {
                        let _ = history.start_cooldown(
                            now_ms,
                            spell_id,
                            0,
                            u64::from(recovery_ms),
                            category_id,
                            u64::from(category_recovery_ms),
                            false,
                        );
                    }
                    if gcd_ms > 0 && start_recovery_category != 0 {
                        history.add_global_cooldown(
                            start_recovery_category,
                            now_ms,
                            u64::from(gcd_ms),
                        );
                    }
                    if from_pet_action {
                        if target_guid != pet_guid {
                            let dx = target_pos.x - pet_pos.x;
                            let dy = target_pos.y - pet_pos.y;
                            if dx * dx + dy * dy > 1e-4 {
                                let mut faced = pet_pos;
                                faced.orientation = dy.atan2(dx);
                                pet.creature_mut().unit_mut().world_mut().relocate(faced);
                            }
                            if damage_amt > 0 {
                                pet.creature_mut()
                                    .unit_mut()
                                    .set_attacking(Some(target_guid));
                            }
                        }
                        if let Some(ci) = pet
                            .creature_mut()
                            .unit_mut()
                            .subsystems_mut()
                            .control
                            .charm_info
                            .as_mut()
                        {
                            ci.is_at_stay = false;
                            ci.is_command_attack = damage_amt > 0;
                            ci.is_returning = false;
                            ci.is_following = false;
                        }
                    }
                }

                let school_mask = spell_store
                    .school_mask_for_difficulty_like_cpp(
                        spell_id as i32,
                        map_difficulty_id,
                        difficulty_store,
                    )
                    .filter(|&m| m != 0)
                    .unwrap_or(SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP);
                let aura_duration_ms = if aura_effects.is_empty() {
                    -1
                } else {
                    spell_store
                        .duration_index_for_difficulty_like_cpp(
                            spell_id as i32,
                            map_difficulty_id,
                            difficulty_store,
                        )
                        .filter(|&idx| idx != 0)
                        .and_then(|idx| spell_duration_store.and_then(|ds| ds.get(u32::from(idx))))
                        .map_or(-1, |entry| entry.duration)
                };
                let aura_is_positive = target_guid == pet_guid || (damage_amt == 0 && heal_amt > 0);

                let mut damage_applied = 0u32;
                let mut heal_applied = 0u32;
                let mut applied_aura = None;

                if target_guid == pet_guid {
                    if let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid) {
                        if heal_amt > 0 {
                            let cur = pet.creature().current_health();
                            let max_hp = pet.creature().max_health();
                            let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                            heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                            pet.creature_mut().unit_mut().set_health(next);
                        }
                        if !aura_effects.is_empty() {
                            applied_aura = apply_pet_aura_to_unit_like_cpp(
                                &mut pet.creature_mut().unit_mut().subsystems_mut().auras,
                                pet_guid,
                                pet_guid,
                                spell_id as i32,
                                map_difficulty_id,
                                pet_level,
                                aura_duration_ms,
                                aura_is_positive,
                                &aura_effects,
                            );
                        }
                    }
                } else if target_guid.is_creature_or_vehicle() {
                    let _ = managed
                        .map_mut()
                        .with_creature_mut_like_cpp(target_guid, |target| {
                            if !target.is_alive() {
                                return;
                            }
                            if damage_amt > 0 {
                                let cur = target.current_health();
                                let next = cur.saturating_sub(u64::from(damage_amt));
                                damage_applied = (cur - next).min(u64::from(u32::MAX)) as u32;
                                target.unit_mut().set_health(next);
                                if next == 0 {
                                    target.combat_stop();
                                } else {
                                    let combat = &mut target.unit_mut().subsystems_mut().combat;
                                    let _ = combat.set_in_combat_with(pet_guid, false, false);
                                    combat.add_threat(pet_guid, damage_applied as f32);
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
                                applied_aura = apply_pet_aura_to_unit_like_cpp(
                                    &mut target.unit_mut().subsystems_mut().auras,
                                    pet_guid,
                                    target_guid,
                                    spell_id as i32,
                                    map_difficulty_id,
                                    pet_level,
                                    aura_duration_ms,
                                    aura_is_positive,
                                    &aura_effects,
                                );
                            }
                        });
                } else if target_guid.is_player()
                    && let Some(target) = managed.map_mut().get_typed_player_mut(target_guid)
                {
                    if heal_amt > 0 && target.unit().is_alive() {
                        let cur = target.unit().data().health;
                        let max_hp = target.unit().data().max_health;
                        let next = cur.saturating_add(u64::from(heal_amt)).min(max_hp);
                        heal_applied = (next - cur).min(u64::from(u32::MAX)) as u32;
                        target.unit_mut().set_health(next);
                    }
                    if !aura_effects.is_empty() && target.unit().is_alive() {
                        applied_aura = apply_pet_aura_to_unit_like_cpp(
                            &mut target.unit_mut().subsystems_mut().auras,
                            pet_guid,
                            target_guid,
                            spell_id as i32,
                            map_difficulty_id,
                            pet_level,
                            aura_duration_ms,
                            aura_is_positive,
                            &aura_effects,
                        );
                    }
                }

                if let Some(ref mut aura) = applied_aura
                    && let Some(ref mut data) = aura.aura_data
                {
                    data.cast_id = server_cast_id;
                }

                found_outcome = PetSpellCastOutcomeLikeCpp::Cast {
                    server_cast_id,
                    target_guid,
                    cast_time_ms: spell_info.cast_time_ms,
                    damage_raw: damage_amt,
                    damage_overkill: damage_amt.saturating_sub(damage_applied),
                    school_mask,
                    heal_raw: heal_amt,
                    heal_overheal: heal_amt.saturating_sub(heal_applied),
                    applied_aura,
                };
            });

            found_outcome
        };

        // Publish packets strictly outside the MapManager lock.
        let core = self.hub.shared().core;
        match outcome {
            PetSpellCastOutcomeLikeCpp::Silent => {}
            PetSpellCastOutcomeLikeCpp::DeadFeedback => {
                core.send_packet_realm(&PetActionFeedback {
                    spell_id: spell_id as i32,
                    response: PET_ACTION_FEEDBACK_DEAD_LIKE_CPP,
                });
            }
            PetSpellCastOutcomeLikeCpp::Failed { cast_id, reason } => {
                core.send_packet_realm(&PetCastFailed {
                    cast_id,
                    spell_id: spell_id as i32,
                    reason: reason as i32,
                    failed_arg1: -1,
                    failed_arg2: -1,
                });
            }
            PetSpellCastOutcomeLikeCpp::Cast {
                server_cast_id,
                target_guid,
                cast_time_ms,
                damage_raw,
                damage_overkill,
                school_mask,
                heal_raw,
                heal_overheal,
                applied_aura,
            } => {
                core.send_packet(&AIReaction {
                    unit_guid: pet_guid,
                    reaction: AiReaction::Hostile,
                });
                if let Some(cid) = client_cast_id {
                    core.send_packet(&SpellPreparePkt {
                        client_cast_id: cid,
                        server_cast_id,
                    });
                }
                let visual = SpellCastVisual {
                    spell_visual_id: 0,
                    script_visual_id: 0,
                };
                let target = SpellTargetData {
                    flags: 0x2,
                    unit: target_guid,
                    item: ObjectGuid::EMPTY,
                    ..Default::default()
                };
                core.send_packet(&SpellStartPkt {
                    cast_data: Default::default(),
                    caster: pet_guid,
                    cast_id: server_cast_id,
                    original_cast_id: ObjectGuid::EMPTY,
                    spell_id: spell_id as i32,
                    visual: visual.clone(),
                    cast_flags: CAST_FLAG_PENDING_LIKE_CPP | CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP,
                    cast_flags_ex: 0,
                    cast_time_ms,
                    target: target.clone(),
                });
                core.send_packet(&SpellGoPkt {
                    cast_data: Default::default(),
                    caster: pet_guid,
                    cast_id: server_cast_id,
                    original_cast_id: ObjectGuid::EMPTY,
                    spell_id: spell_id as i32,
                    visual,
                    cast_flags: CAST_FLAG_HAS_TRAJECTORY_LIKE_CPP,
                    cast_flags_ex: 0,
                    cast_time_ms: 0,
                    target,
                    hit_targets: vec![target_guid],
                    miss_targets: Vec::new(),
                });
                if damage_raw > 0 {
                    core.send_packet(&SpellNonMeleeDamageLog {
                        target: target_guid,
                        caster: pet_guid,
                        cast_id: server_cast_id,
                        spell_id: spell_id as i32,
                        visual_id: 0,
                        damage: damage_raw.min(i32::MAX as u32) as i32,
                        original_damage: damage_raw.min(i32::MAX as u32) as i32,
                        overkill: if damage_overkill > 0 {
                            damage_overkill.min(i32::MAX as u32) as i32
                        } else {
                            -1
                        },
                        school_mask,
                        absorbed: 0,
                        resisted: 0,
                        shield_block: 0,
                        periodic: false,
                        flags: 0,
                    });
                }
                if heal_raw > 0 {
                    core.send_packet(&SpellHealLog {
                        target: target_guid,
                        caster: pet_guid,
                        spell_id: spell_id as i32,
                        health: heal_raw.min(i32::MAX as u32) as i32,
                        original_heal: heal_raw.min(i32::MAX as u32) as i32,
                        over_heal: heal_overheal.min(i32::MAX as u32) as i32,
                        absorbed: 0,
                        crit: false,
                    });
                }
                if let Some(aura) = applied_aura {
                    core.send_packet(&AuraUpdate {
                        unit_guid: target_guid,
                        update_all: false,
                        auras: vec![aura],
                    });
                }
                if heal_raw > 0 && target_guid.is_any_type_creature() {
                    wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                        core,
                        wow_world_core::session::SmartCombatHookEventLikeCpp::ReceiveHeal {
                            target_guid,
                            healer_guid: Some(pet_guid),
                            heal_amount: heal_raw,
                        },
                    );
                }
                if target_guid.is_any_type_creature() || target_guid.is_game_object() {
                    wow_world_core::session::dispatch_combat_smart_ai_hook_like_cpp(
                        core,
                        wow_world_core::session::SmartCombatHookEventLikeCpp::SpellHit {
                            target_guid,
                            caster_guid: Some(pet_guid),
                            spell_id,
                            school_mask: u32::from(school_mask.max(1)),
                        },
                    );
                }
            }
        }
    }
}

/// C++ `SPELLFAMILY_WARLOCK` (`5`) + `SpellFamilyFlags[1] & 0x0040_0000`
/// (`Unit.cpp:6759-6764`) identifying Felhunter Shadow Bite, with fallback to
/// canonical WotLK Shadow Bite spell IDs when `SpellClassOptionsStore` lacks
/// an entry for `spell_id`.
fn is_warlock_shadow_bite_like_cpp(
    spell_id: u32,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
) -> bool {
    const SPELLFAMILY_WARLOCK_LIKE_CPP: u8 = 5;
    const SHADOW_BITE_FAMILY_FLAG1_LIKE_CPP: u32 = 0x0040_0000;
    if let Some(opts) = class_options.and_then(|store| store.entry_for_spell_like_cpp(spell_id)) {
        return opts.spell_class_set == SPELLFAMILY_WARLOCK_LIKE_CPP
            && (opts.spell_class_mask[1] & SHADOW_BITE_FAMILY_FLAG1_LIKE_CPP) != 0;
    }
    matches!(spell_id, 54049 | 54050 | 54051 | 54052 | 54053)
}

/// C++ `Unit::GetDoTsByCaster(ObjectGuid casterGUID)` (`Unit.cpp:4795-4816`):
/// counts active `SPELL_AURA_PERIODIC_DAMAGE` (`3`) and
/// `SPELL_AURA_PERIODIC_DAMAGE_PERCENT` (`89`) effects on `auras` cast by
/// `caster_guid`, deduplicated across `applied_aura_types` and DB2-backed
/// `runtime_applications_like_cpp()`.
fn unit_dots_by_caster_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    caster_guid: ObjectGuid,
    spell_store: &wow_data::SpellStore,
) -> u32 {
    const DOT_AURA_TYPES_LIKE_CPP: [i32; 2] = [
        wow_data::spell::aura_types::SPELL_AURA_PERIODIC_DAMAGE,
        wow_data::spell::aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT,
    ];
    let mut dots = 0_u32;
    let mut seen_slots: Vec<(u8, u32)> = Vec::new();
    for aura_type in DOT_AURA_TYPES_LIKE_CPP {
        for applied in auras
            .applied_aura_types
            .get(&aura_type)
            .into_iter()
            .flatten()
        {
            if applied.caster_guid == caster_guid {
                dots = dots.saturating_add(1);
                seen_slots.push((applied.slot, applied.spell_id));
            }
        }
    }
    for (&slot, app) in auras.runtime_applications_like_cpp() {
        if app.caster_guid != caster_guid {
            continue;
        }
        let Ok(spell_id_u32) = u32::try_from(app.spell_id) else {
            continue;
        };
        if seen_slots.contains(&(slot, spell_id_u32)) {
            continue;
        }
        let Some(spell) = spell_store.get(app.spell_id) else {
            continue;
        };
        for effect in spell.effects() {
            if !DOT_AURA_TYPES_LIKE_CPP.contains(&effect.effect_aura) {
                continue;
            }
            if app.effect_mask != 0 {
                let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
                    continue;
                };
                if app.effect_mask & bit == 0 {
                    continue;
                }
            }
            dots = dots.saturating_add(1);
        }
    }
    dots
}
