// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ 3.4.3 creature/boss-cast `SPELL_EFFECT_DISPEL` (`38`,
//! `SpellEffects.cpp:2071-2168`) and `AfterDispel` backlash execution
//! (*Unstable Affliction* `31117` / *Vampiric Touch* `64085`) on canonical map
//! players and creatures.

use std::time::Instant;

use wow_constants::{DeathState, PowerType};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{dispel_types, spell_effect_types};
use wow_data::{SpellInfo, SpellStore};
use wow_entities::Unit;
use wow_map::{MapKey, MapManager};
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellNonMeleeDamageLog};
use wow_packet::packets::spell::{DispelFailedPkt, SpellDispellData, SpellDispellLogPkt};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};
use wow_world_core::session::CreatureAggroConfigLikeCpp;
use wow_world_spell::{
    DispelBacklashEventLikeCpp, DispelBacklashKindLikeCpp, DispelModeLikeCpp,
    SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP, SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
    UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP, apply_dispel_removals_on_unit_like_cpp,
    apply_silence_aura_directly_on_unit_like_cpp, build_aura_update_for_dispel_mutations_like_cpp,
    calc_dispel_chance_on_unit_like_cpp, collect_dispellable_auras_on_unit_like_cpp,
    execute_dispel_rolls_like_cpp, sync_unit_cc_flags_and_states_from_auras_like_cpp,
    units_are_friendly_like_cpp, victim_spell_damage_taken_multiplier_like_cpp,
};

use crate::creature_spell_effects::calc_creature_spell_effect_value_like_cpp;
use crate::native_player_death::{PendingMapPlayerDeath, admit_map_player_death};

fn push_nearby_event(
    plan: &mut RuntimePlan,
    source_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    source_position: Position,
    visibility_range: f32,
    packet_bytes: Vec<u8>,
) {
    plan.events.push(RuntimeEvent {
        source_guid,
        recipients: RecipientRule::NearbyVisibleDurable {
            source_guid,
            map_id,
            instance_id,
            source_position,
            range: visibility_range,
            required_3d: false,
        },
        packet_bytes,
    });
}

fn unit_ref_on_map(map: &wow_map::Map, guid: ObjectGuid) -> Option<&Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_any_type_creature() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else {
        None
    }
}

