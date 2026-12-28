// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.195 specialized periodic aura tick handlers (`SpellAuraEffects.cpp:5644-5855`):
//! - `SPELL_AURA_OBS_MOD_POWER` (`21`, `% max_power` + `POWER_ALL = 127`) &
//!   `SPELL_AURA_PERIODIC_ENERGIZE` (`24`)
//! - `SPELL_AURA_PERIODIC_HEALTH_FUNNEL` (`62`, never kills caster, heals target)
//! - `SPELL_AURA_PERIODIC_MANA_LEECH` (`64`, power drain/gain + Warlock Mana Feed `32554`).

use num_traits::FromPrimitive;
use wow_constants::PowerType;
use wow_data::spell::{attributes, aura_types};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::SpellHealLog;
use wow_packet::packets::spell::{SpellPeriodicAuraLogEffect, SpellPeriodicAuraLogPkt};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;

use super::periodic_and_cc::{
    DuePeriodicTick, dispatch_periodic_proc_like_cpp, frame_metadata_with_current_revision,
    publish_periodic_aura_log_like_cpp,
};
use super::periodic_math::{
    POWER_ALL_LIKE_CPP, calc_obs_mod_power_gain_like_cpp, calc_periodic_value_multiplier_like_cpp,
    is_target_tick_immune_like_cpp, publish_tick_immune_like_cpp,
};

/// C++ `SPELLFAMILY_WARLOCK` (`SharedDefines.h`).
const SPELL_FAMILY_WARLOCK_LIKE_CPP: u8 = 5;
/// C++ Drain Mana family flag (`SpellAuraEffects.cpp:5772`).
const WARLOCK_DRAIN_MANA_FLAG0_LIKE_CPP: u32 = 0x0000_0010;
/// C++ Mana Feed energize spell (`SpellAuraEffects.cpp:5784`).
const SPELL_WARLOCK_MANA_FEED_ENERGIZE_LIKE_CPP: i32 = 32_554;

pub(super) fn resolve_unit_display_power_type(unit: &wow_entities::Unit) -> PowerType {
    PowerType::from_u8(unit.data().display_power).unwrap_or(PowerType::Mana)
}

pub(super) fn read_unit_power_and_max(
    unit: &wow_entities::Unit,
    power_type: PowerType,
) -> (i32, i32) {
    (unit.get_power(power_type), unit.get_max_power(power_type))
}

pub(super) fn modify_unit_power_clamped(
    unit: &mut wow_entities::Unit,
    power_type: PowerType,
    delta: i32,
) -> i32 {
    if unit.get_power_index(power_type).is_none() {
        return 0;
    }
    let cur = unit.get_power(power_type);
    let max_val = unit.get_max_power(power_type);
    if max_val <= 0 {
        return 0;
    }
    let next = (i64::from(cur) + i64::from(delta)).clamp(0, i64::from(max_val)) as i32;
    unit.set_power(power_type, next);
    next - cur
}

/// C++ `AuraEffect::HandleObsModPowerAuraTick` (`21`, `SpellAuraEffects.cpp:5791-5824`)
/// and `HandlePeriodicEnergizeAuraTick` (`24`, `SpellAuraEffects.cpp:5826-5855`).
pub(super) fn execute_periodic_energize_or_obs_mod_power_tick_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    tick: &DuePeriodicTick,
    attrs: &[u32; 15],
) {
    let is_obs_pct = tick.aura_type == aura_types::SPELL_AURA_OBS_MOD_POWER;
    if is_target_tick_immune_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        tick.school_mask.max(1) as u32,
        attrs,
        false,
    ) {
        publish_tick_immune_like_cpp(host, tick.caster_guid, tick.target_guid, tick.spell_id);
        return;
    }

    let apply_on_unit = |unit: &mut wow_entities::Unit| -> Option<(PowerType, i32)> {
        if !unit.is_alive() {
            return None;
        }
        let power_type = if is_obs_pct && tick.misc_value_1 == POWER_ALL_LIKE_CPP {
            resolve_unit_display_power_type(unit)
        } else {
            PowerType::from_i8(tick.misc_value_1 as i8).unwrap_or(PowerType::Mana)
        };
        let (cur, max_val) = read_unit_power_and_max(unit, power_type);
        if max_val <= 0 {
            return None;
        }
        if tick.is_permanent && cur >= max_val {
            return None;
        }
        let amount = if is_obs_pct {
            calc_obs_mod_power_gain_like_cpp(tick.base_amount, tick.stack_count, max_val)
        } else {
            tick.base_amount
                .max(0)
                .saturating_mul(i32::from(tick.stack_count))
        };
        if amount <= 0 {
            return None;
        }
        let _ = modify_unit_power_clamped(unit, power_type, amount);
        Some((power_type, amount))
    };

    let outcome = if tick.target_is_player {
        host.core()
            .mutate_canonical_player_like_cpp(|player| apply_on_unit(player.unit_mut()))
            .flatten()
    } else {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                apply_on_unit(creature.unit_mut())
            })
            .flatten()
    };

    if let Some((power_type, amount)) = outcome {
        let pkt = SpellPeriodicAuraLogPkt {
            target_guid: tick.target_guid,
            caster_guid: tick.caster_guid,
            spell_id: tick.spell_id,
            effects: vec![SpellPeriodicAuraLogEffect {
                effect: tick.aura_type,
                amount,
                original_damage: amount,
                over_heal_or_kill: 0,
                school_mask_or_power: power_type as i32,
                absorbed_or_amplitude: 0,
                resisted: 0,
                crit: false,
            }],
        };
        publish_periodic_aura_log_like_cpp(host, &pkt);
    }
}

