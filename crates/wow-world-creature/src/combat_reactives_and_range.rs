// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Melee reactives (`Unit.cpp:467-477,9726-9755,10093-10136`) and open-world 15s combat drop.

use std::collections::HashMap;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    Creature, ReactiveTypeLikeCpp, TYPEID_UNIT, UNIT_DATA_AURA_STATE_BIT, UNIT_DATA_BITS,
    UNIT_DATA_FLAGS_BIT, UNIT_DATA_STAND_STATE_PARENT_BIT, Unit, UnitDataUpdate, UnitDataValues,
    UnitValuesUpdate, UpdateMask,
};
use wow_map::{ManagedMap, Map};
use wow_packet::ServerPacket;
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::session::SessionCore;
use wow_world_spell::melee_rules::RepresentedMeleeOutcomeLikeCpp;

pub const HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP: u32 = 15_000;
pub const DEFAULT_OPEN_WORLD_COMBAT_DROP_RANGE_LIKE_CPP: f32 = 100.0;
pub const CLASS_ROGUE_LIKE_CPP: u8 = 4;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerReactivesAndCombatRangeTickSummaryLikeCpp {
    pub aura_state_updated: bool,
    pub combat_refs_dropped: usize,
    pub left_combat: bool,
    pub packets_sent: usize,
}

/// C++ `Unit::ProcSkillsAndAuras` victim melee reactive hook (`Unit.cpp:9726-9755`).
pub fn record_victim_melee_reactive_like_cpp(
    unit: &mut Unit,
    outcome: RepresentedMeleeOutcomeLikeCpp,
    victim_is_rogue: bool,
) -> bool {
    use RepresentedMeleeOutcomeLikeCpp as O;
    if !matches!(outcome, O::Parry | O::Block) && !(outcome == O::Dodge && !victim_is_rogue) {
        return false;
    }
    let auras = &mut unit.subsystems_mut().auras;
    let _ = auras.start_reactive_timer_like_cpp(ReactiveTypeLikeCpp::Defense);
    true
}

fn clear_reciprocal_combat_ref(map: &mut Map, player_guid: ObjectGuid, target_guid: ObjectGuid) {
    if target_guid == player_guid {
        return;
    }
    let clear_unit = |u: &mut Unit| -> bool {
        let cb = &mut u.subsystems_mut().combat;
        cb.pve_refs.remove(&player_guid);
        cb.pvp_refs.remove(&player_guid);
        let _ = cb.remove_threat(player_guid);
        let _ = cb.remove_attacker(player_guid);
        if cb.attacking_guid == Some(player_guid) {
            cb.set_attacking(None);
        }
        let no_combat = !u.subsystems().combat.has_combat();
        if no_combat && u.unit_flags_like_cpp().contains(UnitFlags::IN_COMBAT) {
            u.remove_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        }
        no_combat
    };
    let clear_c = |c: &mut Creature| {
        let no_combat = clear_unit(c.unit_mut());
        if no_combat {
            c.combat_stop();
        }
        if no_combat || c.ai_ownership().combat_target == Some(player_guid) {
            c.ai_ownership_mut().combat_target = None;
        }
    };
    if let Some(c) = map.get_typed_creature_mut(target_guid) {
        clear_c(c);
    } else if let Some(pet) = map.get_typed_pet_mut(target_guid) {
        clear_c(pet.creature_mut());
    } else if let Some(other) = map.get_typed_player_mut(target_guid) {
        let _ = clear_unit(other.unit_mut());
    }
}

