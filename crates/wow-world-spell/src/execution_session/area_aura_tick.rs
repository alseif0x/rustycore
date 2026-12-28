// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `DynObjAura::FillTargetMap` and `Aura::UpdateTargetMap`
//! (`SpellAuras.cpp:619-730, 2637-2665`) for ground-AoE `DynamicObject`
//! (`SPELL_EFFECT_PERSISTENT_AREA_AURA`: Consecration, Blizzard, Death and Decay,
//! Rain of Fire, Flamestrike, Hurricane, Volley, etc.).

use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes, spell_effect_types};
use wow_entities::{AuraCastProvenanceLikeCpp, LineOfSightOptions};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};

use super::SpellExecutionHostLikeCpp;
use super::area_targets::{
    TargetCheckRelationLikeCpp, classify_area_or_cone_target_like_cpp,
    unit_matches_target_relation_like_cpp,
};

/// Reconcile active `PersistentAreaAura` targets for one live `DynamicObject`
/// (`DynObjAura::FillTargetMap` + `Aura::UpdateTargetMap`, `SpellAuras.cpp:619-730`).
///
/// - Applies the spell's `SPELL_EFFECT_PERSISTENT_AREA_AURA` effect mask onto
///   eligible alive, non-flying, in-phase, in-LOS units that entered the radius.
/// - Removes that aura cleanly from units that walked out, died, or left the map.
pub(super) fn reconcile_area_spell_targets_and_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    dyn_guid: ObjectGuid,
) {
    let snapshot = host
        .mutate_cast_execution_like_cpp(|state| {
            state
                .active_area_spells
                .iter()
                .find(|a| a.dynamic_object_guid == dyn_guid)
                .map(|a| {
                    (
                        a.spell_id,
                        a.difficulty_id,
                        a.spell_visual_id,
                        a.cast_id,
                        a.caster_guid,
                        a.center,
                        a.radius,
                        a.expires_at
                            .saturating_duration_since(std::time::Instant::now())
                            .as_millis()
                            .min(u128::from(u32::MAX)) as u32,
                        a.applied_targets.clone(),
                    )
                })
        })
        .flatten();
    let Some((
        spell_id,
        difficulty_id,
        spell_visual_id,
        cast_id,
        caster_guid,
        center,
        radius,
        remaining_ms,
        previous_applied,
    )) = snapshot
    else {
        return;
    };

    let (
        paa_effect_mask,
        relation,
        ignore_los,
        faction_templates,
        group_members,
        aura_flags_for_player,
    ) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let Some(store) = hub.catalogs.spell_store() else {
            return;
        };
        let Some(spell_info) = store.get(spell_id) else {
            return;
        };
        let effects = store
            .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            .unwrap_or_else(|| spell_info.effects());
        let mut mask = 0u32;
        let mut relation = TargetCheckRelationLikeCpp::Enemy;
        for eff in effects {
            if eff.effect == spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA {
                if eff.effect_index < 32 {
                    mask |= 1u32 << eff.effect_index;
                }
                if let Some((_, rel)) = classify_area_or_cone_target_like_cpp(eff.implicit_target_2)
                    .or_else(|| classify_area_or_cone_target_like_cpp(eff.implicit_target_1))
                {
                    relation = rel;
                }
            }
        }
        if mask == 0 {
            return;
        }
        let attrs =
            store.misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties);
        let ignore_los =
            attrs.is_some_and(|a| a[2] & attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT != 0);
        let player_flags =
            crate::aura_session::single_effect_player_aura_flags_like_cpp(spell_info, attrs, false);
        let group_members = host.resolved_group_guid_like_cpp().and_then(|gg| {
            hub.core
                .xp_gain_access_like_cpp(hub.catalogs, hub.config)
                .group_members_for_player_like_cpp(gg, caster_guid)
        });
        (
            mask,
            relation,
            ignore_los,
            hub.catalogs.faction_template_store().cloned(),
            group_members,
            player_flags,
        )
    };

    let eligible_targets = collect_eligible_area_aura_targets_like_cpp(
        host,
        caster_guid,
        center,
        radius,
        relation,
        ignore_los,
        group_members.as_deref(),
        faction_templates.as_deref(),
    );

    let left_targets: Vec<ObjectGuid> = previous_applied
        .iter()
        .copied()
        .filter(|g| !eligible_targets.contains(g))
        .collect();
    if !left_targets.is_empty() {
        strip_area_spell_auras_from_targets_like_cpp(host, spell_id, caster_guid, &left_targets);
    }

    let mut now_applied: Vec<ObjectGuid> = previous_applied
        .into_iter()
        .filter(|g| eligible_targets.contains(g))
        .collect();

    let duration_ms = remaining_ms.max(1_000);
    let provenance = AuraCastProvenanceLikeCpp {
        cast_id,
        spell_visual_id: spell_visual_id.min(i32::MAX as u32) as i32,
        caster_level: None,
    };
    let player_guid = host.player_guid();

    for target_guid in &eligible_targets {
        if now_applied.contains(target_guid) {
            continue;
        }
        let applied_ok = if Some(*target_guid) == player_guid {
            host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                spell_id,
                caster_guid,
                duration_ms,
                aura_flags_for_player,
                paa_effect_mask,
                provenance,
                true,
            )
            .is_ok()
        } else if target_guid.is_creature_or_vehicle() {
            let ok = host
                .apply_creature_aura_with_provenance_like_cpp(
                    spell_id,
                    caster_guid,
                    *target_guid,
                    paa_effect_mask,
                    duration_ms,
                    provenance,
                )
                .is_ok();
            if ok {
                crate::sync_creature_cc_unit_flags_like_cpp(host, *target_guid);
            }
            ok
        } else if target_guid.is_player() {
            apply_remote_player_area_aura_like_cpp(
                host,
                *target_guid,
                spell_id,
                difficulty_id,
                caster_guid,
                duration_ms,
                aura_flags_for_player,
                paa_effect_mask,
            )
        } else {
            false
        };
        if applied_ok {
            now_applied.push(*target_guid);
        }
    }

    host.mutate_cast_execution_like_cpp(|state| {
        if let Some(area) = state
            .active_area_spells
            .iter_mut()
            .find(|a| a.dynamic_object_guid == dyn_guid)
        {
            area.inside_targets = eligible_targets;
            area.applied_targets = now_applied;
        }
    });
}

