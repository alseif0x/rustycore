// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `UnitAura::FillTargetMap` and `Aura::UpdateTargetMap`
//! (`SpellAuras.cpp:619-735, 798-815, 2493-2601`; `SpellInfo.cpp:476-493, 2700-2785`)
//! for all 8 `SPELL_EFFECT_APPLY_AREA_AURA_*` effects plus `SPELL_EFFECT_APPLY_AURA_ON_PET`
//! (Wave P2.191 / `#48`).

use std::collections::HashMap;

use wow_core::ObjectGuid;
use wow_data::spell::{attributes, spell_effect_types};
use wow_entities::{
    AuraCastProvenanceLikeCpp, OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp,
    UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP,
};

use super::SpellExecutionHostLikeCpp;
use super::area_aura_tick::{
    apply_pet_area_aura_like_cpp, apply_remote_player_area_aura_like_cpp,
    remove_pet_area_aura_like_cpp, strip_area_spell_auras_from_targets_like_cpp,
};
use super::unit_area_aura_targets::fill_player_unit_area_aura_target_map_like_cpp;

const SPELLFAMILY_PALADIN: u8 = 10;

/// C++ `SpellInfo::GetSpellSpecific() == SPELL_SPECIFIC_AURA` (`SpellInfo.cpp:2734-2745`),
/// including WotLK 3.4.3 Paladin aura ranks (Devotion, Retribution, Concentration,
/// Shadow/Frost/Fire Resistance, Crusader).
pub fn is_paladin_specific_aura_like_cpp(
    spell_id: i32,
    family_name: u8,
    has_party_or_raid_area_aura: bool,
) -> bool {
    if matches!(
        spell_id,
        // Devotion Aura (all WotLK ranks)
        465 | 10_290 | 643 | 10_291 | 1_032 | 10_292 | 10_293 | 27_149 | 48_941 | 48_942
        // Retribution Aura (WotLK + 3.4.3 modern ID)
        | 7_294 | 10_298 | 10_299 | 10_300 | 10_301 | 27_150 | 54_043 | 183_435
        // Concentration Aura (WotLK + 3.4.3 modern ID)
        | 19_746 | 317_920
        // Shadow / Frost / Fire Resistance Auras (all WotLK ranks)
        | 19_876 | 19_895 | 19_896 | 27_151 | 48_943
        | 19_888 | 19_897 | 19_898 | 27_152 | 48_945
        | 19_891 | 19_899 | 19_900 | 27_153 | 48_947
        // Crusader Aura
        | 32_223
    ) {
        return true;
    }
    family_name == SPELLFAMILY_PALADIN && has_party_or_raid_area_aura
}

/// Resolve all unit-area-aura effects (`SPELL_EFFECT_APPLY_AREA_AURA_*` and
/// `SPELL_EFFECT_APPLY_AURA_ON_PET`) on a spell with their DB2 radii and attributes.
pub(super) fn spell_has_unit_area_aura_effects_like_cpp(spell_info: &wow_data::SpellInfo) -> bool {
    spell_info
        .effects()
        .iter()
        .any(|e| spell_effect_types::is_unit_area_aura_effect_like_cpp(e.effect))
}

