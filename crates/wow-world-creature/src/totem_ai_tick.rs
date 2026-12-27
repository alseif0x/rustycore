// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for live Shaman & Guardian Totems (`Totem::Update`,
//! `Totem::UnSummon`, `TotemAI::UpdateAI`, `Totem.cpp:34-143`, `TotemAI.cpp:41-83`,
//! Wave P2.192 / `#48`).
//!
//! Hooked into `deliver_admitted_creature_lifecycle_talks_like_cpp` immediately BEFORE
//! `tick_temporary_summons_with_entry_on_maps_like_cpp` so `Totem::Update` owns duration
//! expiry, owner-death / totem-death teardown (stripping owned area auras and clearing
//! `m_SummonSlot[slot]`), and `TotemType::Active` nearest-hostile targeting & casting
//! (e.g. Searing Totem, Magma Totem), delivering all packets strictly outside `MapManager`.

use std::collections::HashMap;

use wow_constants::DeathState;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::spell_effect_types;
use wow_entities::{MAX_UNIT_TOTEM_SLOT, PhaseShift, TotemType, UNIT_SUMMON_SLOT_TOTEM, Unit};
use wow_map::Map;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::{HealthUpdate, SpellNonMeleeDamageLog};
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellTargetData};
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::game_time_ms_like_cpp;

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp,
    strip_target_area_aura_on_map_like_cpp, units_are_hostile_like_cpp,
};
use crate::creature_spell_effects::{
    apply_creature_spell_damage_mitigation_like_cpp, calc_creature_spell_effect_value_like_cpp,
    sync_unit_cc_flags_from_auras_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_pending_casts::next_smart_cast_guid_like_cpp;

const SPELL_GO_FLAG_DEFAULT_LIKE_CPP: u32 = 0x0000_0100;

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances `Totem::Update` and `TotemAI::UpdateAI` across all canonical maps by `diff_ms`
/// and delivers resulting combat, aura-clear, and health packets strictly outside `MapManager`.
pub fn tick_live_totems_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    tick_live_totems_on_maps_with_stores_like_cpp(
        catalogs,
        None,
        None,
        manager,
        registry,
        group_for_player,
        diff_ms,
        dirty_maps,
    )
}

