//! Creature spell phase and the cast validation it appends.
//!
//! Moved out of the Session root under #619. #1263 F6-8D3a-1b: the selection
//! half of the phase ([`collect_creature_spell_actions_on_store_like_cpp`])
//! runs over the admitted canonical store; the deferred actions it returns are
//! drained by `creature_spell_actions.rs`.

use super::*;
use wow_world_entities::creature_spell_metadata::CreatureAiSpellTargetLikeCpp;

/// Live C++ `Unit::HasAura(spellId)` check across both `applied_auras` and
/// player-visible `runtime_applications`.
pub(crate) fn unit_has_aura_spell_like_cpp(unit: &wow_entities::Unit, spell_id: u32) -> bool {
    let auras = &unit.subsystems().auras;
    auras.has_aura_spell_like_cpp(spell_id)
        || i32::try_from(spell_id).ok().is_some_and(|signed_id| {
            auras
                .runtime_applications_like_cpp()
                .values()
                .any(|aura| aura.spell_id == signed_id)
        })
}

/// Live C++ `Unit::HasAuraType(auraType)` check across `applied_auras` and
/// `runtime_applications` (when `SpellStore` is available).
pub(crate) fn unit_has_aura_type_like_cpp(
    unit: &wow_entities::Unit,
    aura_type: i32,
    spell_store: Option<&wow_data::SpellStore>,
) -> bool {
    let auras = &unit.subsystems().auras;
    if auras.has_aura_type_like_cpp(aura_type) {
        return true;
    }
    let Some(spell_store) = spell_store else {
        return false;
    };
    auras.runtime_applications_like_cpp().values().any(|aura| {
        spell_store.get(aura.spell_id).is_some_and(|spell| {
            spell.effects().iter().any(|effect| {
                effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    && effect.effect_aura == aura_type
            })
        })
    })
}

/// Live C++ `Unit::HasAuraTypeWithMiscvalue(SPELL_AURA_PROVIDE_SPELL_FOCUS, focusId)`.
pub(crate) fn unit_has_provide_spell_focus_aura_like_cpp(
    unit: &wow_entities::Unit,
    focus_id: u16,
    spell_store: Option<&wow_data::SpellStore>,
) -> bool {
    let focus_misc = i32::from(focus_id);
    let auras = &unit.subsystems().auras;
    if auras.has_aura_type_with_misc_value_like_cpp(
        wow_data::spell::aura_types::SPELL_AURA_PROVIDE_SPELL_FOCUS,
        focus_misc,
    ) {
        return true;
    }
    let Some(spell_store) = spell_store else {
        return false;
    };
    auras.runtime_applications_like_cpp().values().any(|aura| {
        spell_store.get(aura.spell_id).is_some_and(|spell| {
            spell.effects().iter().any(|effect| {
                effect.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA
                    && effect.effect_aura
                        == wow_data::spell::aura_types::SPELL_AURA_PROVIDE_SPELL_FOCUS
                    && effect.effect_misc_value_1 == focus_misc
            })
        })
    })
}

/// Live C++ `Unit::HasAuraState(flag, spellProto, caster)` check combining
/// per-caster aura states (`build_aura_state_update_for_target`) and
/// health-derived aura state bits (`Creature::health_aura_state_like_cpp`).
pub(crate) fn unit_has_aura_state_like_cpp(
    unit: &wow_entities::Unit,
    state: u8,
    caster_guid: ObjectGuid,
) -> bool {
    let Some(bit) = u32::from(state)
        .checked_sub(1)
        .and_then(|shift| 1_u32.checked_shl(shift))
    else {
        return false;
    };
    let effective_mask = unit
        .subsystems()
        .auras
        .build_aura_state_update_for_target(caster_guid)
        | wow_entities::Creature::health_aura_state_like_cpp(
            unit.data().health,
            unit.data().max_health,
            unit.is_alive(),
        );
    effective_mask & bit != 0
}

/// Result of evaluating C++ `UnitAI::DoCast` `AITARGET_ENEMY` / `AITARGET_DEBUFF`
/// candidate selection (`UnitAI.cpp:105-163`, `UnitAICommon.cpp:30-65`) on the
/// canonical map before any random selection draw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CombatAiThreatCandidatesLikeCpp {
    /// `AITARGET_DEBUFF` victim-first fast path (`UnitAI.cpp:157-158`): no
    /// `SelectTarget(Random)` RNG draw occurs.
    DirectVictim(ObjectGuid),
    /// Non-empty ordered candidate pool for `SelectTarget(SelectTargetMethod::Random)`.
    RandomPool(Vec<ObjectGuid>),
    /// All non-offline threat candidates were filtered out (`SPELL_FAILED_BAD_TARGETS`).
    NoEligibleTarget,
    /// Missing spell/range metadata or an unresolved threat entry on the canonical map.
    Unrepresented,
}