/// Register a player-cast `UnitAura` carrying unit-area-aura effects on its canonical
/// owner (`owner_guid`), replacing any conflicting Paladin `SPELL_SPECIFIC_AURA`, and
/// immediately running `Aura::UpdateTargetMap` (`Spell.cpp:3201-3220`, `SpellAuras.cpp:619`).
#[allow(clippy::too_many_arguments)]
pub(super) fn register_and_apply_unit_area_aura_on_cast_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual_id: u32,
    spell_info: &wow_data::SpellInfo,
) -> bool {
    let (effects, duration_ms, disable_while_dead, death_persistent, is_paladin_aura) = {
        let hub = host.hub_ref();
        let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let radius_store = hub.catalogs.spell_catalogs.spell_radius_store.as_deref();
        let store = hub.catalogs.spell_store().map(AsRef::as_ref);
        let eff_slice = store
            .and_then(|s| s.effects_for_difficulty_like_cpp(spell_id, difficulty_id, diffs))
            .unwrap_or_else(|| spell_info.effects());

        let mut area_effects = Vec::new();
        let mut has_party_or_raid = false;
        for eff in eff_slice {
            if !spell_effect_types::is_unit_area_aura_effect_like_cpp(eff.effect) {
                continue;
            }
            if matches!(
                eff.effect,
                spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID
            ) {
                has_party_or_raid = true;
            }
            let r_idx_2 = store.map_or(0, |s| {
                s.effect_radius_index_2_like_cpp(spell_id, difficulty_id, eff.effect_index)
            });
            let r_idx = if eff.effect_radius_index_1 > 0 {
                eff.effect_radius_index_1
            } else {
                r_idx_2
            };
            let radius = wow_data::spell_effect_radius_like_cpp(r_idx, radius_store).max(0.0);
            area_effects.push(OwnedUnitAreaAuraEffectLikeCpp {
                effect_index: eff.effect_index,
                effect_type: eff.effect,
                aura_type: eff.effect_aura,
                amount: eff.calc_value_no_caster_like_cpp(),
                misc_value_1: eff.effect_misc_value_1,
                radius,
            });
        }
        if area_effects.is_empty() {
            return false;
        }
        let dur_idx = store
            .and_then(|s| s.duration_index_for_difficulty_like_cpp(spell_id, difficulty_id, diffs))
            .unwrap_or(0);
        let db2_ms = wow_data::spell_duration_ms_like_cpp(
            u32::from(dur_idx),
            hub.catalogs.spell_catalogs.spell_duration_store.as_deref(),
        );
        let duration_ms = if db2_ms > 0 { db2_ms } else { -1 };
        let attrs = store
            .and_then(|s| s.misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, diffs))
            .unwrap_or([0; 15]);
        let disable_while_dead = (attrs[7] & attributes::SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD) != 0;
        // C++ `SPELL_ATTR3_ALLOW_AURA_WHILE_DEAD` (`0x0010_0000`) / `SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD`
        let death_persistent = (attrs[3] & 0x0010_0000) != 0
            || (attrs[0] & attributes::SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD) != 0
            || duration_ms < 0;
        let family_name = hub
            .catalogs
            .spell_class_options_store()
            .and_then(|co| {
                wow_data::spell::resolve_spell_family(co, spell_id, difficulty_id, diffs).ok()
            })
            .map_or(0u8, |(name, _)| u8::try_from(name).unwrap_or(0));
        let is_paladin =
            is_paladin_specific_aura_like_cpp(spell_id, family_name, has_party_or_raid);
        (
            area_effects,
            duration_ms,
            disable_while_dead,
            death_persistent,
            is_paladin,
        )
    };

    let player_guid = host.player_guid();
    let effective_owner = if owner_guid.is_empty() {
        player_guid.unwrap_or(caster_guid)
    } else {
        owner_guid
    };

    // Single-class Paladin Aura (`SPELL_SPECIFIC_AURA`) replacement: remove any other
    // Paladin Aura owned by this player BEFORE activating the new one.
    if is_paladin_aura && Some(effective_owner) == player_guid {
        let existing_paladin_auras: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = {
            let class_options = host.hub_ref().catalogs.spell_class_options_store().cloned();
            let diffs = host.hub_ref().catalogs.difficulty_store().cloned();
            host.core()
                .with_owned_player_like_cpp(|player| {
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .owned_unit_area_auras_like_cpp()
                        .iter()
                        .filter(|existing| {
                            if existing.spell_id == spell_id && existing.caster_guid == caster_guid {
                                return false;
                            }
                            let has_pr = existing.effects.iter().any(|e| {
                                matches!(
                                    e.effect_type,
                                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                                        | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
                                        | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID
                                )
                            });
                            let fam = class_options
                                .as_deref()
                                .and_then(|co| {
                                    wow_data::spell::resolve_spell_family(
                                        co,
                                        existing.spell_id,
                                        existing.difficulty_id,
                                        diffs.as_deref(),
                                    )
                                    .ok()
                                })
                                .map_or(0u8, |(n, _)| u8::try_from(n).unwrap_or(0));
                            is_paladin_specific_aura_like_cpp(existing.spell_id, fam, has_pr)
                        })
                        .map(|existing| {
                            (
                                existing.spell_id,
                                existing.caster_guid,
                                existing.applied_targets.iter().map(|&(g, _)| g).collect(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        };

        for (old_spell_id, old_caster, old_targets) in existing_paladin_auras {
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .take_owned_unit_area_aura_like_cpp(old_spell_id, old_caster);
            });
            strip_unit_area_aura_targets_like_cpp(host, old_spell_id, old_caster, &old_targets);
        }
    }

    let owned = OwnedUnitAreaAuraLikeCpp {
        spell_id,
        difficulty_id,
        caster_guid,
        cast_id,
        spell_visual_id,
        duration_ms,
        remaining_ms: (duration_ms > 0).then_some(duration_ms),
        update_target_map_timer_ms: 0,
        disable_while_dead,
        death_persistent,
        effects,
        applied_targets: Vec::new(),
    };

    if Some(effective_owner) == player_guid {
        let installed = host
            .core()
            .mutate_canonical_player_like_cpp(|player| {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .register_owned_unit_area_aura_like_cpp(owned);
            })
            .is_some();
        if !installed {
            return false;
        }
        reconcile_player_owned_unit_area_auras_like_cpp(host, 0, true);
        return true;
    }

    // Target is a creature or pet on the current map (e.g., player-applied area aura on a pet/summon).
    if let Some(handle) = host.core().player_handle_like_cpp
        && let Some(mut manager) = host
            .core()
            .canonical_map_manager
            .as_ref()
            .and_then(|m| m.lock().ok())
        && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            manager.player_residence_like_cpp(handle)
        && let Some(map) = manager
            .find_map_mut(key.map_id, key.instance_id)
            .map(|e| e.map_mut())
    {
        if effective_owner.is_creature_or_vehicle()
            && let Some(creature) = map.get_typed_creature_mut(effective_owner)
        {
            let _ = creature
                .unit_mut()
                .subsystems_mut()
                .auras
                .register_owned_unit_area_aura_like_cpp(owned);
            return true;
        }
        if effective_owner.is_pet()
            && let Some(pet) = map.get_typed_pet_mut(effective_owner)
        {
            let _ = pet
                .creature_mut()
                .unit_mut()
                .subsystems_mut()
                .auras
                .register_owned_unit_area_aura_like_cpp(owned);
            return true;
        }
    }
    false
}

/// Advance player-owned unit area aura timers by `diff_ms` and run C++
/// `Aura::UpdateTargetMap` (`UPDATE_TARGET_MAP_INTERVAL = 500ms`) for any due aura.
pub fn tick_player_owned_unit_area_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
) {
    reconcile_player_owned_unit_area_auras_like_cpp(host, diff_ms, false);
}

/// Teardown player-owned unit area auras on death (`is_death = true`) or map transfer/logout
/// (`is_death = false`).
pub fn teardown_player_owned_unit_area_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    is_death: bool,
) {
    let mut to_strip: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = Vec::new();
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        if !is_death {
            for owned in auras.take_all_owned_unit_area_auras_like_cpp() {
                if !owned.applied_targets.is_empty() {
                    to_strip.push((
                        owned.spell_id,
                        owned.caster_guid,
                        owned.applied_targets.into_iter().map(|(g, _)| g).collect(),
                    ));
                }
            }
            return;
        }
        let mut retained = Vec::new();
        for mut owned in auras.take_all_owned_unit_area_auras_like_cpp() {
            if !owned.death_persistent {
                if !owned.applied_targets.is_empty() {
                    to_strip.push((
                        owned.spell_id,
                        owned.caster_guid,
                        owned.applied_targets.into_iter().map(|(g, _)| g).collect(),
                    ));
                }
            } else {
                if owned.disable_while_dead && !owned.applied_targets.is_empty() {
                    let targets = owned.applied_targets.drain(..).map(|(g, _)| g).collect();
                    to_strip.push((owned.spell_id, owned.caster_guid, targets));
                }
                retained.push(owned);
            }
        }
        *auras.owned_unit_area_auras_mut_like_cpp() = retained;
    });

    for (spell_id, caster_guid, targets) in to_strip {
        strip_unit_area_aura_targets_like_cpp(host, spell_id, caster_guid, &targets);
    }
}

