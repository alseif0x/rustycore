//! Validation and append of a creature spell cast plan.
//!
//! Moved out of the Session root under #619. #1263 F6-8D3a-1b: the body
//! ([`validate_and_append_creature_spell_cast_on_manager_like_cpp`]) runs on a
//! locked canonical manager, where the caster is the canonical incarnation.

use super::*;
use wow_world_entities::creature_spell_admission::CanonicalCreatureSpellCastersLikeCpp;

/// Build the live C++ 3.4.3 `WorldObject::SpellHitResult` profile for a canonical
/// `(caster, victim)` pair (`Object.cpp:2527-2670`, `Unit.cpp:2500-2637`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_creature_spell_hit_profile_for_live_pair_like_cpp(
    caster: &wow_entities::Creature,
    victim: &wow_entities::Player,
    spell_id: i32,
    difficulty_id: u8,
    effective_attributes: Option<[u32; 15]>,
    caster_hit_aura_sources_are_empty: bool,
    caster_has_no_owner_or_charmer: bool,
    config: &CreatureAggroConfigLikeCpp,
) -> Option<CreatureSpellHitProfileLikeCpp> {
    let spell_store = config.spell_store.as_ref()?;
    let base_spell = spell_store.get(spell_id)?;
    let spell = creature_ai_effective_spell_info_like_cpp(base_spell, difficulty_id, config);
    let metadata = spell_store.hit_metadata_for_difficulty_like_cpp(
        spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
    )?;
    let attributes = effective_attributes?;
    let active_effects: Vec<&wow_data::SpellEffectInfo> = spell
        .effects()
        .iter()
        .filter(|effect| {
            effect.effect != 0
                && !wow_data::spell::spell_effect_types::is_cpp_null_or_unused_noop(effect.effect)
        })
        .collect();
    let active_effect_indices: Vec<u32> = active_effects.iter().map(|e| e.effect_index).collect();
    let has_only_damage_effects = !active_effects.is_empty()
        && active_effects.iter().all(|e| {
            matches!(
                e.effect,
                wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_ENVIRONMENTAL_DAMAGE
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE_NOSCHOOL
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_WEAPON_DAMAGE
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_WEAPON_PERCENT_DAMAGE
                    | wow_data::spell::spell_effect_types::SPELL_EFFECT_NORMALIZED_WEAPON_DMG
            )
        });
    let victim_auras = &victim.unit().subsystems().auras;
    let victim_hit_authority_represented =
        victim_auras.has_represented_spell_hit_aura_authority_like_cpp();
    let target_has_no_vehicle_kit = victim.unit().subsystems().vehicle.kit.is_none();
    if !caster_hit_aura_sources_are_empty
        || !caster_has_no_owner_or_charmer
        || !victim_hit_authority_represented
        || !target_has_no_vehicle_kit
    {
        return None;
    }
    let school_mask = u32::from(metadata.school_mask.max(1));
    let stats = victim.effective_combat_stats_like_cpp();
    let victim_unit = victim.unit();
    let victim_in_front =
        victim_unit
            .world()
            .has_in_arc(std::f32::consts::PI, caster.unit().world(), 2.0);
    let victim_is_casting = victim_unit
        .current_spell(wow_entities::CurrentSpellSlot::Generic)
        .is_some()
        || victim_unit
            .current_spell(wow_entities::CurrentSpellSlot::Channeled)
            .is_some();
    let victim_is_controlled = victim_unit.has_unit_state(
        UnitState::STUNNED.bits() | UnitState::CONFUSED.bits() | UnitState::FLEEING.bits(),
    ) || victim_unit.subsystems().control.charmer_guid.is_some();
    let hit_input = CreatureSpellHitInputLikeCpp {
        metadata: &metadata,
        active_effect_indices: &active_effect_indices,
        attributes,
        has_only_damage_effects,
        self_cast: false,
        caster_level: caster.unit().data().level,
        victim_level: victim_unit.data().level,
        victim_is_player: true,
        victim_is_alive: victim_unit.is_alive(),
        victim_in_front,
        victim_is_casting,
        victim_is_controlled,
        victim_ignore_hit_direction: victim_auras.has_aura_type_like_cpp(288),
        victim_school_immunity_mask: victim_auras.aura_school_mask_like_cpp(39),
        victim_damage_immunity_mask: victim_auras.aura_school_mask_like_cpp(40),
        victim_reflect_chance_pct: victim_auras.spell_reflect_chance_like_cpp(school_mask),
        victim_deflect_spells_pct: victim_auras.total_aura_modifier_like_cpp(287),
        victim_dodge_pct: stats.dodge_pct,
        victim_parry_pct: stats.parry_pct,
        victim_block_pct: stats.block_pct,
    };
    evaluate_creature_spell_hit_profile_like_cpp(&hit_input)
}