/// Deterministic sibling taking optional `FactionTemplateStore` and `SpellRangeStore` overrides.
#[allow(clippy::too_many_arguments)]
pub fn tick_live_totems_on_maps_with_stores_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    faction_templates: Option<&FactionTemplateStore>,
    spell_range_store: Option<&wow_data::SpellRangeStore>,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }

    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let spell_store = catalogs.spell_store.as_deref();
    let diff_store = catalogs.difficulty_store.as_deref();
    let recipients = registry.creature_text_recipients(group_for_player);
    let diff_i32 = diff_ms.min(i32::MAX as u32) as i32;

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        map_guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map_difficulty_id = managed.difficulty() as u8;
            let map = managed.map_mut();

            for r in &recipients {
                if r.is_in_world
                    && r.map_id == map_id
                    && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                }
            }

            let mut totem_guids: Vec<ObjectGuid> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(|g| {
                    g.is_creature()
                        && map.get_typed_creature(*g).is_some_and(|c| {
                            c.is_totem_unit_type_like_cpp()
                                && c.runtime_like_cpp().totem_runtime_like_cpp.is_some()
                        })
                })
                .collect();
            if totem_guids.is_empty() {
                return;
            }
            totem_guids.sort_by_key(ObjectGuid::to_raw_bytes);

            let mut map_dirty = false;
            for totem_guid in totem_guids {
                let Some(rt) = map
                    .get_typed_creature(totem_guid)
                    .and_then(|c| c.runtime_like_cpp().totem_runtime_like_cpp)
                else {
                    continue;
                };

                // 1. C++ `Totem::Update` (`Totem.cpp:34-48`): unsummon if owner dead/absent,
                //    totem dead, or duration elapsed.
                let owner_alive = is_unit_alive_on_map(map, rt.owner_guid);
                let totem_alive = map
                    .get_typed_creature(totem_guid)
                    .is_some_and(wow_entities::Creature::is_alive);
                if !owner_alive || !totem_alive || rt.duration_ms <= diff_i32 {
                    unsummon_totem_on_map_like_cpp(
                        map,
                        map_id,
                        instance_id,
                        totem_guid,
                        rt.owner_guid,
                        spell_store,
                        diff_store,
                        &mut broadcasts,
                    );
                    map_dirty = true;
                    continue;
                }

                // Decrement remaining duration and active cast cooldown.
                let (
                    totem_pos,
                    totem_phase,
                    totem_faction,
                    totem_level,
                    totem_spell_0,
                    should_cast,
                ) = {
                    let Some(totem) = map.get_typed_creature_mut(totem_guid) else {
                        continue;
                    };
                    let Some(totem_rt) =
                        totem.runtime_like_cpp_mut().totem_runtime_like_cpp.as_mut()
                    else {
                        continue;
                    };
                    totem_rt.duration_ms = totem_rt.duration_ms.saturating_sub(diff_i32);
                    let ready = if totem_rt.totem_type == TotemType::Active {
                        if totem_rt.cast_cooldown_ms <= diff_ms {
                            totem_rt.cast_cooldown_ms = 0;
                            true
                        } else {
                            totem_rt.cast_cooldown_ms -= diff_ms;
                            false
                        }
                    } else {
                        false
                    };
                    (
                        totem.position(),
                        totem.unit().world().phase_shift().clone(),
                        totem.faction(),
                        totem.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                        totem.spells()[0],
                        ready,
                    )
                };

                // 2. C++ `TotemAI::UpdateAI` (`TotemAI.cpp:41-83`): active offensive totems
                //    (Searing Totem, etc.) validate `_victimGUID` or acquire nearest hostile unit
                //    within `max_range` and cast `spell[0]`.
                if !should_cast || totem_spell_0 == 0 {
                    continue;
                }
                let Ok(spell_id) = i32::try_from(totem_spell_0) else {
                    continue;
                };
                let Some(spell_info) = spell_store.and_then(|s| s.get(spell_id)) else {
                    continue;
                };
                let max_range = resolve_active_totem_range_like_cpp(
                    spell_id,
                    map_difficulty_id,
                    rt.active_spell_range_cm,
                    spell_store,
                    diff_store,
                    spell_range_store,
                );
                let owner_group = rt
                    .owner_guid
                    .is_player()
                    .then(|| group_for_player(rt.owner_guid))
                    .flatten();

                let victim_guid = select_totem_ai_victim_like_cpp(
                    map,
                    totem_guid,
                    rt.owner_guid,
                    owner_group,
                    rt.victim_guid,
                    totem_pos,
                    &totem_phase,
                    totem_faction,
                    max_range,
                    faction_templates,
                    group_for_player,
                );

                if let Some(totem) = map.get_typed_creature_mut(totem_guid)
                    && let Some(totem_rt) =
                        totem.runtime_like_cpp_mut().totem_runtime_like_cpp.as_mut()
                {
                    totem_rt.victim_guid = victim_guid;
                    if victim_guid.is_some() {
                        totem_rt.cast_cooldown_ms = spell_info.cast_time_ms.max(1_000);
                    }
                }

                if let Some(victim_guid) = victim_guid {
                    execute_active_totem_spell_hit_like_cpp(
                        map,
                        map_id,
                        instance_id,
                        map_difficulty_id,
                        totem_guid,
                        totem_pos,
                        &totem_phase,
                        totem_level,
                        victim_guid,
                        spell_id,
                        spell_info,
                        spell_store,
                        diff_store,
                        &mut broadcasts,
                    );
                }
            }

            if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        });
    }

    deliver_area_aura_broadcasts_like_cpp(&broadcasts, &recipients, &recipient_phases, registry)
}