fn reconcile_player_owned_unit_area_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    force_immediate: bool,
) {
    let Some(owner_guid) = host.player_guid() else {
        return;
    };

    // 1. Advance duration & target-map cadence timers; extract expired + due snapshots.
    let mut expired_strips: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = Vec::new();
    let mut due_auras: Vec<OwnedUnitAreaAuraLikeCpp> = Vec::new();

    let diff_i32 = diff_ms.min(i32::MAX as u32) as i32;
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        let list = player
            .unit_mut()
            .subsystems_mut()
            .auras
            .owned_unit_area_auras_mut_like_cpp();
        if list.is_empty() {
            return;
        }
        let mut idx = 0;
        while idx < list.len() {
            if let Some(rem) = list[idx].remaining_ms.as_mut() {
                *rem = rem.saturating_sub(diff_i32);
                if *rem <= 0 {
                    let expired = list.remove(idx);
                    if !expired.applied_targets.is_empty() {
                        expired_strips.push((
                            expired.spell_id,
                            expired.caster_guid,
                            expired
                                .applied_targets
                                .into_iter()
                                .map(|(g, _)| g)
                                .collect(),
                        ));
                    }
                    continue;
                }
            }
            let due = force_immediate || list[idx].update_target_map_timer_ms <= diff_ms;
            if due {
                list[idx].update_target_map_timer_ms = UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP;
                due_auras.push(list[idx].clone());
            } else {
                list[idx].update_target_map_timer_ms =
                    list[idx].update_target_map_timer_ms.saturating_sub(diff_ms);
            }
            idx += 1;
        }
    });

    for (spell_id, caster_guid, targets) in expired_strips {
        strip_unit_area_aura_targets_like_cpp(host, spell_id, caster_guid, &targets);
    }
    if due_auras.is_empty() {
        return;
    }

    // 2. Snapshot group membership (full raid + same-subgroup party) and catalogs outside map lock.
    let (raid_members, party_members, faction_templates) = {
        let hub = host.hub_ref();
        let group_snapshot = host.resolved_group_guid_like_cpp().and_then(|gg| {
            hub.core
                .group_difficulty_access_like_cpp()
                .group_snapshot_like_cpp(gg)
        });
        let (raid, party) = if let Some(group) = group_snapshot {
            if group.members.contains(&owner_guid) {
                let raid_list = group.members.clone();
                let party_list = if !group.is_raid_group() {
                    raid_list.clone()
                } else {
                    let owner_subgroup = group
                        .member_slots
                        .iter()
                        .find(|s| s.guid == owner_guid)
                        .map(|s| s.subgroup);
                    match owner_subgroup {
                        Some(sg) => group
                            .member_slots
                            .iter()
                            .filter(|s| s.subgroup == sg)
                            .map(|s| s.guid)
                            .collect(),
                        None => vec![owner_guid],
                    }
                };
                (Some(raid_list), Some(party_list))
            } else {
                (None, None)
            }
        } else {
            (None, None)
        };
        (raid, party, hub.catalogs.faction_template_store().cloned())
    };

    for aura in due_auras {
        let desired = fill_player_unit_area_aura_target_map_like_cpp(
            host,
            owner_guid,
            &aura,
            party_members.as_deref(),
            raid_members.as_deref(),
            faction_templates.as_deref(),
        );

        let previous_map: HashMap<ObjectGuid, u32> = aura.applied_targets.iter().copied().collect();
        let mut to_remove: Vec<ObjectGuid> = Vec::new();
        for &(prev_guid, prev_mask) in &aura.applied_targets {
            match desired.get(&prev_guid) {
                None => to_remove.push(prev_guid),
                Some(&new_mask) if new_mask != prev_mask => to_remove.push(prev_guid),
                Some(_) => {}
            }
        }
        // Temporarily suspend the `OwnedUnitAreaAuraLikeCpp` record while `UpdateTargetMap`
        // strips self (e.g. `UNIT_STATE_ISOLATED` or `SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD`)
        // so `remove_aura` does not treat a temporary target-map suppression as manual cancel.
        let suspended_owned = if to_remove.contains(&owner_guid) {
            host.core()
                .mutate_canonical_player_like_cpp(|player| {
                    player
                        .unit_mut()
                        .subsystems_mut()
                        .auras
                        .take_owned_unit_area_aura_like_cpp(aura.spell_id, aura.caster_guid)
                })
                .flatten()
        } else {
            None
        };
        if !to_remove.is_empty() {
            strip_unit_area_aura_targets_like_cpp(
                host,
                aura.spell_id,
                aura.caster_guid,
                &to_remove,
            );
        }
        if let Some(owned) = suspended_owned {
            let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                let _ = player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .register_owned_unit_area_aura_like_cpp(owned);
            });
        }

        let mut new_applied: Vec<(ObjectGuid, u32)> = aura
            .applied_targets
            .iter()
            .copied()
            .filter(|(g, m)| desired.get(g) == Some(m))
            .collect();

        // Determine aura flags and effective duration for new applications.
        let aura_flags_self =
            resolve_area_aura_flags_like_cpp(host, aura.spell_id, aura.difficulty_id, true);
        let aura_flags_other =
            resolve_area_aura_flags_like_cpp(host, aura.spell_id, aura.difficulty_id, false);
        let apply_duration_ms = aura.remaining_ms.map(|r| r.max(1) as u32).unwrap_or(0);
        let provenance = AuraCastProvenanceLikeCpp {
            cast_id: aura.cast_id,
            spell_visual_id: aura.spell_visual_id.min(i32::MAX as u32) as i32,
            caster_level: None,
        };

        let mut sorted_desired: Vec<(ObjectGuid, u32)> = desired.into_iter().collect();
        sorted_desired.sort_by_key(|(g, _)| g.to_raw_bytes());

        for (target_guid, effect_mask) in sorted_desired {
            if effect_mask == 0 {
                continue;
            }
            if previous_map.get(&target_guid) == Some(&effect_mask) {
                continue;
            }
            // C++ `Aura::UpdateTargetMap` (`SpellAuras.cpp:693-708`):
            // when `target != owner`, do not overwrite an existing non-stacking aura of
            // the same spell from another owner (prevents dual-Paladin / dual-Totem fighting).
            if target_guid != owner_guid
                && target_has_competing_area_aura_like_cpp(
                    host,
                    target_guid,
                    aura.spell_id,
                    aura.caster_guid,
                )
            {
                continue;
            }
            let ok = if target_guid == owner_guid {
                host.apply_aura_with_effect_mask_and_provenance_like_cpp(
                    aura.spell_id,
                    aura.caster_guid,
                    apply_duration_ms,
                    aura_flags_self,
                    effect_mask,
                    provenance,
                    true,
                )
                .is_ok()
            } else if target_guid.is_pet() {
                apply_pet_area_aura_like_cpp(
                    host,
                    target_guid,
                    aura.spell_id,
                    aura.difficulty_id,
                    aura.caster_guid,
                    apply_duration_ms,
                    effect_mask,
                )
            } else if target_guid.is_creature_or_vehicle() {
                let dur = if apply_duration_ms == 0 {
                    // Permanent creature area aura: keep alive while owner ticks.
                    3_600_000
                } else {
                    apply_duration_ms
                };
                let applied = host
                    .apply_creature_aura_with_provenance_like_cpp(
                        aura.spell_id,
                        aura.caster_guid,
                        target_guid,
                        effect_mask,
                        dur,
                        provenance,
                    )
                    .is_ok();
                if applied {
                    crate::sync_creature_cc_unit_flags_like_cpp(host, target_guid);
                }
                applied
            } else if target_guid.is_player() {
                apply_remote_player_area_aura_like_cpp(
                    host,
                    target_guid,
                    aura.spell_id,
                    aura.difficulty_id,
                    aura.caster_guid,
                    apply_duration_ms,
                    aura_flags_other,
                    effect_mask,
                )
            } else {
                false
            };
            if ok {
                new_applied.push((target_guid, effect_mask));
            }
        }

        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            if let Some(slot) = player
                .unit_mut()
                .subsystems_mut()
                .auras
                .owned_unit_area_auras_mut_like_cpp()
                .iter_mut()
                .find(|a| a.spell_id == aura.spell_id && a.caster_guid == aura.caster_guid)
            {
                slot.applied_targets = new_applied;
            }
        });
    }
}