/// Evaluate C++ `UnitAI::DoCast` `AITARGET_ENEMY` / `AITARGET_DEBUFF` candidate
/// filtering (`UnitAI.cpp:105-163`, `UnitAICommon.cpp:30-65`) over the creature's
/// non-offline threat list on the canonical map.
pub(crate) fn collect_combat_ai_threat_candidates_on_map_like_cpp(
    map: &wow_map::Map,
    caster_guid: ObjectGuid,
    current_victim_guid: ObjectGuid,
    target_kind: CreatureAiSpellTargetLikeCpp,
    spell_id: u32,
    difficulty_id: u8,
    config: &CreatureAggroConfigLikeCpp,
) -> CombatAiThreatCandidatesLikeCpp {
    const SPELL_ATTR3_ONLY_ON_PLAYER_LIKE_CPP: u32 = 0x0000_0100;
    const SPELL_ATTR5_NOT_ON_PLAYER_LIKE_CPP: u32 = 0x0000_0080;
    const SPELL_ATTR5_NOT_ON_PLAYER_CONTROLLED_NPC_LIKE_CPP: u32 = 0x0000_0100;
    // C++ `SpellAuraInterruptFlags::NOT_VICTIM = HostileActionReceived | Damage | NonPeriodicDamage`
    // (`SpellDefines.h:106`).
    const SPELL_AURA_INTERRUPT_FLAG_NOT_VICTIM_LIKE_CPP: u32 =
        0x0000_0001 | 0x0000_0002 | 0x0100_0000;

    let Some(caster) = map.get_typed_creature(caster_guid) else {
        return CombatAiThreatCandidatesLikeCpp::Unrepresented;
    };
    let Some(range) = creature_ai_effective_spell_range_like_cpp(spell_id, difficulty_id, config)
    else {
        return CombatAiThreatCandidatesLikeCpp::Unrepresented;
    };
    let Ok(signed_spell_id) = i32::try_from(spell_id) else {
        return CombatAiThreatCandidatesLikeCpp::Unrepresented;
    };
    let Some(spell_store) = config.spell_store.as_deref() else {
        return CombatAiThreatCandidatesLikeCpp::Unrepresented;
    };
    let Some(attrs) = spell_store.misc_attributes_for_difficulty_like_cpp(
        signed_spell_id,
        difficulty_id,
        config.difficulty_store.as_deref(),
    ) else {
        return CombatAiThreatCandidatesLikeCpp::Unrepresented;
    };

    let max_range_hostile = range.range_max[0].max(0.0);
    let is_debuff = target_kind == CreatureAiSpellTargetLikeCpp::Debuff;
    let exclude_aura_spell = is_debuff.then_some(spell_id);
    let has_not_victim_interrupt = is_debuff
        && spell_store
            .aura_interrupt_flags_for_difficulty_like_cpp(
                signed_spell_id,
                difficulty_id,
                config.difficulty_store.as_deref(),
            )
            .is_some_and(|flags| flags[0] & SPELL_AURA_INTERRUPT_FLAG_NOT_VICTIM_LIKE_CPP != 0);

    let matches_selector = |cand_guid: ObjectGuid| -> Result<bool, ()> {
        let (is_player, is_controlled_by_player, unit) =
            if let Some(player) = map.get_typed_player(cand_guid) {
                (true, false, player.unit())
            } else if let Some(npc) = map.get_typed_creature(cand_guid) {
                let control = &npc.unit().subsystems().control;
                let controlled = control.controlled_by_player
                    || control.owner_guid.is_some_and(|g| g.is_player())
                    || control.charmer_guid.is_some_and(|g| g.is_player());
                (false, controlled, npc.unit())
            } else {
                return Err(());
            };

        if !is_player {
            if attrs[3] & SPELL_ATTR3_ONLY_ON_PLAYER_LIKE_CPP != 0 {
                return Ok(false);
            }
            if attrs[5] & SPELL_ATTR5_NOT_ON_PLAYER_CONTROLLED_NPC_LIKE_CPP != 0
                && is_controlled_by_player
            {
                return Ok(false);
            }
        } else if attrs[5] & SPELL_ATTR5_NOT_ON_PLAYER_LIKE_CPP != 0 {
            return Ok(false);
        }

        if !caster.phase_shift().can_see(unit.world().phase_shift()) {
            return Ok(false);
        }
        if max_range_hostile > 0.0 {
            let reach_sum = caster.unit().world().combat_reach().max(0.0)
                + unit.world().combat_reach().max(0.0);
            let max_dist = max_range_hostile + reach_sum;
            let dist_sq = caster
                .unit()
                .world()
                .position()
                .distance_sq(&unit.world().position());
            // C++ `Unit::IsWithinCombatRange` uses strict `distsq < maxdist * maxdist`.
            if !(dist_sq < max_dist * max_dist) {
                return Ok(false);
            }
        }
        if let Some(debuff_spell_id) = exclude_aura_spell
            && unit_has_aura_spell_like_cpp(unit, debuff_spell_id)
        {
            return Ok(false);
        }
        Ok(true)
    };

    if is_debuff && !has_not_victim_interrupt {
        match matches_selector(current_victim_guid) {
            Ok(true) => {
                return CombatAiThreatCandidatesLikeCpp::DirectVictim(current_victim_guid);
            }
            Ok(false) => {}
            Err(()) => return CombatAiThreatCandidatesLikeCpp::Unrepresented,
        }
    }

    // C++ `UnitAI::PrepareTargetListSelection` (`UnitAI.cpp:344-357`):
    // start with `currentVictim`, then append non-offline sorted threat entries.
    let combat = &caster.unit().subsystems().combat;
    let mut threat_order = vec![current_victim_guid];
    for threat_guid in combat.sorted_threat_guids() {
        if threat_guid == current_victim_guid {
            continue;
        }
        if combat
            .threat_ref(threat_guid)
            .is_some_and(|reference| !reference.is_offline())
        {
            threat_order.push(threat_guid);
        }
    }

    let mut pool = Vec::with_capacity(threat_order.len());
    for cand_guid in threat_order {
        match matches_selector(cand_guid) {
            Ok(true) => pool.push(cand_guid),
            Ok(false) => {}
            Err(()) => return CombatAiThreatCandidatesLikeCpp::Unrepresented,
        }
    }
    if pool.is_empty() {
        CombatAiThreatCandidatesLikeCpp::NoEligibleTarget
    } else {
        CombatAiThreatCandidatesLikeCpp::RandomPool(pool)
    }
}

