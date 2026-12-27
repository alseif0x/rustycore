// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Player melee application: private Session responsibility.
//! Relocated under #1233; canonical state, phase order and public paths are unchanged.

use super::{ATTACK_DISPLAY_DELAY_LIKE_CPP_MS, HashMap, MIN_MELEE_REACH_LIKE_CPP};
use super::{NOMINAL_MELEE_RANGE_LIKE_CPP, ObjectGuid, Position, UnitState, WeaponAttackType};

/// One C++ `Unit::DoMeleeAttackIfReady` pass over a canonical player.
///
/// Lifted out of `impl WorldSession` by #28: the body was already exactly one
/// closure over `&mut Player`, and the global legacy loop reaches the same
/// player through the canonical map rather than through a session. Behaviour,
/// argument order and C++ anchors are unchanged.
pub fn take_canonical_player_attack_swings_like_cpp(
    player: &mut wow_entities::Player,
    diff_ms: u32,
    in_melee_range: bool,
    facing_target: bool,
    within_los: bool,
    melee_damage_bonus: [RepresentedMeleeDamageBonusLikeCpp; 2],
    armor_mitigation: RepresentedArmorMitigationLikeCpp,
    outcome_facts: (
        wow_world_spell::melee_rules::RepresentedMeleeAttackerFactsLikeCpp,
        wow_world_spell::melee_rules::RepresentedMeleeVictimFactsLikeCpp,
    ),
    damage_taken: wow_world_spell::melee_rules::RepresentedMeleeDamageTakenLikeCpp,
) -> Option<(Vec<RepresentedMeleeSwingLikeCpp>, Option<Option<u8>>)> {
    take_canonical_player_attack_swings_with_block_like_cpp(
        player,
        diff_ms,
        in_melee_range,
        facing_target,
        within_los,
        melee_damage_bonus,
        armor_mitigation,
        outcome_facts,
        damage_taken,
        wow_world_spell::melee_rules::CREATURE_BLOCK_PERCENT_LIKE_CPP,
        0,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn take_canonical_player_attack_swings_with_block_like_cpp(
    player: &mut wow_entities::Player,
    diff_ms: u32,
    in_melee_range: bool,
    facing_target: bool,
    within_los: bool,
    melee_damage_bonus: [RepresentedMeleeDamageBonusLikeCpp; 2],
    armor_mitigation: RepresentedArmorMitigationLikeCpp,
    outcome_facts: (
        wow_world_spell::melee_rules::RepresentedMeleeAttackerFactsLikeCpp,
        wow_world_spell::melee_rules::RepresentedMeleeVictimFactsLikeCpp,
    ),
    damage_taken: wow_world_spell::melee_rules::RepresentedMeleeDamageTakenLikeCpp,
    victim_block_percent: f32,
    victim_block_crit_pct: i32,
) -> Option<(Vec<RepresentedMeleeSwingLikeCpp>, Option<Option<u8>>)> {
    // C++ `Unit::MeleeDamageBonusDone`'s `SPELL_AURA_MOD_AUTOATTACK_DAMAGE`
    // product, written by the owning session and read here by both owners.
    let autoattack_damage_multiplier = player.unit().mod_autoattack_damage_pct_like_cpp();
    // C++ `DoMeleeAttackIfReady` reads the `UnitData` ranges recalculated by
    // `UpdateDamagePhysical`; when `UNIT_FLAG_DISARMED` is active outside feral
    // form (`HandleAuraModDisarm` -> `_ApplyWeaponDamage`, `SpellAuraEffects.cpp:2342`),
    // fall back to unarmed base damage even before a full stat rebuild runs.
    let is_in_feral_form = player.is_in_feral_form_like_cpp();
    let mainhand_disarmed = !is_in_feral_form
        && player
            .unit()
            .unit_flags_like_cpp()
            .contains(wow_constants::UnitFlags::DISARMED);
    let base_weapon_damage = if mainhand_disarmed {
        player.unit().weapon_damage(WeaponAttackType::BaseAttack)
    } else {
        player.weapon_damage_like_cpp(WeaponAttackType::BaseAttack)
    };
    let offhand_weapon_damage = player.weapon_damage_like_cpp(WeaponAttackType::OffAttack);
    // C++ `Unit::DoMeleeAttackIfReady` admits the offhand branch only when
    // `!IsInFeralForm() && haveOffhandWeapon()` (Unit.cpp:2140). Resolve both
    // predicates before borrowing the mutable Unit; dual-wield capability by
    // itself is not an equipped weapon.
    let has_offhand_weapon = player.has_offhand_weapon_for_attack_like_cpp();
    let unit = player.unit_mut();
    let spell_pauses_combat_timer = [
        wow_entities::CurrentSpellSlot::Generic,
        wow_entities::CurrentSpellSlot::Channeled,
    ]
    .into_iter()
    .any(|slot| {
        unit.current_spell(slot)
            .is_some_and(|spell| spell.delay_combat_timer_during_cast)
    });
    if !spell_pauses_combat_timer {
        unit.update_attack_timers_like_cpp(diff_ms);
    }
    let mut swings = Vec::new();
    let mut processed_ready_attack = false;
    let mut base_attack_error_update = None;
    // C++: Unit::DoMeleeAttackIfReady, Unit.cpp:2087 exits before
    // processing swings unless UNIT_STATE_MELEE_ATTACKING is present.
    if !unit.has_unit_state(UnitState::MELEE_ATTACKING.bits()) {
        return None;
    }
    // C++: Unit::DoMeleeAttackIfReady, Unit.cpp:2090 exits while charging.
    if unit.has_unit_state(UnitState::CHARGING.bits()) {
        return None;
    }
    // C++: Unit::DoMeleeAttackIfReady returns while casting unless
    // the active channeled spell explicitly allows actions.
    if unit.has_unit_state(UnitState::CASTING.bits()) {
        let channeled = unit.current_spell(wow_entities::CurrentSpellSlot::Channeled);
        if !channeled.is_some_and(|spell| spell.allow_actions_during_channel) {
            return None;
        }
    }
    let has_auto_attack_error = !in_melee_range || !facing_target;
    let melee_state_update_allowed =
        within_los && unit.can_attacker_state_update_melee_like_cpp(false);

    if unit.is_attack_ready_like_cpp(WeaponAttackType::BaseAttack) {
        processed_ready_attack = true;
        if has_auto_attack_error {
            base_attack_error_update = Some(Some(if !in_melee_range { 0 } else { 1 }));
            unit.set_attack_timer(WeaponAttackType::BaseAttack, 100);
        } else {
            base_attack_error_update = Some(None);
            if has_offhand_weapon
                && unit.attack_timer(WeaponAttackType::OffAttack) < ATTACK_DISPLAY_DELAY_LIKE_CPP_MS
            {
                unit.set_attack_timer(
                    WeaponAttackType::OffAttack,
                    ATTACK_DISPLAY_DELAY_LIKE_CPP_MS,
                );
            }
            if melee_state_update_allowed {
                unit.remove_attacking_interrupt_auras_like_cpp();
                if unit
                    .current_spell(wow_entities::CurrentSpellSlot::Melee)
                    .is_some()
                {
                    let _ = unit.finish_spell(wow_entities::CurrentSpellSlot::Melee);
                    if let Some(melee) = unit
                        .subsystems_mut()
                        .spells
                        .execution
                        .pending_melee_spell
                        .as_mut()
                    {
                        melee.ready_for_execution = true;
                    }
                } else {
                    let [min_damage, max_damage] = base_weapon_damage;
                    swings.push(represented_white_swing_damage_like_cpp(
                        min_damage,
                        max_damage,
                        autoattack_damage_multiplier,
                        melee_damage_bonus[0],
                        armor_mitigation,
                        outcome_facts,
                        damage_taken,
                        victim_block_percent,
                        victim_block_crit_pct,
                        false,
                    ));
                }
            }
            unit.reset_attack_timer_like_cpp(WeaponAttackType::BaseAttack);
        }
    }

    if !is_in_feral_form
        && has_offhand_weapon
        && unit.is_attack_ready_like_cpp(WeaponAttackType::OffAttack)
    {
        processed_ready_attack = true;
        if has_auto_attack_error {
            unit.set_attack_timer(WeaponAttackType::OffAttack, 100);
        } else {
            if unit.attack_timer(WeaponAttackType::BaseAttack) < ATTACK_DISPLAY_DELAY_LIKE_CPP_MS {
                unit.set_attack_timer(
                    WeaponAttackType::BaseAttack,
                    ATTACK_DISPLAY_DELAY_LIKE_CPP_MS,
                );
            }
            if melee_state_update_allowed {
                unit.remove_attacking_interrupt_auras_like_cpp();
                let [min_damage, max_damage] = offhand_weapon_damage;
                swings.push(represented_white_swing_damage_like_cpp(
                    min_damage,
                    max_damage,
                    autoattack_damage_multiplier,
                    melee_damage_bonus[1],
                    armor_mitigation,
                    outcome_facts,
                    damage_taken,
                    victim_block_percent,
                    victim_block_crit_pct,
                    true,
                ));
            }
            unit.reset_attack_timer_like_cpp(WeaponAttackType::OffAttack);
        }
    }

    processed_ready_attack.then_some((swings, base_attack_error_update))
}

/// C++ `Unit::HandleProcExtraAttackFor(victim, count)` -> `count` calls to
/// `Unit::AttackerStateUpdate(victim, BASE_ATTACK, true)` (`Unit.cpp:437-449, 2158-2255`).
///
/// Extra attacks execute main-hand white swings without advancing/resetting the
/// auto-attack timers, without requiring `UNIT_STATE_MELEE_ATTACKING`, and
/// without consuming `CURRENT_MELEE_SPELL`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn take_canonical_player_extra_attack_swings_with_block_like_cpp(
    player: &mut wow_entities::Player,
    extra_count: u32,
    within_los: bool,
    melee_damage_bonus: [RepresentedMeleeDamageBonusLikeCpp; 2],
    armor_mitigation: RepresentedArmorMitigationLikeCpp,
    outcome_facts: (
        wow_world_spell::melee_rules::RepresentedMeleeAttackerFactsLikeCpp,
        wow_world_spell::melee_rules::RepresentedMeleeVictimFactsLikeCpp,
    ),
    damage_taken: wow_world_spell::melee_rules::RepresentedMeleeDamageTakenLikeCpp,
    victim_block_percent: f32,
    victim_block_crit_pct: i32,
) -> Option<Vec<RepresentedMeleeSwingLikeCpp>> {
    if extra_count == 0 {
        return None;
    }
    let autoattack_damage_multiplier = player.unit().mod_autoattack_damage_pct_like_cpp();
    let is_in_feral_form = player.is_in_feral_form_like_cpp();
    let mainhand_disarmed = !is_in_feral_form
        && player
            .unit()
            .unit_flags_like_cpp()
            .contains(wow_constants::UnitFlags::DISARMED);
    let base_weapon_damage = if mainhand_disarmed {
        player.unit().weapon_damage(WeaponAttackType::BaseAttack)
    } else {
        player.weapon_damage_like_cpp(WeaponAttackType::BaseAttack)
    };
    let unit = player.unit_mut();
    if !within_los || !unit.can_attacker_state_update_melee_like_cpp(true) {
        return None;
    }
    unit.remove_attacking_interrupt_auras_like_cpp();
    let [min_damage, max_damage] = base_weapon_damage;
    let mut swings = Vec::with_capacity(extra_count as usize);
    for _ in 0..extra_count {
        swings.push(represented_white_swing_damage_like_cpp(
            min_damage,
            max_damage,
            autoattack_damage_multiplier,
            melee_damage_bonus[0],
            armor_mitigation,
            outcome_facts,
            damage_taken,
            victim_block_percent,
            victim_block_crit_pct,
            false,
        ));
    }
    Some(swings)
}

/// Apply one player's melee swings to a canonical player victim.
///
/// Source `Unit::Kill` (Unit.cpp:10457,10611) admits a living victim once and
/// enters JUST_DIED on a lethal hit. This scalar transition does not execute
/// the remaining Player death participants.
#[cfg(test)]
pub(crate) fn apply_player_melee_to_canonical_player_like_cpp(
    victim: &mut wow_entities::Player,
    swings: &[RepresentedMeleeSwingLikeCpp],
) -> Option<(Vec<(u32, i32)>, u8)> {
    apply_player_melee_to_canonical_player_before_native_death(victim, swings, false)
        .map(|(swings, level, _)| (swings, level))
}

#[cfg(test)]
pub(crate) fn apply_player_melee_to_canonical_player_before_native_death(
    victim: &mut wow_entities::Player,
    swings: &[RepresentedMeleeSwingLikeCpp],
    native_death: bool,
) -> Option<(Vec<(u32, i32)>, u8, bool)> {
    apply_player_melee_to_canonical_player_with_duel_like_cpp(victim, swings, native_death, false)
        .map(|(sent, level, lethal, _)| (sent, level, lethal))
}

pub(crate) fn apply_player_melee_to_canonical_player_with_duel_like_cpp(
    victim: &mut wow_entities::Player,
    swings: &[RepresentedMeleeSwingLikeCpp],
    native_death: bool,
    is_duel_opponent_in_progress: bool,
) -> Option<(Vec<(u32, i32)>, u8, bool, bool)> {
    if !victim.unit().is_alive() || victim.unit().data().health == 0 {
        return None;
    }
    let target_level = victim.unit().data().level.clamp(0, i32::from(u8::MAX)) as u8;
    let mut sent_swings = Vec::new();
    for swing in swings {
        // C++ `DealMeleeDamage` applies nothing for a missed or avoided swing.
        if swing.damage == 0 {
            sent_swings.push((0, -1));
            continue;
        }
        let health_before = victim.unit().data().health;
        // C++ `Unit::DealDamage` (`Unit.cpp:876-886`): fatal blow from active duel opponent
        // clamps health to 1 HP without killing the victim and queues duel completion.
        if is_duel_opponent_in_progress
            && u64::from(swing.damage) >= health_before.saturating_sub(1)
        {
            let clamped = health_before.saturating_sub(1).min(u32::MAX as u64) as u32;
            victim.unit_mut().set_health(1);
            let _ = victim.unit_mut().attack_stop_like_cpp();
            victim.unit_mut().subsystems_mut().combat.end_all_combat();
            victim.unit_mut().subsystems_mut().combat.clear_attackers();
            victim
                .unit_mut()
                .remove_unit_flags_like_cpp(wow_constants::UnitFlags::IN_COMBAT);
            let mut rt =
                victim
                    .duel_runtime_like_cpp()
                    .unwrap_or(wow_entities::PlayerDuelRuntimeLikeCpp {
                        initiator: ObjectGuid::EMPTY,
                        start_time_secs: 0,
                        start_instant: None,
                        out_of_bounds_time_secs: None,
                        is_mounted: false,
                        to_the_death: false,
                        pending_melee_knockout: false,
                    });
            rt.pending_melee_knockout = true;
            victim.set_duel_runtime_like_cpp(Some(rt));
            sent_swings.push((clamped, -1));
            return Some((sent_swings, target_level, false, true));
        }
        let damage = swing.damage;
        let health_after = health_before.saturating_sub(u64::from(damage));
        if health_after == 0 && !native_death {
            victim
                .unit_mut()
                .set_death_state(wow_constants::DeathState::JustDied);
        }
        if health_after != 0 || !native_death {
            victim.unit_mut().set_health(health_after);
        }
        let over_damage = if health_after == 0 {
            u64::from(damage).saturating_sub(health_before) as i32
        } else {
            -1
        };
        sent_swings.push((damage, over_damage));
        if health_after == 0 {
            if native_death {
                return Some((sent_swings, target_level, true, false));
            }
            // Unit::Kill (Unit.cpp:10635): remember the Player attacker for
            // corpse type and reclaim delay before a release request can run.
            victim.set_pvp_death_like_cpp(true);
            break;
        }
    }
    Some((sent_swings, target_level, false, false))
}

#[cfg(test)]
#[path = "../unit_tests/player_melee_death.rs"]
mod death_tests;

/// What one player's melee pass did to a legacy creature.
///
/// `move_stop` carries the stop position and spline id rather than serialised
/// bytes: whoever owns the tick applies the transition, and the session that
/// owns the receiver builds the packet. Keeping construction at the session is
/// what makes the bytes identical — `MonsterMoveStop` is viewer-independent,
/// but the values update beside it is not (#28).
#[derive(Clone, Debug)]
pub(crate) struct PlayerMeleeCreatureHitLikeCpp {
    /// `(damage, killed, over_damage)` per swing, in swing order.
    pub swings: Vec<(u32, bool, i32)>,
    /// `(hit_info, victim_state, blocked, original_damage)` per swing,
    /// index-aligned with `swings`.
    pub swing_presentations: Vec<(u32, u8, u32, u32)>,
    pub entry: u32,
    pub level: u8,
    pub died: bool,
    pub move_stop: Option<(Position, u32)>,
    pub values_update: wow_entities::UnitValuesUpdate,
}

/// Module-level so the global legacy loop, which has no session, shares the
/// same arithmetic as the session owner (#28): C++ `CalculateMeleeDamage`
/// (`Unit.cpp:1326-1334`) rolls `CalculateDamage`, passes it through
/// `MeleeDamageBonusDone` and applies `CalcArmorReducedDamage`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn represented_white_swing_damage_like_cpp(
    min_damage: f32,
    max_damage: f32,
    autoattack_damage_multiplier: f32,
    melee_damage_bonus: RepresentedMeleeDamageBonusLikeCpp,
    armor_mitigation: RepresentedArmorMitigationLikeCpp,
    outcome_facts: (
        wow_world_spell::melee_rules::RepresentedMeleeAttackerFactsLikeCpp,
        wow_world_spell::melee_rules::RepresentedMeleeVictimFactsLikeCpp,
    ),
    damage_taken: wow_world_spell::melee_rules::RepresentedMeleeDamageTakenLikeCpp,
    victim_block_percent: f32,
    victim_block_crit_pct: i32,
    offhand: bool,
) -> RepresentedMeleeSwingLikeCpp {
    let rolled =
        wow_world_spell::melee_damage::white_swing_roll_like_cpp(min_damage, max_damage) as f32;
    let damage = (rolled + melee_damage_bonus.flat as f32)
        * melee_damage_bonus.pct
        * autoattack_damage_multiplier;
    // C++ `CalculateMeleeDamage` runs `MeleeDamageBonusTaken` between the done
    // bonus and the armour reduction (`Unit.cpp:1326-1341`).
    let damage = wow_world_spell::melee_rules::melee_damage_taken_apply_like_cpp(
        damage_taken,
        damage.max(1.0).round() as u32,
    );
    let damage = wow_world_spell::melee_damage::armor_reduced_damage_like_cpp(
        damage,
        armor_mitigation.attacker_level,
        armor_mitigation.victim_level,
        armor_mitigation.victim_armor,
        armor_mitigation.armor_penetration_pct,
        armor_mitigation.target_resistance_normal_aura,
        armor_mitigation.ignore_target_resist_normal_pct,
        armor_mitigation.bypass_armor_pct_by_caster,
    );
    // C++ assigns `OriginalDamage` inside the outcome switch, so the shared
    // arithmetic returns it with the dealt damage (`Unit.cpp:1343-1440`).
    // C++ rolls the attack table after mitigation and before the outcome
    // switch (`Unit.cpp:1341-1343`).
    let outcome_inputs = wow_world_spell::melee_rules::melee_outcome_inputs_like_cpp(
        &outcome_facts.0,
        &outcome_facts.1,
    );
    let outcome = wow_world_spell::melee_rules::rolled_melee_outcome_like_cpp(
        &outcome_inputs[usize::from(offhand)],
    );
    let block_critical = victim_block_crit_pct > 0
        && wow_core::urand_like_cpp(0, 99) < (victim_block_crit_pct.clamp(0, 100) as u32);
    let (damage, blocked, original_damage) =
        wow_world_spell::melee_rules::melee_outcome_damage_with_block_crit_like_cpp(
            outcome,
            damage,
            armor_mitigation.attacker_level,
            armor_mitigation.victim_level,
            outcome_facts.0.crit_damage_multiplier,
            victim_block_percent,
            block_critical,
        );
    let (hit_info, victim_state) =
        wow_world_spell::melee_rules::melee_outcome_presentation_like_cpp(outcome, offhand);
    RepresentedMeleeSwingLikeCpp {
        damage,
        original_damage,
        blocked,
        hit_info,
        victim_state,
    }
}

