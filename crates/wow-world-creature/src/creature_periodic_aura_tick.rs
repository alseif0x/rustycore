// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.195 map-wide periodic aura tick driver for canonical map creatures
//! (`AuraEffect::Update` / `PeriodicTick`, `SpellAuraEffects.cpp:1080-1192, 5410-5903`).
//!
//! Deduplication invariant:
//! - Online player-cast periodic auras on creatures (`caster_guid.is_player()` where that
//!   player is currently in-world) are owned and ticked by that player's session tick
//!   (`tick_periodic_auras_and_finalize_kills_like_cpp`) with full player SpellPower/AP/crit
//!   and XP/loot/quest kill cascades.
//! - All other creature periodic auras (creature-cast HoTs, creature-cast DoTs, boss periodic
//!   energize/`OBS_MOD_POWER`, pet/totem/offline-caster DoTs on creatures) are ticked here on
//!   the authoritative map loop and broadcast strictly outside the `MapManager` lock.

use std::collections::{HashMap, HashSet};

use wow_constants::{DeathState, PowerType, UnitState};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types};
use wow_entities::{PhaseShift, Unit};
use wow_map::Map;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellHealLog, SpellNonMeleeDamageLog};
use wow_packet::packets::spell::{
    SpellOrDamageImmunePkt, SpellPeriodicAuraLogEffect, SpellPeriodicAuraLogPkt,
};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp,
};
use crate::creature_spell_effects::apply_creature_spell_damage_mitigation_like_cpp;
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;

struct MapCreaturePeriodicTick {
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_id: i32,
    aura_type: i32,
    base_amount: i32,
    amplitude: f32,
    misc_value_1: i32,
    school_mask: u32,
    mechanic_mask: u64,
    attrs: [u32; 15],
    stack_count: u8,
    is_permanent: bool,
    ticks: u32,
}

