// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free [`ScriptActionLikeCpp`] flusher over `&mut wow_map::MapManager`
//! and `&mut wow_map::Map` for `wow-world-creature`.

use wow_core::ObjectGuid;

use super::context::cleanup_aura_state_like_cpp;
use super::delayed_events::{DelayedScriptEventLikeCpp, schedule_delayed_script_event_like_cpp};
use super::executor_sync::power_type_from_u8;
use super::hooks::ScriptActionLikeCpp;

fn unit_mut_on_map(map: &mut wow_map::Map, guid: ObjectGuid) -> Option<&mut wow_entities::Unit> {
    if guid.is_player() {
        map.get_typed_player_mut(guid).map(|p| p.unit_mut())
    } else if guid.is_any_type_creature() {
        map.get_typed_creature_mut(guid).map(|c| c.unit_mut())
    } else {
        None
    }
}

/// Apply [`ScriptActionLikeCpp`] actions directly on an already-borrowed canonical
/// `wow_map::Map` (without acquiring any nested map lock).
pub fn flush_script_actions_on_map_like_cpp(
    map: &mut wow_map::Map,
    actions: Vec<ScriptActionLikeCpp>,
) -> usize {
    if actions.is_empty() {
        return 0;
    }
    let mut executed = 0usize;
    for action in actions {
        match action {
            ScriptActionLikeCpp::ScheduleDelayedEvent {
                owner_guid,
                delay_ms,
                event,
            } => {
                schedule_delayed_script_event_like_cpp(owner_guid, delay_ms, event);
                executed += 1;
            }
            ScriptActionLikeCpp::CastSpell {
                caster,
                target,
                spell_id,
                dest,
                triggered_flags,
                bp,
                ..
            } => {
                schedule_delayed_script_event_like_cpp(
                    caster,
                    0,
                    DelayedScriptEventLikeCpp::CastSpellAfterDelay {
                        caster_guid: caster,
                        target_guid: target,
                        spell_id,
                        dest,
                        triggered_flags,
                        bp,
                    },
                );
                executed += 1;
            }
            ScriptActionLikeCpp::RemoveAura {
                target,
                spell_id,
                caster_filter,
                ..
            } => {
                cleanup_aura_state_like_cpp(
                    target,
                    spell_id,
                    caster_filter.unwrap_or(ObjectGuid::EMPTY),
                );
                if let Some(unit) = unit_mut_on_map(map, target) {
                    let _ = unit
                        .subsystems_mut()
                        .auras
                        .remove_auras_due_to_spell_like_cpp(
                            spell_id,
                            caster_filter.unwrap_or(ObjectGuid::EMPTY),
                            0,
                        );
                    executed += 1;
                }
            }
            ScriptActionLikeCpp::RemoveAurasByType { target, aura_type } => {
                if let Some(unit) = unit_mut_on_map(map, target) {
                    let _ = unit
                        .subsystems_mut()
                        .auras
                        .remove_auras_by_type_like_cpp(i32::from(aura_type));
                    executed += 1;
                }
            }
            ScriptActionLikeCpp::ModifyHealth { target, delta } => {
                if let Some(unit) = unit_mut_on_map(map, target) {
                    let cur = unit.data().health as i128;
                    let max_hp = unit.data().max_health as i128;
                    let next = (cur + i128::from(delta)).clamp(0, max_hp.max(0)) as u64;
                    unit.set_health(next);
                    executed += 1;
                }
            }
            ScriptActionLikeCpp::ModifyPower {
                target,
                power_type,
                delta,
            } => {
                let pt = power_type_from_u8(power_type);
                if let Some(unit) = unit_mut_on_map(map, target) {
                    let cur = unit.get_power(pt);
                    let max_val = unit.get_max_power(pt).max(cur);
                    let next =
                        (i64::from(cur) + i64::from(delta)).clamp(0, i64::from(max_val)) as i32;
                    unit.set_power(pt, next);
                    executed += 1;
                }
            }
            ScriptActionLikeCpp::AddThreat {
                creature,
                target,
                amount,
            } => {
                let _ = wow_world_entities::add_threat_with_redirects_on_map_like_cpp(
                    map, creature, target, amount, false,
                );
                executed += 1;
            }
            ScriptActionLikeCpp::EjectVehiclePassenger {
                vehicle_guid,
                seat_id,
            } => {
                let passengers: Vec<ObjectGuid> = map
                    .get_typed_creature(vehicle_guid)
                    .and_then(|c| c.unit().subsystems().vehicle.kit.as_ref())
                    .and_then(|kit| kit.vehicle())
                    .map(|vehicle| match seat_id {
                        Some(sid) => vehicle.passenger(sid).into_iter().collect(),
                        None => vehicle
                            .seats()
                            .keys()
                            .copied()
                            .filter_map(|sid| vehicle.passenger(sid))
                            .collect(),
                    })
                    .unwrap_or_default();
                for passenger in passengers {
                    if wow_world_entities::eject_passenger_on_map_like_cpp(
                        map,
                        vehicle_guid,
                        passenger,
                    )
                    .is_some()
                    {
                        executed += 1;
                    }
                }
            }
            _ => {}
        }
    }
    executed
}

/// Session-free flusher for [`ScriptActionLikeCpp`] on a canonical `MapManager`
/// (called by `wow-world-creature` without holding nested locks or session state).
pub fn flush_script_actions_for_creature_map_like_cpp(
    manager: &mut wow_map::MapManager,
    map_id: u16,
    instance_id: u32,
    actions: Vec<ScriptActionLikeCpp>,
) -> usize {
    if actions.is_empty() {
        return 0;
    }
    let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) else {
        return 0;
    };
    flush_script_actions_on_map_like_cpp(managed.map_mut(), actions)
}