pub(crate) fn is_within_melee_range_like_cpp(
    attacker_position: Position,
    attacker_combat_reach: f32,
    target_position: Position,
    target_combat_reach: f32,
) -> bool {
    let melee_range = (attacker_combat_reach.max(0.0) + target_combat_reach.max(0.0) + 4.0 / 3.0)
        .max(NOMINAL_MELEE_RANGE_LIKE_CPP);
    attacker_position.distance(&target_position) <= melee_range
}

pub(crate) fn is_within_target_boundary_radius_like_cpp(
    attacker_position: Position,
    attacker_combat_reach: f32,
    target_position: Position,
    target_combat_reach: f32,
    target_bounding_radius: f32,
) -> bool {
    let boundary_radius = target_bounding_radius.max(MIN_MELEE_REACH_LIKE_CPP)
        + attacker_combat_reach.max(0.0)
        + target_combat_reach.max(0.0);
    attacker_position.distance(&target_position) < boundary_radius
}

pub fn is_unit_facing_target_for_melee_like_cpp(
    unit_position: Position,
    target_position: Position,
) -> bool {
    let dx = target_position.x - unit_position.x;
    let dy = target_position.y - unit_position.y;
    if dx.abs() <= f32::EPSILON && dy.abs() <= f32::EPSILON {
        return true;
    }

    let target_angle = dy.atan2(dx);
    let mut diff = (target_angle - unit_position.orientation).rem_euclid(std::f32::consts::TAU);
    if diff > std::f32::consts::PI {
        diff = std::f32::consts::TAU - diff;
    }
    diff <= std::f32::consts::PI / 3.0
}