fn power_type_from_i32(value: i32) -> PowerType {
    match value {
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

fn display_power_type(unit: &Unit) -> PowerType {
    power_type_from_i32(i32::from(unit.data().display_power))
}

fn read_unit_power_and_max(unit: &Unit, power_type: PowerType) -> (i32, i32) {
    (unit.get_power(power_type), unit.get_max_power(power_type))
}

fn modify_unit_power_clamped(unit: &mut Unit, power_type: PowerType, delta: i32) -> i32 {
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

fn resolve_effect_period_ms(
    store: &wow_data::SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    eff: &wow_data::SpellEffectInfo,
    diff_store: Option<&wow_data::DifficultyStore>,
) -> u32 {
    let db2 = store.effect_aura_period_for_difficulty_like_cpp(
        spell_id,
        difficulty_id,
        eff.effect_index,
        diff_store,
    );
    if db2 > 0 {
        return db2 as u32;
    }
    if eff.effect_amplitude > 0.0 {
        return eff.effect_amplitude.round().max(1.0) as u32;
    }
    0
}

fn caster_haste_and_level(map: &Map, caster_guid: ObjectGuid) -> (f32, f32, u8) {
    if caster_guid.is_creature()
        && let Some(c) = map.get_typed_creature(caster_guid)
    {
        let d = c.unit().data();
        return (
            d.mod_casting_speed,
            d.mod_haste,
            d.level.clamp(1, i32::from(u8::MAX)) as u8,
        );
    }
    if caster_guid.is_pet()
        && let Some(p) = map.get_typed_pet(caster_guid)
    {
        let d = p.creature().unit().data();
        return (
            d.mod_casting_speed,
            d.mod_haste,
            d.level.clamp(1, i32::from(u8::MAX)) as u8,
        );
    }
    if caster_guid.is_player()
        && let Some(p) = map.get_typed_player(caster_guid)
    {
        let d = p.unit().data();
        return (
            d.mod_casting_speed,
            d.mod_haste,
            d.level.clamp(1, i32::from(u8::MAX)) as u8,
        );
    }
    (1.0, 1.0, 1)
}

/// Production entry point wired into `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// ticks non-session-tracked periodic auras on all alive canonical map creatures by `diff_ms`,
/// broadcasting combat logs and health updates to visible players outside `MapManager`.
pub fn tick_creature_periodic_auras_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let Some(spell_store) = catalogs.spell_store.as_deref() else {
        return 0;
    };
    let diff_store = catalogs.difficulty_store.as_deref();
    let recipients = registry.creature_text_recipients(group_for_player);
    let online_players: HashSet<ObjectGuid> = recipients
        .iter()
        .filter(|r| r.is_in_world)
        .map(|r| r.guid)
        .collect();

    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        map_guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map = managed.map_mut();
            for r in &recipients {
                if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                }
            }

            let mut creature_guids: Vec<ObjectGuid> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(|g| {
                    g.is_creature()
                        && map.get_typed_creature(*g).is_some_and(|c| {
                            c.unit().is_alive()
                                && !c
                                    .unit()
                                    .subsystems()
                                    .auras
                                    .runtime_applications_like_cpp()
                                    .is_empty()
                        })
                })
                .collect();
            creature_guids.sort_by_key(ObjectGuid::to_raw_bytes);

            let mut due_ticks: Vec<MapCreaturePeriodicTick> = Vec::new();
            for guid in &creature_guids {
                let guid = *guid;
                let apps: Vec<(u8, i32, u8, ObjectGuid, i32, u32, u8)> = map
                    .get_typed_creature(guid)
                    .map(|c| {
                        c.unit()
                            .subsystems()
                            .auras
                            .runtime_applications_like_cpp()
                            .values()
                            .filter(|app| {
                                !(app.caster_guid.is_player()
                                    && online_players.contains(&app.caster_guid))
                            })
                            .map(|app| {
                                (
                                    app.slot,
                                    app.spell_id,
                                    app.difficulty_id,
                                    app.caster_guid,
                                    app.duration_total,
                                    app.effect_mask,
                                    app.stack_count.max(1),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if apps.is_empty() {
                    continue;
                }

                // Resolve caster haste snapshots before mutably borrowing target creature.
                let mut resolved_periods: Vec<(usize, u32, [u32; 15], u32, u64, Vec<(wow_data::SpellEffectInfo, u32)>)> =
                    Vec::new();
                for (idx, &(_, spell_id, diff_id, caster_guid, _, effect_mask, _)) in
                    apps.iter().enumerate()
                {
                    let Some(effects) = spell_store
                        .effects_for_difficulty_like_cpp(spell_id, diff_id, diff_store)
                        .filter(|s| !s.is_empty())
                        .or_else(|| spell_store.get(spell_id).map(wow_data::SpellInfo::effects))
                    else {
                        continue;
                    };
                    let attrs = spell_store
                        .misc_attributes_for_difficulty_like_cpp(spell_id, diff_id, diff_store)
                        .unwrap_or([0; 15]);
                    let school_mask = u32::from(
                        spell_store
                            .hit_metadata_for_difficulty_like_cpp(spell_id, diff_id, diff_store)
                            .map_or(1, |m| m.school_mask.max(1)),
                    );
                    let mechanic_mask = spell_store
                        .spell_all_effects_mechanic_mask_for_difficulty_like_cpp(
                            spell_id, diff_id, diff_store,
                        );
                    let (mod_cast, mod_haste, _) = caster_haste_and_level(map, caster_guid);
                    let mut periodic_effs = Vec::new();
                    for eff in effects {
                        if effect_mask & (1u32 << eff.effect_index) == 0
                            || !wow_world_spell::is_periodic_aura_type_like_cpp(eff.effect_aura)
                        {
                            continue;
                        }
                        let base_period =
                            resolve_effect_period_ms(spell_store, spell_id, diff_id, eff, diff_store);
                        let period_ms = wow_world_spell::apply_periodic_haste_to_period_ms_like_cpp(
                            base_period,
                            &attrs,
                            mod_cast,
                            mod_haste,
                        );
                        let (is_periodic, period_ms) =
                            wow_world_spell::spell_scripts::run_map_aura_calc_periodic_hook_like_cpp(
                                map,
                                map_id,
                                None,
                                spell_id,
                                eff.effect_index.min(u32::from(u8::MAX)) as u8,
                                caster_guid,
                                guid,
                                period_ms > 0,
                                period_ms,
                            );
                        if is_periodic && period_ms > 0 {
                            periodic_effs.push((eff.clone(), period_ms));
                        }
                    }
                    if !periodic_effs.is_empty() {
                        resolved_periods.push((
                            idx,
                            (attrs[5] & attributes::SPELL_ATTR5_EXTRA_INITIAL_PERIOD),
                            attrs,
                            school_mask,
                            mechanic_mask,
                            periodic_effs,
                        ));
                    }
                }

                if let Some(creature) = map.get_typed_creature_mut(guid) {
                    let auras = &mut creature.unit_mut().subsystems_mut().auras;
                    for (app_idx, extra_bit, attrs, school_mask, mechanic_mask, effs) in
                        resolved_periods
                    {
                        let (slot, spell_id, _, caster_guid, duration_total, _, stacks) =
                            apps[app_idx];
                        let extra_initial = extra_bit != 0;
                        for (eff, period_ms) in effs {
                            let (ticks, _) = auras.advance_periodic_aura_tick_with_options_like_cpp(
                                slot,
                                eff.effect_index,
                                period_ms,
                                duration_total,
                                extra_initial,
                                diff_ms,
                            );
                            if ticks > 0 {
                                due_ticks.push(MapCreaturePeriodicTick {
                                    target_guid: guid,
                                    caster_guid,
                                    spell_id,
                                    aura_type: eff.effect_aura,
                                    base_amount: eff.effect_base_points,
                                    amplitude: eff.effect_amplitude,
                                    misc_value_1: eff.effect_misc_value_1,
                                    school_mask,
                                    mechanic_mask,
                                    attrs,
                                    stack_count: stacks,
                                    is_permanent: duration_total <= 0,
                                    ticks,
                                });
                            }
                        }
                    }
                }
            }

            for guid in &creature_guids {
                let due_events = wow_world_spell::spell_scripts::drain_due_delayed_script_events_like_cpp(
                    *guid, diff_ms,
                );
                let _ = due_events;
            }
            for tick in due_ticks {
                for _ in 0..tick.ticks {
                    execute_map_creature_periodic_tick_like_cpp(
                        map,
                        map_id,
                        instance_id,
                        &tick,
                        &mut broadcasts,
                    );
                }
            }
        });
    }

    deliver_area_aura_broadcasts_like_cpp(&broadcasts, &recipients, &recipient_phases, registry)
}

fn push_broadcast(
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
    map_id: u16,
    instance_id: u32,
    origin: wow_core::Position,
    phase: &PhaseShift,
    bytes: Vec<u8>,
) {
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin,
        phase: phase.clone(),
        direct_player: None,
        bytes,
    });
}

fn execute_map_creature_periodic_tick_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    tick: &MapCreaturePeriodicTick,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let (_, _, caster_level) = caster_haste_and_level(map, tick.caster_guid);
    let Some((origin, phase, alive, isolated, school_immune)) =
        map.get_typed_creature(tick.target_guid).map(|c| {
            let u = c.unit();
            let pierces = (tick.attrs[0] & attributes::SPELL_ATTR0_NO_IMMUNITIES) != 0
                || (tick.attrs[2] & attributes::SPELL_ATTR2_NO_SCHOOL_IMMUNITIES) != 0;
            let immune = !pierces
                && u.subsystems()
                    .auras
                    .is_immuned_to_damage_school_like_cpp(tick.school_mask.max(1));
            (
                u.world().position(),
                u.world().phase_shift().clone(),
                u.is_alive(),
                u.has_unit_state(UnitState::ISOLATED.bits()),
                immune,
            )
        })
    else {
        return;
    };
    if !alive {
        return;
    }

    let harmful = matches!(
        tick.aura_type,
        aura_types::SPELL_AURA_PERIODIC_DAMAGE
            | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT
            | aura_types::SPELL_AURA_PERIODIC_LEECH
            | aura_types::SPELL_AURA_PERIODIC_MANA_LEECH
            | aura_types::SPELL_AURA_POWER_BURN
    );
    if isolated || (harmful && school_immune) {
        if let Ok(spell_id_u32) = u32::try_from(tick.spell_id) {
            let pkt = SpellOrDamageImmunePkt {
                caster_guid: tick.caster_guid,
                victim_guid: tick.target_guid,
                spell_id: spell_id_u32,
                is_periodic: true,
            };
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                pkt.to_bytes(),
            );
        }
        return;
    }

    let mut script_actions = Vec::new();
    let update_out = wow_world_spell::spell_scripts::run_map_aura_lifecycle_hook_like_cpp(
        map,
        map_id,
        None,
        wow_world_spell::spell_scripts::AuraHookKindLikeCpp::OnEffectUpdatePeriodic,
        tick.spell_id,
        0,
        tick.caster_guid,
        tick.target_guid,
        tick.base_amount,
        tick.stack_count,
        0,
    );
    script_actions.extend(update_out.actions);
    let periodic_out = wow_world_spell::spell_scripts::run_map_aura_lifecycle_hook_like_cpp(
        map,
        map_id,
        None,
        wow_world_spell::spell_scripts::AuraHookKindLikeCpp::OnEffectPeriodic,
        tick.spell_id,
        0,
        tick.caster_guid,
        tick.target_guid,
        update_out.amount,
        tick.stack_count,
        0,
    );
    script_actions.extend(periodic_out.actions);
    if !script_actions.is_empty() {
        let _ = wow_world_spell::spell_scripts::flush_script_actions_on_map_like_cpp(
            map,
            script_actions,
        );
    }
    if periodic_out.prevent_default_action {
        return;
    }

    match tick.aura_type {
        aura_types::SPELL_AURA_PERIODIC_DAMAGE | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT => {
            let is_pct = tick.aura_type == aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT;
            let Some(creature) = map.get_typed_creature_mut(tick.target_guid) else {
                return;
            };
            let max_hp = creature.unit().data().max_health;
            let raw = if is_pct {
                wow_world_spell::ceil_pct_of_max_health_like_cpp(
                    max_hp,
                    tick.base_amount,
                    tick.stack_count,
                )
            } else {
                u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
            };
            let raw_u32 = raw.min(u32::MAX as u64) as u32;
            if raw_u32 == 0 {
                return;
            }
            let ignore_taken =
                (tick.attrs[4] & attributes::SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS) != 0;
            let armor = if wow_world_spell::is_periodic_damage_reduced_by_armor_like_cpp(
                tick.school_mask,
                tick.mechanic_mask,
            ) {
                creature.combat_log_stats_like_cpp().armor
            } else {
                0
            };
            let res = apply_creature_spell_damage_mitigation_like_cpp(
                creature.unit_mut(),
                armor,
                [0; 7],
                caster_level,
                tick.school_mask,
                tick.mechanic_mask.min(u64::from(u32::MAX)) as u32,
                ignore_taken,
                raw_u32,
            );
            let pre_hp = creature.unit().data().health;
            let died = if res.final_damage > 0 {
                creature.take_damage_before_death_state_like_cpp(res.final_damage)
            } else {
                false
            };
            if died {
                let combat = &mut creature.unit_mut().subsystems_mut().combat;
                combat.clear_threat();
                combat.clear_attackers();
                creature.unit_mut().set_death_state(DeathState::JustDied);
            }
            let after_hp = creature.unit().data().health;
            let overkill = u64::from(res.final_damage).saturating_sub(pre_hp);
            if !died && !tick.caster_guid.is_empty() && res.final_damage > 0 {
                let _ = wow_world_entities::add_threat_with_redirects_on_map_like_cpp(
                    map,
                    tick.target_guid,
                    tick.caster_guid,
                    res.final_damage as f32,
                    false,
                );
            }
            let hp_pkt = HealthUpdate {
                guid: tick.target_guid,
                health: after_hp as i64,
            };
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                hp_pkt.to_bytes(),
            );
            let log_pkt = SpellPeriodicAuraLogPkt {
                target_guid: tick.target_guid,
                caster_guid: tick.caster_guid,
                spell_id: tick.spell_id,
                effects: vec![SpellPeriodicAuraLogEffect {
                    effect: tick.aura_type,
                    amount: res.final_damage.min(i32::MAX as u32) as i32,
                    original_damage: res.original_damage.min(i32::MAX as u32) as i32,
                    over_heal_or_kill: overkill.min(i32::MAX as u64) as i32,
                    school_mask_or_power: tick.school_mask as i32,
                    absorbed_or_amplitude: res.absorbed.min(i32::MAX as u32) as i32,
                    resisted: res.resisted.min(i32::MAX as u32) as i32,
                    crit: false,
                }],
            };
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                log_pkt.to_bytes(),
            );
        }
        aura_types::SPELL_AURA_PERIODIC_HEAL | aura_types::SPELL_AURA_OBS_MOD_HEALTH => {
            let is_obs_pct = tick.aura_type == aura_types::SPELL_AURA_OBS_MOD_HEALTH;
            let Some(creature) = map.get_typed_creature_mut(tick.target_guid) else {
                return;
            };
            let pre_hp = creature.unit().data().health;
            let max_hp = creature.unit().data().max_health;
            if tick.is_permanent && pre_hp >= max_hp {
                return;
            }
            let base_heal: u64 = if is_obs_pct {
                ((max_hp as f64) * f64::from(tick.base_amount.max(0)) / 100.0).max(0.0) as u64
            } else {
                u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
            };
            if base_heal == 0 {
                return;
            }
            let taken_mult = creature
                .unit()
                .subsystems()
                .auras
                .healing_taken_multiplier_for_type_like_cpp(true, Some(tick.caster_guid));
            let heal = ((base_heal.min(u32::MAX as u64) as f32) * taken_mult)
                .clamp(0.0, u32::MAX as f32) as u64;
            let after_hp = pre_hp.saturating_add(heal).min(max_hp);
            let effective = after_hp.saturating_sub(pre_hp);
            let overheal = heal.saturating_sub(effective);
            creature.unit_mut().set_health(after_hp);
            let hp_pkt = HealthUpdate {
                guid: tick.target_guid,
                health: after_hp as i64,
            };
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                hp_pkt.to_bytes(),
            );
            let log_pkt = SpellPeriodicAuraLogPkt {
                target_guid: tick.target_guid,
                caster_guid: tick.caster_guid,
                spell_id: tick.spell_id,
                effects: vec![SpellPeriodicAuraLogEffect {
                    effect: tick.aura_type,
                    amount: heal.min(i32::MAX as u64) as i32,
                    original_damage: heal.min(i32::MAX as u64) as i32,
                    over_heal_or_kill: overheal.min(i32::MAX as u64) as i32,
                    school_mask_or_power: tick.school_mask as i32,
                    absorbed_or_amplitude: 0,
                    resisted: 0,
                    crit: false,
                }],
            };
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                log_pkt.to_bytes(),
            );
        }
        aura_types::SPELL_AURA_PERIODIC_ENERGIZE | aura_types::SPELL_AURA_OBS_MOD_POWER => {
            let is_obs_pct = tick.aura_type == aura_types::SPELL_AURA_OBS_MOD_POWER;
            let Some(creature) = map.get_typed_creature_mut(tick.target_guid) else {
                return;
            };
            let power_type =
                if is_obs_pct && tick.misc_value_1 == wow_world_spell::POWER_ALL_LIKE_CPP {
                    display_power_type(creature.unit())
                } else {
                    power_type_from_i32(tick.misc_value_1)
                };
            let (cur, max_val) = read_unit_power_and_max(creature.unit(), power_type);
            if max_val <= 0 || (tick.is_permanent && cur >= max_val) {
                return;
            }
            let amount = if is_obs_pct {
                wow_world_spell::calc_obs_mod_power_gain_like_cpp(
                    tick.base_amount,
                    tick.stack_count,
                    max_val,
                )
            } else {
                tick.base_amount
                    .max(0)
                    .saturating_mul(i32::from(tick.stack_count))
            };
            if amount <= 0 {
                return;
            }
            let _ = modify_unit_power_clamped(creature.unit_mut(), power_type, amount);
            let log_pkt = SpellPeriodicAuraLogPkt {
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
            push_broadcast(
                broadcasts,
                map_id,
                instance_id,
                origin,
                &phase,
                log_pkt.to_bytes(),
            );
        }
        aura_types::SPELL_AURA_PERIODIC_HEALTH_FUNNEL => {
            let raw_donation =
                u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count);
            if raw_donation == 0 || !tick.caster_guid.is_creature() {
                return;
            }
            let donated = map.get_typed_creature_mut(tick.caster_guid).and_then(|c| {
                if !c.unit().is_alive() {
                    return None;
                }
                let hp = c.unit().data().health;
                let dmg = if hp <= raw_donation {
                    hp.saturating_sub(1)
                } else {
                    raw_donation
                };
                if dmg == 0 {
                    return None;
                }
                let after = hp.saturating_sub(dmg);
                c.unit_mut().set_health(after);
                Some((dmg, after))
            });
            let Some((donated_hp, caster_after)) = donated else {
                return;
            };
            let mult = if tick.amplitude > 0.0 {
                tick.amplitude
            } else {
                1.0
            };
            let heal = ((donated_hp as f32) * mult).max(0.0) as u64;
            if let Some(target) = map.get_typed_creature_mut(tick.target_guid)
                && heal > 0
            {
                let prev = target.unit().data().health;
                let next = prev
                    .saturating_add(heal)
                    .min(target.unit().data().max_health);
                let overheal = heal.saturating_sub(next.saturating_sub(prev));
                target.unit_mut().set_health(next);
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    HealthUpdate {
                        guid: tick.caster_guid,
                        health: caster_after as i64,
                    }
                    .to_bytes(),
                );
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    HealthUpdate {
                        guid: tick.target_guid,
                        health: next as i64,
                    }
                    .to_bytes(),
                );
                let heal_i32 = heal.min(i32::MAX as u64) as i32;
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    SpellHealLog {
                        target: tick.target_guid,
                        caster: tick.caster_guid,
                        spell_id: tick.spell_id,
                        health: heal_i32,
                        original_heal: heal_i32,
                        over_heal: overheal.min(i32::MAX as u64) as i32,
                        absorbed: 0,
                        crit: false,
                    }
                    .to_bytes(),
                );
            }
        }
        aura_types::SPELL_AURA_PERIODIC_MANA_LEECH | aura_types::SPELL_AURA_POWER_BURN => {
            let power_type = power_type_from_i32(tick.misc_value_1);
            let amt = tick
                .base_amount
                .max(0)
                .saturating_mul(i32::from(tick.stack_count));
            if amt <= 0 {
                return;
            }
            let drained = map.get_typed_creature_mut(tick.target_guid).and_then(|c| {
                if display_power_type(c.unit()) != power_type {
                    return None;
                }
                let delta = modify_unit_power_clamped(c.unit_mut(), power_type, -amt);
                Some((-delta).max(0))
            });
            let Some(drained_amount) = drained else {
                return;
            };
            let mult = if tick.amplitude > 0.0 {
                tick.amplitude
            } else {
                1.0
            };
            if tick.aura_type == aura_types::SPELL_AURA_PERIODIC_MANA_LEECH {
                let gain = ((drained_amount as f32) * mult).max(0.0) as i32;
                if gain > 0
                    && tick.caster_guid.is_creature()
                    && let Some(caster) = map.get_typed_creature_mut(tick.caster_guid)
                    && caster.unit().is_alive()
                {
                    let _ = modify_unit_power_clamped(caster.unit_mut(), power_type, gain);
                }
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount: drained_amount,
                            original_damage: amt,
                            over_heal_or_kill: 0,
                            school_mask_or_power: power_type as i32,
                            absorbed_or_amplitude: 0,
                            resisted: 0,
                            crit: false,
                        }],
                    }
                    .to_bytes(),
                );
            } else {
                let raw_dmg = ((drained_amount as f32) * mult).clamp(0.0, u32::MAX as f32) as u32;
                let Some(creature) = map.get_typed_creature_mut(tick.target_guid) else {
                    return;
                };
                let pre_hp = creature.unit().data().health;
                let died = raw_dmg > 0 && creature.take_damage_before_death_state_like_cpp(raw_dmg);
                if died {
                    let combat = &mut creature.unit_mut().subsystems_mut().combat;
                    combat.clear_threat();
                    combat.clear_attackers();
                    creature.unit_mut().set_death_state(DeathState::JustDied);
                }
                let after_hp = creature.unit().data().health;
                let overkill = u64::from(raw_dmg).saturating_sub(pre_hp);
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    HealthUpdate {
                        guid: tick.target_guid,
                        health: after_hp as i64,
                    }
                    .to_bytes(),
                );
                push_broadcast(
                    broadcasts,
                    map_id,
                    instance_id,
                    origin,
                    &phase,
                    SpellNonMeleeDamageLog {
                        target: tick.target_guid,
                        caster: tick.caster_guid,
                        cast_id: ObjectGuid::EMPTY,
                        spell_id: tick.spell_id,
                        visual_id: 0,
                        damage: raw_dmg.min(i32::MAX as u32) as i32,
                        original_damage: raw_dmg.min(i32::MAX as u32) as i32,
                        overkill: if overkill > 0 {
                            overkill.min(i32::MAX as u64) as i32
                        } else {
                            -1
                        },
                        school_mask: tick.school_mask.min(u32::from(u8::MAX)) as u8,
                        absorbed: 0,
                        resisted: 0,
                        shield_block: 0,
                        periodic: true,
                        flags: 0,
                    }
                    .to_bytes(),
                );
            }
        }
        _ => {}
    }
}
