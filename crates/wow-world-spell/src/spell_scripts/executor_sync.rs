// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Synchronous player-host action execution for [`ScriptActionLikeCpp`].
//! All canonical `MapManager` borrows are strictly short-lived and dropped
//! before any packet send or `.await`.

use std::sync::atomic::{AtomicI64, Ordering};

use wow_constants::PowerType;
use wow_constants::object::TempSummonType;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{AuraDurationUpdatePolicy, Creature, MapObjectRecord};
use wow_packet::packets::combat::PowerUpdate;
use wow_packet::packets::movement::{MoveKnockBack, MoveKnockBackSpeeds};

use crate::SpellExecutionHostLikeCpp;
use crate::effect_session::apply_modify_cooldown_effect_like_cpp;

use super::delayed_events::schedule_delayed_script_event_like_cpp;
use super::executor_sync_auras::{
    apply_add_aura, apply_change_aura_effect_amount, apply_mod_aura_stack, apply_remove_aura,
};
use super::hooks::ScriptActionLikeCpp;

static NEXT_SCRIPT_SUMMON_COUNTER: AtomicI64 = AtomicI64::new(0x5A00_0000);

pub(super) const fn power_type_from_u8(raw: u8) -> PowerType {
    match raw {
        0 => PowerType::Mana,
        1 => PowerType::Rage,
        2 => PowerType::Focus,
        3 => PowerType::Energy,
        4 => PowerType::ComboPoints,
        5 => PowerType::Runes,
        6 => PowerType::RunicPower,
        _ => PowerType::Mana,
    }
}