fn resolve_area_aura_flags_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    difficulty_id: u8,
    caster_is_self: bool,
) -> u32 {
    let hub = host.hub_ref();
    let Some(store) = hub.catalogs.spell_store() else {
        return 0;
    };
    let Some(spell_info) = store.get(spell_id) else {
        return 0;
    };
    let attrs = store.misc_attributes_for_difficulty_like_cpp(
        spell_id,
        difficulty_id,
        hub.catalogs.difficulty_store().map(AsRef::as_ref),
    );
    crate::aura_session::single_effect_player_aura_flags_like_cpp(spell_info, attrs, caster_is_self)
}

fn target_has_competing_area_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    target_guid: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
) -> bool {
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return false;
    };
    let Some(manager) = core
        .canonical_map_manager
        .as_ref()
        .and_then(|m| m.lock().ok())
    else {
        return false;
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return false;
    };
    let Some(map) = manager
        .find_map(key.map_id, key.instance_id)
        .map(|e| e.map())
    else {
        return false;
    };
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    if target_guid.is_player() {
        map.get_typed_player(target_guid).is_some_and(|p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == spell_id && a.caster_guid != caster_guid)
        })
    } else if target_guid.is_pet() {
        map.get_typed_pet(target_guid).is_some_and(|p| {
            p.creature()
                .unit()
                .subsystems()
                .auras
                .visible_auras
                .values()
                .any(|r| r.spell_id == spell_u32 && r.caster_guid != caster_guid)
        })
    } else if target_guid.is_creature_or_vehicle() {
        map.get_typed_creature(target_guid).is_some_and(|c| {
            c.unit()
                .subsystems()
                .auras
                .visible_auras
                .values()
                .any(|r| r.spell_id == spell_u32 && r.caster_guid != caster_guid)
        })
    } else {
        false
    }
}

fn strip_unit_area_aura_targets_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    targets: &[ObjectGuid],
) {
    let mut non_pet = Vec::new();
    for &guid in targets {
        if guid.is_pet() {
            remove_pet_area_aura_like_cpp(host, guid, spell_id, caster_guid);
        } else {
            non_pet.push(guid);
        }
    }
    if !non_pet.is_empty() {
        strip_area_spell_auras_from_targets_like_cpp(host, spell_id, caster_guid, &non_pet);
    }
}