/// Run one caster operation for `command`; `None` when the caster is gone.
fn with_command_caster_mut_like_cpp<R>(
    manager: &mut wow_map::MapManager,
    casters: &mut CanonicalCreatureSpellCastersLikeCpp,
    command: &CreatureSpellCastPlanLikeCpp,
    operation: impl FnOnce(&mut wow_entities::Creature) -> R,
) -> Option<R> {
    casters.with_spell_caster_mut_like_cpp(
        manager,
        command.map_id,
        command.instance_id,
        command.caster_guid,
        operation,
    )
}

/// The cast validation and append body on a locked canonical manager, with the
/// caster's engagement, timers and RNG on its canonical incarnation.
pub(crate) fn validate_and_append_creature_spell_cast_on_manager_like_cpp(
    manager: &mut wow_map::MapManager,
    casters: &mut CanonicalCreatureSpellCastersLikeCpp,
    command: &CreatureSpellCastPlanLikeCpp,
    difficulty_id: u8,
    turret_ai: bool,
    config: &CreatureAggroConfigLikeCpp,
    plan: &mut RuntimePlan,
    damaged_targets: &mut Vec<
        wow_world_entities::creature_aggro_contracts::CreatureSmartDamagedTargetEventLikeCpp,
    >,
    pending_deaths: Option<&mut Vec<Result<super::PendingMapPlayerDeath, &'static str>>>,
) -> CreatureSpellCastValidationResultLikeCpp {
    const SPELL_RANGE_MELEE_LIKE_CPP: u8 = 0x01;
    const SPELL_RANGE_RANGED_LIKE_CPP: u8 = 0x02;

    let caster_facts = casters.with_spell_caster_like_cpp(
        manager,
        command.map_id,
        command.instance_id,
        command.caster_guid,
        |caster| {
            let target_is_combat_or_threat = caster.ai_ownership().combat_target
                == Some(command.target_guid)
                || caster
                    .unit()
                    .subsystems()
                    .combat
                    .threat_ref(command.target_guid)
                    .is_some_and(|reference| !reference.is_offline());
            if !caster.is_alive()
                || caster.state() != wow_entities::CreatureAiState::InCombat
                || !target_is_combat_or_threat
                || caster.creature_spell_engagement_epoch_like_cpp() != command.engagement_epoch
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            }
            // C++ `Spell::prepare` (`Spell.cpp:3453`): reject starting a second
            // non-melee cast while `UnitState::CASTING` or a tracked non-instant
            // cast is already active on this creature.
            if caster.unit().has_unit_state(UnitState::CASTING.bits())
                || caster.active_creature_noninstant_cast_like_cpp().is_some()
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::CastingInProgress);
            }
            // The planning phase read this creature before the canonical tick
            // could replace it. Prove the live caster is still that incarnation
            // before any cooldown, timer or RNG state is consumed from it.
            if !command.caster_incarnation.matches_like_cpp(caster) {
                return Err(CreatureSpellCastValidationResultLikeCpp::CasterIncarnationRejected);
            }
            let caster_hit_aura_sources_are_empty = caster
                .unit()
                .subsystems()
                .auras
                .has_represented_spell_hit_aura_authority_like_cpp();
            let caster_has_no_owner_or_charmer = {
                let control = &caster.unit().subsystems().control;
                control.owner_guid.is_none()
                    && control.charmer_guid.is_none()
                    && !control.controlled_by_player
                    // C++ CanHaveGlobalCooldown treats any Creature with CharmInfo
                    // as controlled even if its owner/charmer GUIDs are
                    // momentarily empty. Keep that GCD-bearing surface outside
                    // this stock-AI slice.
                    && !control.has_charm_info()
            };
            Ok((
                caster.runtime_elapsed_ms_like_cpp(),
                caster_hit_aura_sources_are_empty,
                caster_has_no_owner_or_charmer,
            ))
        },
    );
    let (cooldown_now_ms, caster_hit_aura_sources_are_empty, caster_has_no_owner_or_charmer) =
        match caster_facts {
            None => return CreatureSpellCastValidationResultLikeCpp::MissingTarget,
            Some(Err(result)) => return result,
            Some(Ok(facts)) => facts,
        };
    let cooldown_profile = u32::try_from(command.spell_id).ok().and_then(|spell_id| {
        creature_ai_spell_cooldown_profile_like_cpp(spell_id, difficulty_id, config)
    });
    // `UnitAI::DoSpellAttackIfReady` resets BASE_ATTACK once its raw-max
    // combat-range gate admitted the attempt. Nothing the closure below reads
    // depends on the swing timer, so the reset is applied right after it.
    let mut turret_attempt_resets_swing = false;
    let Some(managed) = manager.find_map(u32::from(command.map_id), command.instance_id) else {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    };
    let prepared = {
        let map = managed.map();
        map.with_creature_like_cpp(command.caster_guid, |caster| {
            // A canonical replacement can hold the same GUID as the legacy creature
            // the plan was built from. Validating, starting cooldowns and publishing
            // START/GO from it while the timers and RNG come from the stale legacy
            // creature would mix two incarnations, so require the same identity here
            // too.
            if !command.caster_incarnation.matches_like_cpp(caster) {
                return Err(CreatureSpellCastValidationResultLikeCpp::CasterIncarnationRejected);
            }
            let Some(victim) = map.get_typed_player(command.target_guid) else {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            };
            if !caster.unit().is_alive() || !victim.unit().is_alive() {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            }
            // C++ constructs `MessageDistDeliverer` from the live caster during
            // `SendSpellGo`; it does not reuse the earlier AI-selection position.
            // Snapshot both fanout inputs from the same canonical caster whose
            // range, LOS and hit preconditions are validated below.
            let source_position = caster.unit().world().position();
            let visibility_range = caster.unit().world().get_visibility_range(map);
            let Some(spell_id_u32) = u32::try_from(command.spell_id).ok() else {
                return Err(CreatureSpellCastValidationResultLikeCpp::MissingTarget);
            };
            let Some(range) =
                creature_ai_effective_spell_range_like_cpp(spell_id_u32, difficulty_id, config)
            else {
                return Err(CreatureSpellCastValidationResultLikeCpp::OutOfRange);
            };

            let caster_reach = caster.unit().world().combat_reach().max(0.0);
            let victim_reach = victim.unit().world().combat_reach().max(0.0);
            let reach_sum = caster_reach + victim_reach;
            let melee_range = (reach_sum + 4.0 / 3.0).max(NOMINAL_MELEE_RANGE_LIKE_CPP);
            let mut minimum = range.range_min[0].max(0.0);
            let mut maximum = range.range_max[0].max(0.0);
            let turret_combat_maximum = maximum + reach_sum;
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
            let caster_movement = caster.unit().movement_flags_like_cpp();
            let victim_movement = victim.unit().movement_flags_like_cpp();
            if caster_movement.intersects(MovementFlag::MASK_MOVING)
                && victim_movement.intersects(MovementFlag::MASK_MOVING)
                && !caster_movement.contains(MovementFlag::WALKING)
                && !victim_movement.contains(MovementFlag::WALKING)
            {
                // C++ `Spell::GetMinMaxRange(true)` adds this latency allowance
                // when both units run and the target is a player.
                maximum += 8.0 / 3.0;
            }
            let distance_sq = caster
                .unit()
                .world()
                .position()
                .distance_sq(&victim.unit().world().position());
            // `TurretAI::DoSpellAttackIfReady` first uses strict
            // `IsWithinCombatRange` with the raw spell max plus combat reaches;
            // `Spell::CheckRange(true)` (including moving allowance) follows.
            if turret_ai && distance_sq >= turret_combat_maximum * turret_combat_maximum {
                return Err(CreatureSpellCastValidationResultLikeCpp::OutOfRange);
            }
            if turret_ai {
                // `UnitAI::DoSpellAttackIfReady` calls `CastSpell` after only the
                // raw-max combat-range gate, then resets BASE_ATTACK regardless of
                // whether Spell::CheckRange/CheckCast rejects min range or LOS.
                turret_attempt_resets_swing = true;
            }
            let spell_school_mask = config
                .spell_store
                .as_ref()
                .and_then(|store| {
                    store.hit_metadata_for_difficulty_like_cpp(
                        command.spell_id,
                        difficulty_id,
                        config.difficulty_store.as_deref(),
                    )
                })
                .map_or(0_u32, |meta| u32::from(meta.school_mask));
            if spell_school_mask != 0
                && caster
                    .unit()
                    .subsystems()
                    .spells
                    .history
                    .is_school_locked(
                        spell_school_mask,
                        wow_world_core::session::unix_now_ms_like_cpp(),
                    )
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::CooldownRejected);
            }
            if cooldown_profile.is_some_and(|profile| {
                !profile.passive
                    && (caster.unit().subsystems().spells.history.has_cooldown(
                        profile.spell_id,
                        profile.category_id,
                        cooldown_now_ms,
                    ) || !caster
                        .unit()
                        .subsystems()
                        .spells
                        .history
                        .has_charge_at_like_cpp(
                            profile.charge_category_id,
                            profile.max_charges,
                            cooldown_now_ms,
                        ))
            }) {
                // C++ Spell::CheckCast (`SpellHistory::IsReady`) rejects this
                // attempt before hit resolution when on cooldown or out of charges.
                // CombatAI still executes its following ScheduleEvent, and
                // TurretAI has already reset BASE_ATTACK after calling CastSpell.
                return Err(CreatureSpellCastValidationResultLikeCpp::CooldownRejected);
            }
            if distance_sq > maximum * maximum || (minimum > 0.0 && distance_sq < minimum * minimum)
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::OutOfRange);
            }
            let effective_attributes = config.spell_store.as_ref().and_then(|store| {
                store.misc_attributes_for_difficulty_like_cpp(
                    command.spell_id,
                    difficulty_id,
                    config.difficulty_store.as_deref(),
                )
            });
            let ignores_line_of_sight = effective_attributes.is_some_and(|attributes| {
                attributes[2] & wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT != 0
            });
            if !ignores_line_of_sight
                && !caster.unit().world().is_within_los_in_map(
                    victim.unit().world(),
                    map,
                    wow_entities::LineOfSightOptions::default(),
                )
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::LosRejected);
            }

            // C++ `Spell::CheckCast` -> `Spell::CheckPower()` (`Spell.cpp:5979, 7170-7212`):
            // compute live creature power costs and reject (`SPELL_FAILED_NO_POWER`) when
            // canonical health/power is insufficient. CombatAI still drains its repeat
            // schedule and TurretAI has already armed `turret_attempt_resets_swing`.
            let computed_power_costs = match config
                .spell_store
                .as_ref()
                .and_then(|store| store.get(command.spell_id))
            {
                Some(spell) => {
                    let effective_spell =
                        creature_ai_effective_spell_info_like_cpp(spell, difficulty_id, config);
                    match creature_calc_spell_power_costs_like_cpp(
                        caster,
                        &effective_spell,
                        difficulty_id,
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
                // C++ `Spell::CheckCast` (`SPELL_FACING_FLAG_INFRONT` -> `SPELL_FAILED_UNIT_NOT_INFRONT`).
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
                // C++ Spell::CheckCast rejects this before melee hit resolution.
                // Preserve the queued CombatAI repeat and exact RNG authority so
                // its following ScheduleEvent can draw the next delay.
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            // C++ `SpellInfo::CheckTargetCreatureType` & `CheckExplicitTarget`
            // (`SpellInfo.cpp:2269-2275, 2416-2434`) run before target aura
            // restrictions.
            let target_ignores_creature_type = creature_spell_tick::unit_has_aura_type_like_cpp(
                victim.unit(),
                wow_data::spell::aura_types::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS,
                config.spell_store.as_deref(),
            );
            let target_is_passenger_of_caster =
                victim.unit().subsystems().vehicle.vehicle_guid == Some(command.caster_guid);
            match config.evaluate_creature_target_restrictions_with_context_like_cpp(
                spell_id_u32,
                difficulty_id,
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

            let caster_is_vehicle_or_target_is_charmer_or_owner = caster
                .unit()
                .subsystems()
                .vehicle
                .kit
                .is_some()
                || caster
                    .unit()
                    .subsystems()
                    .control
                    .charmer_or_owner_guid()
                    == Some(command.target_guid);
            if !matches!(
                config.evaluate_creature_target_aura_restrictions_like_cpp(
                    spell_id_u32,
                    difficulty_id,
                    caster_is_vehicle_or_target_is_charmer_or_owner,
                    |id| creature_spell_tick::unit_has_aura_spell_like_cpp(victim.unit(), id),
                    |state| {
                        creature_spell_tick::unit_has_aura_state_like_cpp(
                            victim.unit(),
                            state,
                            command.caster_guid,
                        )
                    },
                ),
                wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
            ) {
                // C++ `SpellInfo::CheckTarget` (`SpellInfo.cpp:2298-2315`) returns
                // `SPELL_FAILED_TARGET_AURASTATE` before hit resolution.
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            if wow_world_spell::spell_scripts::run_map_check_cast_hook_like_cpp(
                map,
                command.map_id,
                config.spell_script_names_store.as_deref(),
                command.spell_id,
                command.caster_guid,
                command.target_guid,
            )
            .is_some()
            {
                return Err(CreatureSpellCastValidationResultLikeCpp::TargetRejected);
            }

            let represented_cast = (|| {
                let hit_profile = build_creature_spell_hit_profile_for_live_pair_like_cpp(
                    caster,
                    victim,
                    command.spell_id,
                    difficulty_id,
                    effective_attributes,
                    caster_hit_aura_sources_are_empty,
                    caster_has_no_owner_or_charmer,
                    config,
                )?;
                let auras = &caster.unit().subsystems().auras;
                let can_build_log_data = auras.has_complete_spell_cast_log_aura_authority_like_cpp()
                    || auras.has_represented_spell_hit_aura_authority_like_cpp();
                Some((hit_profile, can_build_log_data))
            })();
            let (hit_profile, can_build_log_data) =
                represented_cast.map_or((None, false), |(profile, log_ok)| (Some(profile), log_ok));
            Ok((
                hit_profile,
                source_position,
                visibility_range,
                can_build_log_data,
                computed_power_costs,
            ))
        })
    };
    if turret_attempt_resets_swing
        && with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::record_swing,
        )
        .is_none()
    {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    }
    let (hit_profile, source_position, visibility_range, can_build_log_data, computed_power_costs) =
        match prepared {
            Some(Ok(prepared)) => prepared,
            Some(Err(result)) => return result,
            None => return CreatureSpellCastValidationResultLikeCpp::MissingTarget,
        };
    if command.cast_time_ms > 0 {
        // Non-instant (`cast_time_ms > 0`) cast (`Spell::prepare`, `Spell.cpp:3526-3574`):
        // verify hit-profile & cast-log authority before committing `SMSG_SPELL_START`
        // so an unrepresented avoidance/log case fails closed cleanly instead of
        // stranding a live cast bar. Hit roll, `TakePower`, cooldowns (unless
        // `SPELL_ATTR12_START_COOLDOWN_ON_CAST_START`), and `SMSG_SPELL_GO` run
        // on completion in `advance_pending_creature_noninstant_casts_on_manager_like_cpp`.
        if hit_profile.filter(|_| can_build_log_data).is_none() {
            if with_command_caster_mut_like_cpp(
                manager,
                casters,
                command,
                wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
            )
            .is_none()
            {
                return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
            }
            return CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented;
        }
        return creature_spell_noninstant::start_creature_noninstant_cast_on_manager_like_cpp(
            manager,
            command,
            difficulty_id,
            turret_ai,
            cooldown_now_ms,
            cooldown_profile,
            source_position,
            visibility_range,
            config,
            plan,
        );
    }
    if !turret_ai
        && creature_ai_successful_untriggered_spell_resets_combat_timers_like_cpp(
            command,
            difficulty_id,
            config,
        )
        // `Spell::ResetCombatTimers` rearms BASE_ATTACK before the same map
        // update can reach `DoMeleeAttackIfReady` (Spell.cpp:8363-8372).
        && with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::record_swing,
        )
        .is_none()
    {
        return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
    }
    // At this point C++ may have returned before its melee hit roll
    // (immunity/reflection) or after consuming it (avoidance/facing). The
    // exact shared-RNG position is therefore unknowable. Tombstone exact
    // creature-spell RNG accreditation; the pre-existing transitional
    // melee and movement runtimes remain available as best-effort work.
    let Some(hit_profile) = hit_profile.filter(|_| can_build_log_data) else {
        if with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
        )
        .is_none()
        {
            return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
        }
        return CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented;
    };
    let roll = if hit_profile.requires_roll_like_cpp() {
        let Some(roll) = with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::random_creature_spell_hit_roll_like_cpp,
        ) else {
            return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
        };
        let Some(roll) = roll else {
            return CreatureSpellCastValidationResultLikeCpp::RuntimeRngAuthorityRejected;
        };
        Some(roll)
    } else {
        None
    };
    let Some(hit_result) = resolve_creature_spell_hit_profile_like_cpp(hit_profile, roll) else {
        let _ = with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
        );
        return CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented;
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
                    command.spell_id,
                    difficulty_id,
                    config.difficulty_store.as_deref(),
                )
            })
            .map_or(1_u32, |m| u32::from(m.school_mask.max(1)));
        if let Some(managed) = manager.find_map_mut(u32::from(command.map_id), command.instance_id)
            && let Some(victim) = managed.map_mut().get_typed_player_mut(command.target_guid)
        {
            let _ = victim
                .unit_mut()
                .subsystems_mut()
                .auras
                .consume_one_spell_reflect_charge_like_cpp(school_mask);
        }
    }
    // C++ `Spell::cast`: `TakePower()` (`Spell.cpp:3819`) deducts power BEFORE
    // `SendSpellCooldown()` (`3831`) and `SendSpellGo()` (`3843`), so
    // `SpellCastLogData::Initialize` observes post-deduction power amounts.
    let full_log_data = {
        let Some(managed) = manager.find_map_mut(u32::from(command.map_id), command.instance_id)
        else {
            return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
        };
        let Some(canonical_caster) = managed
            .map_mut()
            .get_typed_creature_mut(command.caster_guid)
        else {
            return CreatureSpellCastValidationResultLikeCpp::MissingTarget;
        };
        if !computed_power_costs.is_empty() {
            creature_spell_take_power_like_cpp(canonical_caster, &computed_power_costs);
        }
        if let Some(profile) = cooldown_profile
            && !profile.passive
            && ((profile.charge_category_id != 0
                && profile.max_charges > 0
                && profile.charge_recovery_time_ms > 0)
                || profile.recovery_time_ms != 0
                || profile.category_recovery_time_ms != 0)
        {
            let history = &mut canonical_caster.unit_mut().subsystems_mut().spells.history;
            // C++ `Unit::Update` runs `SpellHistory::Update()` before AI cast
            // execution so expired charges are popped before `ConsumeCharge`
            // appends to the tail of the recharge queue (`SpellHistory.cpp:242, 819`).
            history.update(cooldown_now_ms);
            // C++ `SpellHistory::HandleCooldowns` (`SpellHistory.cpp:257-276`):
            // if `ConsumeCharge` succeeds it returns early without starting normal
            // spell/category cooldowns.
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
        let Some(log_data) = creature_spell_cast_log_data_with_costs_like_cpp(
            canonical_caster,
            &computed_power_costs,
            difficulty_id,
        ) else {
            return CreatureSpellCastValidationResultLikeCpp::HitResultUnrepresented;
        };
        log_data
    };
    // Validation and allocation share the already-held canonical manager guard.
    // Player and creature casts use one Map sequence, never process-local IDs.
    let counter = manager
        .find_map_mut(u32::from(command.map_id), command.instance_id)
        .expect("validated map remains present under its manager guard")
        .map_mut()
        .generate_low_guid_like_cpp(HighGuid::Cast)
        .expect("Cast is a supported map GUID sequence");
    let cast_id = represented_spell_cast_guid_for_map_like_cpp(
        command.caster_guid.realm_id(),
        command.map_id,
        command.spell_id,
        counter,
    );
    append_committed_creature_spell_packets_like_cpp(
        plan,
        command,
        cast_id,
        hit_result,
        source_position,
        visibility_range,
        &full_log_data,
    );
    crate::creature_spell_effects::execute_creature_spell_effects_on_map_like_cpp(
        manager,
        command.map_id,
        command.instance_id,
        command.caster_guid,
        command.target_guid,
        command.spell_id,
        difficulty_id,
        command.spell_x_spell_visual_id,
        cast_id,
        hit_result,
        source_position,
        visibility_range,
        config,
        plan,
        damaged_targets,
        pending_deaths,
    );
    if hit_result == CreatureSpellTargetHitResultLikeCpp::Hit {
        // C++ enters HandleLaunchPhase before SendSpellGo. Every HIT target
        // consumes at least the unconditional `roll_chance_f(critChance)` in
        // PreprocessSpellLaunch, followed by effect-specific value/variance
        // draws. Stop later creature-spell schedules or hit results from
        // claiming an exact shared-RNG position after a hit.
        let _ = with_command_caster_mut_like_cpp(
            manager,
            casters,
            command,
            wow_entities::Creature::invalidate_runtime_rng_authority_like_cpp,
        );
    }
    CreatureSpellCastValidationResultLikeCpp::Ready(hit_result)
}

