// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Helper routines split from `totem_and_summon.rs` (`Totem::InitSummon` initial area-aura
//! target pass and non-totem `SummonProperties.db2` guardian/minion/companion spawning,
//! Wave P2.192 / `#48`).

use std::collections::HashMap;
use std::sync::atomic::Ordering;

use wow_constants::object::TempSummonType;
use wow_constants::unit::UnitFlags;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{
    AuraCastProvenanceLikeCpp, Creature, MAX_CREATURE_SPELLS, MapObjectRecord,
    OwnedUnitAreaAuraLikeCpp, UNIT_MASK_GUARDIAN, UNIT_MASK_MINION, UNIT_MASK_SUMMON,
};
use wow_packet::packets::spell::SpellTargetData;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::area_aura_tick::{apply_pet_area_aura_like_cpp, apply_remote_player_area_aura_like_cpp};
use super::totem_and_summon::{
    NEXT_SUMMON_TYPE_GUID_COUNTER, SUMMON_CATEGORY_PET_LIKE_CPP, SUMMON_TITLE_COMPANION_LIKE_CPP,
    SUMMON_TITLE_GUARDIAN_LIKE_CPP, SUMMON_TITLE_PET_LIKE_CPP, SUMMON_TITLE_RUNEBLADE_LIKE_CPP,
};