/// How often the map-wide combat-reference sweep runs, per map, in the player
/// melee phase.
///
/// The session did this every combat tick — roughly every 100 ms
/// (`driver/mod.rs`, every second pass). The loop runs at the map update
/// interval, so calling it per tick would promote an O(combat units) map-wide
/// sweep from 10 Hz to 100 Hz. #28 preserves the cadence instead of the call
/// site.
pub(crate) const PLAYER_MELEE_COMBAT_REF_REVALIDATE_INTERVAL_MS: u32 = 100;

/// Accumulated time per map key, so the sweep above keeps its cadence across
/// ticks. Owned by the loop task, not by any map guard.
#[derive(Debug, Default)]
pub struct PlayerMeleePhaseStateLikeCpp {
    pub(crate) revalidate_accumulated_ms: HashMap<(u16, u32), u32>,
}

/// One attacker the tick owner will resolve this frame.
///
/// Built from the player registry before any map lock is taken, so the phase
/// never needs a session to know who is swinging.
#[derive(Clone, Debug)]
pub struct PlayerMeleeAttackerSnapshotLikeCpp {
    pub registration: wow_world_core::session::directory::PlayerRegistration,
    pub player_guid: ObjectGuid,
    pub map_id: u16,
    pub instance_id: u32,
    /// The attacker's published combat mirror, used to notice that a session
    /// still believes it is fighting a victim the map resolved away.
    pub in_combat_mirror: bool,
    pub tap_group_guids: Vec<ObjectGuid>,
}