#[allow(clippy::too_many_arguments)]
fn unsummon_totem_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    totem_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let mut owned_strip_work: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = Vec::new();
    let mut fallback_spells: [u32; 2] = [0; 2];
    if let Some(totem) = map.get_typed_creature_mut(totem_guid) {
        totem.combat_stop();
        let spells = totem.spells();
        fallback_spells = [spells[0], spells[1]];
        for owned in totem
            .unit_mut()
            .subsystems_mut()
            .auras
            .owned_unit_area_auras_mut_like_cpp()
            .drain(..)
        {
            let targets = owned.applied_targets.into_iter().map(|(g, _)| g).collect();
            owned_strip_work.push((owned.spell_id, owned.caster_guid, targets));
        }
    }

    for (spell_id, caster_guid, targets) in owned_strip_work {
        for target_guid in targets {
            if target_guid == totem_guid {
                continue;
            }
            strip_target_area_aura_on_map_like_cpp(
                map,
                map_id,
                instance_id,
                target_guid,
                spell_id,
                caster_guid,
                spell_store,
                diff_store,
                broadcasts,
            );
        }
    }
    for spell_u32 in fallback_spells {
        if spell_u32 != 0
            && let Ok(spell_i32) = i32::try_from(spell_u32)
        {
            strip_target_area_aura_on_map_like_cpp(
                map,
                map_id,
                instance_id,
                owner_guid,
                spell_i32,
                totem_guid,
                spell_store,
                diff_store,
                broadcasts,
            );
        }
    }

    // Clear `owner->m_SummonSlot[i]` (`Totem.cpp:112-119`).
    if owner_guid.is_player()
        && let Some(owner) = map.get_typed_player_mut(owner_guid)
    {
        for slot in UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT {
            if owner.unit().subsystems().control.summon_slots[slot] == totem_guid {
                let _ = owner
                    .unit_mut()
                    .subsystems_mut()
                    .control
                    .clear_summon_slot(slot);
                break;
            }
        }
    } else if owner_guid.is_creature()
        && let Some(owner) = map.get_typed_creature_mut(owner_guid)
    {
        for slot in UNIT_SUMMON_SLOT_TOTEM..MAX_UNIT_TOTEM_SLOT {
            if owner.unit().subsystems().control.summon_slots[slot] == totem_guid {
                let _ = owner
                    .unit_mut()
                    .subsystems_mut()
                    .control
                    .clear_summon_slot(slot);
                break;
            }
        }
    }

    let _ = map.remove_from_map_like_cpp(totem_guid, true);
}

fn resolve_active_totem_range_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    cached_range_cm: u32,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    spell_range_store: Option<&wow_data::SpellRangeStore>,
) -> f32 {
    if let Some(range_store) = spell_range_store
        && let Some(idx) = spell_store
            .and_then(|s| {
                s.range_index_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store)
            })
            .filter(|&i| i != 0)
        && let Some(entry) = range_store.get(u32::from(idx))
    {
        let r = entry.range_max[0].max(entry.range_max[1]);
        if r > 0.0 {
            return r;
        }
    }
    if cached_range_cm > 0 {
        (cached_range_cm as f32 / 100.0).max(5.0)
    } else {
        20.0
    }
}

#[allow(clippy::too_many_arguments)]
fn select_totem_ai_victim_like_cpp(
    map: &Map,
    totem_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    owner_group: Option<ObjectGuid>,
    cached_victim: Option<ObjectGuid>,
    totem_pos: Position,
    totem_phase: &PhaseShift,
    totem_faction: u32,
    max_range: f32,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    let is_valid_victim = |cand_guid: ObjectGuid| -> Option<f32> {
        if cand_guid.is_empty() || cand_guid == totem_guid || cand_guid == owner_guid {
            return None;
        }
        let unit = unit_ref_on_map(map, cand_guid)?;
        if !unit.is_alive() || !unit.world().object().is_in_world() {
            return None;
        }
        if !unit.world().phase_shift().can_see(totem_phase) {
            return None;
        }
        if cand_guid.is_player()
            && owner_group.is_some()
            && group_for_player(cand_guid) == owner_group
        {
            return None;
        }
        if cand_guid.is_pet()
            && let Some(pet) = map.get_typed_pet(cand_guid)
            && (pet.owner_guid() == owner_guid
                || (owner_group.is_some() && group_for_player(pet.owner_guid()) == owner_group))
        {
            return None;
        }
        if cand_guid.is_creature()
            && let Some(c) = map.get_typed_creature(cand_guid)
            && (c.unit().subsystems().control.owner_guid == Some(owner_guid)
                || c.temp_summon_state_like_cpp()
                    .is_some_and(|s| s.summoner_guid == owner_guid))
        {
            return None;
        }
        let target_faction = u32::try_from(unit.data().faction_template).unwrap_or(0);
        if !units_are_hostile_like_cpp(totem_faction, target_faction, faction_templates) {
            return None;
        }
        let dist = totem_pos.distance(&unit.world().position());
        let reach = unit.data().bounding_radius.max(0.0);
        (dist <= max_range + reach).then_some(dist)
    };

    if let Some(prev) = cached_victim
        && is_valid_victim(prev).is_some()
    {
        return Some(prev);
    }

    let mut best: Option<(f32, ObjectGuid)> = None;
    let mut candidates = map.collect_alive_units_in_radius_like_cpp(totem_pos, max_range);
    candidates.extend(map.typed_pet_guids_like_cpp());
    for cand in candidates {
        let Some(dist) = is_valid_victim(cand) else {
            continue;
        };
        let replace = match best {
            None => true,
            Some((best_dist, best_guid)) => {
                dist < best_dist - 0.001
                    || ((dist - best_dist).abs() <= 0.001
                        && cand.to_raw_bytes() < best_guid.to_raw_bytes())
            }
        };
        if replace {
            best = Some((dist, cand));
        }
    }
    best.map(|(_, guid)| guid)
}