fn tick_player_on_managed_map(
    managed: &mut ManagedMap,
    guid: ObjectGuid,
    diff_ms: u32,
    summary: &mut PlayerReactivesAndCombatRangeTickSummaryLikeCpp,
) -> Option<Vec<u8>> {
    let (kind, vis) = (managed.kind(), managed.map().visibility_range());
    let is_dungeon =
        kind.is_dungeon() || (!kind.is_battleground_or_arena() && managed.instance_id() != 0);
    let range = (vis > 0.0 && vis.is_finite())
        .then_some(vis)
        .unwrap_or(DEFAULT_OPEN_WORLD_COMBAT_DROP_RANGE_LIKE_CPP);
    let map_id = u16::try_from(managed.map_id()).unwrap_or(0);
    let map = managed.map_mut();

    let (old_aura, old_flags, range_check) = {
        let p = map.get_typed_player_mut(guid)?;
        let old_aura = p.unit().subsystems().auras.aura_state_mask;
        let (old_flags, alive) = (p.unit().data().flags, p.unit().is_alive());
        let (hp, max_hp) = (p.unit().data().health, p.unit().data().max_health);
        let auras = &mut p.unit_mut().subsystems_mut().auras;
        let _ = auras.update_reactives_like_cpp(diff_ms);
        if alive {
            let _ = auras.sync_health_threshold_aura_states_like_cpp(hp, max_hp, true);
        }
        let mut check = None;
        if alive && !is_dungeon {
            let timer = &mut p
                .gameplay_state_mut()
                .hostile_reference_check_timer_ms_like_cpp;
            *timer = timer.saturating_add(diff_ms);
            if *timer >= HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP {
                *timer = 0;
                let cb = &p.unit().subsystems().combat;
                let mut refs = Vec::with_capacity(cb.pve_refs.len() + cb.pvp_refs.len());
                refs.extend(cb.pve_refs.keys().copied());
                refs.extend(cb.pvp_refs.keys().copied());
                if !refs.is_empty() {
                    check = Some((p.unit().world().position(), refs));
                }
            }
        }
        (old_aura, old_flags, check)
    };

    if let Some((player_pos, ref_guids)) = range_check {
        let mut pos_map: HashMap<ObjectGuid, Position> = HashMap::with_capacity(ref_guids.len());
        for g in ref_guids {
            let pos = map
                .get_typed_creature(g)
                .map(Creature::position)
                .or_else(|| map.get_typed_pet(g).map(|p| p.creature().position()))
                .or_else(|| map.get_typed_player(g).map(|p| p.unit().world().position()));
            if let Some(pos) = pos {
                pos_map.insert(g, pos);
            }
        }
        let mut dropped = Vec::new();
        if let Some(p) = map.get_typed_player_mut(guid) {
            let u = p.unit_mut();
            let cb = &mut u.subsystems_mut().combat;
            dropped = cb.end_combat_beyond_range_like_cpp(range, true, |g| {
                pos_map.get(&g).map(|pos| player_pos.distance(pos))
            });
            summary.combat_refs_dropped = dropped.len();
            if !dropped.is_empty()
                && !u.subsystems().combat.has_combat()
                && u.unit_flags_like_cpp().contains(UnitFlags::IN_COMBAT)
            {
                u.remove_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
                summary.left_combat = true;
            }
        }
        for (target_guid, _) in dropped {
            clear_reciprocal_combat_ref(map, guid, target_guid);
        }
    }

    let p = map.get_typed_player(guid)?;
    let auras = &p.unit().subsystems().auras;
    let (new_aura, new_flags) = (auras.aura_state_mask, p.unit().data().flags);
    let (aura_changed, flags_changed) = (new_aura != old_aura, new_flags != old_flags);
    summary.aura_state_updated = aura_changed;
    if !aura_changed && !flags_changed {
        return None;
    }
    let mut mask = UpdateMask::new(UNIT_DATA_BITS);
    mask.set(UNIT_DATA_STAND_STATE_PARENT_BIT);
    if aura_changed {
        mask.set(UNIT_DATA_AURA_STATE_BIT);
    }
    if flags_changed {
        mask.set(UNIT_DATA_FLAGS_BIT);
    }
    let update = UnitValuesUpdate {
        changed_object_type_mask: 1 << TYPEID_UNIT,
        object_data: None,
        unit_data: Some(UnitDataUpdate {
            mask,
            aura_state: auras.build_aura_state_update_for_target(guid),
            aura_state_per_caster: Vec::new(),
            values: UnitDataValues {
                flags: new_flags,
                ..Default::default()
            },
        }),
    };
    unit_values_update_to_update_object(guid, map_id, &update).map(|p| p.to_bytes())
}