/// The difficulty of every canonical map, keyed by `(map_id, instance_id)`.
pub(super) fn creature_spell_map_difficulties_like_cpp(
    manager: &wow_map::MapManager,
) -> HashMap<(u16, u32), u8> {
    let mut map_difficulties = HashMap::new();
    manager.do_for_all_maps(|managed| {
        if let Ok(map_id) = u16::try_from(managed.map_id()) {
            map_difficulties.insert((map_id, managed.instance_id()), managed.difficulty());
        }
    });
    map_difficulties
}

/// The selection half of `CombatAI::UpdateAI` / `TurretAI::UpdateAI`
/// (`CombatAI.cpp:91-107, 217-223`): for every creature of the store, the
/// schedule initialisation, the due-event choice and the represented cast
/// plan, deferred as actions in C++ order (#1263 F6-8D3a-1b).
pub(super) fn collect_creature_spell_actions_on_store_like_cpp(
    store: &mut AdmittedCanonicalCreatureStoreLikeCpp<'_>,
    map_difficulties: &HashMap<(u16, u32), u8>,
    spell_store: &wow_data::SpellStore,
    config: &CreatureAggroConfigLikeCpp,
    outcome: &mut CreatureSpellTickOutcomeLikeCpp,
) -> Vec<PendingCreatureSpellActionLikeCpp> {
    let mut pending_actions = Vec::new();
    let map_keys = store.phase_map_keys_like_cpp();
    outcome.maps_seen = map_keys.len();
    for (map_id, instance_id) in map_keys {
        let difficulty_id = map_difficulties
            .get(&(map_id, instance_id))
            .copied()
            .unwrap_or(0);
        for guid in store.phase_creature_guids_like_cpp(map_id, instance_id) {
            let Some(creature) = store.phase_creature_mut_like_cpp(map_id, instance_id, guid)
            else {
                continue;
            };
            outcome.creatures_seen += 1;
            if !creature.is_alive() || creature.state() != wow_entities::CreatureAiState::InCombat {
                continue;
            }
            let Some(recipient_guid) = creature.ai_ownership().combat_target else {
                continue;
            };
            // Creature-vs-creature effects need a future map-owned generic
            // spell executor and are intentionally not fabricated here.
            if !recipient_guid.is_player() {
                continue;
            }

            let ai_kind = match creature_ai_selection_decision_like_cpp(creature, config) {
                CreatureAiSelectionDecisionLikeCpp::Selected(ai_kind) => ai_kind,
                CreatureAiSelectionDecisionLikeCpp::ScriptRegistryUnrepresented => {
                    outcome.ai_selection_unrepresented += 1;
                    continue;
                }
            };
            let spells = creature.spells();

            match ai_kind {
                CreatureAiKindLikeCpp::CombatAI => {
                    if difficulty_id != 0 && spells.iter().any(|spell_id| *spell_id != 0) {
                        // Effects/range/cooldowns have difficulty-aware stores,
                        // but cast time, focus and SpellPower rows are still
                        // hydrated only from difficulty 0. Do not claim a
                        // successful active-difficulty cast from mixed metadata.
                        outcome.spell_effects_unrepresented += 1;
                        continue;
                    }
                    if creature_ai_has_temporally_unrepresented_noninstant_spell_like_cpp(
                        &spells,
                        difficulty_id,
                        config,
                    ) {
                        outcome.noninstant_casts_unrepresented += 1;
                        continue;
                    }
                    if !creature.creature_spell_schedule_initialized_like_cpp() {
                        creature.mark_creature_spell_schedule_initialized_like_cpp();
                        outcome.schedules_initialized += 1;
                        'spell_slots: for (slot, spell_id) in spells.into_iter().enumerate() {
                            if spell_id == 0 {
                                continue;
                            }
                            let Some(spell) = i32::try_from(spell_id)
                                .ok()
                                .and_then(|spell_id| spell_store.get(spell_id))
                            else {
                                outcome.missing_spell_metadata += 1;
                                continue;
                            };
                            let spell = creature_ai_effective_spell_info_like_cpp(
                                spell,
                                difficulty_id,
                                config,
                            );
                            match creature_ai_spell_condition_like_cpp(
                                spell_id,
                                difficulty_id,
                                config,
                            ) {
                                CreatureAiSpellConditionLikeCpp::Aggro => {
                                    // C++ `CombatAI::JustEngagedWith` casts
                                    // AICOND_AGGRO directly on `who`, bypassing
                                    // `UnitAI::DoCast` target classification.
                                    match creature_ai_spell_disable_decision_like_cpp(
                                        spell_id, map_id, creature, config,
                                    ) {
                                        CreatureSpellDisableDecisionLikeCpp::Enabled => {}
                                        CreatureSpellDisableDecisionLikeCpp::Disabled => {
                                            outcome.spells_disabled += 1;
                                            continue;
                                        }
                                        CreatureSpellDisableDecisionLikeCpp::ContextUnrepresented => {
                                            outcome.spell_disable_context_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                    }
                                    if !config
                                        .spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id)
                                    {
                                        outcome.spell_runtime_hooks_unrepresented += 1;
                                        creature.record_swing();
                                        break 'spell_slots;
                                    }
                                    match config.evaluate_creature_casting_requirements_like_cpp(
                                        spell_id,
                                        creature.unit().world().area_id(),
                                        |focus| {
                                            unit_has_provide_spell_focus_aura_like_cpp(
                                                creature.unit(),
                                                focus,
                                                config.spell_store.as_deref(),
                                            )
                                        },
                                    ) {
                                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Allowed => {}
                                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Rejected => {
                                            continue;
                                        }
                                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented => {
                                            outcome.spell_casting_requirements_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                    }
                                    match config.evaluate_creature_shapeshift_like_cpp(
                                        creature.unit().shapeshift_form_id_like_cpp(),
                                        spell_id,
                                        difficulty_id,
                                    ) {
                                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Allowed => {}
                                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Rejected => {
                                            continue;
                                        }
                                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Unrepresented => {
                                            outcome.spell_casting_requirements_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                    }
                                    match config.evaluate_creature_caster_aura_restrictions_like_cpp(
                                        spell_id,
                                        difficulty_id,
                                        |id| unit_has_aura_spell_like_cpp(creature.unit(), id),
                                        |state| {
                                            unit_has_aura_state_like_cpp(
                                                creature.unit(),
                                                state,
                                                guid,
                                            )
                                        },
                                    ) {
                                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed => {}
                                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected => {
                                            continue;
                                        }
                                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Unrepresented => {
                                            outcome.spell_effects_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                    }
                                    if !creature_ai_spell_has_represented_cooldown_semantics_like_cpp(
                                        spell_id,
                                        difficulty_id,
                                        config,
                                    ) {
                                        outcome.spell_effects_unrepresented += 1;
                                        creature.record_swing();
                                        break 'spell_slots;
                                    }
                                    if creature_ai_spell_is_combat_forbidden_like_cpp(
                                        spell_id,
                                        difficulty_id,
                                        config,
                                    ) {
                                        // C++ `Spell::CheckCast` rejects `SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL`
                                        // with `SPELL_FAILED_AFFECTING_COMBAT` (`Spell.cpp:5791`).
                                        if config.spell_store.is_none() {
                                            outcome.spell_effects_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                        continue;
                                    }
                                    if creature_ai_zero_power_rows_have_unrepresented_implicit_cost_like_cpp(
                                        &spell,
                                        difficulty_id,
                                        config,
                                        creature,
                                    ) {
                                        outcome.spell_effects_unrepresented += 1;
                                        creature.record_swing();
                                        break 'spell_slots;
                                    }
                                    if creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp(
                                        spell_id,
                                        difficulty_id,
                                        config,
                                    ) {
                                        outcome.spell_effects_unrepresented += 1;
                                        creature.record_swing();
                                        break 'spell_slots;
                                    }
                                    match creature_ai_spell_single_unit_topology_like_cpp(
                                        &spell,
                                        recipient_guid,
                                        recipient_guid,
                                        creature_ai_spell_requires_projectile_payload_like_cpp(
                                            spell_id,
                                            difficulty_id,
                                            config,
                                        ),
                                    ) {
                                        Ok(()) => {}
                                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::NonInstant) => {
                                            outcome.noninstant_casts_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::ProjectileOrAmmo) => {
                                            outcome.spell_projectiles_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget) => {
                                            outcome.spell_effects_unrepresented += 1;
                                            creature.record_swing();
                                            break 'spell_slots;
                                        }
                                    }
                                    let Ok(command) = creature_ai_spell_plan_like_cpp(
                                        creature,
                                        guid,
                                        recipient_guid,
                                        map_id,
                                        instance_id,
                                        spell_id,
                                        &spell,
                                        difficulty_id,
                                        config,
                                    ) else {
                                        outcome.spell_visuals_unrepresented += 1;
                                        creature.record_swing();
                                        break 'spell_slots;
                                    };
                                    pending_actions.push(PendingCreatureSpellActionLikeCpp::Cast(
                                        PendingCreatureSpellCastLikeCpp {
                                            command,
                                            difficulty_id,
                                            turret_ai: false,
                                        },
                                    ));
                                    outcome.casts_ready += 1;
                                }
                                CreatureAiSpellConditionLikeCpp::Combat => {
                                    // Preserve the C++ slot order: an earlier
                                    // AICOND_AGGRO cast (and its hit roll) runs
                                    // before a later AICOND_COMBAT schedule
                                    // draws its randomized initial delay.
                                    let minimum = creature_ai_spell_initial_cooldown_like_cpp(
                                        spell_id,
                                        &spell,
                                        difficulty_id,
                                        config,
                                    );
                                    pending_actions.push(
                                        PendingCreatureSpellActionLikeCpp::Schedule(
                                            PendingCreatureSpellScheduleLikeCpp {
                                                caster_guid: guid,
                                                map_id,
                                                instance_id,
                                                engagement_epoch: creature
                                                    .creature_spell_engagement_epoch_like_cpp(),
                                                slot,
                                                minimum_ms: minimum,
                                            },
                                        ),
                                    );
                                }
                                CreatureAiSpellConditionLikeCpp::Die => {}
                            }
                        }
                    }

                    // C++ advances EventMap before this gate but executes no
                    // due event while the creature owns UNIT_STATE_CASTING.
                    if creature.unit().has_unit_state(UnitState::CASTING.bits()) {
                        outcome.unit_state_casting_skips += 1;
                        continue;
                    }

                    if let Some(slot) = creature.first_due_creature_spell_slot_like_cpp() {
                        // C++ `EventMap::ExecuteEvent` removes the due event
                        // before `DoCast`. A represented repeat schedule below
                        // rearms it; an RNG tombstone deliberately leaves it
                        // absent instead of retrying the same event every tick.
                        creature.clear_creature_spell_slot_like_cpp(slot);
                        let spell_id = spells[slot];
                        let Some(spell) = i32::try_from(spell_id)
                            .ok()
                            .and_then(|spell_id| spell_store.get(spell_id))
                        else {
                            outcome.missing_spell_metadata += 1;
                            continue;
                        };
                        let spell =
                            creature_ai_effective_spell_info_like_cpp(spell, difficulty_id, config);
                        let target_kind = creature_ai_spell_target_like_cpp(
                            spell_id,
                            &spell,
                            difficulty_id,
                            config,
                        );
                        // `CombatAI::UpdateAI` re-schedules after every
                        // `DoCast` attempt, including a failed one. Defer the
                        // delay draw until after a represented hit roll so the
                        // shared creature RNG follows C++ DoCast -> ScheduleEvent.
                        let minimum = creature_ai_spell_repeat_cooldown_like_cpp(
                            spell_id,
                            &spell,
                            difficulty_id,
                            config,
                        );
                        let engagement_epoch = creature.creature_spell_engagement_epoch_like_cpp();
                        let schedule = PendingCreatureSpellScheduleLikeCpp {
                            caster_guid: guid,
                            map_id,
                            instance_id,
                            engagement_epoch,
                            slot,
                            minimum_ms: minimum,
                        };

                        let target_guid = if target_kind.requires_random_threat_selection_like_cpp()
                        {
                            let candidates = store
                                .manager_like_cpp()
                                .find_map(u32::from(map_id), instance_id)
                                .map_or(CombatAiThreatCandidatesLikeCpp::Unrepresented, |managed| {
                                    collect_combat_ai_threat_candidates_on_map_like_cpp(
                                        managed.map(),
                                        guid,
                                        recipient_guid,
                                        target_kind,
                                        spell_id,
                                        difficulty_id,
                                        config,
                                    )
                                });
                            match candidates {
                                CombatAiThreatCandidatesLikeCpp::DirectVictim(selected) => selected,
                                CombatAiThreatCandidatesLikeCpp::NoEligibleTarget => {
                                    // C++ `UnitAI::DoCast` returns `SPELL_FAILED_BAD_TARGETS`
                                    // without drawing selection RNG; `CombatAI::UpdateAI`
                                    // still schedules the repeat event.
                                    pending_actions.push(
                                        PendingCreatureSpellActionLikeCpp::Schedule(schedule),
                                    );
                                    continue;
                                }
                                CombatAiThreatCandidatesLikeCpp::Unrepresented => {
                                    outcome.spell_effects_unrepresented += 1;
                                    if let Some(creature) =
                                        store.phase_creature_mut_like_cpp(map_id, instance_id, guid)
                                    {
                                        creature.invalidate_runtime_rng_authority_like_cpp();
                                    }
                                    continue;
                                }
                                CombatAiThreatCandidatesLikeCpp::RandomPool(pool) => {
                                    let Some(creature) =
                                        store.phase_creature_mut_like_cpp(map_id, instance_id, guid)
                                    else {
                                        continue;
                                    };
                                    let Some(selected_index) =
                                        creature.random_creature_spell_target_index_like_cpp(pool.len())
                                    else {
                                        outcome.runtime_rng_authority_rejections += 1;
                                        continue;
                                    };
                                    let selected = pool[selected_index];
                                    if !selected.is_player() {
                                        outcome.spell_effects_unrepresented += 1;
                                        pending_actions.push(
                                            PendingCreatureSpellActionLikeCpp::Schedule(schedule),
                                        );
                                        continue;
                                    }
                                    selected
                                }
                            }
                        } else {
                            target_kind.resolve_for_single_player_threat_list_like_cpp(
                                guid,
                                recipient_guid,
                            )
                        };
                        let Some(creature) =
                            store.phase_creature_mut_like_cpp(map_id, instance_id, guid)
                        else {
                            continue;
                        };

                        match creature_ai_spell_disable_decision_like_cpp(
                            spell_id, map_id, creature, config,
                        ) {
                            CreatureSpellDisableDecisionLikeCpp::Enabled => {}
                            CreatureSpellDisableDecisionLikeCpp::Disabled => {
                                outcome.spells_disabled += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            CreatureSpellDisableDecisionLikeCpp::ContextUnrepresented => {
                                outcome.spell_disable_context_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                        }
                        if !config.spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id) {
                            outcome.spell_runtime_hooks_unrepresented += 1;
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        }
                        match config.evaluate_creature_casting_requirements_like_cpp(
                            spell_id,
                            creature.unit().world().area_id(),
                            |focus| {
                                unit_has_provide_spell_focus_aura_like_cpp(
                                    creature.unit(),
                                    focus,
                                    config.spell_store.as_deref(),
                                )
                            },
                        ) {
                            wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Allowed => {}
                            wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Rejected => {
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented => {
                                outcome.spell_casting_requirements_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                        }
                        match config.evaluate_creature_shapeshift_like_cpp(
                            creature.unit().shapeshift_form_id_like_cpp(),
                            spell_id,
                            difficulty_id,
                        ) {
                            wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Allowed => {}
                            wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Rejected => {
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Unrepresented => {
                                outcome.spell_casting_requirements_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                        }
                        match config.evaluate_creature_caster_aura_restrictions_like_cpp(
                            spell_id,
                            difficulty_id,
                            |id| unit_has_aura_spell_like_cpp(creature.unit(), id),
                            |state| unit_has_aura_state_like_cpp(creature.unit(), state, guid),
                        ) {
                            wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed => {}
                            wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected => {
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Unrepresented => {
                                outcome.spell_effects_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                        }
                        if !creature_ai_spell_has_represented_cooldown_semantics_like_cpp(
                            spell_id,
                            difficulty_id,
                            config,
                        ) {
                            outcome.spell_effects_unrepresented += 1;
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        }
                        if creature_ai_spell_is_combat_forbidden_like_cpp(
                            spell_id,
                            difficulty_id,
                            config,
                        ) {
                            if config.spell_store.is_none() {
                                outcome.spell_effects_unrepresented += 1;
                            }
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        }
                        if creature_ai_zero_power_rows_have_unrepresented_implicit_cost_like_cpp(
                            &spell,
                            difficulty_id,
                            config,
                            creature,
                        ) {
                            outcome.spell_effects_unrepresented += 1;
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        }
                        if creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp(
                            spell_id,
                            difficulty_id,
                            config,
                        ) {
                            outcome.spell_effects_unrepresented += 1;
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        }
                        let cast_recipient_guid = if target_guid.is_player() {
                            target_guid
                        } else {
                            recipient_guid
                        };
                        match creature_ai_spell_single_unit_topology_like_cpp(
                            &spell,
                            target_guid,
                            cast_recipient_guid,
                            creature_ai_spell_requires_projectile_payload_like_cpp(
                                spell_id,
                                difficulty_id,
                                config,
                            ),
                        ) {
                            Ok(()) => {}
                            Err(CreatureAiSpellRepresentationRejectionLikeCpp::NonInstant) => {
                                outcome.noninstant_casts_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            Err(
                                CreatureAiSpellRepresentationRejectionLikeCpp::ProjectileOrAmmo,
                            ) => {
                                outcome.spell_projectiles_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                            Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget) => {
                                outcome.spell_effects_unrepresented += 1;
                                pending_actions
                                    .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                                continue;
                            }
                        }
                        let Ok(command) = creature_ai_spell_plan_like_cpp(
                            creature,
                            guid,
                            target_guid,
                            map_id,
                            instance_id,
                            spell_id,
                            &spell,
                            difficulty_id,
                            config,
                        ) else {
                            outcome.spell_visuals_unrepresented += 1;
                            pending_actions
                                .push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                            continue;
                        };
                        pending_actions.push(PendingCreatureSpellActionLikeCpp::Cast(
                            PendingCreatureSpellCastLikeCpp {
                                command,
                                difficulty_id,
                                turret_ai: false,
                            },
                        ));
                        pending_actions.push(PendingCreatureSpellActionLikeCpp::Schedule(schedule));
                        outcome.casts_ready += 1;
                    }
                }
                CreatureAiKindLikeCpp::TurretAI => {
                    if difficulty_id != 0 && spells[0] != 0 {
                        // See the CombatAI gate above: TurretAI has the same
                        // unhydrated difficulty-specific cast metadata.
                        outcome.spell_effects_unrepresented += 1;
                        continue;
                    }
                    // C++ TurretAI only ever reads `m_spells[0]`; unrelated
                    // template slots cannot put it into UNIT_STATE_CASTING.
                    if creature_ai_has_temporally_unrepresented_noninstant_spell_like_cpp(
                        &spells[..1],
                        difficulty_id,
                        config,
                    ) {
                        outcome.noninstant_casts_unrepresented += 1;
                        continue;
                    }
                    if creature.unit().has_unit_state(UnitState::CASTING.bits()) {
                        outcome.unit_state_casting_skips += 1;
                        continue;
                    }
                    let spell_id = spells[0];
                    if spell_id == 0 || !creature.can_swing() {
                        continue;
                    }
                    let Some(spell) = i32::try_from(spell_id)
                        .ok()
                        .and_then(|spell_id| spell_store.get(spell_id))
                    else {
                        outcome.missing_spell_metadata += 1;
                        continue;
                    };
                    let spell =
                        creature_ai_effective_spell_info_like_cpp(spell, difficulty_id, config);
                    match creature_ai_spell_disable_decision_like_cpp(
                        spell_id, map_id, creature, config,
                    ) {
                        CreatureSpellDisableDecisionLikeCpp::Enabled => {}
                        CreatureSpellDisableDecisionLikeCpp::Disabled => {
                            outcome.spells_disabled += 1;
                            // C++ reaches `CastSpell` and lets `Spell::CheckCast`
                            // reject the disabled spell, so BASE_ATTACK is still
                            // consumed whenever the raw combat-range gate in
                            // `DoSpellAttackIfReady` admitted the attempt.
                            // Deciding that here would use the pre-tick legacy
                            // position, so defer it to the canonical drain.
                            pending_actions.push(
                                PendingCreatureSpellActionLikeCpp::TurretRejectedAttempt(
                                    TurretRejectedCastAttemptLikeCpp {
                                        caster_guid: guid,
                                        target_guid: recipient_guid,
                                        map_id,
                                        instance_id,
                                        engagement_epoch: creature
                                            .creature_spell_engagement_epoch_like_cpp(),
                                        spell_id,
                                        difficulty_id,
                                    },
                                ),
                            );
                            continue;
                        }
                        CreatureSpellDisableDecisionLikeCpp::ContextUnrepresented => {
                            outcome.spell_disable_context_unrepresented += 1;
                            continue;
                        }
                    }
                    if !config.spell_has_no_unrepresented_runtime_hooks_like_cpp(spell_id) {
                        outcome.spell_runtime_hooks_unrepresented += 1;
                        continue;
                    }
                    match config.evaluate_creature_casting_requirements_like_cpp(
                        spell_id,
                        creature.unit().world().area_id(),
                        |focus| {
                            unit_has_provide_spell_focus_aura_like_cpp(
                                creature.unit(),
                                focus,
                                config.spell_store.as_deref(),
                            )
                        },
                    ) {
                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Allowed => {}
                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Rejected => {
                            // TurretAI resets BASE_ATTACK after its CastSpell attempt even when
                            // SpellInfo::CheckLocation rejects the cast (`CombatAI.cpp:222`).
                            creature.record_swing();
                            continue;
                        }
                        wow_world_core::session::CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented => {
                            outcome.spell_casting_requirements_unrepresented += 1;
                            continue;
                        }
                    }
                    match config.evaluate_creature_shapeshift_like_cpp(
                        creature.unit().shapeshift_form_id_like_cpp(),
                        spell_id,
                        difficulty_id,
                    ) {
                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Allowed => {}
                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Rejected => {
                            // TurretAI resets BASE_ATTACK after its CastSpell attempt even when
                            // SpellInfo::CheckShapeshift rejects the cast (`CombatAI.cpp:222`).
                            creature.record_swing();
                            continue;
                        }
                        wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp::Unrepresented => {
                            outcome.spell_casting_requirements_unrepresented += 1;
                            creature.record_swing();
                            continue;
                        }
                    }
                    match config.evaluate_creature_caster_aura_restrictions_like_cpp(
                        spell_id,
                        difficulty_id,
                        |id| unit_has_aura_spell_like_cpp(creature.unit(), id),
                        |state| unit_has_aura_state_like_cpp(creature.unit(), state, guid),
                    ) {
                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed => {}
                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected => {
                            creature.record_swing();
                            continue;
                        }
                        wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp::Unrepresented => {
                            outcome.spell_effects_unrepresented += 1;
                            continue;
                        }
                    }
                    if !creature_ai_spell_has_represented_cooldown_semantics_like_cpp(
                        spell_id,
                        difficulty_id,
                        config,
                    ) {
                        outcome.spell_effects_unrepresented += 1;
                        continue;
                    }
                    if creature_ai_spell_is_combat_forbidden_like_cpp(
                        spell_id,
                        difficulty_id,
                        config,
                    ) {
                        if config.spell_store.is_none() {
                            outcome.spell_effects_unrepresented += 1;
                        }
                        // TurretAI resets BASE_ATTACK after its CastSpell call
                        // even when CheckCast rejects the peaceful-only spell.
                        creature.record_swing();
                        continue;
                    }
                    if creature_ai_zero_power_rows_have_unrepresented_implicit_cost_like_cpp(
                        &spell,
                        difficulty_id,
                        config,
                        creature,
                    ) {
                        outcome.spell_effects_unrepresented += 1;
                        continue;
                    }
                    if creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp(
                        spell_id,
                        difficulty_id,
                        config,
                    ) {
                        outcome.spell_effects_unrepresented += 1;
                        continue;
                    }
                    match creature_ai_spell_single_unit_topology_like_cpp(
                        &spell,
                        recipient_guid,
                        recipient_guid,
                        creature_ai_spell_requires_projectile_payload_like_cpp(
                            spell_id,
                            difficulty_id,
                            config,
                        ),
                    ) {
                        Ok(()) => {}
                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::NonInstant) => {
                            outcome.noninstant_casts_unrepresented += 1;
                            continue;
                        }
                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::ProjectileOrAmmo) => {
                            outcome.spell_projectiles_unrepresented += 1;
                            continue;
                        }
                        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget) => {
                            outcome.spell_effects_unrepresented += 1;
                            continue;
                        }
                    }
                    let Ok(command) = creature_ai_spell_plan_like_cpp(
                        creature,
                        guid,
                        recipient_guid,
                        map_id,
                        instance_id,
                        spell_id,
                        &spell,
                        difficulty_id,
                        config,
                    ) else {
                        outcome.spell_visuals_unrepresented += 1;
                        continue;
                    };
                    pending_actions.push(PendingCreatureSpellActionLikeCpp::Cast(
                        PendingCreatureSpellCastLikeCpp {
                            command,
                            difficulty_id,
                            turret_ai: true,
                        },
                    ));
                    outcome.casts_ready += 1;
                }
                _ => {}
            }
        }
    }
    pending_actions
}
