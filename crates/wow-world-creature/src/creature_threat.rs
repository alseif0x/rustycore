//! Creature threat accumulation and victim selection.
//!
//! Moved out of the Session root under #619. Behaviour is preserved.

use super::*;
use wow_data::reputation::ReputationRankLikeCpp;

/// C++ `Creature::_IsTargetAcceptable` (`Creature.cpp:2631`):
/// `m_vehicle && (IsOnVehicle(target) || m_vehicle->GetBase()->IsOnVehicle(target))` —
/// a creature riding `target` directly (or riding a vehicle that is itself riding
/// `target`) must never keep `target` as an online threat or aggro victim.
pub(crate) fn creature_is_on_target_vehicle_like_cpp(
    creature: &wow_entities::Creature,
    target_guid: ObjectGuid,
    owner_snapshots: &HashMap<ObjectGuid, CreatureAggroOwnerSnapshotLikeCpp>,
) -> bool {
    let Some(vehicle_guid) = creature.unit().subsystems().vehicle.vehicle_guid else {
        return false;
    };
    vehicle_guid == target_guid
        || owner_snapshots
            .get(&vehicle_guid)
            .is_some_and(|base| base.vehicle_guid == Some(target_guid))
}

pub(crate) fn creature_update_threat_victim_like_cpp(
    creature: &mut wow_entities::Creature,
    candidates: &[&CreatureAggroCandidateLikeCpp],
    config: &CreatureAggroConfigLikeCpp,
    owner_snapshots: &HashMap<ObjectGuid, CreatureAggroOwnerSnapshotLikeCpp>,
) -> CreatureThreatUpdateLikeCpp {
    if creature.state() != wow_entities::CreatureAiState::InCombat {
        return CreatureThreatUpdateLikeCpp::Unchanged;
    }

    let old_victim = creature.ai_ownership().combat_target;
    if let Some(old_victim) = old_victim {
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .add_threat(old_victim, 0.0);
    }

    let candidate_by_guid: HashMap<_, _> = candidates
        .iter()
        .map(|candidate| (candidate.player_guid, *candidate))
        .collect();
    // C++ `ThreatReference::ShouldBeOffline` keeps a reference online through
    // `Creature::_IsTargetAcceptable`: not friendly, targetable for attack (the
    // vehicle clause is unrepresented), not dead, and then
    // `IsEngagedBy(target) || IsHostileTo(target)`. The engaged clause is what
    // keeps a neutral creature fighting the player who attacked it (#1344);
    // aggro *start* stays hostile-only in the detection scan.
    let is_engaged_by = |guid: ObjectGuid| {
        let combat = &creature.unit().subsystems().combat;
        if combat.owner_can_have_threat_list {
            combat.is_threatened_by_with_offline(guid, true)
        } else {
            combat.is_in_combat_with(guid)
        }
    };
    let target_acceptable = |guid: ObjectGuid, reaction: Option<ReputationRankLikeCpp>| {
        !creature_is_on_target_vehicle_like_cpp(creature, guid, owner_snapshots)
            && reaction.is_some_and(|rank| {
                rank < ReputationRankLikeCpp::Friendly
                    && (is_engaged_by(guid) || rank <= ReputationRankLikeCpp::Hostile)
            })
    };
    let mut eligible_candidate_guids: HashSet<_> = candidates
        .iter()
        .filter(|candidate| {
            creature_aggro_candidate_is_targetable_for_attack_like_cpp(creature, candidate)
                && target_acceptable(
                    candidate.player_guid,
                    creature_reaction_to_candidate_like_cpp(creature, candidate, config),
                )
                && creature_aggro_candidate_is_accessible_for_creature_like_cpp(creature, candidate)
                && matches!(
                    creature_aggro_candidate_visibility_decision_like_cpp(
                        creature,
                        creature.map_id() as u16,
                        creature.instance_id(),
                        candidate,
                        false,
                    ),
                    CreatureAggroVisibilityDecisionLikeCpp::Allowed
                )
                && matches!(
                    creature_can_attack_leash_decision_like_cpp(
                        creature,
                        candidate,
                        config,
                        owner_snapshots,
                    ),
                    CreatureCanAttackLeashDecisionLikeCpp::Allowed
                )
        })
        .map(|candidate| candidate.player_guid)
        .collect();
    eligible_candidate_guids.extend(owner_snapshots.iter().filter_map(|(guid, snapshot)| {
        (*guid != creature.guid()
            && !candidate_by_guid.contains_key(guid)
            && snapshot.map_id == creature.map_id() as u16
            && snapshot.instance_id == creature.instance_id()
            && creature.phase_shift().can_see(&snapshot.phase_shift)
            && snapshot.alive
            && !snapshot.in_evade_mode
            && !snapshot.unit_flags.intersects(
                UnitFlags::NON_ATTACKABLE
                    | UnitFlags::NON_ATTACKABLE_2
                    | UnitFlags::NOT_ATTACKABLE_1
                    | UnitFlags::ON_TAXI
                    | UnitFlags::IMMUNE_TO_NPC
                    | UnitFlags::UNINTERACTIBLE,
            )
            && target_acceptable(
                *guid,
                creature_reaction_to_snapshot_like_cpp(creature, snapshot, config),
            )
            && if snapshot.in_water {
                creature.can_enter_water_like_cpp()
            } else {
                creature.can_walk_like_cpp() || creature.can_fly_like_cpp()
            }
            && matches!(
                creature_can_attack_snapshot_leash_decision_like_cpp(
                    creature,
                    snapshot,
                    config,
                    owner_snapshots,
                ),
                CreatureCanAttackLeashDecisionLikeCpp::Allowed
            ))
        .then_some(*guid)
    }));
    let threat_guids = creature.unit().subsystems().combat.sorted_threat_guids();
    let (reevaluate_all_suppressed, pending_suppressed_threat) = creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .take_suppressed_reactivation_requests_like_cpp();
    let melee_school_mask = creature.melee_damage_school_mask();
    for threat_guid in threat_guids {
        let previous_state = creature
            .unit()
            .subsystems()
            .combat
            .threat_ref(threat_guid)
            .copied();
        let is_taunting = previous_state.is_some_and(|reference| reference.is_taunting());
        let should_be_suppressed = owner_snapshots.get(&threat_guid).is_some_and(|snapshot| {
            !is_taunting
                && ((melee_school_mask != 0
                    && ((snapshot.school_immunity_mask | snapshot.damage_immunity_mask)
                        & melee_school_mask)
                        == melee_school_mask)
                    || snapshot.has_confuse_aura
                    || snapshot.has_breakable_stun_aura)
        });
        let online_state = match previous_state.map(|reference| reference.online_state) {
            _ if !eligible_candidate_guids.contains(&threat_guid) => {
                wow_entities::ThreatOnlineState::Offline
            }
            Some(wow_entities::ThreatOnlineState::Online) if should_be_suppressed => {
                wow_entities::ThreatOnlineState::Suppressed
            }
            Some(wow_entities::ThreatOnlineState::Suppressed)
                if !should_be_suppressed
                    && (reevaluate_all_suppressed
                        || pending_suppressed_threat.contains_key(&threat_guid)) =>
            {
                wow_entities::ThreatOnlineState::Online
            }
            Some(wow_entities::ThreatOnlineState::Suppressed) => {
                wow_entities::ThreatOnlineState::Suppressed
            }
            Some(wow_entities::ThreatOnlineState::Offline) if should_be_suppressed => {
                wow_entities::ThreatOnlineState::Suppressed
            }
            _ => wow_entities::ThreatOnlineState::Online,
        };
        creature
            .unit_mut()
            .subsystems_mut()
            .combat
            .set_threat_online_state(threat_guid, online_state);
        if online_state == wow_entities::ThreatOnlineState::Online {
            if let Some(amount) = pending_suppressed_threat.get(&threat_guid) {
                creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .add_threat(threat_guid, *amount);
            }
        }
    }

    let highest_guid = creature
        .unit()
        .subsystems()
        .combat
        .sorted_threat_guids()
        .into_iter()
        .find(|guid| {
            creature
                .unit()
                .subsystems()
                .combat
                .threat_ref(*guid)
                .is_some_and(wow_entities::ThreatReferenceState::is_online)
        });
    if highest_guid.is_none() {
        let participant_guids = creature.unit().subsystems().combat.sorted_threat_guids();
        let combat = &mut creature.unit_mut().subsystems_mut().combat;
        combat.clear_threat();
        combat.clear_attackers();
        creature.unit_mut().add_unit_state(UnitState::EVADE.bits());
        creature.clear_tap_list_for_evade();
        let removed_taunt_slots = creature.reset_combat();
        return CreatureThreatUpdateLikeCpp::Evade {
            previous_victim: old_victim,
            participant_guids,
            removed_taunt_slots,
        };
    }

    let melee_candidate_guids = owner_snapshots
        .iter()
        .filter(|(guid, snapshot)| {
            eligible_candidate_guids.contains(guid)
                && is_within_melee_range_like_cpp(
                    creature.position(),
                    creature.unit().world().combat_reach(),
                    snapshot.position,
                    snapshot.combat_reach,
                )
        })
        .map(|(guid, _)| *guid)
        .collect();
    let selected = creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .reselect_victim(&melee_candidate_guids);
    let Some(selected) = selected else {
        let participant_guids = creature.unit().subsystems().combat.sorted_threat_guids();
        let combat = &mut creature.unit_mut().subsystems_mut().combat;
        combat.clear_threat();
        combat.clear_attackers();
        creature.unit_mut().add_unit_state(UnitState::EVADE.bits());
        let removed_taunt_slots = creature.reset_combat();
        return CreatureThreatUpdateLikeCpp::Evade {
            previous_victim: old_victim,
            participant_guids,
            removed_taunt_slots,
        };
    };
    if !eligible_candidate_guids.contains(&selected) {
        let participant_guids = creature.unit().subsystems().combat.sorted_threat_guids();
        let combat = &mut creature.unit_mut().subsystems_mut().combat;
        combat.clear_threat();
        combat.clear_attackers();
        creature.unit_mut().add_unit_state(UnitState::EVADE.bits());
        let removed_taunt_slots = creature.reset_combat();
        return CreatureThreatUpdateLikeCpp::Evade {
            previous_victim: old_victim,
            participant_guids,
            removed_taunt_slots,
        };
    }

    if old_victim != Some(selected) {
        creature.enter_combat(selected);
        CreatureThreatUpdateLikeCpp::Switched {
            previous_victim: old_victim.unwrap_or(ObjectGuid::EMPTY),
        }
    } else {
        CreatureThreatUpdateLikeCpp::Unchanged
    }
}