/// Read-only snapshot of a spawned in-world `GAMEOBJECT_TYPE_SPELL_FOCUS` (`8`)
/// or `GAMEOBJECT_TYPE_UI_LINK` (`48`) object for `Spell::SearchSpellFocus`
/// (`Spell.cpp:2308-2315`, `GridNotifiers.h:696-716`).
pub(crate) struct SpawnedSpellFocusLikeCpp {
    pub position: wow_core::Position,
    pub phase_shift: wow_entities::PhaseShift,
    pub combat_reach: f32,
    pub focus_type: u32,
    pub radius: u32,
    pub map_visibility_range: f32,
}

/// Snapshot all spawned in-world spell-focus GameObjects on `(map_id, instance_id)`
/// once before borrowing `&mut Creature` in `collect_creature_spell_actions_on_store_like_cpp`.
pub(crate) fn snapshot_map_spell_focus_objects_like_cpp(
    manager: &wow_map::MapManager,
    map_id: u16,
    instance_id: u32,
) -> Vec<SpawnedSpellFocusLikeCpp> {
    let Some(managed) = manager.find_map(u32::from(map_id), instance_id) else {
        return Vec::new();
    };
    let map = managed.map();
    let vis_range = map.visibility_range();
    let mut out = Vec::new();
    for guid in map.game_event_smart_ai_target_guids_like_cpp().1 {
        let Some(go) = map.get_typed_game_object(guid) else {
            continue;
        };
        let world = go.world();
        if !world.object().is_in_world() || !go.is_spawned_like_cpp() {
            continue;
        }
        let Some(source) = go.represented_spell_focus_use_source_like_cpp() else {
            continue;
        };
        out.push(SpawnedSpellFocusLikeCpp {
            position: world.position(),
            phase_shift: world.phase_shift().clone(),
            combat_reach: world.combat_reach(),
            focus_type: source.focus_type,
            radius: source.radius,
            map_visibility_range: vis_range,
        });
    }
    out
}