/// C++ `AuraEffect::HandlePeriodicHealthFunnelAuraTick` (`62`, `SpellAuraEffects.cpp:5644-5672`).
/// Never kills the caster (clamps donation to `caster.health - 1`).
pub(super) async fn execute_periodic_health_funnel_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    attrs: &[u32; 15],
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    if tick.caster_guid.is_empty() {
        return;
    }
    if is_target_tick_immune_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        tick.school_mask.max(1) as u32,
        attrs,
        false,
    ) {
        publish_tick_immune_like_cpp(host, tick.caster_guid, tick.target_guid, tick.spell_id);
        return;
    }
    let target_alive = if tick.target_is_player {
        host.core()
            .canonical_player_snapshot_like_cpp(|p| p.unit().is_alive())
            .unwrap_or(false)
    } else {
        host.core()
            .with_represented_creature_like_cpp(tick.target_guid, |c| c.unit().is_alive())
            .unwrap_or(false)
    };
    if !target_alive {
        return;
    }
    let raw_donation = u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count);
    if raw_donation == 0 {
        return;
    }

    let caster_is_player = Some(tick.caster_guid) == host.player_guid();
    let donated = if caster_is_player {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                if !player.unit().is_alive() {
                    return None;
                }
                let hp = player.unit().data().health;
                let dmg = if hp <= raw_donation {
                    hp.saturating_sub(1)
                } else {
                    raw_donation
                };
                if dmg == 0 {
                    return None;
                }
                let after = hp.saturating_sub(dmg);
                player.unit_mut().set_health(after);
                Some((dmg, after))
            })
            .flatten()
    } else if tick.caster_guid.is_creature_or_vehicle() {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.caster_guid, |creature| {
                if !creature.unit().is_alive() {
                    return None;
                }
                let hp = creature.unit().data().health;
                let dmg = if hp <= raw_donation {
                    hp.saturating_sub(1)
                } else {
                    raw_donation
                };
                if dmg == 0 {
                    return None;
                }
                let after = hp.saturating_sub(dmg);
                creature.unit_mut().set_health(after);
                Some((dmg, after))
            })
            .flatten()
    } else {
        None
    };

    let Some((donated_hp, caster_after_hp)) = donated else {
        return;
    };
    host.core()
        .send_player_health_update_like_cpp(tick.caster_guid, caster_after_hp);

    let gain_mult = calc_periodic_value_multiplier_like_cpp(
        host,
        tick.spell_id,
        tick.caster_guid,
        tick.amplitude,
    );
    let heal = ((donated_hp as f32) * gain_mult).max(0.0) as u64;
    if heal == 0 {
        return;
    }
    let heal_outcome = if tick.target_is_player {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                if !player.unit().is_alive() {
                    return None;
                }
                let prev = player.unit().data().health;
                let next = prev
                    .saturating_add(heal)
                    .min(player.unit().data().max_health);
                let eff = next.saturating_sub(prev);
                player.unit_mut().set_health(next);
                Some((next, heal.saturating_sub(eff)))
            })
            .flatten()
    } else {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                if !creature.unit().is_alive() {
                    return None;
                }
                let prev = creature.unit().data().health;
                let next = prev
                    .saturating_add(heal)
                    .min(creature.unit().data().max_health);
                let eff = next.saturating_sub(prev);
                creature.unit_mut().set_health(next);
                Some((next, heal.saturating_sub(eff)))
            })
            .flatten()
    };

    if let Some((target_after_hp, overheal)) = heal_outcome {
        host.core()
            .send_player_health_update_like_cpp(tick.target_guid, target_after_hp);
        let heal_i32 = heal.min(i32::MAX as u64) as i32;
        let pkt = SpellHealLog {
            target: tick.target_guid,
            caster: tick.caster_guid,
            spell_id: tick.spell_id,
            health: heal_i32,
            original_heal: heal_i32,
            over_heal: overheal.min(i32::MAX as u64) as i32,
            absorbed: 0,
            crit: false,
        };
        let meta = frame_metadata_with_current_revision(host);
        publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
        dispatch_periodic_proc_like_cpp(
            host,
            tick,
            false,
            heal.min(u32::MAX as u64) as u32,
            false,
            item_guid_generator,
            creature_spawn_catalogs,
        )
        .await;
    }
}