/// One resolved victim, carried between the collect and execute phases with no
/// guard held.
#[derive(Clone, Debug)]
pub(crate) struct PendingPlayerSwingLikeCpp {
    pub(crate) attacker: PlayerMeleeAttackerSnapshotLikeCpp,
    pub(crate) victim_guid: ObjectGuid,
    /// When `Some(count)`, executes `Unit::HandleProcExtraAttackFor(victim, count)`
    /// (`Unit.cpp:439-447, 2248-2255`) rather than normal `DoMeleeAttackIfReady`.
    pub(crate) extra_attack_count: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct PlayerMeleeTickOutcomeLikeCpp {
    pub attackers_seen: usize,
    pub maps_seen: usize,
    pub combat_ref_revalidations: usize,
    pub victims_resolved: usize,
    pub swings_ready: usize,
    pub creature_hits: usize,
    pub player_hits: usize,
    pub creature_kills: usize,
    pub victim_missing: usize,
    pub victim_not_alive: usize,
    pub attacker_unavailable: usize,
    pub in_combat_reconciles: usize,
    pub commands: Vec<wow_world_core::session::mailbox::ApplyPlayerMeleeResultLikeCppCommand>,
    pub plan: wow_world_core::runtime_plan::RuntimePlan,
}

/// One resolved white swing: the damage after every C++
/// `Unit::CalculateMeleeDamage` stage the represented model implements, plus the
/// hit outcome `SMSG_ATTACKERSTATEUPDATE` publishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepresentedMeleeSwingLikeCpp {
    pub damage: u32,
    /// C++ `CalcDamageInfo::OriginalDamage`.
    pub original_damage: u32,
    /// C++ `CalcDamageInfo::Blocked`.
    pub blocked: u32,
    /// C++ `CalcDamageInfo::HitInfo`.
    pub hit_info: u32,
    /// C++ `CalcDamageInfo::TargetState`.
    pub victim_state: u8,
}