/// C++ `Spell::CheckCast` (`Spell.cpp:5951-5959`) + `Spell::SearchSpellFocus`
/// (`Spell.cpp:2308-2315`) + `GameObjectFocusCheck` (`GridNotifiers.h:696-716`,
/// `GridNotifiersImpl.h:208-226`): satisfied by `SPELL_AURA_PROVIDE_SPELL_FOCUS`
/// OR a nearby spawned same-phase `SpellFocus`/`UILink` GameObject within 3D
/// `radius + go.combat_reach + caster.combat_reach` and map visibility range.
pub(crate) fn creature_has_spell_focus_like_cpp(
    creature: &wow_entities::Creature,
    focus_id: u16,
    spell_store: Option<&wow_data::SpellStore>,
    map_focus_objects: &[SpawnedSpellFocusLikeCpp],
) -> bool {
    if crate::creature_spell_tick::unit_has_provide_spell_focus_aura_like_cpp(
        creature.unit(),
        focus_id,
        spell_store,
    ) {
        return true;
    }
    let caster_pos = creature.position();
    let caster_phase = creature.phase_shift();
    let caster_reach = creature.unit().world().combat_reach().max(0.0);
    let want = u32::from(focus_id);
    map_focus_objects.iter().any(|go| {
        if go.focus_type != want || !caster_phase.can_see(&go.phase_shift) {
            return false;
        }
        let max_dist = (go.radius as f32 + go.combat_reach.max(0.0) + caster_reach)
            .min(go.map_visibility_range.max(0.0));
        go.position.is_within_dist(&caster_pos, max_dist)
    })
}