#[allow(clippy::too_many_arguments)]
fn execute_active_totem_spell_hit_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    difficulty_id: u8,
    totem_guid: ObjectGuid,
    totem_pos: Position,
    totem_phase: &PhaseShift,
    totem_level: u8,
    victim_guid: ObjectGuid,
    spell_id: i32,
    spell_info: &wow_data::SpellInfo,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let mut damage_raw: u32 = 0;
    for eff in spell_info.effects() {
        if eff.effect == spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE {
            let val = calc_creature_spell_effect_value_like_cpp(eff, 0, 0);
            if val > 0 {
                damage_raw = damage_raw.saturating_add(val as u32);
            }
        }
    }
    if damage_raw == 0 && spell_info.effect_type == spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE {
        damage_raw = spell_info.effect_base_points.max(0) as u32;
    }
    let cast_id = next_smart_cast_guid_like_cpp(totem_guid.realm_id(), map_id, spell_id);
    let school_mask_u8 = spell_store
        .and_then(|s| s.school_mask_for_difficulty_like_cpp(spell_id, difficulty_id, diff_store))
        .unwrap_or(1)
        .max(1);
    let school_mask = u32::from(school_mask_u8);
    let spell_go = SpellGoPkt {
        cast_data: Default::default(),
        caster: totem_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id,
        visual: SpellCastVisual::default(),
        cast_flags: SPELL_GO_FLAG_DEFAULT_LIKE_CPP,
        cast_flags_ex: 0,
        cast_time_ms: game_time_ms_like_cpp(),
        target: SpellTargetData {
            unit: victim_guid,
            ..SpellTargetData::default()
        },
        hit_targets: vec![victim_guid],
        miss_targets: Vec::new(),
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: totem_pos,
        phase: totem_phase.clone(),
        direct_player: None,
        bytes: spell_go.to_bytes(),
    });

    if damage_raw == 0 {
        return;
    }

    let mut damage_res = Default::default();
    let mut overkill: u32 = 0;
    let mut target_health_after: Option<u64> = None;
    let mut values_update_bytes: Option<Vec<u8>> = None;
    let mut broken_slots: Vec<u8> = Vec::new();
    let mut victim_pos = totem_pos;
    let mut victim_phase = totem_phase.clone();

    if victim_guid.is_creature()
        && let Some(creature) = map.get_typed_creature_mut(victim_guid)
        && creature.is_alive()
    {
        victim_pos = creature.position();
        victim_phase = creature.unit().world().phase_shift().clone();
        let armor = creature.combat_log_stats_like_cpp().armor;
        damage_res = apply_creature_spell_damage_mitigation_like_cpp(
            creature.unit_mut(),
            armor,
            [0; 7],
            totem_level,
            school_mask,
            0,
            false,
            damage_raw,
        );
        let cur_hp = creature.current_health();
        let final_dmg = damage_res.final_damage;
        overkill = u64::from(final_dmg)
            .saturating_sub(cur_hp)
            .min(u64::from(u32::MAX)) as u32;
        let died = if final_dmg > 0 {
            creature.take_damage_before_death_state_like_cpp(final_dmg)
        } else {
            false
        };
        if died {
            creature.unit_mut().set_death_state(DeathState::JustDied);
            creature.combat_stop();
        } else if final_dmg > 0 || damage_res.absorbed > 0 {
            let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
            let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                creature.unit_mut(),
                false,
                spell_store,
                diff_store,
                None,
                difficulty_id,
                Some(spell_id),
                true,
                final_dmg > 0,
                true,
                now_ms,
            );
            if !broken.is_empty() {
                broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                sync_unit_cc_flags_from_auras_like_cpp(creature.unit_mut());
            }
        }
        values_update_bytes = unit_values_update_to_update_object(
            victim_guid,
            map_id,
            &creature.unit().values_update(),
        )
        .map(|pkt| pkt.to_bytes());
    } else if victim_guid.is_player()
        && let Some(player) = map.get_typed_player_mut(victim_guid)
        && player.unit().is_alive()
    {
        victim_pos = player.unit().world().position();
        victim_phase = player.unit().world().phase_shift().clone();
        damage_res = apply_creature_spell_damage_mitigation_like_cpp(
            player.unit_mut(),
            0,
            [0; 7],
            totem_level,
            school_mask,
            0,
            false,
            damage_raw,
        );
        let cur_hp = player.unit().data().health;
        let final_dmg = damage_res.final_damage;
        overkill = u64::from(final_dmg)
            .saturating_sub(cur_hp)
            .min(u64::from(u32::MAX)) as u32;
        let next_hp = cur_hp.saturating_sub(u64::from(final_dmg));
        player.unit_mut().set_health(next_hp);
        target_health_after = Some(next_hp);
        if next_hp > 0 && (final_dmg > 0 || damage_res.absorbed > 0) {
            let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
            let broken = wow_world_spell::interrupt_unit_auras_on_damage_like_cpp(
                player.unit_mut(),
                true,
                spell_store,
                diff_store,
                None,
                difficulty_id,
                Some(spell_id),
                true,
                final_dmg > 0,
                true,
                now_ms,
            );
            if !broken.is_empty() {
                broken_slots.extend(broken.into_iter().map(|(s, _)| s));
                sync_unit_cc_flags_from_auras_like_cpp(player.unit_mut());
            }
        }
        values_update_bytes = unit_values_update_to_update_object(
            victim_guid,
            map_id,
            &player.unit().values_update(),
        )
        .map(|pkt| pkt.to_bytes());
    }

    if !broken_slots.is_empty() {
        let clear_pkt = AuraUpdate {
            unit_guid: victim_guid,
            update_all: false,
            auras: broken_slots
                .into_iter()
                .map(|slot| AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                })
                .collect(),
        };
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase.clone(),
            direct_player: victim_guid.is_player().then_some(victim_guid),
            bytes: clear_pkt.to_bytes(),
        });
    }

    let dmg_pkt = SpellNonMeleeDamageLog {
        target: victim_guid,
        caster: totem_guid,
        cast_id,
        spell_id,
        visual_id: 0,
        damage: damage_res.final_damage.min(i32::MAX as u32) as i32,
        original_damage: damage_res.original_damage.min(i32::MAX as u32) as i32,
        overkill: if overkill > 0 {
            overkill.min(i32::MAX as u32) as i32
        } else {
            -1
        },
        school_mask: school_mask_u8,
        absorbed: damage_res.absorbed.min(i32::MAX as u32) as i32,
        resisted: damage_res.resisted.min(i32::MAX as u32) as i32,
        shield_block: 0,
        periodic: false,
        flags: 0,
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: victim_pos,
        phase: victim_phase.clone(),
        direct_player: victim_guid.is_player().then_some(victim_guid),
        bytes: dmg_pkt.to_bytes(),
    });

    if let Some(hp) = target_health_after {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase.clone(),
            direct_player: victim_guid.is_player().then_some(victim_guid),
            bytes: HealthUpdate {
                guid: victim_guid,
                health: hp.min(i64::MAX as u64) as i64,
            }
            .to_bytes(),
        });
    }
    if let Some(bytes) = values_update_bytes {
        broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: victim_pos,
            phase: victim_phase,
            direct_player: victim_guid.is_player().then_some(victim_guid),
            bytes,
        });
    }
}

fn is_unit_alive_on_map(map: &Map, guid: ObjectGuid) -> bool {
    unit_ref_on_map(map, guid).is_some_and(Unit::is_alive)
}

fn unit_ref_on_map<'a>(map: &'a Map, guid: ObjectGuid) -> Option<&'a Unit> {
    if guid.is_player() {
        map.get_typed_player(guid).map(|p| p.unit())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().unit())
    } else if guid.is_creature() {
        map.get_typed_creature(guid).map(|c| c.unit())
    } else {
        None
    }
}