impl RepresentedMeleeSwingLikeCpp {
    /// A plain landed hit, for the paths that resolve their own damage without
    /// the represented attack table (the creature-owned swing).
    pub fn hit_like_cpp(damage: u32) -> Self {
        let (hit_info, victim_state) =
            wow_world_spell::melee_rules::melee_outcome_presentation_like_cpp(
                wow_world_spell::melee_rules::RepresentedMeleeOutcomeLikeCpp::Hit,
                false,
            );
        Self {
            damage,
            original_damage: damage,
            blocked: 0,
            hit_info,
            victim_state,
        }
    }

    /// Whether this white swing originated from `OFF_ATTACK` (`HITINFO_OFFHAND`).
    #[must_use]
    pub const fn is_offhand_like_cpp(&self) -> bool {
        (self.hit_info & wow_packet::packets::combat::HIT_INFO_OFFHAND) != 0
    }
}

/// C++ `Unit::CalcArmorReducedDamage` inputs the swing owner resolves once per
/// victim. `NONE` means "no represented armour": every field is zero, so the
/// reduction is zero and the swing damage is unchanged.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RepresentedArmorMitigationLikeCpp {
    pub attacker_level: u8,
    pub victim_level: u8,
    pub victim_armor: i32,
    pub armor_penetration_pct: f32,
    pub target_resistance_normal_aura: i32,
    /// The attacker's `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` (269) sum for
    /// `SPELL_SCHOOL_MASK_NORMAL`.
    pub ignore_target_resist_normal_pct: f32,
    /// The victim's `SPELL_AURA_BYPASS_ARMOR_FOR_CASTER` (345) sum for effects
    /// this attacker cast.
    pub bypass_armor_pct_by_caster: f32,
}