pub(super) fn apply_initial_totem_area_aura_targets_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    totem_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    player_guid: ObjectGuid,
    totem_pos: Position,
    owned: &OwnedUnitAreaAuraLikeCpp,
) {
    let (raid_members, party_members): (Option<Vec<ObjectGuid>>, Option<Vec<ObjectGuid>>) =
        if owner_guid.is_player() {
            host.resolved_group_guid_like_cpp()
                .and_then(|gg| {
                    let group = host
                        .core()
                        .group_difficulty_access_like_cpp()
                        .group_snapshot_like_cpp(gg)?;
                    if !group.members.contains(&owner_guid) {
                        return None;
                    }
                    let raid_list = group.members.clone();
                    let party_list = if !group.is_raid_group() {
                        raid_list.clone()
                    } else {
                        let owner_sub = group
                            .member_slots
                            .iter()
                            .find(|s| s.guid == owner_guid)
                            .map(|s| s.subgroup);
                        match owner_sub {
                            Some(sg) => group
                                .member_slots
                                .iter()
                                .filter(|s| s.subgroup == sg)
                                .map(|s| s.guid)
                                .collect(),
                            None => vec![owner_guid],
                        }
                    };
                    Some((Some(raid_list), Some(party_list)))
                })
                .unwrap_or((None, None))
        } else {
            (None, None)
        };

    let (desired, aura_flags) = {
        let hub = host.hub_ref();
        let diffs = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let spell_store = hub.catalogs.spell_store();
        let aura_flags = spell_store
            .and_then(|s| s.get(owned.spell_id))
            .map(|info| {
                let attrs = spell_store.and_then(|s| {
                    s.misc_attributes_for_difficulty_like_cpp(
                        owned.spell_id,
                        owned.difficulty_id,
                        diffs,
                    )
                });
                crate::aura_session::single_effect_player_aura_flags_like_cpp(info, attrs, false)
            })
            .unwrap_or(0x10);
        let mut desired: HashMap<ObjectGuid, u32> = HashMap::new();
        if let Some(handle) = host.core().player_handle_like_cpp
            && let Some(mgr_lock) = host.core().canonical_map_manager.as_ref()
            && let Ok(mgr) = mgr_lock.lock()
            && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                mgr.player_residence_like_cpp(handle)
            && let Some(managed) = mgr.find_map(key.map_id, key.instance_id)
        {
            let map = managed.map();
            let totem_phase = map
                .get_typed_creature(totem_guid)
                .map(|c| c.unit().world().phase_shift().clone())
                .unwrap_or_default();
            let pet_guids = map.typed_pet_guids_like_cpp();
            for eff in &owned.effects {
                let Some(bit) = 1u32.checked_shl(eff.effect_index) else {
                    continue;
                };
                match eff.effect_type {
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID => {
                        let member_ok = |guid: ObjectGuid| -> bool {
                            if guid == owner_guid {
                                return true;
                            }
                            let list = if eff.effect_type
                                == spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID
                            {
                                raid_members.as_deref()
                            } else {
                                party_members.as_deref()
                            };
                            list.is_some_and(|m| m.contains(&guid))
                        };
                        for cand in map.collect_alive_units_in_radius_like_cpp(totem_pos, eff.radius) {
                            if cand.is_player()
                                && member_ok(cand)
                                && let Some(p) = map.get_typed_player(cand)
                                && p.unit().world().phase_shift().can_see(&totem_phase)
                            {
                                *desired.entry(cand).or_insert(0) |= bit;
                            }
                        }
                        for &pg in &pet_guids {
                            if let Some(pet) = map.get_typed_pet(pg)
                                && member_ok(pet.owner_guid())
                                && pet.creature().unit().is_alive()
                                && pet.creature().unit().world().phase_shift().can_see(&totem_phase)
                                && totem_pos.distance(&pet.creature().unit().world().position())
                                    <= eff.radius + pet.creature().unit().data().bounding_radius.max(0.0)
                            {
                                *desired.entry(pg).or_insert(0) |= bit;
                            }
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER => {
                        if let Some(p) = map.get_typed_player(owner_guid)
                            && p.unit().is_alive()
                            && p.unit().world().phase_shift().can_see(&totem_phase)
                            && totem_pos.distance(&p.unit().world().position())
                                <= eff.radius + p.unit().data().bounding_radius.max(0.0)
                        {
                            *desired.entry(owner_guid).or_insert(0) |= bit;
                        }
                    }
                    _ => {}
                }
            }
        }
        (desired, aura_flags)
    };

    let dur_u32 = owned.duration_ms.max(1) as u32;
    let provenance = AuraCastProvenanceLikeCpp {
        cast_id: owned.cast_id,
        spell_visual_id: 0,
        caster_level: None,
    };
    let mut applied_targets = Vec::new();
    let mut sorted: Vec<(ObjectGuid, u32)> = desired.into_iter().collect();
    sorted.sort_by_key(|(g, _)| g.to_raw_bytes());
    for (target_guid, effect_mask) in sorted {
        if target_guid == player_guid {
            if host
                .apply_aura_with_effect_mask_and_provenance_like_cpp(
                    owned.spell_id,
                    totem_guid,
                    dur_u32,
                    aura_flags,
                    effect_mask,
                    provenance,
                    true,
                )
                .is_ok()
            {
                applied_targets.push((target_guid, effect_mask));
            }
        } else if target_guid.is_player() {
            if apply_remote_player_area_aura_like_cpp(
                host,
                target_guid,
                owned.spell_id,
                owned.difficulty_id,
                totem_guid,
                dur_u32,
                aura_flags,
                effect_mask,
            ) {
                applied_targets.push((target_guid, effect_mask));
            }
        } else if target_guid.is_pet()
            && apply_pet_area_aura_like_cpp(
                host,
                target_guid,
                owned.spell_id,
                owned.difficulty_id,
                totem_guid,
                dur_u32,
                effect_mask,
            )
        {
            applied_targets.push((target_guid, effect_mask));
        }
    }

    if !applied_targets.is_empty()
        && let Some(handle) = host.core().player_handle_like_cpp
        && let Some(mgr_lock) = host.core().canonical_map_manager.as_ref()
        && let Ok(mut mgr) = mgr_lock.lock()
        && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            mgr.player_residence_like_cpp(handle)
        && let Some(managed) = mgr.find_map_mut(key.map_id, key.instance_id)
        && let Some(totem) = managed.map_mut().get_typed_creature_mut(totem_guid)
        && let Some(slot) = totem
            .unit_mut()
            .subsystems_mut()
            .auras
            .owned_unit_area_auras_mut_like_cpp()
            .iter_mut()
            .find(|a| a.spell_id == owned.spell_id && a.caster_guid == totem_guid)
    {
        slot.applied_targets = applied_targets;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn spawn_non_totem_summons_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    spell_id: i32,
    creature_entry: u32,
    props: Option<&wow_data::SummonPropertiesEntry>,
    num_summons: u32,
    db2_duration_ms: i32,
    caster_guid: ObjectGuid,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    template: Option<&wow_data::CreatureTemplateLifecycleRecordLikeCpp>,
) -> Vec<ObjectGuid> {
    let realm_id = host.core().realm_id as u16;
    let count = num_summons.clamp(1, 16);
    let spawned_guids = {
        let core = host.core();
        let Some(handle) = core.player_handle_like_cpp else {
            return Vec::new();
        };
        let Some(mut manager) = core.canonical_map_manager.as_ref().and_then(|m| m.lock().ok())
        else {
            return Vec::new();
        };
        let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            manager.player_residence_like_cpp(handle)
        else {
            return Vec::new();
        };
        let Some(managed) = manager.find_map_mut(key.map_id, key.instance_id) else {
            return Vec::new();
        };
        let map = managed.map_mut();
        let Some((caster_pos, caster_level, caster_faction, caster_phase)) = ({
            let unit = if caster_guid.is_player() {
                map.get_typed_player(caster_guid).map(|p| p.unit())
            } else if caster_guid.is_creature_or_vehicle() {
                map.get_typed_creature(caster_guid).map(|c| c.unit())
            } else {
                None
            };
            unit.map(|u| {
                (
                    u.world().position(),
                    u.data().level.max(1) as u8,
                    u.data().faction_template.max(0) as u32,
                    u.world().phase_shift().clone(),
                )
            })
        }) else {
            return Vec::new();
        };

        let base_pos = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|l| l.position)
            .unwrap_or_else(|| {
                Position::new(
                    caster_pos.x + caster_pos.orientation.cos() * 2.0,
                    caster_pos.y + caster_pos.orientation.sin() * 2.0,
                    caster_pos.z,
                    caster_pos.orientation,
                )
            });

        let unit_type_mask = match props {
            Some(p) if p.title == SUMMON_TITLE_COMPANION_LIKE_CPP => {
                UNIT_MASK_SUMMON | UNIT_MASK_MINION
            }
            Some(p)
                if matches!(
                    p.title,
                    SUMMON_TITLE_PET_LIKE_CPP
                        | SUMMON_TITLE_GUARDIAN_LIKE_CPP
                        | SUMMON_TITLE_RUNEBLADE_LIKE_CPP
                ) || p.control == SUMMON_CATEGORY_PET_LIKE_CPP =>
            {
                UNIT_MASK_SUMMON | UNIT_MASK_MINION | UNIT_MASK_GUARDIAN
            }
            _ => UNIT_MASK_SUMMON | UNIT_MASK_MINION,
        };
        let is_companion = props.is_some_and(|p| p.title == SUMMON_TITLE_COMPANION_LIKE_CPP);
        let faction = props
            .filter(|p| p.faction > 0)
            .map_or(caster_faction, |p| p.faction as u32);
        let temp_type = if db2_duration_ms > 0 {
            TempSummonType::TimedDespawn
        } else {
            TempSummonType::ManualDespawn
        };

        let mut guids = Vec::with_capacity(count as usize);
        for idx in 0..count {
            let spawn_pos = if count == 1 {
                base_pos
            } else {
                let angle = base_pos.orientation
                    + (idx as f32) * (std::f32::consts::TAU / count as f32);
                Position::new(
                    base_pos.x + angle.cos() * 2.0,
                    base_pos.y + angle.sin() * 2.0,
                    base_pos.z,
                    base_pos.orientation,
                )
            };
            let counter = NEXT_SUMMON_TYPE_GUID_COUNTER.fetch_add(1, Ordering::Relaxed);
            let guid = ObjectGuid::create_world_object(
                HighGuid::Creature,
                0,
                realm_id,
                key.map_id as u16,
                key.instance_id,
                creature_entry,
                counter,
            );
            let mut creature = Creature::new(false);
            creature.unit_mut().world_mut().object_mut().create(guid);
            creature
                .unit_mut()
                .world_mut()
                .object_mut()
                .set_entry(creature_entry);
            let _ = creature.unit_mut().world_mut().set_map(key.map_id, key.instance_id);
            creature.unit_mut().world_mut().relocate(spawn_pos);
            *creature.unit_mut().world_mut().phase_shift_mut() = caster_phase.clone();
            creature.unit_mut().set_level(caster_level);
            creature.unit_mut().set_summoned_by_like_cpp(caster_guid);
            creature.unit_mut().set_created_by_like_cpp(caster_guid);
            creature.unit_mut().set_created_by_spell_like_cpp(spell_id);
            creature
                .unit_mut()
                .subsystems_mut()
                .control
                .set_owner_guid(Some(caster_guid));
            creature.add_unit_type_mask_like_cpp(unit_type_mask);
            creature.set_summon_like_cpp(true);
            creature.init_temp_summon_like_cpp(
                temp_type,
                db2_duration_ms.max(0) as u32,
                caster_guid,
            );
            let mut display_id = creature_entry;
            if let Some(tpl) = template {
                for (si, &sp) in tpl.spells.iter().enumerate().take(MAX_CREATURE_SPELLS) {
                    creature.set_spell(si, sp);
                }
                if let Some(model) = tpl.models.first()
                    && model.creature_display_id != 0
                {
                    display_id = model.creature_display_id;
                }
            }
            let max_hp = u64::from(caster_level).saturating_mul(100).max(100);
            creature.unit_mut().set_max_health(max_hp);
            creature.unit_mut().set_health(max_hp);
            let unit_flags = if is_companion {
                (UnitFlags::IMMUNE_TO_PC | UnitFlags::IMMUNE_TO_NPC).bits()
            } else {
                0
            };
            creature.set_ai_identity_runtime(display_id, faction, 0, unit_flags);

            if let Ok(record) = MapObjectRecord::new_creature(creature)
                && map.add_map_object_record_to_map_like_cpp(record).is_ok()
            {
                guids.push(guid);
            }
        }
        if let Some(&last_guid) = guids.last()
            && caster_guid.is_player()
            && let Some(player) = map.get_typed_player_mut(caster_guid)
        {
            player.unit_mut().set_minion_guid_like_cpp(Some(last_guid));
        }
        guids
    };

    if !spawned_guids.is_empty() {
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
    spawned_guids
}