/// C++ `AuraEffect::HandlePeriodicManaLeechAuraTick` (`64`, `SpellAuraEffects.cpp:5732-5789`),
/// including Warlock Drain Mana -> Mana Feed (`32554`) to caster's active guardian pet.
pub(super) async fn execute_periodic_mana_leech_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    attrs: &[u32; 15],
) {
    if tick.caster_guid.is_empty() {
        return;
    }
    let power_type = PowerType::from_i8(tick.misc_value_1 as i8).unwrap_or(PowerType::Mana);
    if is_target_tick_immune_like_cpp(
        host,
        tick.target_guid,
        tick.target_is_player,
        tick.school_mask.max(1) as u32,
        attrs,
        true,
    ) {
        publish_tick_immune_like_cpp(host, tick.caster_guid, tick.target_guid, tick.spell_id);
        return;
    }

    let caster_is_player = Some(tick.caster_guid) == host.player_guid();
    let caster_alive = if caster_is_player {
        host.core()
            .canonical_player_snapshot_like_cpp(|p| p.unit().is_alive())
            .unwrap_or(false)
    } else if tick.caster_guid.is_creature_or_vehicle() {
        host.core()
            .with_represented_creature_like_cpp(tick.caster_guid, |c| c.unit().is_alive())
            .unwrap_or(false)
    } else {
        false
    };
    if !caster_alive {
        return;
    }

    let drain_amount = tick
        .base_amount
        .max(0)
        .saturating_mul(i32::from(tick.stack_count));
    if drain_amount <= 0 {
        return;
    }

    let drained = if tick.target_is_player {
        host.core()
            .mutate_canonical_player_like_cpp(|player| {
                let unit = player.unit_mut();
                if !unit.is_alive() || resolve_unit_display_power_type(unit) != power_type {
                    return None;
                }
                let delta = modify_unit_power_clamped(unit, power_type, -drain_amount);
                Some((-delta).max(0))
            })
            .flatten()
    } else {
        host.core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                let unit = creature.unit_mut();
                if !unit.is_alive() || resolve_unit_display_power_type(unit) != power_type {
                    return None;
                }
                let delta = modify_unit_power_clamped(unit, power_type, -drain_amount);
                Some((-delta).max(0))
            })
            .flatten()
    };

    let Some(drained_amount) = drained else {
        return;
    };

    let gain_mult = calc_periodic_value_multiplier_like_cpp(
        host,
        tick.spell_id,
        tick.caster_guid,
        tick.amplitude,
    );
    let gain_amount = ((drained_amount as f32) * gain_mult).max(0.0) as i32;
    let gained_amount = if gain_amount > 0 {
        if caster_is_player {
            host.core()
                .mutate_canonical_player_like_cpp(|player| {
                    modify_unit_power_clamped(player.unit_mut(), power_type, gain_amount).max(0)
                })
                .unwrap_or(0)
        } else if tick.caster_guid.is_creature_or_vehicle() {
            host.core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(tick.caster_guid, |creature| {
                    modify_unit_power_clamped(creature.unit_mut(), power_type, gain_amount).max(0)
                })
                .unwrap_or(0)
        } else {
            0
        }
    } else {
        0
    };

    if gained_amount > 0
        && !tick.target_is_player
        && (attrs[4] & attributes::SPELL_ATTR4_NO_HELPFUL_THREAT) == 0
    {
        let _ = wow_world_entities::apply_creature_threat_delta_with_redirects_from_core_like_cpp(
            host.core(),
            tick.target_guid,
            tick.caster_guid,
            (gained_amount as f32) * 0.5,
            false,
            false,
            0,
        );
    }

    if gained_amount > 0 && caster_is_player {
        maybe_apply_warlock_mana_feed_like_cpp(host, tick, gained_amount);
    }

    let pkt = SpellPeriodicAuraLogPkt {
        target_guid: tick.target_guid,
        caster_guid: tick.caster_guid,
        spell_id: tick.spell_id,
        effects: vec![SpellPeriodicAuraLogEffect {
            effect: tick.aura_type,
            amount: drained_amount,
            original_damage: drain_amount,
            over_heal_or_kill: 0,
            school_mask_or_power: power_type as i32,
            absorbed_or_amplitude: 0,
            resisted: 0,
            crit: false,
        }],
    };
    publish_periodic_aura_log_like_cpp(host, &pkt);
}

