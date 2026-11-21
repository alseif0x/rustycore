// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `SpellInfo::CheckLocation` over the effective spell and Player catalogs.

use wow_constants::SpellCastResult;
use wow_data::skill::SKILL_RIDING_LIKE_CPP;
use wow_data::spell::attributes::{
    SPELL_ATTR4_ONLY_FLYING_AREAS, SPELL_ATTR6_NOT_IN_RAID_INSTANCES,
    SPELL_ATTR8_NOT_IN_BATTLEGROUND, SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS,
};
use wow_world_quest::QuestSessionHostLikeCpp;
use wow_world_spell::AuraHostLikeCpp;

const AREA_WINTERGRASP_LIKE_CPP: u32 = 4197;
const STATUS_WAIT_JOIN_LIKE_CPP: u8 = 2;
const SPELL_AURA_MOUNT_RESTRICTIONS_LIKE_CPP: i32 = 336;
const FLYING_PLAYER_CONDITION_ID_LIKE_CPP: u32 = 72_968;

pub fn check_location_like_cpp<H>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    map_id: u32,
    zone_id: u32,
    area_id: u32,
) -> Result<SpellCastResult, &'static str>
where
    H: QuestSessionHostLikeCpp + AuraHostLikeCpp,
{
    let hub = host.hub_ref();
    let spell_store = hub
        .catalogs
        .spell_catalogs
        .spell_store
        .clone()
        .ok_or("CheckLocation spell catalog is unavailable")?;
    let area_store = hub
        .catalogs
        .area_table_store
        .clone()
        .ok_or("CheckLocation area catalog is unavailable")?;
    let spell_id = u32::try_from(spell_info.spell_id).map_err(|_| "Invalid CheckLocation spell")?;
    let attributes = spell_store
        .misc_attributes_for_difficulty_like_cpp(spell_info.spell_id, 0, None)
        .unwrap_or([0; 15]);

    let required_areas_id = spell_store.required_areas_id_like_cpp(spell_info.spell_id);
    if required_areas_id > 0 {
        let group_store = hub
            .catalogs
            .maps
            .area_group_member_store
            .as_ref()
            .ok_or("CheckLocation area-group catalog is unavailable")?;
        let found = group_store
            .entries()
            .filter(|entry| entry.area_group_id == required_areas_id)
            .any(|entry| area_store.is_in_area_like_cpp(area_id, u32::from(entry.area_id)));
        if !found {
            return Ok(SpellCastResult::IncorrectArea);
        }
    }

    if attributes[4] & SPELL_ATTR4_ONLY_FLYING_AREAS != 0 {
        let restriction_effects = hub
            .player_aura_subsystem_snapshot_like_cpp()
            .map(|auras| {
                wow_world_core::session::player_aura_effects_full_by_spell_aura_type_like_cpp(
                    auras.runtime_applications_like_cpp(),
                    &spell_store,
                    SPELL_AURA_MOUNT_RESTRICTIONS_LIKE_CPP,
                )
            })
            .ok_or("CheckLocation aura authority is unavailable")?;
        let mount_flags = if restriction_effects.is_empty() {
            area_store.get(area_id).map_or(0, |area| area.mount_flags)
        } else {
            restriction_effects
                .iter()
                .fold(0_i32, |flags, effect| flags | effect.misc_value)
        };
        if mount_flags & i32::from(wow_data::AREA_MOUNT_FLAG_ALLOW_FLYING_MOUNTS) == 0 {
            return Ok(SpellCastResult::IncorrectArea);
        }
        let condition_projection = host.player_condition_projection_cx_like_cpp();
        if !wow_world_quest::represented_meets_player_condition_id_like_cpp(
            &condition_projection,
            hub.catalogs.player_condition_store.as_deref(),
            FLYING_PLAYER_CONDITION_ID_LIKE_CPP,
        ) {
            return Ok(SpellCastResult::IncorrectArea);
        }
    }

    let map_entry = || {
        hub.catalogs
            .maps
            .store
            .as_ref()
            .and_then(|store| store.get(map_id))
            .copied()
    };
    if attributes[6] & SPELL_ATTR6_NOT_IN_RAID_INSTANCES != 0
        && map_entry().is_none_or(|entry| entry.is_raid())
    {
        return Ok(SpellCastResult::NotInRaidInstance);
    }
    if attributes[8] & SPELL_ATTR8_REMOVE_OUTSIDE_DUNGEONS_AND_RAIDS != 0
        && map_entry().is_none_or(|entry| !entry.is_dungeon())
    {
        return Ok(SpellCastResult::TargetNotInInstance);
    }
    if attributes[8] & SPELL_ATTR8_NOT_IN_BATTLEGROUND != 0
        && map_entry().is_none_or(|entry| entry.is_battleground())
    {
        return Ok(SpellCastResult::NotInBattleground);
    }

    let spell_area_store = hub
        .catalogs
        .spell_catalogs
        .spell_area_store
        .as_ref()
        .ok_or("CheckLocation SpellArea catalog is unavailable")?;
    let spell_areas = spell_area_store.spell_area_map_bounds_like_cpp(spell_id);
    if !spell_areas.is_empty() {
        for row in spell_areas {
            if super::quest_failure::spell_area_fits(host, row, zone_id, area_id)? {
                return Ok(SpellCastResult::Success);
            }
        }
        return Ok(SpellCastResult::IncorrectArea);
    }

    let battleground = hub.player_battleground_state_snapshot_like_cpp();
    let in_battleground = battleground
        .as_ref()
        .is_some_and(|state| state.battleground_instance_id_like_cpp().is_some());
    match spell_id {
        23_333 | 23_335 => {
            return Ok(if map_id == 489 && in_battleground {
                SpellCastResult::Success
            } else {
                SpellCastResult::RequiresArea
            });
        }
        2_584 | 42_792 | 43_681 | 44_535 => {
            let Some(entry) = map_entry() else {
                return Ok(SpellCastResult::IncorrectArea);
            };
            return Ok(
                if zone_id == AREA_WINTERGRASP_LIKE_CPP
                    || (entry.is_battleground() && in_battleground)
                {
                    SpellCastResult::Success
                } else {
                    SpellCastResult::RequiresArea
                },
            );
        }
        44_521 => {
            let Some(entry) = map_entry() else {
                return Ok(SpellCastResult::IncorrectArea);
            };
            if !entry.is_battleground() {
                return Ok(SpellCastResult::RequiresArea);
            }
            return Ok(
                if battleground.as_ref().is_some_and(|state| {
                    state.battleground_status_like_cpp() == Some(STATUS_WAIT_JOIN_LIKE_CPP)
                }) {
                    SpellCastResult::Success
                } else {
                    SpellCastResult::RequiresArea
                },
            );
        }
        32_724 | 32_725 | 35_774 | 35_775 => {
            let Some(entry) = map_entry() else {
                return Ok(SpellCastResult::IncorrectArea);
            };
            return Ok(if entry.is_battle_arena() && in_battleground {
                SpellCastResult::Success
            } else {
                SpellCastResult::RequiresArea
            });
        }
        32_727 => {
            let Some(entry) = map_entry() else {
                return Ok(SpellCastResult::IncorrectArea);
            };
            if !entry.is_battle_arena() {
                return Ok(SpellCastResult::RequiresArea);
            }
            return Ok(
                if battleground.as_ref().is_some_and(|state| {
                    state.battleground_status_like_cpp() == Some(STATUS_WAIT_JOIN_LIKE_CPP)
                }) {
                    SpellCastResult::Success
                } else {
                    SpellCastResult::RequiresArea
                },
            );
        }
        _ => {}
    }

    for effect in spell_info
        .effects()
        .iter()
        .filter(|effect| effect.is_aura_like_cpp())
    {
        let mount_type_id = if effect.is_mod_shapeshift_aura_like_cpp() {
            hub.catalogs
                .spell_catalogs
                .spell_shapeshift_form_store
                .as_ref()
                .and_then(|store| {
                    u32::try_from(effect.effect_misc_value_1)
                        .ok()
                        .and_then(|form_id| store.get(form_id))
                })
                .map_or(0, |form| i32::from(form.mount_type_id))
        } else if effect.is_mounted_aura_like_cpp() {
            hub.catalogs
                .mount_store
                .as_ref()
                .and_then(|store| store.get_by_source_spell_id_like_cpp(spell_id))
                .map_or(effect.effect_misc_value_2, |mount| {
                    i32::from(mount.mount_type_id)
                })
        } else {
            continue;
        };
        let Ok(mount_type_id) = u16::try_from(mount_type_id) else {
            return Ok(SpellCastResult::NotHere);
        };
        if mount_type_id == 0 {
            continue;
        }
        let (is_submerged, is_in_water) = hub
            .represented_player_mount_liquid_state_like_cpp()
            .ok_or("CheckLocation mount liquid authority is unavailable")?;
        let riding_skill = hub
            .resolved_player_skill_value_like_cpp(SKILL_RIDING_LIKE_CPP)
            .ok_or("CheckLocation riding skill authority is unavailable")?;
        let restriction_effects = hub
            .player_aura_subsystem_snapshot_like_cpp()
            .map(|auras| {
                wow_world_core::session::player_aura_effects_full_by_spell_aura_type_like_cpp(
                    auras.runtime_applications_like_cpp(),
                    &spell_store,
                    SPELL_AURA_MOUNT_RESTRICTIONS_LIKE_CPP,
                )
            })
            .ok_or("CheckLocation aura authority is unavailable")?;
        let mount_restriction_flags = (!restriction_effects.is_empty()).then(|| {
            restriction_effects
                .iter()
                .fold(0_i32, |flags, effect| flags | effect.misc_value) as u8
        });
        if wow_world_spell::represented_mount_capability_selection_for_type_like_cpp(
            host,
            mount_type_id,
            u32::from(riding_skill),
            mount_restriction_flags,
            is_submerged,
            is_in_water,
        )
        .is_err()
        {
            return Ok(SpellCastResult::NotHere);
        }
    }

    Ok(SpellCastResult::Success)
}

pub(super) fn remove_location_limited_auras_like_cpp<H>(
    host: &mut H,
    map_id: u32,
    zone_id: u32,
    area_id: u32,
) -> Result<(), &'static str>
where
    H: QuestSessionHostLikeCpp + AuraHostLikeCpp,
{
    let (spell_store, auras) = {
        let hub = host.hub_ref();
        let spell_store = hub
            .catalogs
            .spell_catalogs
            .spell_store
            .clone()
            .ok_or("Area aura spell catalog is unavailable")?;
        let auras = hub
            .player_aura_subsystem_snapshot_like_cpp()
            .ok_or("Area aura authority is unavailable")?
            .runtime_applications_like_cpp()
            .values()
            .map(|aura| (aura.slot, aura.spell_id))
            .collect::<Vec<_>>();
        (spell_store, auras)
    };

    for (slot, spell_id) in auras {
        let spell_info = spell_store
            .get(spell_id)
            .ok_or("Area aura SpellInfo is unavailable")?;
        if check_location_like_cpp(host, spell_info, map_id, zone_id, area_id)?
            != SpellCastResult::Success
        {
            host.remove_aura(slot)?;
        }
    }
    Ok(())
}