/// Runs C++ `Unit::Update` reactives + health `AuraState` sync (`Unit.cpp:467-477`) and
/// `Player::Update` open-world 15s combat range drop (`Player.cpp:1140-1150`) under one
/// short `MapManager` lock, emitting any `UpdateObject` `ValuesUpdate` outside the lock.
pub fn tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(
    core: &SessionCore,
    diff_ms: u32,
) -> PlayerReactivesAndCombatRangeTickSummaryLikeCpp {
    let mut summary = PlayerReactivesAndCombatRangeTickSummaryLikeCpp::default();
    let (Some(guid), Some(mgr), Some(key)) = (
        core.player_guid(),
        core.canonical_map_manager.as_ref(),
        core.current_canonical_player_map_key_like_cpp(),
    ) else {
        return summary;
    };
    let packet_bytes = mgr.lock().ok().and_then(|mut guard| {
        let managed = guard.find_map_mut(key.map_id, key.instance_id)?;
        tick_player_on_managed_map(managed, guid, diff_ms, &mut summary)
    });
    if let Some(bytes) = packet_bytes {
        core.send_raw_packet(&bytes);
        summary.packets_sent = 1;
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::DeathState;
    use wow_entities::{AURA_STATE_DEFENSIVE, REACTIVE_TIMER_START_MS_LIKE_CPP};
    use wow_world_test_support::map_objects as mo;

    #[test]
    fn melee_reactive_records_dodge_parry_block_and_skips_rogue_dodge() {
        use RepresentedMeleeOutcomeLikeCpp as O;
        let rec = record_victim_melee_reactive_like_cpp;
        let def = ReactiveTypeLikeCpp::Defense;
        let t = |u: &Unit| u.subsystems().auras.reactive_timer_ms_like_cpp(def);
        let mut u = Unit::new(true);
        assert!(!rec(&mut u, O::Dodge, true) && u.subsystems().auras.aura_state_mask == 0);
        assert!(!rec(&mut u, O::Hit, false) && !rec(&mut u, O::Crit, false));
        assert!(!rec(&mut u, O::Miss, false) && !rec(&mut u, O::Glancing, false));
        assert!(!rec(&mut u, O::Crushing, false) && !rec(&mut u, O::Immune, false));
        assert!(!rec(&mut u, O::Evade, false));
        assert!(rec(&mut u, O::Dodge, false) && t(&u) == REACTIVE_TIMER_START_MS_LIKE_CPP);
        assert!(u.subsystems().auras.has_aura_state(AURA_STATE_DEFENSIVE));
        let _ = u.subsystems_mut().auras.update_reactives_like_cpp(2_500);
        assert!(rec(&mut u, O::Parry, true) && t(&u) == REACTIVE_TIMER_START_MS_LIKE_CPP);
        let a = &mut u.subsystems_mut().auras;
        let _ = a.clear_all_reactives_with_timers_like_cpp();
        assert!(rec(&mut u, O::Block, false));
        assert!(u.subsystems().auras.has_aura_state(AURA_STATE_DEFENSIVE));
    }

    #[test]
    fn open_world_tick_syncs_reactives_health_and_drops_far_combat_after_15s() {
        let mgr = mo::shared_map_manager();
        let pg = ObjectGuid::create_player(1, 238_001);
        let nc = ObjectGuid::create_creature_like_cpp(0, 0, 2381, 1);
        let fc = ObjectGuid::create_creature_like_cpp(0, 0, 2382, 2);
        let px = |x| Position::xyz(x, 0.0, 0.0);
        mo::add_canonical_test_player_on_map(&mgr, pg, px(0.0), 0, 0);
        mo::add_canonical_test_creature_on_map(&mgr, nc, 2381, px(25.0), 0, 0, 0);
        mo::add_canonical_test_creature_on_map(&mgr, fc, 2382, px(150.0), 0, 0, 0);
        let mut g = mgr.lock().unwrap();
        let m = g.find_map_mut(0, 0).unwrap();
        let engage = |u: &mut Unit, other| {
            let cb = &mut u.subsystems_mut().combat;
            let _ = cb.set_in_combat_with(other, false, false);
            u.set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        };
        let pu = m.map_mut().get_typed_player_mut(pg).unwrap().unit_mut();
        pu.set_max_health(100);
        pu.set_health(15);
        record_victim_melee_reactive_like_cpp(pu, RepresentedMeleeOutcomeLikeCpp::Parry, false);
        for cg in [nc, fc] {
            engage(m.map_mut().get_typed_player_mut(pg).unwrap().unit_mut(), cg);
            let c = m.map_mut().get_typed_creature_mut(cg).unwrap();
            c.enter_combat(pg);
            engage(c.unit_mut(), pg);
        }
        let tick = |m: &mut ManagedMap, ms| {
            let mut s = Default::default();
            let pkt = tick_player_on_managed_map(m, pg, ms, &mut s);
            (s, pkt)
        };
        let (s1, p1) = tick(m, 4_000);
        assert!(s1.aura_state_updated && s1.combat_refs_dropped == 0 && p1.is_some());
        let (s2, _) = tick(m, 11_000);
        assert_eq!((s2.combat_refs_dropped, s2.left_combat), (1, false));
        let fu = m.map().get_typed_creature(fc).unwrap().unit();
        let ff = fu.unit_flags_like_cpp();
        assert!(!fu.subsystems().combat.has_combat() && !ff.contains(UnitFlags::IN_COMBAT));
        let nu = m.map_mut().get_typed_creature_mut(nc).unwrap().unit_mut();
        nu.world_mut().relocate(px(200.0));
        let (s3, p3) = tick(m, 15_000);
        assert!(s3.combat_refs_dropped == 1 && s3.left_combat && p3.is_some());
        let pu = m.map_mut().get_typed_player_mut(pg).unwrap().unit_mut();
        let mask_before_dead_tick = pu.subsystems().auras.aura_state_mask;
        pu.set_death_state(DeathState::Dead);
        // C++ `Unit::Update` (`Unit.cpp:467-476`): skips health-threshold AuraState
        // updates while `!IsAlive()` (ClearAllReactives runs only on JUST_DIED).
        let (s4, p4) = tick(m, 100);
        assert!(!s4.aura_state_updated && p4.is_none());
        let pu = m.map().get_typed_player(pg).unwrap().unit();
        assert_eq!(pu.subsystems().auras.aura_state_mask, mask_before_dead_tick);
    }
}