/// Remove a ground-AoE `DynamicObject`'s applied aura from every listed target
/// (called on leave, DynObj expiry, channel cancel, or caster death/transfer).
pub(super) fn strip_area_spell_auras_from_targets_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    targets: &[ObjectGuid],
) {
    let player_guid = host.player_guid();
    for &target_guid in targets {
        if Some(target_guid) == player_guid {
            let slot = host
                .hub_ref()
                .resolved_player_visible_auras_like_cpp()
                .and_then(|auras| {
                    auras
                        .values()
                        .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
                        .map(|a| a.slot)
                });
            if let Some(slot) = slot {
                let _ = host.remove_aura(slot);
                crate::sync_player_cc_unit_flags_like_cpp(host);
            }
        } else if target_guid.is_creature_or_vehicle() {
            let matching: Vec<(u8, u32)> = host
                .split_world_entities_ref()
                .0
                .active_represented_creature_auras_like_cpp()
                .into_iter()
                .filter(|t| {
                    t.target_guid == target_guid
                        && t.spell_id == spell_id
                        && t.caster_guid == caster_guid
                })
                .map(|t| (t.slot, t.effect_mask))
                .collect();
            let mut removed_slots = Vec::new();
            for (slot, effect_mask) in matching {
                let removed = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                        let auras = &mut creature.unit_mut().subsystems_mut().auras;
                        let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
                        let mut did = false;
                        for eff_idx in 0..u32::BITS {
                            let bit = 1u32 << eff_idx;
                            if effect_mask & bit != 0 {
                                let applied = wow_entities::AppliedAuraRef::new(
                                    spell_u32,
                                    caster_guid,
                                    slot,
                                    bit,
                                );
                                did |= auras.unapply_aura(applied, 0);
                            }
                        }
                        let _ = auras.clear_visible(slot);
                        did
                    })
                    .unwrap_or(false);
                if removed {
                    host.split_world_entities_mut()
                        .0
                        .remove_represented_creature_aura_slot_like_cpp(target_guid, slot);
                    removed_slots.push(slot);
                }
            }
            for slot in removed_slots {
                let pkt = AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                };
                host.send_packet(&pkt);
                host.broadcast_creature_packet_to_visible_set_like_cpp(target_guid, pkt.to_bytes());
                crate::sync_creature_cc_unit_flags_like_cpp(host, target_guid);
            }
        } else if target_guid.is_player() {
            remove_remote_player_area_aura_like_cpp(host, target_guid, spell_id, caster_guid);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_eligible_area_aura_targets_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    center: Position,
    radius: f32,
    relation: TargetCheckRelationLikeCpp,
    ignore_los: bool,
    group_members: Option<&[ObjectGuid]>,
    faction_templates: Option<&wow_data::progression_rewards::FactionTemplateStore>,
) -> Vec<ObjectGuid> {
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return Vec::new();
    };
    let Some(manager) = core
        .canonical_map_manager
        .as_ref()
        .and_then(|m| m.lock().ok())
    else {
        return Vec::new();
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return Vec::new();
    };
    let Some(map) = manager
        .find_map(key.map_id, key.instance_id)
        .map(|e| e.map())
    else {
        return Vec::new();
    };
    let Some(caster_player) = map.get_typed_player(caster_guid) else {
        return Vec::new();
    };
    let caster_unit = caster_player.unit();
    let caster_world = caster_unit.world();

    let mut out = Vec::new();
    for cand_guid in map.collect_alive_units_in_radius_like_cpp(center, radius) {
        let (cand_unit, cand_player) = if cand_guid.is_player() {
            let Some(p) = map.get_typed_player(cand_guid) else {
                continue;
            };
            // C++ `Aura::UpdateTargetMap` (`SpellAuras.cpp:686`): DynObj auras do not hit flying targets.
            if p.taxi_state_like_cpp().is_in_flight_like_cpp() {
                continue;
            }
            (p.unit(), Some(p))
        } else if cand_guid.is_creature_or_vehicle() {
            let Some(c) = map.get_typed_creature(cand_guid) else {
                continue;
            };
            (c.unit(), None)
        } else {
            continue;
        };
        if !cand_unit.world().in_same_phase(caster_world) {
            continue;
        }
        let pos = cand_unit.world().position();
        let reach = cand_unit.data().bounding_radius.max(0.0);
        if center.distance_2d(&pos) > radius + reach || (pos.z - center.z).abs() > radius + reach {
            continue;
        }
        if !unit_matches_target_relation_like_cpp(
            caster_guid,
            caster_unit,
            Some(caster_player),
            None,
            cand_guid,
            cand_unit,
            cand_player,
            relation,
            group_members,
            faction_templates,
        ) {
            continue;
        }
        if !ignore_los {
            let map_los = caster_world.is_within_los_in_map(
                cand_unit.world(),
                map,
                LineOfSightOptions::default(),
            );
            let terrain_los = core.live_terrain.as_ref().is_none_or(|terrain| {
                terrain.is_within_los_between_positions_like_cpp(key.map_id, center, pos)
            });
            if !map_los || !terrain_los {
                continue;
            }
        }
        out.push(cand_guid);
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_remote_player_area_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    duration_ms: u32,
    aura_flags: u32,
    effect_mask: u32,
) -> bool {
    let (effects, interrupt_flags, spell_store, diffs) = {
        let hub = host.hub_ref();
        let store = hub.catalogs.spell_store().cloned();
        let diffs = hub.catalogs.difficulty_store().cloned();
        let effects = store
            .as_deref()
            .and_then(|s| {
                s.effects_for_difficulty_like_cpp(spell_id, difficulty_id, diffs.as_deref())
                    .or_else(|| s.get(spell_id).map(wow_data::SpellInfo::effects))
            })
            .map(|list| {
                list.iter()
                    .filter(|e| {
                        e.effect_index < 32 && (effect_mask & (1u32 << e.effect_index)) != 0
                    })
                    .map(|e| {
                        (
                            e.effect_index,
                            e.effect_aura,
                            e.effect_base_points,
                            e.effect_misc_value_1,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let intr = store
            .as_deref()
            .and_then(|s| {
                s.aura_interrupt_flags_for_difficulty_like_cpp(
                    spell_id,
                    difficulty_id,
                    diffs.as_deref(),
                )
            })
            .unwrap_or([0, 0]);
        (effects, intr, store, diffs)
    };
    let applied_info = (|| -> Option<(u8, Position, wow_entities::AuraApplicationLikeCpp)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let target = map.get_typed_player_mut(target_guid)?;
        if !target.unit().is_alive() {
            return None;
        }
        let target_pos = target.unit().world().position();
        let auras = &mut target.unit_mut().subsystems_mut().auras;
        let slot = auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
            .map(|a| a.slot)
            .or_else(|| {
                (0u8..=254u8).find(|s| {
                    !auras.visible_auras.contains_key(s)
                        && !auras.runtime_applications_like_cpp().contains_key(s)
                })
            })?;
        let dur_i32 = if duration_ms == 0 {
            -1
        } else {
            duration_ms.min(i32::MAX as u32) as i32
        };
        let app = wow_entities::AuraApplicationLikeCpp {
            spell_id,
            difficulty_id,
            caster_guid,
            slot,
            duration_total: dur_i32,
            duration_remaining: dur_i32,
            stack_count: 1,
            aura_flags,
            effect_mask,
            aura_interrupt_flags: interrupt_flags[0],
            aura_interrupt_flags2: interrupt_flags[1],
            represented_effect: None,
            represented_amount: effects.first().map_or(0, |e| e.2),
            represented_effect_amounts: Vec::new(),
            represented_misc_value: effects.first().map(|e| e.3),
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        };
        auras.insert_runtime_application_like_cpp(app.clone());
        for &(eff_idx, aura_type, bp, misc1) in &effects {
            let applied = wow_entities::AppliedAuraRef::new(
                spell_id as u32,
                caster_guid,
                slot,
                1u32 << eff_idx,
            );
            auras.register_applied_aura_effect_like_cpp(applied, aura_type, bp, misc1);
        }
        crate::sync_unit_cc_flags_and_states_from_auras_like_cpp(
            target.unit_mut(),
            spell_store.as_deref(),
            diffs.as_deref(),
            difficulty_id,
        );
        Some((slot, target_pos, app))
    })();
    if let Some((_, target_pos, app)) = applied_info {
        let info = crate::session::player_aura_info_like_cpp(
            &app,
            host.hub_ref().player_level_like_cpp(),
            host.core().player_map_id_like_cpp(),
        );
        let pkt = AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![info],
        };
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                target_pos,
                bytes,
                false,
            );
        return true;
    }
    false
}

pub(super) fn remove_remote_player_area_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
) {
    let removed = (|| -> Option<(u8, Position)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let target = map.get_typed_player_mut(target_guid)?;
        let pos = target.unit().world().position();
        let auras = &mut target.unit_mut().subsystems_mut().auras;
        let (slot, effect_mask) = auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
            .map(|a| (a.slot, a.effect_mask))?;
        let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
        for eff_idx in 0..u32::BITS {
            let bit = 1u32 << eff_idx;
            if effect_mask & bit != 0 {
                let applied = wow_entities::AppliedAuraRef::new(spell_u32, caster_guid, slot, bit);
                let _ = auras.unapply_aura(applied, 0);
            }
        }
        let _ = auras.clear_visible(slot);
        let _ = auras.remove_runtime_application_like_cpp(slot);
        Some((slot, pos))
    })();
    if let Some((slot, pos)) = removed {
        let pkt = AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }],
        };
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                pos,
                bytes,
                false,
            );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_pet_area_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    duration_ms: u32,
    effect_mask: u32,
) -> bool {
    let (effects, spell_store, diffs) = {
        let hub = host.hub_ref();
        let store = hub.catalogs.spell_store().cloned();
        let diffs = hub.catalogs.difficulty_store().cloned();
        let effects = store
            .as_deref()
            .and_then(|s| {
                s.effects_for_difficulty_like_cpp(spell_id, difficulty_id, diffs.as_deref())
                    .or_else(|| s.get(spell_id).map(wow_data::SpellInfo::effects))
            })
            .map(|list| {
                list.iter()
                    .filter(|e| {
                        e.effect_index < 32 && (effect_mask & (1u32 << e.effect_index)) != 0
                    })
                    .map(|e| {
                        (
                            e.effect_index,
                            e.effect_aura,
                            e.calc_value_no_caster_like_cpp(),
                            e.effect_misc_value_1,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        (effects, store, diffs)
    };
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let applied = (|| -> Option<(u8, Position)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let pet = map.get_typed_pet_mut(target_guid)?;
        if !pet.creature().unit().is_alive() {
            return None;
        }
        let pos = pet.creature().unit().world().position();
        let auras = &mut pet.creature_mut().unit_mut().subsystems_mut().auras;
        let aura_ref = wow_entities::AuraRef::new(spell_u32, caster_guid);
        let slot = auras
            .visible_auras
            .iter()
            .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == caster_guid)
            .map(|(&s, _)| s)
            .or_else(|| (0u8..=254u8).find(|s| !auras.visible_auras.contains_key(s)))?;
        let dur_i32 = if duration_ms == 0 {
            -1
        } else {
            duration_ms.min(i32::MAX as u32) as i32
        };
        for &(eff_idx, aura_type, bp, misc1) in &effects {
            let applied_ref =
                wow_entities::AppliedAuraRef::new(spell_u32, caster_guid, slot, 1u32 << eff_idx);
            auras.register_applied_aura_effect_like_cpp(applied_ref, aura_type, bp, misc1);
        }
        auras.set_loaded_aura_state_like_cpp(
            aura_ref,
            wow_entities::LoadedAuraStateLikeCpp::new(dur_i32, dur_i32, 0, 1, 0),
        );
        auras.set_visible_with_application_like_cpp(
            slot,
            aura_ref,
            wow_entities::VisibleAuraApplicationLikeCpp::new(0, Vec::new()),
        );
        crate::sync_unit_cc_flags_and_states_from_auras_like_cpp(
            pet.creature_mut().unit_mut(),
            spell_store.as_deref(),
            diffs.as_deref(),
            difficulty_id,
        );
        Some((slot, pos))
    })();
    if let Some((slot, pos)) = applied {
        let dur_i32 = if duration_ms == 0 {
            -1
        } else {
            duration_ms.min(i32::MAX as u32) as i32
        };
        let app = wow_entities::AuraApplicationLikeCpp {
            spell_id,
            difficulty_id,
            caster_guid,
            slot,
            duration_total: dur_i32,
            duration_remaining: dur_i32,
            stack_count: 1,
            aura_flags: 0,
            effect_mask,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        };
        let info = crate::session::player_aura_info_like_cpp(
            &app,
            host.hub_ref().player_level_like_cpp(),
            host.core().player_map_id_like_cpp(),
        );
        let pkt = AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![info],
        };
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                pos,
                bytes,
                false,
            );
        return true;
    }
    false
}

pub(super) fn remove_pet_area_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
) {
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let removed = (|| -> Option<(u8, Position)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let wow_map::PlayerResidenceLikeCpp::Active(key) =
            manager.player_residence_like_cpp(handle)?
        else {
            return None;
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let pet = map.get_typed_pet_mut(target_guid)?;
        let pos = pet.creature().unit().world().position();
        let auras = &mut pet.creature_mut().unit_mut().subsystems_mut().auras;
        let slot = auras
            .visible_auras
            .iter()
            .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == caster_guid)
            .map(|(&s, _)| s)?;
        let matching: Vec<wow_entities::AppliedAuraRef> = auras
            .applied_auras
            .iter()
            .copied()
            .filter(|a| a.spell_id == spell_u32 && a.caster_guid == caster_guid)
            .collect();
        for applied in matching {
            let _ = auras.unapply_aura(applied, 0);
        }
        let _ = auras.clear_visible(slot);
        Some((slot, pos))
    })();
    if let Some((slot, pos)) = removed {
        let pkt = AuraUpdate {
            unit_guid: target_guid,
            update_all: false,
            auras: vec![AuraInfoLikeCpp {
                slot,
                aura_data: None,
            }],
        };
        let bytes = pkt.to_bytes();
        host.send_packet(&pkt);
        host.core()
            .packet_publication_access_like_cpp()
            .broadcast_from_position_to_visible_set_and_connection_like_cpp(
                target_guid,
                pos,
                bytes,
                false,
            );
    }
}
