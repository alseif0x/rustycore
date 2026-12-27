// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical non-instant (`cast_time_ms > 0`) creature AI cast scheduling,
//! completion, and cancellation (`Spell::prepare`, `Spell::update`,
//! `Spell::cast`, `Spell::cancel` — `Spell.cpp:3500-3870, 4209-4294, 5166-5183`).

use super::*;
use wow_world_entities::creature_spell_admission::CanonicalCreatureSpellCastersLikeCpp;

/// `SharedDefines.h:705` (`SPELL_ATTR7_RESET_SWING_TIMER_AT_SPELL_START`).
pub(crate) const SPELL_ATTR7_RESET_SWING_TIMER_AT_SPELL_START_LIKE_CPP: u32 = 0x0000_8000;
/// `SharedDefines.h:898` (`SPELL_ATTR12_START_COOLDOWN_ON_CAST_START`).
pub(crate) const SPELL_ATTR12_START_COOLDOWN_ON_CAST_START_LIKE_CPP: u32 = 0x0080_0000;

/// Apply cooldown or charge consumption on `canonical_caster` (`SpellHistory::HandleCooldowns`,
/// `SpellHistory.cpp:242-276`).
pub(crate) fn apply_creature_spell_cooldown_profile_like_cpp(
    canonical_caster: &mut wow_entities::Creature,
    profile: wow_world_entities::creature_spell_metadata::CreatureSpellCooldownProfileLikeCpp,
    cooldown_now_ms: u64,
) {
    if profile.passive
        || !((profile.charge_category_id != 0
            && profile.max_charges > 0
            && profile.charge_recovery_time_ms > 0)
            || profile.recovery_time_ms != 0
            || profile.category_recovery_time_ms != 0)
    {
        return;
    }
    let history = &mut canonical_caster.unit_mut().subsystems_mut().spells.history;
    history.update(cooldown_now_ms);
    if !history.consume_charge(
        profile.charge_category_id,
        cooldown_now_ms,
        profile.charge_recovery_time_ms,
        profile.max_charges,
    ) && !profile.cooldown_starts_on_event
        && (profile.recovery_time_ms != 0 || profile.category_recovery_time_ms != 0)
    {
        history.start_cooldown(
            cooldown_now_ms,
            profile.spell_id,
            0,
            profile.recovery_time_ms,
            profile.category_id,
            profile.category_recovery_time_ms,
            false,
        );
    }
}