/// Execute all `SPELL_EFFECT_DISPEL` (`38`) effects of a committed creature/boss
/// spell against `effective_target_guid` (player or creature), emitting
/// `SMSG_DISPEL_FAILED`, `SMSG_AURA_UPDATE`, `SMSG_SPELL_DISPELL_LOG`, and any
/// `AfterDispel` backlash packets onto `plan`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_creature_spell_dispel_effects_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    caster_guid: ObjectGuid,
    effective_target_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    reflected: bool,
    effective_spell: &SpellInfo,
    spell_store: &SpellStore,
    source_position: Position,
    visibility_range: f32,
    config: &CreatureAggroConfigLikeCpp,
    plan: &mut RuntimePlan,
    pending_deaths: &mut Option<&mut Vec<Result<PendingMapPlayerDeath, &'static str>>>,
) {
    let dispel_effects: Vec<(u32, usize)> = effective_spell
        .effects()
        .iter()
        .filter(|e| e.effect == spell_effect_types::SPELL_EFFECT_DISPEL)
        .filter_map(|e| {
            let dispel_type = u32::try_from(e.effect_misc_value_1).ok()?;
            let mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
            if mask == 0 {
                return None;
            }
            let count = usize::try_from(calc_creature_spell_effect_value_like_cpp(e, 0, 0).max(1))
                .unwrap_or(1);
            Some((mask, count))
        })
        .collect();
    if dispel_effects.is_empty() {
        return;
    }

    let now = Instant::now();
    let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
    let mut backlash_queue: Vec<DispelBacklashEventLikeCpp> = Vec::new();

    for (dispel_mask, count_limit) in dispel_effects {
        let candidates = {
            let Some(managed) = manager.find_map(u32::from(map_id), instance_id) else {
                return;
            };
            let map = managed.map();
            let Some(target_unit) = unit_ref_on_map(map, effective_target_guid) else {
                return;
            };
            if !target_unit.is_alive() {
                return;
            }
            let target_faction = target_unit.data().faction_template as u32;
            let caster_faction =
                unit_ref_on_map(map, caster_guid).map_or(0, |u| u.data().faction_template as u32);
            let is_friendly = units_are_friendly_like_cpp(
                effective_target_guid,
                caster_guid,
                target_faction,
                caster_faction,
                config.faction_template_store.as_deref(),
            );
            collect_dispellable_auras_on_unit_like_cpp(
                target_unit,
                dispel_mask,
                DispelModeLikeCpp::Dispel {
                    is_friendly,
                    is_reflect: reflected,
                },
                difficulty_id,
                spell_store,
                config.difficulty_store.as_deref(),
                None,
                now,
                |aura_spell_id, aura_caster_guid| {
                    let aura_caster = unit_ref_on_map(map, aura_caster_guid);
                    calc_dispel_chance_on_unit_like_cpp(
                        aura_caster,
                        aura_spell_id,
                        spell_store,
                        None,
                    )
                },
            )
        };
        if candidates.is_empty() {
            continue;
        }
        let roll_outcome = execute_dispel_rolls_like_cpp(candidates, count_limit);

        if !roll_outcome.failed_spells.is_empty() {
            let failed_pkt = DispelFailedPkt {
                caster_guid,
                victim_guid: effective_target_guid,
                spell_id: spell_id.max(0) as u32,
                failed_spells: roll_outcome.failed_spells.clone(),
            };
            push_nearby_event(
                plan,
                caster_guid,
                map_id,
                instance_id,
                source_position,
                visibility_range,
                failed_pkt.to_bytes(),
            );
        }
        if roll_outcome.succeeded.is_empty() {
            continue;
        }

        let mutation = {
            let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) else {
                return;
            };
            let target_unit = if effective_target_guid.is_player() {
                managed
                    .map_mut()
                    .get_typed_player_mut(effective_target_guid)
                    .map(|p| p.unit_mut())
            } else if effective_target_guid.is_any_type_creature() {
                managed
                    .map_mut()
                    .get_typed_creature_mut(effective_target_guid)
                    .map(|c| c.unit_mut())
            } else {
                None
            };
            let Some(unit) = target_unit else {
                return;
            };
            apply_dispel_removals_on_unit_like_cpp(
                unit,
                effective_target_guid,
                caster_guid,
                &roll_outcome.succeeded,
                false,
                spell_store,
                config.difficulty_store.as_deref(),
                None,
                None,
                now,
                now_ms,
            )
        };

        if let Some(aura_pkt) = build_aura_update_for_dispel_mutations_like_cpp(
            effective_target_guid,
            &mutation.removed_slots,
            &mutation.updated_slots,
            now,
        ) {
            push_nearby_event(
                plan,
                effective_target_guid,
                map_id,
                instance_id,
                source_position,
                visibility_range,
                aura_pkt.to_bytes(),
            );
        }

        let log_pkt = SpellDispellLogPkt {
            is_steal: false,
            is_break: false,
            target_guid: effective_target_guid,
            caster_guid,
            dispelled_by_spell_id: spell_id,
            data: roll_outcome
                .succeeded
                .iter()
                .map(|e| SpellDispellData {
                    spell_id: e.spell_id,
                    harmful: e.harmful,
                    rolled: None,
                    needed: None,
                })
                .collect(),
        };
        push_nearby_event(
            plan,
            caster_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            log_pkt.to_bytes(),
        );
        backlash_queue.extend(mutation.backlash_events);
    }

    for event in backlash_queue {
        execute_creature_dispel_backlash_on_map_like_cpp(
            manager,
            map_id,
            instance_id,
            event,
            spell_store,
            source_position,
            visibility_range,
            config,
            plan,
            pending_deaths,
            now,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_creature_dispel_backlash_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    event: DispelBacklashEventLikeCpp,
    spell_store: &SpellStore,
    source_position: Position,
    visibility_range: f32,
    config: &CreatureAggroConfigLikeCpp,
    plan: &mut RuntimePlan,
    pending_deaths: &mut Option<&mut Vec<Result<PendingMapPlayerDeath, &'static str>>>,
    now: Instant,
) {
    let (backlash_spell_id, victim_guid, base_dot, mult, apply_silence) = match event.kind {
        DispelBacklashKindLikeCpp::UnstableAffliction { dot_amount } => (
            SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP,
            event.dispeller_guid,
            dot_amount,
            9_i32,
            true,
        ),
        DispelBacklashKindLikeCpp::VampiricTouch { dot_amount } => (
            SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP,
            event.aura_owner_guid,
            dot_amount,
            8_i32,
            false,
        ),
    };
    if victim_guid.is_empty() {
        return;
    }
    let backlash_caster = if event.aura_caster_guid.is_empty() {
        event.aura_owner_guid
    } else {
        event.aura_caster_guid
    };
    const SHADOW_SCHOOL_MASK: u32 = 0x20;
    let silence_duration_ms = if apply_silence {
        spell_store
            .duration_index_for_difficulty_like_cpp(
                backlash_spell_id,
                event.difficulty_id,
                config.difficulty_store.as_deref(),
            )
            .filter(|&idx| idx != 0)
            .and_then(|idx| {
                config
                    .spell_duration_store
                    .as_deref()
                    .and_then(|ds| ds.get(u32::from(idx)))
            })
            .filter(|d| d.duration > 0)
            .map_or(UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP, |d| {
                d.duration as u32
            })
    } else {
        0
    };

    let mut raw_damage = 0u32;
    let mut final_dmg = 0u32;
    let mut absorbed = 0u32;
    let mut overkill = -1_i32;
    let mut hp_after = None;
    let mut lethal_player = false;
    let mut values_update = None;
    let mut silence_pkt = None;

    if let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) {
        let target_unit = if victim_guid.is_player() {
            managed
                .map_mut()
                .get_typed_player_mut(victim_guid)
                .map(|p| p.unit_mut())
        } else if victim_guid.is_any_type_creature() {
            managed
                .map_mut()
                .get_typed_creature_mut(victim_guid)
                .map(|c| c.unit_mut())
        } else {
            None
        };
        if let Some(unit) = target_unit
            && unit.is_alive()
        {
            let taken_mult = victim_spell_damage_taken_multiplier_like_cpp(
                &unit.subsystems().auras,
                Some(spell_store),
                config.difficulty_store.as_deref(),
                None,
                backlash_caster,
                SHADOW_SCHOOL_MASK,
                event.aura_spell_id,
                event.difficulty_id,
                0,
                false,
                true,
                &[],
            );
            let scaled_dot =
                ((base_dot.max(0) as f32) * taken_mult).clamp(0.0, i32::MAX as f32) as i32;
            raw_damage = scaled_dot.saturating_mul(mult).max(0) as u32;
            if raw_damage > 0 {
                let mut mana = unit.get_power(PowerType::Mana).max(0) as u32;
                let mana_before = mana;
                let (fd, abs, _) = unit
                    .subsystems_mut()
                    .auras
                    .apply_incoming_damage_mitigation_and_absorbs_like_cpp(
                        SHADOW_SCHOOL_MASK,
                        raw_damage,
                        &mut mana,
                    );
                if mana != mana_before {
                    unit.set_power(PowerType::Mana, mana.min(i32::MAX as u32) as i32);
                }
                final_dmg = fd;
                absorbed = abs;
                let cur_hp = unit.data().health;
                if u64::from(final_dmg) >= cur_hp && cur_hp > 0 {
                    overkill = (u64::from(final_dmg) - cur_hp).min(i32::MAX as u64) as i32;
                    if victim_guid.is_player() {
                        lethal_player = true;
                        if pending_deaths.is_none() {
                            unit.set_health(0);
                            unit.set_death_state(DeathState::JustDied);
                            hp_after = Some(0);
                        }
                    } else {
                        unit.set_health(0);
                        unit.set_death_state(DeathState::JustDied);
                        hp_after = Some(0);
                    }
                } else if final_dmg > 0 {
                    let next = cur_hp.saturating_sub(u64::from(final_dmg));
                    unit.set_health(next);
                    hp_after = Some(next);
                }
            }
            if apply_silence && silence_duration_ms > 0 && !lethal_player && unit.is_alive() {
                silence_pkt = apply_silence_aura_directly_on_unit_like_cpp(
                    unit,
                    victim_guid,
                    backlash_caster,
                    backlash_spell_id,
                    event.difficulty_id,
                    silence_duration_ms,
                    now,
                );
                sync_unit_cc_flags_and_states_from_auras_like_cpp(
                    unit,
                    Some(spell_store),
                    config.difficulty_store.as_deref(),
                    event.difficulty_id,
                );
            }
            if victim_guid.is_any_type_creature() && hp_after.is_some() {
                values_update = unit_values_update_to_update_object(
                    victim_guid,
                    map_id,
                    &unit.values_update(),
                )
                .map(|p| p.to_bytes());
            }
        }
    }

    if lethal_player
        && let Some(deaths) = pending_deaths.as_deref_mut()
    {
        deaths.push(admit_map_player_death(
            manager,
            MapKey::new(u32::from(map_id), instance_id),
            victim_guid,
            backlash_caster,
            true,
        ));
    }

    if raw_damage > 0 {
        let dmg_pkt = SpellNonMeleeDamageLog {
            target: victim_guid,
            caster: backlash_caster,
            cast_id: ObjectGuid::EMPTY,
            spell_id: backlash_spell_id,
            visual_id: 0,
            damage: final_dmg.min(i32::MAX as u32) as i32,
            original_damage: raw_damage.min(i32::MAX as u32) as i32,
            overkill,
            school_mask: SHADOW_SCHOOL_MASK as u8,
            absorbed: absorbed.min(i32::MAX as u32) as i32,
            resisted: 0,
            shield_block: 0,
            periodic: false,
            flags: 0,
        };
        push_nearby_event(
            plan,
            backlash_caster,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            dmg_pkt.to_bytes(),
        );
    }
    if let Some(hp) = hp_after
        && victim_guid.is_player()
    {
        plan.events.push(RuntimeEvent {
            source_guid: victim_guid,
            recipients: RecipientRule::ExplicitPlayer(victim_guid),
            packet_bytes: HealthUpdate {
                guid: victim_guid,
                health: hp.min(i64::MAX as u64) as i64,
            }
            .to_bytes(),
        });
    }
    if let Some(bytes) = values_update {
        push_nearby_event(
            plan,
            victim_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            bytes,
        );
    }
    if let Some(pkt) = silence_pkt {
        push_nearby_event(
            plan,
            victim_guid,
            map_id,
            instance_id,
            source_position,
            visibility_range,
            pkt.to_bytes(),
        );
    }
}