pub(super) fn apply_sync_action_for_player_host<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    player_guid: ObjectGuid,
    action: ScriptActionLikeCpp,
) -> Result<bool, ScriptActionLikeCpp> {
    match action {
        ScriptActionLikeCpp::AddAura {
            caster,
            target,
            spell_id,
            duration_ms,
            stacks,
        } => Ok(apply_add_aura(
            host,
            player_guid,
            caster,
            target,
            spell_id,
            duration_ms,
            stacks,
        )),
        ScriptActionLikeCpp::RemoveAura {
            target,
            spell_id,
            caster_filter,
            ..
        } => Ok(apply_remove_aura(
            host,
            player_guid,
            target,
            spell_id,
            caster_filter,
        )),
        ScriptActionLikeCpp::RemoveAurasByType { target, aura_type } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            let aura_type_i32 = i32::from(aura_type);
            if eff_target == player_guid {
                let slots: Vec<u8> = {
                    let hub = host.hub_ref();
                    let Some(store) = hub.catalogs.spell_store() else {
                        return Ok(false);
                    };
                    let Some(auras) = hub.resolved_player_visible_auras_like_cpp() else {
                        return Ok(false);
                    };
                    auras
                        .values()
                        .filter(|a| {
                            store.get(a.spell_id).is_some_and(|info| {
                                info.effects()
                                    .iter()
                                    .any(|e| e.effect_aura == aura_type_i32)
                            })
                        })
                        .map(|a| a.slot)
                        .collect()
                };
                for slot in &slots {
                    let _ = host.remove_aura(*slot);
                }
                return Ok(!slots.is_empty());
            }
            Ok(host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(eff_target, |creature| {
                    !creature
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .remove_auras_by_type_like_cpp(aura_type_i32)
                        .is_empty()
                })
                .unwrap_or(false))
        }
        ScriptActionLikeCpp::ModAuraStack {
            target,
            spell_id,
            caster_filter,
            delta,
        } => Ok(apply_mod_aura_stack(
            host,
            player_guid,
            target,
            spell_id,
            caster_filter,
            delta,
        )),
        ScriptActionLikeCpp::SetAuraDuration {
            target,
            spell_id,
            caster_filter,
            duration_ms,
            refresh_max,
        } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            let Ok(spell_id_i32) = i32::try_from(spell_id) else {
                return Ok(false);
            };
            if eff_target != player_guid {
                return Ok(false);
            }
            if refresh_max {
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    let auras = &mut player.unit_mut().subsystems_mut().auras;
                    let slots: Vec<u8> = auras
                        .runtime_applications_like_cpp()
                        .values()
                        .filter(|a| {
                            a.spell_id == spell_id_i32
                                && caster_filter.is_none_or(|c| a.caster_guid == c)
                        })
                        .map(|a| a.slot)
                        .collect();
                    for slot in slots {
                        if let Some(app) = auras.runtime_application_mut_like_cpp(slot) {
                            app.duration_total = duration_ms;
                        }
                    }
                });
            }
            let updated = crate::set_player_aura_duration(
                host,
                spell_id_i32,
                caster_filter.unwrap_or(ObjectGuid::EMPTY),
                duration_ms.max(0) as u32,
                AuraDurationUpdatePolicy::LegacyElapsed,
            );
            Ok(updated > 0)
        }
        ScriptActionLikeCpp::ChangeAuraEffectAmount {
            target,
            spell_id,
            effect_index,
            new_amount,
        } => Ok(apply_change_aura_effect_amount(
            host,
            player_guid,
            target,
            spell_id,
            effect_index,
            new_amount,
        )),
        ScriptActionLikeCpp::ResetCooldown { target, spell_id } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            if eff_target != player_guid {
                return Ok(false);
            }
            Ok(host
                .core()
                .mutate_canonical_player_like_cpp(|p| {
                    p.unit_mut()
                        .subsystems_mut()
                        .spells
                        .history
                        .clear_cooldown(spell_id)
                })
                .unwrap_or(false))
        }
        ScriptActionLikeCpp::ModifyCooldown {
            target,
            spell_id,
            delta_ms,
        } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            Ok(apply_modify_cooldown_effect_like_cpp(
                host,
                delta_ms,
                spell_id as i32,
                eff_target,
            ))
        }
        ScriptActionLikeCpp::ModifyCooldownsByCategory {
            target,
            category_id,
            delta_ms,
        } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            if eff_target != player_guid {
                return Ok(false);
            }
            let now_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());
            Ok(host
                .core()
                .mutate_canonical_player_like_cpp(|p| {
                    p.unit_mut()
                        .subsystems_mut()
                        .spells
                        .history
                        .modify_cooldowns_by_category_like_cpp(
                            category_id,
                            i64::from(delta_ms),
                            now_ms,
                        )
                })
                .unwrap_or(0)
                > 0)
        }
        ScriptActionLikeCpp::ModifyPower {
            target,
            power_type,
            delta,
        } => {
            if delta == 0 {
                return Ok(false);
            }
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            let pt = power_type_from_u8(power_type);
            if eff_target == player_guid {
                let updated = host
                    .core()
                    .mutate_canonical_player_like_cpp(|player| {
                        let unit = player.unit_mut();
                        if unit.get_power_index(pt).is_none() {
                            return None;
                        }
                        let cur = unit.get_power(pt);
                        let max_val = unit.get_max_power(pt).max(cur);
                        let next =
                            (i64::from(cur) + i64::from(delta)).clamp(0, i64::from(max_val)) as i32;
                        (next != cur).then(|| {
                            unit.set_power(pt, next);
                            next
                        })
                    })
                    .flatten();
                if let Some(next) = updated {
                    host.send_packet(&PowerUpdate {
                        guid: player_guid,
                        powers: vec![(next, power_type)],
                    });
                    return Ok(true);
                }
                return Ok(false);
            }
            Ok(host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(eff_target, |creature| {
                    let unit = creature.unit_mut();
                    let cur = unit.get_power(pt);
                    let max_val = unit.get_max_power(pt).max(cur);
                    let next =
                        (i64::from(cur) + i64::from(delta)).clamp(0, i64::from(max_val)) as i32;
                    unit.set_power(pt, next);
                    next != cur
                })
                .unwrap_or(false))
        }
        ScriptActionLikeCpp::ModifyComboPoints { player, delta } => {
            if delta == 0 {
                return Ok(false);
            }
            let eff_player = if player.is_empty() {
                player_guid
            } else {
                player
            };
            if eff_player != player_guid {
                return Ok(false);
            }
            let updated = host
                .core()
                .mutate_canonical_player_like_cpp(|p| {
                    if p.unit().get_power_index(PowerType::ComboPoints).is_none() {
                        return None;
                    }
                    let cur = p.unit().get_power(PowerType::ComboPoints);
                    let max_cp = p.unit().get_max_power(PowerType::ComboPoints).max(5);
                    let next = cur.saturating_add(i32::from(delta)).clamp(0, max_cp);
                    (next != cur).then(|| {
                        p.unit_mut().set_power(PowerType::ComboPoints, next);
                        (next, p.values_update(true))
                    })
                })
                .flatten();
            if let Some((next, update)) = updated {
                host.send_packet(&PowerUpdate {
                    guid: player_guid,
                    powers: vec![(next, PowerType::ComboPoints as u8)],
                });
                host.core().send_player_values_update_like_cpp(&update);
                return Ok(true);
            }
            Ok(false)
        }
        ScriptActionLikeCpp::AddThreat {
            creature,
            target,
            amount,
        } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            let _ =
                wow_world_entities::apply_creature_threat_delta_with_redirects_from_core_like_cpp(
                    host.core(),
                    creature,
                    eff_target,
                    amount,
                    false,
                    false,
                    0,
                );
            Ok(true)
        }
        ScriptActionLikeCpp::AreaExploredOrEventHappens { player, quest_id } => {
            let eff_player = if player.is_empty() {
                player_guid
            } else {
                player
            };
            if eff_player != player_guid || quest_id == 0 {
                return Ok(false);
            }
            Ok(host
                .core()
                .quest_objective_access_like_cpp()
                .mark_quest_explored_like_cpp(
                    quest_id,
                    wow_conditions::QUEST_STATUS_FAILED_LIKE_CPP,
                    true,
                )
                .unwrap_or(false))
        }
        ScriptActionLikeCpp::KnockbackOrJump {
            target,
            horizontal_speed,
            vertical_speed,
            dest,
        } => {
            let eff_target = if target.is_empty() {
                player_guid
            } else {
                target
            };
            if let Some((x, y, z)) = dest {
                let pos = Position::new(x, y, z, 0.0);
                if let Some(handle) = host.core().player_handle_like_cpp
                    && let Some(mgr_lock) = host.core().canonical_map_manager.as_ref()
                    && let Ok(mut mgr) = mgr_lock.lock()
                {
                    if eff_target == player_guid {
                        let _ = mgr.relocate_player_like_cpp(handle, pos);
                    } else if let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                        mgr.player_residence_like_cpp(handle)
                        && let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id)
                    {
                        let _ = managed
                            .map_mut()
                            .relocate_map_object_like_cpp(eff_target, pos);
                    }
                }
            }
            if eff_target == player_guid {
                let seq = host
                    .core()
                    .mutate_canonical_player_like_cpp(|p| {
                        p.unit_mut().next_movement_counter_like_cpp()
                    })
                    .unwrap_or(0);
                host.send_packet(&MoveKnockBack {
                    mover_guid: player_guid,
                    sequence_index: seq,
                    direction_x: 1.0,
                    direction_y: 0.0,
                    speeds: MoveKnockBackSpeeds {
                        horz_speed: horizontal_speed.abs(),
                        vert_speed: -vertical_speed,
                    },
                });
            }
            Ok(true)
        }
        ScriptActionLikeCpp::EjectVehiclePassenger {
            vehicle_guid,
            seat_id,
        } => {
            let passengers: Vec<ObjectGuid> = host
                .core()
                .current_canonical_player_map_key_like_cpp()
                .and_then(|key| {
                    let mgr = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
                    let map = mgr.find_map(key.map_id, key.instance_id)?.map();
                    let kit = if vehicle_guid.is_creature_or_vehicle() {
                        map.get_typed_creature(vehicle_guid)?
                            .unit()
                            .subsystems()
                            .vehicle
                            .kit
                            .as_ref()?
                    } else if vehicle_guid.is_player() {
                        map.get_typed_player(vehicle_guid)?
                            .unit()
                            .subsystems()
                            .vehicle
                            .kit
                            .as_ref()?
                    } else {
                        return None;
                    };
                    let vehicle = kit.vehicle()?;
                    Some(match seat_id {
                        Some(sid) => vehicle.passenger(sid).into_iter().collect(),
                        None => vehicle
                            .seats()
                            .keys()
                            .copied()
                            .filter_map(|sid| vehicle.passenger(sid))
                            .collect(),
                    })
                })
                .unwrap_or_default();
            let mut ejected = false;
            for passenger in passengers {
                ejected |= wow_world_entities::eject_passenger_from_core_like_cpp(
                    host.core(),
                    vehicle_guid,
                    passenger,
                );
            }
            Ok(ejected)
        }
        ScriptActionLikeCpp::ScheduleDelayedEvent {
            owner_guid,
            delay_ms,
            event,
        } => {
            let owner = if owner_guid.is_empty() {
                player_guid
            } else {
                owner_guid
            };
            schedule_delayed_script_event_like_cpp(owner, delay_ms, event);
            Ok(true)
        }
        ScriptActionLikeCpp::SummonCreature {
            summoner,
            entry,
            map_id,
            x,
            y,
            z,
            o,
            despawn_ms,
        } => {
            let eff_summoner = if summoner.is_empty() {
                player_guid
            } else {
                summoner
            };
            let spawned = host
                .core()
                .current_canonical_player_map_key_like_cpp()
                .and_then(|key| {
                    let mut mgr = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
                    let managed = mgr.find_map_mut(u32::from(map_id), key.instance_id)?;
                    let counter = NEXT_SCRIPT_SUMMON_COUNTER.fetch_add(1, Ordering::Relaxed);
                    let guid = ObjectGuid::create_world_object(
                        HighGuid::Creature,
                        0,
                        eff_summoner.realm_id(),
                        map_id,
                        key.instance_id,
                        entry,
                        counter,
                    );
                    let mut creature = Creature::new(false);
                    creature.unit_mut().world_mut().object_mut().create(guid);
                    creature
                        .unit_mut()
                        .world_mut()
                        .object_mut()
                        .set_entry(entry);
                    let _ = creature
                        .unit_mut()
                        .world_mut()
                        .set_map(u32::from(map_id), key.instance_id);
                    creature
                        .unit_mut()
                        .world_mut()
                        .relocate(Position::new(x, y, z, o));
                    creature.unit_mut().set_summoned_by_like_cpp(eff_summoner);
                    creature.set_summon_like_cpp(true);
                    if despawn_ms > 0 {
                        creature.init_temp_summon_like_cpp(
                            TempSummonType::TimedDespawn,
                            despawn_ms,
                            eff_summoner,
                        );
                    }
                    let record = MapObjectRecord::new_creature(creature).ok()?;
                    managed
                        .map_mut()
                        .add_map_object_record_to_map_like_cpp(record)
                        .ok()
                        .map(|_| true)
                })
                .unwrap_or(false);
            Ok(spawned)
        }
        async_action => Err(async_action),
    }
}