impl RepresentedArmorMitigationLikeCpp {
    pub const NONE: Self = Self {
        attacker_level: 0,
        victim_level: 0,
        victim_armor: 0,
        armor_penetration_pct: 0.0,
        target_resistance_normal_aura: 0,
        ignore_target_resist_normal_pct: 0.0,
        bypass_armor_pct_by_caster: 0.0,
    };
}

/// C++ `Unit::GetAPMultiplier(attType, normalized = false)` clamped by
/// `Player::CalculateMinMaxDamage`: the equipped delay in seconds, or the
/// two-second unarmed default, never below the 0.25 floor.
pub fn legacy_attack_power_multiplier_like_cpp(base_attack_speed_ms: u32) -> f32 {
    if base_attack_speed_ms > 0 {
        (base_attack_speed_ms as f32 / 1000.0).max(0.25)
    } else {
        2.0
    }
}

/// C++ `Unit::MeleeDamageBonusDone`'s `(DoneFlatBenefit, DoneTotalMod)` pair the
/// swing owner computes for one attack type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RepresentedMeleeDamageBonusLikeCpp {
    pub flat: i32,
    pub pct: f32,
}

impl RepresentedMeleeDamageBonusLikeCpp {
    pub const NONE: Self = Self { flat: 0, pct: 1.0 };
}
