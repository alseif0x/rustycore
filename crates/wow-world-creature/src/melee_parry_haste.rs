// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Runtime Parry Haste and Creature Rear-Attack Daze (`1604`) application
//! (`Unit::DealMeleeDamage`, `Unit.cpp:1475-1533`, Wave P2.205 / `#48`).

use wow_constants::UnitState;
use wow_constants::creature::CreatureFlagsExtra;
use wow_constants::unit::WeaponAttackType;
use wow_core::{ObjectGuid, Position, urand_like_cpp};
use wow_data::spell::aura_types;
use wow_entities::{Creature, CreatureAiState, Player};
use wow_map::MapManager;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{VICTIM_STATE_HIT, VICTIM_STATE_PARRY};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_spell::melee_rules::{
    ParryHasteSlotLikeCpp, compute_creature_rear_daze_chance_like_cpp,
    compute_parry_haste_like_cpp, victim_faces_attacker_in_pi_arc_like_cpp,
};
use wow_world_spell::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp;

use crate::smart_script_pending_casts::apply_smart_cast_aura_to_unit_state_like_cpp;

/// C++ `SPELL_DAZED = 1604` (`Unit.cpp:1532`: 4s 50% movement slow).
pub const SPELL_DAZED_LIKE_CPP: i32 = 1604;
pub const SPELL_DAZED_DURATION_MS_LIKE_CPP: i32 = 4_000;
pub const SPELL_DAZED_SLOW_PCT_LIKE_CPP: i32 = -50;

/// Apply C++ `Unit::DealMeleeDamage` Parry Haste (`Unit.cpp:1475-1506`) to a canonical `Player`.
pub fn apply_parry_haste_to_player_like_cpp(player: &mut Player) -> bool {
    if !player.unit().is_alive() || player.unit().has_unit_state(UnitState::IN_FLIGHT.bits()) {
        return false;
    }
    let has_offhand = player.has_offhand_weapon_for_attack_like_cpp();
    let unit = player.unit_mut();
    let base_timer = unit.attack_timer(WeaponAttackType::BaseAttack);
    let base_speed = unit.base_attack_speed()[WeaponAttackType::BaseAttack as usize];
    let off_timer = unit.attack_timer(WeaponAttackType::OffAttack);
    let off_speed = unit.base_attack_speed()[WeaponAttackType::OffAttack as usize];
    let Some(update) =
        compute_parry_haste_like_cpp(has_offhand, base_timer, base_speed, off_timer, off_speed)
    else {
        return false;
    };
    let attack_type = match update.slot {
        ParryHasteSlotLikeCpp::MainHand => WeaponAttackType::BaseAttack,
        ParryHasteSlotLikeCpp::OffHand => WeaponAttackType::OffAttack,
    };
    unit.set_attack_timer(attack_type, update.new_timer_ms);
    true
}

/// Apply C++ `Unit::DealMeleeDamage` Parry Haste (`Unit.cpp:1475-1506`) to a player on `MapManager`.
pub fn apply_parry_haste_to_player_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    victim_guid: ObjectGuid,
) -> bool {
    let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) else {
        return false;
    };
    let Some(player) = managed.map_mut().get_typed_player_mut(victim_guid) else {
        return false;
    };
    apply_parry_haste_to_player_like_cpp(player)
}

/// Apply C++ `Unit::DealMeleeDamage` Parry Haste (`Unit.cpp:1475-1506`) to a canonical `Creature`,
/// respecting `CREATURE_FLAG_EXTRA_NO_PARRY_HASTEN`, alive, flight, and evade state.
pub fn apply_parry_haste_to_creature_like_cpp(creature: &mut Creature) -> bool {
    if !creature.is_alive()
        || creature.ai_state() == CreatureAiState::Returning
        || creature.unit().has_unit_state(UnitState::IN_FLIGHT.bits())
        || (creature.lifecycle_metadata().flags_extra & CreatureFlagsExtra::NO_PARRY_HASTEN.bits())
            != 0
    {
        return false;
    }
    let remaining_ms = creature.remaining_swing_timer_ms_like_cpp();
    let base_speed_ms = creature
        .base_attack_time_like_cpp()
        .min(u64::from(u32::MAX)) as u32;
    let Some(update) = compute_parry_haste_like_cpp(false, remaining_ms, base_speed_ms, 0, 0)
    else {
        return false;
    };
    creature.apply_parry_haste_timer_like_cpp(update.new_timer_ms);
    true
}

/// Apply Parry Haste for each parried swing in a player melee batch against a creature victim.
pub fn apply_creature_parry_haste_for_swings_like_cpp(
    creature: &mut Creature,
    swings: &[crate::RepresentedMeleeSwingLikeCpp],
) -> usize {
    let mut applied = 0usize;
    for swing in swings {
        if swing.victim_state == VICTIM_STATE_PARRY
            && apply_parry_haste_to_creature_like_cpp(creature)
        {
            applied += 1;
        }
    }
    applied
}