fn maybe_apply_warlock_mana_feed_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    gained_amount: i32,
) {
    let Ok(spell_id_u32) = u32::try_from(tick.spell_id) else {
        return;
    };
    let is_warlock_drain_mana = host
        .hub_ref()
        .catalogs
        .spell_class_options_store()
        .and_then(|s| s.entry_for_spell_like_cpp(spell_id_u32))
        .is_some_and(|opts| {
            opts.spell_class_set == SPELL_FAMILY_WARLOCK_LIKE_CPP
                && (opts.spell_class_mask[0] & WARLOCK_DRAIN_MANA_FLAG0_LIKE_CPP) != 0
        });
    if !is_warlock_drain_mana {
        return;
    }
    let mana_feed_pct = host
        .hub_ref()
        .catalogs
        .spell_store()
        .and_then(|store| store.get(tick.spell_id))
        .and_then(|spell| spell.effects().iter().find(|e| e.effect_index == 1))
        .map_or(0, |eff| eff.effect_base_points);
    if mana_feed_pct <= 0 {
        return;
    }
    let feed_amount = (i64::from(gained_amount) * i64::from(mana_feed_pct) / 100)
        .clamp(0, i64::from(i32::MAX)) as i32;
    if feed_amount <= 0 {
        return;
    }
    let pet_guid = host
        .core()
        .canonical_player_snapshot_like_cpp(|p| p.unit().subsystems().control.pet_guid())
        .filter(|g| !g.is_empty());
    let (Some(pet_guid), Some(map_key), Some(manager)) = (
        pet_guid,
        host.core().current_canonical_player_map_key_like_cpp(),
        host.core().canonical_map_manager.as_ref().cloned(),
    ) else {
        return;
    };
    let pet_gained = if let Ok(mut guard) = manager.lock()
        && let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id)
        && let Some(pet) = managed.map_mut().get_typed_pet_mut(pet_guid)
    {
        if pet.creature().unit().is_alive() {
            modify_unit_power_clamped(pet.creature_mut().unit_mut(), PowerType::Mana, feed_amount)
        } else {
            0
        }
    } else {
        0
    };
    if pet_gained > 0 {
        let pkt = SpellPeriodicAuraLogPkt {
            target_guid: pet_guid,
            caster_guid: tick.caster_guid,
            spell_id: SPELL_WARLOCK_MANA_FEED_ENERGIZE_LIKE_CPP,
            effects: vec![SpellPeriodicAuraLogEffect {
                effect: aura_types::SPELL_AURA_PERIODIC_ENERGIZE,
                amount: pet_gained,
                original_damage: feed_amount,
                over_heal_or_kill: 0,
                school_mask_or_power: PowerType::Mana as i32,
                absorbed_or_amplitude: 0,
                resisted: 0,
                crit: false,
            }],
        };
        publish_periodic_aura_log_like_cpp(host, &pkt);
    }
}