/// Start a validated non-instant (`cast_time_ms > 0`) creature cast (`Spell::prepare`,
/// `Spell.cpp:3526-3574`): allocates map-authoritative `cast_id`, installs
/// `CurrentSpellSlot::Generic` (`SpellState::Preparing`, setting `UnitState::CASTING`),
/// records `PendingCreatureNonInstantCastLikeCpp` on the canonical creature, and
/// emits `SMSG_SPELL_START` alone without deducting power or emitting `SMSG_SPELL_GO`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start_creature_noninstant_cast_on_manager_like_cpp(
    manager: &mut wow_map::MapManager,
    command: &CreatureSpellCastPlanLikeCpp,
    difficulty_id: u8,
    turret_ai: bool,
    cooldown_now_ms: u64,
    cooldown_profile: Option<
        wow_world_entities::creature_spell_metadata::CreatureSpellCooldownProfileLikeCpp,
    >,
    source_position: Position,
    visibility_range: f32,
    config: &CreatureAggroConfigLikeCpp,
    plan: &mut RuntimePlan,
) -> CreatureSpellCastValidationResultLikeCpp {
    let Some(spell_id_u32) = u32::try_from(command.spell_id).ok() else {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    };
    let Some(managed) = manager.find_map_mut(u32::from(command.map_id), command.instance_id) else {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    };
    let Ok(counter) = managed.map_mut().generate_low_guid_like_cpp(HighGuid::Cast) else {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    };
    let cast_id = represented_spell_cast_guid_for_map_like_cpp(
        command.caster_guid.realm_id(),
        command.map_id,
        command.spell_id,
        counter,
    );

    let effective_attributes = config.spell_store.as_ref().and_then(|store| {
        store.misc_attributes_for_difficulty_like_cpp(
            command.spell_id,
            difficulty_id,
            config.difficulty_store.as_deref(),
        )
    });
    let start_cooldown_at_start = effective_attributes
        .is_some_and(|attrs| attrs[12] & SPELL_ATTR12_START_COOLDOWN_ON_CAST_START_LIKE_CPP != 0);
    let reset_swing_at_start = !turret_ai
        && effective_attributes.is_some_and(|attrs| {
            attrs[7] & SPELL_ATTR7_RESET_SWING_TIMER_AT_SPELL_START_LIKE_CPP != 0
        })
        && creature_ai_successful_untriggered_spell_resets_combat_timers_like_cpp(
            command,
            difficulty_id,
            config,
        );

    let Some(canonical_caster) = managed
        .map_mut()
        .get_typed_creature_mut(command.caster_guid)
    else {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    };

    if start_cooldown_at_start && let Some(profile) = cooldown_profile {
        apply_creature_spell_cooldown_profile_like_cpp(canonical_caster, profile, cooldown_now_ms);
    }
    if reset_swing_at_start {
        canonical_caster.record_swing();
    }

    let current_spell =
        wow_entities::CurrentSpellRef::new(spell_id_u32, Some(command.caster_guid), Some(cast_id))
            .with_cast_time_ms(command.cast_time_ms)
            .with_state(wow_constants::SpellState::Preparing)
            .with_interruptible(true);
    canonical_caster
        .unit_mut()
        .set_current_cast_spell(wow_entities::CurrentSpellSlot::Generic, current_spell);

    let cast_end_ms = canonical_caster
        .runtime_elapsed_ms_like_cpp()
        .saturating_add(u64::from(command.cast_time_ms));
    canonical_caster.set_active_creature_noninstant_cast_like_cpp(Some(
        wow_entities::PendingCreatureNonInstantCastLikeCpp {
            spell_id: command.spell_id,
            target_guid: command.target_guid,
            cast_id,
            spell_x_spell_visual_id: command.spell_x_spell_visual_id,
            cast_time_ms: command.cast_time_ms,
            cast_end_ms,
            spell_go_cast_flags: command.spell_go_cast_flags,
            ammo_display_id: command.ammo_display_id,
            ammo_inventory_type: command.ammo_inventory_type,
            difficulty_id,
            engagement_epoch: command.engagement_epoch,
            turret_ai,
            cooldown_started_on_cast_start: start_cooldown_at_start,
            swing_reset_on_cast_start: reset_swing_at_start,
        },
    ));

    append_creature_spell_start_packet_like_cpp(
        plan,
        command,
        cast_id,
        source_position,
        visibility_range,
    );
    CreatureSpellCastValidationResultLikeCpp::StartedNonInstant
}

enum NonInstantAdvanceActionLikeCpp {
    StillCasting,
    CancelInterrupted {
        pending: wow_entities::PendingCreatureNonInstantCastLikeCpp,
        source_position: Position,
        visibility_range: f32,
        missing_target: bool,
    },
    CompleteDue {
        pending: wow_entities::PendingCreatureNonInstantCastLikeCpp,
        source_position: Position,
        visibility_range: f32,
    },
}