/// Apply Parry Haste for each parried swing in a PvP player melee batch against a player victim.
pub fn apply_player_parry_haste_for_swings_like_cpp(
    victim: &mut Player,
    swings: &[crate::RepresentedMeleeSwingLikeCpp],
) -> usize {
    let mut applied = 0usize;
    for swing in swings {
        if swing.victim_state == VICTIM_STATE_PARRY && apply_parry_haste_to_player_like_cpp(victim)
        {
            applied += 1;
        }
    }
    applied
}

/// Roll and apply C++ `Unit::DealMeleeDamage` rear-attack creature Daze (`SPELL_DAZED = 1604`,
/// `Unit.cpp:1512-1533`) against a live player victim, returning serialized `SMSG_AURA_UPDATE`
/// bytes for delivery strictly outside `MapManager`.
#[allow(clippy::too_many_arguments)]
pub fn maybe_apply_creature_rear_daze_on_player_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    attacker_guid: ObjectGuid,
    attacker_position: Position,
    victim_guid: ObjectGuid,
    victim_state: u8,
) -> Option<Vec<u8>> {
    // Deterministic thread-local percent roll in [0.0, 100.0) without perturbing creature RNG.
    let roll_pct = (urand_like_cpp(0, 9_999) as f32) / 100.0_f32;
    apply_creature_rear_daze_on_player_with_roll_like_cpp(
        manager,
        map_id,
        instance_id,
        attacker_guid,
        attacker_position,
        victim_guid,
        victim_state,
        roll_pct,
    )
}

/// Deterministic roll entrypoint for rear-attack creature Daze (`1604`), shared by production
/// (`roll_pct = urand(0..10000)/100.0`) and integration tests.
#[allow(clippy::too_many_arguments)]
pub fn apply_creature_rear_daze_on_player_with_roll_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    attacker_guid: ObjectGuid,
    attacker_position: Position,
    victim_guid: ObjectGuid,
    victim_state: u8,
    roll_pct: f32,
) -> Option<Vec<u8>> {
    if victim_state != VICTIM_STATE_HIT || !attacker_guid.is_any_type_creature() {
        return None;
    }
    let managed = manager.find_map_mut(u32::from(map_id), instance_id)?;
    let (attacker_level, attacker_controlled) = {
        let map = managed.map();
        let creature = map.get_typed_creature(attacker_guid)?;
        let ctrl = &creature.unit().subsystems().control;
        let controlled = ctrl.owner_guid.is_some()
            || ctrl.charmer_guid.is_some()
            || !creature.unit().data().summoned_by.is_empty();
        (creature.level().max(1), controlled)
    };
    if attacker_controlled {
        return None;
    }
    let victim = managed.map_mut().get_typed_player_mut(victim_guid)?;
    if !victim.unit().is_alive()
        || victim.unit().data().health == 0
        || victim.unit().subsystems().vehicle.vehicle_guid.is_some()
        || victim
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_hit_inert_aura_authority_like_cpp()
    {
        return None;
    }
    let victim_pos = victim.unit().world().position();
    if victim_faces_attacker_in_pi_arc_like_cpp(
        victim_pos.x,
        victim_pos.y,
        victim_pos.orientation,
        attacker_position.x,
        attacker_position.y,
    ) {
        return None;
    }
    let victim_level = victim.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8;
    let chance = compute_creature_rear_daze_chance_like_cpp(
        u32::from(attacker_level) * 5,
        u32::from(victim_level) * 5,
        victim_level,
    );
    if roll_pct >= chance {
        return None;
    }
    let cast_id = represented_spell_cast_guid_for_map_like_cpp(
        attacker_guid.realm_id(),
        map_id,
        SPELL_DAZED_LIKE_CPP,
        attacker_guid.counter().max(1),
    );
    let applied = apply_smart_cast_aura_to_unit_state_like_cpp(
        &mut victim.unit_mut().subsystems_mut().auras,
        attacker_guid,
        victim_guid,
        cast_id,
        SPELL_DAZED_LIKE_CPP,
        0,
        u16::from(attacker_level),
        SPELL_DAZED_DURATION_MS_LIKE_CPP,
        false,
        &[(
            0,
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED,
            SPELL_DAZED_SLOW_PCT_LIKE_CPP,
            0,
        )],
    )?;
    let pkt = AuraUpdate {
        unit_guid: victim_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot: applied.slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id,
                spell_id: SPELL_DAZED_LIKE_CPP,
                spell_visual_id: 0,
                flags: applied.aura_flags,
                active_flags: applied.effect_mask,
                caster_guid: attacker_guid,
                cast_level: applied.cast_level,
                applications: applied.stack_count,
                duration_ms: Some(SPELL_DAZED_DURATION_MS_LIKE_CPP),
                remaining_ms: Some(SPELL_DAZED_DURATION_MS_LIKE_CPP),
                points: applied.points,
            }),
        }],
    };
    Some(pkt.to_bytes())
}
