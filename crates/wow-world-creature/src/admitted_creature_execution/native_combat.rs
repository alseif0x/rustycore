//! The same admitted combat future, with required Player death callbacks at
//! the lethal damage sites. Every synchronous Map borrow ends before await.

use super::*;

mod helpers;
use self::helpers::*;

pub async fn run_admitted_creature_combat_phases_with_native_death(
    admission: &AdmittedCreatureExecutionLikeCpp,
    manager: &SharedCanonicalMapManager,
    lease: &SharedCreatureExecutionLeaseLikeCpp,
    inputs: AdmittedCreatureCombatPhaseInputsLikeCpp<'_>,
    combat_call: &mut MapPlayerCombatCallback<'_>,
    submit_respawns: &mut (
             dyn FnMut(&mut Vec<wow_persistence::RespawnPersistenceMutationLikeCpp>) + Send
         ),
) -> Result<AdmittedCreatureCombatPhasesOutcomeLikeCpp, NativePlayerDeathFailure> {
    let owner = CreatureExecutionOwnerLikeCpp::CanonicalAdmitted;
    let admitted = {
        let manager = manager
            .lock()
            .map_err(|_| "Combat Map lock is unavailable")?;
        admit_and_claim_admitted_creature_execution_like_cpp(admission, &manager, lease, owner)
    };
    let mut outcome = AdmittedCreatureCombatPhasesOutcomeLikeCpp::refused_like_cpp(admitted, owner);
    if !admitted.is_admitted_like_cpp() {
        return Ok(outcome);
    }
    let (pending, difficulties) = {
        let mut manager = manager
            .lock()
            .map_err(|_| "Player melee Map lock is unavailable")?;
        outcome.player_melee.attackers_seen = inputs.player_melee_attackers.len();
        collect_player_melee_swings_on_manager_like_cpp(
            &mut manager,
            inputs.player_melee_attackers,
            admission.diff_ms,
            inputs.player_melee_phase_state,
            &mut outcome.player_melee,
        )
    };
    outcome.player_melee.swings_ready = pending.len();
    for swing in pending {
        let death = {
            let mut manager = manager
                .lock()
                .map_err(|_| "Player melee Map lock is unavailable")?;
            if !admission.fence_like_cpp(&manager).is_admitted_like_cpp() {
                return Err("Player melee admission changed during callback".into());
            }
            let mut death = None;
            super::super::player_tick::execute_player_melee_swing_before_native_death(
                &mut manager,
                &mut CanonicalPlayerMeleeCreatureVictimsLikeCpp,
                &swing,
                &difficulties,
                admission.diff_ms,
                inputs.config,
                &mut outcome.player_melee,
                Some(&mut death),
            );
            death
        };
        if let Some(death) = death {
            combat_call(MapPlayerCombatCall::NativeDeath(death?)).await?;
        }
    }
    outcome
        .melee
        .plan
        .events
        .extend(outcome.player_melee.plan.events.drain(..));
    let mut selection = admission.objects.clone();
    {
        let mut manager = manager
            .lock()
            .map_err(|_| "Creature combat Map lock is unavailable")?;
        if !admission.fence_like_cpp(&manager).is_admitted_like_cpp() {
            return Err("Creature combat admission changed during callback".into());
        }
        outcome.lifecycle.record_module_events_like_cpp = inputs.record_creature_module_events;
        run_creature_lifecycle_phase_on_manager_like_cpp(
            &mut manager,
            &admission.maps,
            &mut selection,
            inputs.terrain,
            inputs.map_store,
            inputs.now,
            &mut outcome.lifecycle,
        );
        outcome.admitted_diff_ms = admission.diff_ms;
        outcome.admitted_creatures = selection
            .iter()
            .filter_map(|obj| {
                u16::try_from(obj.map_id)
                    .ok()
                    .map(|m| (m, obj.instance_id, obj.creature_guid))
            })
            .collect();
    }
    submit_respawns(&mut outcome.lifecycle.respawn_db_mutations);
    let spell_pending_deaths = {
        let mut manager = manager
            .lock()
            .map_err(|_| "Creature phase Map lock is unavailable")?;
        if manager.tick_coordination_like_cpp()
            != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(admission.tick_epoch)
            || admission.maps.iter().any(|map| {
                manager.map_incarnation_like_cpp(wow_map::MapKey::new(map.map_id, map.instance_id))
                    != Some(map.incarnation)
            })
        {
            return Err("Creature phase Map admission changed after respawn submission".into());
        }
        capture_new_selection_record_identities_like_cpp(&manager, &mut selection)?;
        run_creature_movement_phase_on_manager_like_cpp(
            &mut manager,
            &admission.maps,
            &selection,
            inputs.terrain,
            inputs.mmap_config,
            inputs.mmap_pathfinder,
            inputs.resolve_waypoint_path,
            inputs.chase_targets,
            admission.diff_ms,
            &mut outcome.movement,
        );
        outcome.clock_advanced_ms =
            (outcome.movement.creatures_seen as u64).saturating_mul(u64::from(admission.diff_ms));
        let aggro = run_creature_aggro_phase_on_manager_like_cpp(
            &mut manager,
            &admission.maps,
            &selection,
            inputs.terrain,
            inputs.aggro_candidates,
            inputs.config,
        );
        outcome.aggro = aggro.outcome;
        outcome.aggro_committed_starts = aggro.committed_starts;
        outcome.aggro_committed_stops = aggro.committed_stops;
        let mut spell_deaths = Vec::new();
        super::combat_phases::run_creature_spell_phase_on_manager_with_native_death_like_cpp(
            &mut manager,
            &admission.maps,
            &selection,
            inputs.config,
            &mut outcome.spell,
            Some(&mut spell_deaths),
        );
        outcome.spell_phase_executed = true;
        spell_deaths
    };
    for death in spell_pending_deaths {
        combat_call(MapPlayerCombatCall::NativeDeath(death?)).await?;
    }
    let pending = {
        let mut manager = manager
            .lock()
            .map_err(|_| "Creature melee Map lock is unavailable")?;
        let mut store = AdmittedCanonicalCreatureStoreLikeCpp::new_like_cpp(
            &mut manager,
            &admission.maps,
            &selection,
        );
        collect_creature_melee_swings_on_store_like_cpp(&mut store, &mut outcome.melee)
    };
    for mut swing in pending {
        let (prepared, committed, primary_creature_identity) = {
            let mut manager = manager
                .lock()
                .map_err(|_| "Creature melee Map lock is unavailable")?;
            if manager.tick_coordination_like_cpp()
                != wow_map::MapTickCoordinationStateLikeCpp::AwaitingSessions(admission.tick_epoch)
                || admission.maps.iter().any(|map| {
                    manager
                        .map_incarnation_like_cpp(wow_map::MapKey::new(map.map_id, map.instance_id))
                        != Some(map.incarnation)
                })
            {
                return Err("Creature melee Map admission changed during callback".into());
            }
            if !selected_creature_record_is_current_like_cpp(
                &manager,
                &selection,
                swing.map_id,
                swing.instance_id,
                swing.attacker_guid,
            ) {
                return Err("Creature melee selected record changed before calculation".into());
            }
            let mut primary_creature_identity = if swing.victim_guid.is_player() {
                None
            } else {
                manager
                    .find_map(u32::from(swing.map_id), swing.instance_id)
                    .and_then(|managed| {
                        managed.map().with_creature_like_cpp(
                            swing.victim_guid,
                            super::admission::canonical_creature_record_identity_like_cpp,
                        )
                    })
            };
            let first_command = outcome.melee.commands.len();
            let prepared = super::super::creature_melee_tick::prepare_creature_melee_swing_like_cpp(
                &mut manager,
                &mut CanonicalCreatureMeleeAttackersLikeCpp,
                swing,
                inputs.config,
                &mut outcome.melee,
            );
            if let Some(ref prepared_swing) = prepared
                && prepared_swing.swing.victim_guid != swing.victim_guid
            {
                swing = prepared_swing.swing;
                primary_creature_identity = if swing.victim_guid.is_player() {
                    None
                } else {
                    manager
                        .find_map(u32::from(swing.map_id), swing.instance_id)
                        .and_then(|managed| {
                            managed.map().with_creature_like_cpp(
                                swing.victim_guid,
                                super::admission::canonical_creature_record_identity_like_cpp,
                            )
                        })
                };
            }
            if prepared.is_some()
                && !swing.victim_guid.is_player()
                && primary_creature_identity.is_none()
            {
                return Err("Creature melee primary Creature identity is unavailable".into());
            }
            let commands = outcome
                .melee
                .commands
                .drain(first_command..)
                .collect::<Vec<_>>();
            let mut committed_calls = Vec::with_capacity(commands.len());
            for command in commands {
                let mut committed_call =
                    super::super::native_player_death::capture_committed_creature_melee(
                        &manager, command,
                    )?;
                attach_matching_attack_start_like_cpp(&mut outcome, &mut committed_call);
                committed_calls.push(committed_call);
            }
            (prepared, committed_calls, primary_creature_identity)
        };
        for committed_call in committed {
            let primary_player = Some((
                committed_call.handle,
                committed_call.map_key,
                committed_call.map_incarnation,
                committed_call.residence_revision,
            ));
            combat_call(MapPlayerCombatCall::CommittedCreatureMelee(committed_call)).await?;
            let manager = manager
                .lock()
                .map_err(|_| "Melee callback Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err(
                    "Creature melee selection or Player residence changed during callback".into(),
                );
            }
        }
        let Some(mut prepared) = prepared else {
            continue;
        };

        let mut primary_player = None;
        if swing.victim_guid.is_player() {
            let committed_call = {
                let manager = manager
                    .lock()
                    .map_err(|_| "Creature melee absorb Map lock is unavailable")?;
                let command = super::super::creature_melee_tick::primary_creature_melee_prefix_command_like_cpp(
                    &manager,
                    &prepared,
                    prepared.damage,
                )
                .ok_or("Creature melee primary Player disappeared before absorb callbacks")?;
                let mut committed_call =
                    super::super::native_player_death::capture_committed_creature_melee(
                        &manager, command,
                    )?;
                committed_call.presentation_stage =
                    wow_world_core::session::mailbox::CreatureMeleePresentationStageLikeCpp::AbsorbOnly;
                attach_matching_attack_start_like_cpp(&mut outcome, &mut committed_call);
                committed_call
            };
            primary_player = Some((
                committed_call.handle,
                committed_call.map_key,
                committed_call.map_incarnation,
                committed_call.residence_revision,
            ));
            combat_call(MapPlayerCombatCall::CommittedCreatureMelee(committed_call)).await?;
            let manager = manager
                .lock()
                .map_err(|_| "Creature melee absorb callback Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection or primary Player residence changed after absorb callbacks".into());
            }
        } else {
            let absorb_events = {
                let manager = manager
                    .lock()
                    .map_err(|_| "Creature melee absorb Map lock is unavailable")?;
                if !selected_swing_and_primary_residence_are_current_like_cpp(
                    &manager,
                    admission,
                    &selection,
                    &swing,
                    None,
                    primary_creature_identity,
                ) {
                    return Err("Creature melee selection changed before absorb callbacks".into());
                }
                let mut events: Vec<_> = take_committed_attack_start_like_cpp(
                    &mut outcome.aggro_committed_starts,
                    &mut outcome.aggro.plan,
                    swing.attacker_guid,
                    swing.victim_guid,
                    swing.map_id,
                    swing.instance_id,
                )
                .map(|(_, events)| events)
                .unwrap_or_default();
                events.extend(prepared.state.creature_victim_absorb_events.drain(..));
                events
            };
            if !absorb_events.is_empty() {
                combat_call(ordered_combat_events_like_cpp(
                    absorb_events,
                    admission,
                    swing.map_id,
                    swing.instance_id,
                )?)
                .await?;
                let manager = manager
                    .lock()
                    .map_err(|_| "Creature absorb callback Map lock is unavailable")?;
                if !selected_swing_and_primary_residence_are_current_like_cpp(
                    &manager,
                    admission,
                    &selection,
                    &swing,
                    None,
                    primary_creature_identity,
                ) {
                    return Err("Creature melee selection changed after absorb callbacks".into());
                }
            }
        }

        let (split_identities, difficulty_id) = {
            let manager = manager
                .lock()
                .map_err(|_| "Creature split snapshot Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection changed before split snapshot".into());
            }
            let difficulty_id = manager
                .find_map(u32::from(swing.map_id), swing.instance_id)
                .map(|managed| managed.difficulty())
                .unwrap_or(0);
            let identities = inputs
                .config
                .spell_store
                .as_deref()
                .map_or_else(Vec::new, |spells| {
                    super::super::creature_melee_split::split_aura_identities_like_cpp(
                        &manager,
                        swing.map_id,
                        swing.instance_id,
                        swing.victim_guid,
                        spells,
                        difficulty_id,
                        inputs.config.difficulty_store.as_deref(),
                    )
                });
            (identities, difficulty_id)
        };
        if let Some(spell_store) = inputs.config.spell_store.as_deref() {
            for identity in split_identities {
                let entry = {
                    let mut manager = manager
                        .lock()
                        .map_err(|_| "Creature split entry Map lock is unavailable")?;
                    if !selected_swing_and_primary_residence_are_current_like_cpp(
                        &manager,
                        admission,
                        &selection,
                        &swing,
                        primary_player,
                        primary_creature_identity,
                    ) {
                        return Err("Creature melee selection changed before split entry".into());
                    }
                    super::super::creature_melee_split::apply_melee_split_entry_like_cpp(
                        &mut manager,
                        swing.map_id,
                        swing.instance_id,
                        swing.attacker_guid,
                        swing.victim_guid,
                        identity,
                        prepared.damage,
                        0x01,
                        prepared.attacker_facts.is_charmed_owned_by_player_or_player,
                        spell_store,
                        inputs.config.spell_misc_store.as_deref(),
                        inputs.config.spell_threat_store.as_deref(),
                        inputs.config.spell_chain_store.as_deref(),
                        difficulty_id,
                        inputs.config.difficulty_store.as_deref(),
                        true,
                    )?
                };
                let Some(mut entry) = entry else {
                    continue;
                };
                prepared.damage = entry.damage_after;
                split_damage_state_after_entry_like_cpp(
                    &mut prepared.state,
                    entry.damage_after,
                    entry.absorbed,
                );
                if let Some(pending_death) = entry.pending_death.take() {
                    combat_call(MapPlayerCombatCall::NativeDeath(pending_death)).await?;
                    let manager = manager
                        .lock()
                        .map_err(|_| "Split death completion Map lock is unavailable")?;
                    if !selected_swing_and_primary_residence_are_current_like_cpp(
                        &manager,
                        admission,
                        &selection,
                        &swing,
                        primary_player,
                        primary_creature_identity,
                    ) {
                        return Err("Creature melee selection or primary Player residence changed after split death".into());
                    }
                }
                let mut events = entry.mutation_events;
                events.push(split_log_event_like_cpp(
                    entry.combat_log_source_guid,
                    swing.map_id,
                    swing.instance_id,
                    entry.combat_log_packet,
                ));
                combat_call(ordered_combat_events_like_cpp(
                    events,
                    admission,
                    swing.map_id,
                    swing.instance_id,
                )?)
                .await?;
                let manager = manager
                    .lock()
                    .map_err(|_| "Split publication Map lock is unavailable")?;
                if !selected_swing_and_primary_residence_are_current_like_cpp(
                    &manager,
                    admission,
                    &selection,
                    &swing,
                    primary_player,
                    primary_creature_identity,
                ) {
                    return Err("Creature melee selection or primary Player residence changed after split publication".into());
                }
            }
        }

        if swing.victim_guid.is_player() {
            let committed_call = {
                let manager = manager
                    .lock()
                    .map_err(|_| "Creature AttackerState Map lock is unavailable")?;
                if !selected_swing_and_primary_residence_are_current_like_cpp(
                    &manager,
                    admission,
                    &selection,
                    &swing,
                    primary_player,
                    primary_creature_identity,
                ) {
                    return Err(
                        "Creature melee selection changed before AttackerStateUpdate".into(),
                    );
                }
                let command = super::super::creature_melee_tick::primary_creature_melee_prefix_command_like_cpp(
                    &manager,
                    &prepared,
                    prepared.damage,
                )
                .ok_or("Creature melee primary Player disappeared before AttackerStateUpdate")?;
                let mut committed_call =
                    super::super::native_player_death::capture_committed_creature_melee(
                        &manager, command,
                    )?;
                committed_call.presentation_stage =
                    wow_world_core::session::mailbox::CreatureMeleePresentationStageLikeCpp::AttackerStateOnly;
                attach_matching_attack_start_like_cpp(&mut outcome, &mut committed_call);
                let binding = (
                    committed_call.handle,
                    committed_call.map_key,
                    committed_call.map_incarnation,
                    committed_call.residence_revision,
                );
                if primary_player.is_some_and(|primary| primary != binding) {
                    return Err(
                        "Creature melee primary Player identity changed between prefix stages"
                            .into(),
                    );
                }
                committed_call
            };
            primary_player = Some((
                committed_call.handle,
                committed_call.map_key,
                committed_call.map_incarnation,
                committed_call.residence_revision,
            ));
            combat_call(MapPlayerCombatCall::CommittedCreatureMelee(committed_call)).await?;
            let manager = manager
                .lock()
                .map_err(|_| "AttackerState callback Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection or primary Player residence changed after AttackerStateUpdate".into());
            }
        } else {
            let event = {
                let mut manager = manager
                    .lock()
                    .map_err(|_| "Creature AttackerState Map lock is unavailable")?;
                if !selected_swing_and_primary_residence_are_current_like_cpp(
                    &manager,
                    admission,
                    &selection,
                    &swing,
                    None,
                    primary_creature_identity,
                ) {
                    return Err(
                        "Creature melee selection changed before AttackerStateUpdate".into(),
                    );
                }
                super::super::creature_movement_tick::preview_creature_melee_attacker_state_event_like_cpp(
                    &mut manager,
                    &swing,
                    prepared.damage,
                    prepared.state.creature_victim_presentation,
                    prepared.state.absorbed_damage,
                    prepared.attacker_facts.is_charmed_owned_by_player_or_player,
                    prepared.primary_threat_plan,
                )
                .map_err(|_| "Creature AttackerStateUpdate validation changed before share damage")?
            };
            combat_call(ordered_combat_events_like_cpp(
                vec![event],
                admission,
                swing.map_id,
                swing.instance_id,
            )?)
            .await?;
            let manager = manager
                .lock()
                .map_err(|_| "AttackerState publication Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                None,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection changed after AttackerStateUpdate".into());
            }
        }

        let (primary_wire_health_before, represented_damage_done, share_identities) = {
            let manager = manager
                .lock()
                .map_err(|_| "Creature share snapshot Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection changed before share snapshot".into());
            }
            let managed = manager
                .find_map(u32::from(swing.map_id), swing.instance_id)
                .ok_or("Creature melee primary Map disappeared before share damage")?;
            let primary_wire_health_before = if swing.victim_guid.is_player() {
                managed
                    .map()
                    .get_typed_player(swing.victim_guid)
                    .map(|victim| victim.unit().data().health)
            } else {
                managed
                    .map()
                    .with_creature_like_cpp(swing.victim_guid, |victim| victim.unit().data().health)
            }
            .ok_or("Creature melee primary target disappeared before share damage")?;
            let represented_damage_done = if prepared.damage > 0 && !swing.victim_guid.is_player() {
                managed
                    .map()
                    .with_creature_like_cpp(swing.victim_guid, |victim| {
                        victim.calculate_damage_for_sparring_like_cpp(
                            true,
                            prepared.attacker_facts.is_charmed_owned_by_player_or_player,
                            prepared.damage,
                        )
                    })
                    .unwrap_or(prepared.damage)
            } else {
                prepared.damage
            };
            let share_identities =
                inputs
                    .config
                    .spell_store
                    .as_deref()
                    .map_or_else(Vec::new, |spells| {
                        super::super::creature_melee_share::share_aura_identities_like_cpp(
                            &manager,
                            swing.map_id,
                            swing.instance_id,
                            swing.victim_guid,
                            represented_damage_done,
                            spells,
                            managed.difficulty(),
                            inputs.config.difficulty_store.as_deref(),
                        )
                    });
            (
                primary_wire_health_before,
                represented_damage_done,
                share_identities,
            )
        };

        let mut primary_was_share_target = false;
        if let Some(spell_store) = inputs.config.spell_store.as_deref() {
            for identity in share_identities {
                let entry = {
                    let mut manager = manager
                        .lock()
                        .map_err(|_| "Creature share entry Map lock is unavailable")?;
                    if !selected_swing_and_primary_residence_are_current_like_cpp(
                        &manager,
                        admission,
                        &selection,
                        &swing,
                        primary_player,
                        primary_creature_identity,
                    ) {
                        return Err("Creature melee selection changed before share entry".into());
                    }
                    super::super::creature_melee_share::apply_melee_share_entry_like_cpp(
                        &mut manager,
                        swing.map_id,
                        swing.instance_id,
                        swing.attacker_guid,
                        swing.victim_guid,
                        identity,
                        represented_damage_done,
                        0x01,
                        prepared.attacker_facts.is_charmed_owned_by_player_or_player,
                        spell_store,
                        inputs.config.spell_misc_store.as_deref(),
                        inputs.config.spell_threat_store.as_deref(),
                        inputs.config.spell_chain_store.as_deref(),
                        difficulty_id,
                        inputs.config.difficulty_store.as_deref(),
                        true,
                    )?
                };
                let Some(mut entry) = entry else {
                    continue;
                };
                primary_was_share_target |= entry.primary_target;
                if let Some(pending_death) = entry.pending_death.take() {
                    combat_call(MapPlayerCombatCall::NativeDeath(pending_death)).await?;
                    let manager = manager
                        .lock()
                        .map_err(|_| "Share death completion Map lock is unavailable")?;
                    if !selected_swing_and_primary_residence_are_current_like_cpp(
                        &manager,
                        admission,
                        &selection,
                        &swing,
                        primary_player,
                        primary_creature_identity,
                    ) {
                        return Err("Creature melee selection or primary Player residence changed after share death".into());
                    }
                }
                if !entry.mutation_events.is_empty() {
                    combat_call(ordered_combat_events_like_cpp(
                        entry.mutation_events,
                        admission,
                        swing.map_id,
                        swing.instance_id,
                    )?)
                    .await?;
                    let manager = manager
                        .lock()
                        .map_err(|_| "Share publication Map lock is unavailable")?;
                    if !selected_swing_and_primary_residence_are_current_like_cpp(
                        &manager,
                        admission,
                        &selection,
                        &swing,
                        primary_player,
                        primary_creature_identity,
                    ) {
                        return Err("Creature melee selection or primary Player residence changed after share publication".into());
                    }
                }
            }
        }

        let secondary =
            super::super::creature_melee_tick::MeleeSecondaryTargetsOutcomeLikeCpp::awaited_like_cpp(
                prepared.damage,
                primary_wire_health_before,
                represented_damage_done,
                primary_was_share_target,
            );
        let (death, committed) = {
            let mut manager = manager
                .lock()
                .map_err(|_| "Creature primary apply Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection or primary Player residence changed before primary apply".into());
            }
            let mut death = None;
            let first_command = outcome.melee.commands.len();
            super::super::creature_melee_tick::finish_prepared_creature_melee_swing_like_cpp(
                &mut manager,
                &mut CanonicalCreatureMeleeAttackersLikeCpp,
                prepared,
                secondary,
                inputs.config,
                &mut outcome.melee,
                Some(&mut death),
                true,
            );
            let commands = outcome
                .melee
                .commands
                .drain(first_command..)
                .collect::<Vec<_>>();
            let mut committed_calls = Vec::with_capacity(commands.len());
            for command in commands {
                let mut committed_call =
                    super::super::native_player_death::capture_committed_creature_melee(
                        &manager, command,
                    )?;
                committed_call.presentation_stage =
                    wow_world_core::session::mailbox::CreatureMeleePresentationStageLikeCpp::HealthOnly;
                committed_calls.push(committed_call);
            }
            (death, committed_calls)
        };
        if let Some(death) = death {
            let pending_death = death?;
            combat_call(MapPlayerCombatCall::NativeDeath(pending_death)).await?;
            let mut manager = manager
                .lock()
                .map_err(|_| "Melee completion Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                primary_player,
                primary_creature_identity,
            ) {
                return Err(
                    "Creature melee selection or primary Player residence changed before rearm"
                        .into(),
                );
            }
            outcome.melee.attacking_interrupt_auras_removed +=
                CanonicalCreatureMeleeAttackersLikeCpp
                    .with_attacker_like_cpp(&mut manager, &swing, |attacker| {
                        let removed = attacker
                            .unit_mut()
                            .remove_attacking_interrupt_auras_like_cpp();
                        attacker.record_swing();
                        removed
                    })
                    .unwrap_or_default();
            outcome.melee.canonical_hits += 1;
        }
        for committed_call in committed {
            let binding = Some((
                committed_call.handle,
                committed_call.map_key,
                committed_call.map_incarnation,
                committed_call.residence_revision,
            ));
            if primary_player.is_some_and(|primary| primary != binding.unwrap()) {
                return Err(
                    "Creature melee primary Player identity changed before health publication"
                        .into(),
                );
            }
            combat_call(MapPlayerCombatCall::CommittedCreatureMelee(committed_call)).await?;
            let manager = manager
                .lock()
                .map_err(|_| "Melee health callback Map lock is unavailable")?;
            if !selected_swing_and_primary_residence_are_current_like_cpp(
                &manager,
                admission,
                &selection,
                &swing,
                binding,
                primary_creature_identity,
            ) {
                return Err("Creature melee selection or primary Player residence changed after health publication".into());
            }
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests;