/// Advance all in-flight non-instant creature casts across admitted creatures
/// before `CombatAI::UpdateAI` / `TurretAI::UpdateAI` runs (`Unit::Update` ->
/// `Spell::update` -> `Spell::cast(false)` / `Spell::cancel`).
pub(crate) fn advance_pending_creature_noninstant_casts_on_manager_like_cpp(
    manager: &mut wow_map::MapManager,
    maps: &[AdmittedCreatureExecutionMapLikeCpp],
    selection: &[AdmittedCreatureExecutionObjectLikeCpp],
    config: &CreatureAggroConfigLikeCpp,
    outcome: &mut CreatureSpellTickOutcomeLikeCpp,
    mut pending_deaths: Option<&mut Vec<Result<super::PendingMapPlayerDeath, &'static str>>>,
) {
    let mut candidates: Vec<(u16, u32, ObjectGuid)> = Vec::new();
    for map_entry in maps {
        let Some(managed) = manager.find_map(u32::from(map_entry.map_id), map_entry.instance_id)
        else {
            continue;
        };
        for obj in selection {
            if obj.map_id != map_entry.map_id || obj.instance_id != map_entry.instance_id {
                continue;
            }
            let has_pending = managed
                .map()
                .with_creature_like_cpp(obj.creature_guid, |c| {
                    c.active_creature_noninstant_cast_like_cpp().is_some()
                })
                .unwrap_or(false);
            if has_pending && let Ok(map_id) = u16::try_from(obj.map_id) {
                candidates.push((map_id, obj.instance_id, obj.creature_guid));
            }
        }
    }

    for (map_id, instance_id, caster_guid) in candidates {
        let action = {
            let Some(managed) = manager.find_map(u32::from(map_id), instance_id) else {
                continue;
            };
            let map = managed.map();
            map.with_creature_like_cpp(caster_guid, |caster| {
                let pending = caster.active_creature_noninstant_cast_like_cpp()?.clone();
                let source_position = caster.unit().world().position();
                let visibility_range = caster.unit().world().get_visibility_range(map);

                let current_matches = caster
                    .unit()
                    .current_spell(wow_entities::CurrentSpellSlot::Generic)
                    .is_some_and(|curr| {
                        curr.cast_id == Some(pending.cast_id)
                            && i32::try_from(curr.spell_id).ok() == Some(pending.spell_id)
                    });
                let cc_interrupted = caster.unit().has_unit_state(
                    (UnitState::STUNNED | UnitState::CONFUSED | UnitState::FLEEING).bits(),
                ) || caster
                    .unit()
                    .unit_flags_like_cpp()
                    .contains(UnitFlags::SILENCED);
                if !current_matches
                    || cc_interrupted
                    || !caster.is_alive()
                    || caster.state() != wow_entities::CreatureAiState::InCombat
                    || caster.creature_spell_engagement_epoch_like_cpp() != pending.engagement_epoch
                {
                    return Some(NonInstantAdvanceActionLikeCpp::CancelInterrupted {
                        pending,
                        source_position,
                        visibility_range,
                        missing_target: false,
                    });
                }

                let target_alive = map
                    .get_typed_player(pending.target_guid)
                    .is_some_and(|victim| victim.unit().is_alive());
                if !target_alive {
                    return Some(NonInstantAdvanceActionLikeCpp::CancelInterrupted {
                        pending,
                        source_position,
                        visibility_range,
                        missing_target: true,
                    });
                }

                if caster.runtime_elapsed_ms_like_cpp() < pending.cast_end_ms {
                    return Some(NonInstantAdvanceActionLikeCpp::StillCasting);
                }
                Some(NonInstantAdvanceActionLikeCpp::CompleteDue {
                    pending,
                    source_position,
                    visibility_range,
                })
            })
            .flatten()
        };

        match action {
            None | Some(NonInstantAdvanceActionLikeCpp::StillCasting) => {}
            Some(NonInstantAdvanceActionLikeCpp::CancelInterrupted {
                pending,
                source_position,
                visibility_range,
                missing_target,
            }) => {
                if let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id)
                    && let Some(caster) = managed.map_mut().get_typed_creature_mut(caster_guid)
                {
                    let _ = caster.take_active_creature_noninstant_cast_like_cpp();
                    if caster
                        .unit()
                        .current_spell(wow_entities::CurrentSpellSlot::Generic)
                        .is_some_and(|curr| curr.cast_id == Some(pending.cast_id))
                    {
                        let _ = caster
                            .unit_mut()
                            .finish_spell(wow_entities::CurrentSpellSlot::Generic);
                    }
                }
                if missing_target {
                    outcome.canonical_cast_missing_target += 1;
                }
                if pending.spell_id > 0 && caster_guid.is_any_type_creature() {
                    outcome.spell_lifecycle_events.push(
                        wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleEventLikeCpp {
                            map_id,
                            instance_id,
                            caster_guid,
                            spell_id: pending.spell_id as u32,
                            kind: wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleKindLikeCpp::Failed,
                        },
                    );
                }
                append_creature_spell_interrupted_packets_like_cpp(
                    &mut outcome.plan,
                    caster_guid,
                    map_id,
                    instance_id,
                    pending.spell_id,
                    pending.spell_x_spell_visual_id,
                    pending.cast_id,
                    0,
                    source_position,
                    visibility_range,
                );
            }
            Some(NonInstantAdvanceActionLikeCpp::CompleteDue {
                pending,
                source_position,
                visibility_range,
            }) => {
                complete_due_creature_noninstant_cast_like_cpp(
                    manager,
                    map_id,
                    instance_id,
                    caster_guid,
                    &pending,
                    source_position,
                    visibility_range,
                    config,
                    outcome,
                    pending_deaths.as_deref_mut(),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn complete_due_creature_noninstant_cast_like_cpp(
    manager: &mut wow_map::MapManager,
    map_id: u16,
    instance_id: u32,
    caster_guid: ObjectGuid,
    pending: &wow_entities::PendingCreatureNonInstantCastLikeCpp,
    source_position: Position,
    visibility_range: f32,
    config: &CreatureAggroConfigLikeCpp,
    outcome: &mut CreatureSpellTickOutcomeLikeCpp,
    pending_deaths: Option<&mut Vec<Result<super::PendingMapPlayerDeath, &'static str>>>,
) {
    const SPELL_RANGE_MELEE_LIKE_CPP: u8 = 0x01;
    const SPELL_RANGE_RANGED_LIKE_CPP: u8 = 0x02;

    // Take pending cast and clear `CurrentSpellSlot::Generic` + `UnitState::CASTING`
    // before running `Spell::cast(false)` completion checks (`Spell.cpp:4249-4251`).
    let cooldown_now_ms = {
        let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) else {
            return;
        };
        let Some(caster) = managed.map_mut().get_typed_creature_mut(caster_guid) else {
            return;
        };
        let _ = caster.take_active_creature_noninstant_cast_like_cpp();
        let _ = caster
            .unit_mut()
            .finish_spell(wow_entities::CurrentSpellSlot::Generic);
        caster.runtime_elapsed_ms_like_cpp()
    };

    let Some(spell_id_u32) = u32::try_from(pending.spell_id).ok() else {
        return;
    };
    let cooldown_profile =
        creature_ai_spell_cooldown_profile_like_cpp(spell_id_u32, pending.difficulty_id, config);

    let completion_check = {
        let Some(managed) = manager.find_map(u32::from(map_id), instance_id) else {
            return;
        };
        let map = managed.map();
        map.with_creature_like_cpp(caster_guid, |caster| {
            let Some(victim) = map.get_typed_player(pending.target_guid) else {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            };
            if !caster.unit().is_alive() || !victim.unit().is_alive() {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            }
            let Some(range) = creature_ai_effective_spell_range_like_cpp(
                spell_id_u32,
                pending.difficulty_id,
                config,
            ) else {
                return Err(CreatureSpellCastValidationResultLikeCpp::OutOfRange);
            };

            let reach_sum = caster.unit().world().combat_reach().max(0.0)
                + victim.unit().world().combat_reach().max(0.0);
            let melee_range = (reach_sum + 4.0 / 3.0).max(NOMINAL_MELEE_RANGE_LIKE_CPP);
            let mut minimum = range.range_min[0].max(0.0);
            let mut maximum = range.range_max[0].max(0.0);
            if range.flags & SPELL_RANGE_MELEE_LIKE_CPP != 0 {
                minimum = 0.0;
                maximum = melee_range;
            } else {
                if range.flags & SPELL_RANGE_RANGED_LIKE_CPP != 0 {
                    minimum += melee_range;
                } else if minimum > 0.0 {
                    minimum += reach_sum;
                }
                maximum += reach_sum;
            }
            let distance_sq = caster
                .unit()
                .world()
                .position()
                .distance_sq(&victim.unit().world().position());
            if distance_sq > maximum * maximum || (minimum > 0.0 && distance_sq < minimum * minimum)
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::OutOfRange);
            }

            let effective_attributes = config.spell_store.as_ref().and_then(|store| {
                store.misc_attributes_for_difficulty_like_cpp(
                    pending.spell_id,
                    pending.difficulty_id,
                    config.difficulty_store.as_deref(),
                )
            });
            let ignores_los = effective_attributes.is_some_and(|attrs| {
                attrs[2] & wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT != 0
            });
            if !ignores_los
                && !caster.unit().world().is_within_los_in_map(
                    victim.unit().world(),
                    map,
                    wow_entities::LineOfSightOptions::default(),
                )
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::LosRejected);
            }

            let computed_power_costs = match config
                .spell_store
                .as_ref()
                .and_then(|store| store.get(pending.spell_id))
            {
                Some(spell) => {
                    let effective_spell = creature_ai_effective_spell_info_like_cpp(
                        spell,
                        pending.difficulty_id,
                        config,
                    );
                    match creature_calc_spell_power_costs_like_cpp(
                        caster,
                        &effective_spell,
                        pending.difficulty_id,
                        config,
                    ) {
                        Ok(costs) => {
                            if !creature_spell_check_power_like_cpp(caster, &costs) {
                                return Err(CreatureSpellCastValidationResultLikeCpp::PowerRejected);
                            }
                            costs
                        }
                        Err(()) => {
                            return Err(
                                CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented,
                            );
                        }
                    }
                }
                None => Vec::new(),
            };

            if config.creature_spell_requires_target_in_front_like_cpp(spell_id_u32)
                && !caster
                    .unit()
                    .world()
                    .is_in_front(victim.unit().world(), std::f32::consts::PI)
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            if let Some(attributes) = effective_attributes
                && !creature_spell_target_is_valid_attack_target_like_cpp(
                    caster,
                    victim,
                    &attributes,
                    config,
                )
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            let target_ignores_creature_type = creature_spell_tick::unit_has_aura_type_like_cpp(
                victim.unit(),
                wow_data::spell::aura_types::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS,
                config.spell_store.as_deref(),
            );
            let target_is_passenger_of_caster =
                victim.unit().subsystems().vehicle.vehicle_guid == Some(caster_guid);
            match config.evaluate_creature_target_restrictions_with_context_like_cpp(
                spell_id_u32,
                pending.difficulty_id,
                victim.race_like_cpp(),
                victim.unit().shapeshift_form_id_like_cpp(),
                target_ignores_creature_type,
                target_is_passenger_of_caster,
            ) {
                wow_world_core::session::CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed => {
                }
                wow_world_core::session::CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected => {
                    return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
                }
                wow_world_core::session::CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented => {
                    return Err(CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented);
                }
            }

            let caster_is_vehicle_or_owner = caster.unit().subsystems().vehicle.kit.is_some()
                || caster
                    .unit()
                    .subsystems()
                    .control
                    .charmer_or_owner_guid()
                    == Some(pending.target_guid);
            if !matches!(
                config.evaluate_creature_target_aura_restrictions_like_cpp(
                    spell_id_u32,
                    pending.difficulty_id,
                    caster_is_vehicle_or_owner,
                    |id| creature_spell_tick::unit_has_aura_spell_like_cpp(victim.unit(), id),
                    |state| {
                        creature_spell_tick::unit_has_aura_state_like_cpp(
                            victim.unit(),
                            state,
                            caster_guid,
                        )
                    },
                ),
                wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
            ) {
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            let hit_profile = {
                let control = &caster.unit().subsystems().control;
                let caster_uncontrolled = control.owner_guid.is_none()
                    && control.charmer_guid.is_none()
                    && !control.controlled_by_player
                    && !control.has_charm_info();
                let caster_inert = caster
                    .unit()
                    .subsystems()
                    .auras
                    .has_represented_spell_hit_aura_authority_like_cpp();
                creature_spell_validation::build_creature_spell_hit_profile_for_live_pair_like_cpp(
                    caster,
                    victim,
                    pending.spell_id,
                    pending.difficulty_id,
                    effective_attributes,
                    caster_inert,
                    caster_uncontrolled,
                    config,
                )
            };

            Ok((hit_profile, computed_power_costs, effective_attributes))
        })
    };

    let (hit_profile, computed_power_costs, effective_attributes) = match completion_check {
        Some(Ok(ok)) => ok,
        Some(Err(reason)) => {
            match reason {
                CreatureSpellCastValidationResultLikeCpp::OutOfRange => {
                    outcome.spell_range_rejections += 1;
                }
                CreatureSpellCastValidationResultLikeCpp::LosRejected => {
                    outcome.spell_los_rejections += 1;
                }
                CreatureSpellCastValidationResultLikeCpp::PowerRejected => {
                    outcome.canonical_cast_power_rejections += 1;
                }
                CreatureSpellCastValidationResultLikeCpp::TargetRejected => {
                    outcome.canonical_cast_target_rejections += 1;
                }
                CreatureSpellCastValidationResultLikeCpp::MissingTarget => {
                    outcome.canonical_cast_missing_target += 1;
                }
                _ => {
                    outcome.spell_hit_results_unrepresented += 1;
                }
            }
            if pending.spell_id > 0 && caster_guid.is_any_type_creature() {
                outcome.spell_lifecycle_events.push(
                    wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleEventLikeCpp {
                        map_id,
                        instance_id,
                        caster_guid,
                        spell_id: pending.spell_id as u32,
                        kind: wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleKindLikeCpp::Failed,
                    },
                );
            }
            append_creature_spell_interrupted_packets_like_cpp(
                &mut outcome.plan,
                caster_guid,
                map_id,
                instance_id,
                pending.spell_id,
                pending.spell_x_spell_visual_id,
                pending.cast_id,
                0,
                source_position,
                visibility_range,
            );
            return;
        }
        None => return,
    };

    let mut casters = CanonicalCreatureSpellCastersLikeCpp;
    let resets_swing = !pending.turret_ai
        && !pending.swing_reset_on_cast_start
        && effective_attributes.is_none_or(|attrs| attrs[2] & 0x0002_0000 == 0);
    if resets_swing {
        let _ = casters.with_spell_caster_mut_like_cpp(
            manager,
            map_id,
            instance_id,
            caster_guid,
            wow_entities::Creature::record_swing,
        );
    }

    let Some(hit_profile) = hit_profile else {
        let _ = casters.with_spell_caster_mut_like_cpp(
            manager,
            map_id,
            instance_id,
            caster_guid,
            wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
        );
        outcome.spell_hit_results_unrepresented += 1;
        append_creature_spell_interrupted_packets_like_cpp(
            &mut outcome.plan,
            caster_guid,
            map_id,
            instance_id,
            pending.spell_id,
            pending.spell_x_spell_visual_id,
            pending.cast_id,
            0,
            source_position,
            visibility_range,
        );
        return;
    };

    let roll = if hit_profile.requires_roll_like_cpp() {
        let roll = casters
            .with_spell_caster_mut_like_cpp(
                manager,
                map_id,
                instance_id,
                caster_guid,
                wow_entities::Creature::random_creature_spell_hit_roll_like_cpp,
            )
            .flatten();
        let Some(roll) = roll else {
            outcome.runtime_rng_authority_rejections += 1;
            return;
        };
        Some(roll)
    } else {
        None
    };
    let Some(hit_result) = resolve_creature_spell_hit_profile_like_cpp(hit_profile, roll) else {
        let _ = casters.with_spell_caster_mut_like_cpp(
            manager,
            map_id,
            instance_id,
            caster_guid,
            wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
        );
        outcome.spell_hit_results_unrepresented += 1;
        return;
    };
    if hit_profile.reflected_by_aura_like_cpp()
        && matches!(
            hit_result,
            CreatureSpellTargetHitResultLikeCpp::Reflect
                | CreatureSpellTargetHitResultLikeCpp::Deflect
        )
    {
        let school_mask = config
            .spell_store
            .as_ref()
            .and_then(|store| {
                store.hit_metadata_for_difficulty_like_cpp(
                    pending.spell_id,
                    pending.difficulty_id,
                    config.difficulty_store.as_deref(),
                )
            })
            .map_or(1_u32, |m| u32::from(m.school_mask.max(1)));
        if let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id)
            && let Some(victim) = managed.map_mut().get_typed_player_mut(pending.target_guid)
        {
            let _ = victim
                .unit_mut()
                .subsystems_mut()
                .auras
                .consume_one_spell_reflect_charge_like_cpp(school_mask);
        }
    }

    // C++ `Spell::_cast`: `TakePower()` (`Spell.cpp:3819`) before `SendSpellCooldown()` (`3831`)
    // and `SendSpellGo()` (`3843`).
    if let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id)
        && let Some(canonical_caster) = managed.map_mut().get_typed_creature_mut(caster_guid)
    {
        if !computed_power_costs.is_empty() {
            creature_spell_take_power_like_cpp(canonical_caster, &computed_power_costs);
        }
        if !pending.cooldown_started_on_cast_start
            && let Some(profile) = cooldown_profile
        {
            apply_creature_spell_cooldown_profile_like_cpp(
                canonical_caster,
                profile,
                cooldown_now_ms,
            );
        }
    }

    append_creature_spell_go_packet_like_cpp(
        &mut outcome.plan,
        caster_guid,
        pending.target_guid,
        map_id,
        instance_id,
        pending.spell_id,
        pending.spell_x_spell_visual_id,
        pending.spell_go_cast_flags,
        pending.ammo_display_id,
        pending.ammo_inventory_type,
        pending.cast_id,
        hit_result,
        source_position,
        visibility_range,
    );
    crate::creature_spell_effects::execute_creature_spell_effects_on_map_like_cpp(
        manager,
        map_id,
        instance_id,
        caster_guid,
        pending.target_guid,
        pending.spell_id,
        pending.difficulty_id,
        pending.spell_x_spell_visual_id,
        pending.cast_id,
        hit_result,
        source_position,
        visibility_range,
        config,
        &mut outcome.plan,
        &mut outcome.damaged_targets,
        pending_deaths,
    );
    outcome.canonical_cast_preconditions_passed += 1;
    if pending.spell_id > 0 && caster_guid.is_any_type_creature() {
        outcome.spell_lifecycle_events.push(
            wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleEventLikeCpp {
                map_id,
                instance_id,
                caster_guid,
                spell_id: pending.spell_id as u32,
                kind: wow_world_entities::creature_aggro_contracts::CreatureSmartSpellLifecycleKindLikeCpp::Cast,
            },
        );
    }
    match hit_result {
        CreatureSpellTargetHitResultLikeCpp::Hit => {
            outcome.spell_hits += 1;
            if pending.spell_id > 0 {
                let school_mask = config
                    .spell_store
                    .as_ref()
                    .and_then(|store| {
                        store.hit_metadata_for_difficulty_like_cpp(
                            pending.spell_id,
                            pending.difficulty_id,
                            config.difficulty_store.as_deref(),
                        )
                    })
                    .map_or(1_u32, |m| u32::from(m.school_mask.max(1)));
                outcome.spell_hit_targets.push(
                    wow_world_entities::creature_aggro_contracts::CreatureSmartSpellHitTargetEventLikeCpp {
                        map_id,
                        instance_id,
                        caster_guid,
                        target_guid: pending.target_guid,
                        spell_id: pending.spell_id as u32,
                        school_mask,
                    },
                );
            }
            let _ = casters.with_spell_caster_mut_like_cpp(
                manager,
                map_id,
                instance_id,
                caster_guid,
                wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
            );
        }
        _ => {
            outcome.spell_misses += 1;
        }
    }
}
