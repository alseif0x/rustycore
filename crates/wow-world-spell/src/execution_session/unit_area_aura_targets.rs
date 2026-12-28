// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Target-collection helper (`UnitAura::FillTargetMap`, `SpellAuras.cpp:2493-2601`)
//! for player-owned unit area auras (`unit_area_aura_tick.rs`, Wave P2.191).

use std::collections::HashMap;

use wow_constants::UnitState;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{OwnedUnitAreaAuraLikeCpp, Unit};

use super::SpellExecutionHostLikeCpp;
use super::area_targets::{TargetCheckRelationLikeCpp, unit_matches_target_relation_like_cpp};

/// C++ `UnitAura::FillTargetMap` (`SpellAuras.cpp:2493-2601`) for a canonical player owner.
pub(super) fn fill_player_unit_area_aura_target_map_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    owner_guid: ObjectGuid,
    aura: &OwnedUnitAreaAuraLikeCpp,
    party_members: Option<&[ObjectGuid]>,
    raid_members: Option<&[ObjectGuid]>,
    faction_templates: Option<&wow_data::progression_rewards::FactionTemplateStore>,
) -> HashMap<ObjectGuid, u32> {
    let mut targets: HashMap<ObjectGuid, u32> = HashMap::new();
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return targets;
    };
    let Some(manager) = core
        .canonical_map_manager
        .as_ref()
        .and_then(|m| m.lock().ok())
    else {
        return targets;
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return targets;
    };
    let Some(map) = manager
        .find_map(key.map_id, key.instance_id)
        .map(|e| e.map())
    else {
        return targets;
    };
    let Some(owner_player) = map.get_typed_player(owner_guid) else {
        return targets;
    };
    let owner_unit = owner_player.unit();
    if aura.disable_while_dead && !owner_unit.is_alive() {
        return targets;
    }
    if !owner_unit.world().object().is_in_world() {
        return targets;
    }
    if owner_unit.has_unit_state(UnitState::ISOLATED.bits()) {
        return targets;
    }

    let owner_pos = owner_unit.world().position();
    let owner_world = owner_unit.world();
    let owner_pet_guid = {
        let g = owner_unit.subsystems().control.pet_guid();
        if !g.is_empty() {
            Some(g)
        } else {
            owner_player.gameplay_state().pet_guid
        }
    };
    let pet_guids = map.typed_pet_guids_like_cpp();

    for eff in &aura.effects {
        let Some(bit) = 1u32.checked_shl(eff.effect_index) else {
            continue;
        };
        match eff.effect_type {
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM => {
                collect_group_area_targets_like_cpp(
                    map,
                    owner_guid,
                    owner_unit,
                    owner_pos,
                    eff.radius,
                    party_members,
                    &pet_guids,
                    bit,
                    &mut targets,
                );
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID => {
                collect_group_area_targets_like_cpp(
                    map,
                    owner_guid,
                    owner_unit,
                    owner_pos,
                    eff.radius,
                    raid_members,
                    &pet_guids,
                    bit,
                    &mut targets,
                );
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
            | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY => {
                let relation =
                    if eff.effect_type == spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY {
                        TargetCheckRelationLikeCpp::Enemy
                    } else {
                        TargetCheckRelationLikeCpp::Ally
                    };
                if relation == TargetCheckRelationLikeCpp::Ally && owner_unit.is_alive() {
                    *targets.entry(owner_guid).or_insert(0) |= bit;
                }
                for cand_guid in map.collect_alive_units_in_radius_like_cpp(owner_pos, eff.radius) {
                    let (cand_unit, cand_player) = if cand_guid.is_player() {
                        let Some(p) = map.get_typed_player(cand_guid) else {
                            continue;
                        };
                        (p.unit(), Some(p))
                    } else if cand_guid.is_creature_or_vehicle() {
                        let Some(c) = map.get_typed_creature(cand_guid) else {
                            continue;
                        };
                        (c.unit(), None)
                    } else {
                        continue;
                    };
                    if !cand_unit.world().in_same_phase(owner_world) {
                        continue;
                    }
                    if !unit_within_area_radius_like_cpp(owner_pos, eff.radius, cand_unit) {
                        continue;
                    }
                    if unit_matches_target_relation_like_cpp(
                        owner_guid,
                        owner_unit,
                        Some(owner_player),
                        None,
                        cand_guid,
                        cand_unit,
                        cand_player,
                        relation,
                        raid_members,
                        faction_templates,
                    ) {
                        *targets.entry(cand_guid).or_insert(0) |= bit;
                    }
                }
                for &pet_guid in &pet_guids {
                    let Some(pet) = map.get_typed_pet(pet_guid) else {
                        continue;
                    };
                    let pet_unit = pet.creature().unit();
                    if !pet_unit.is_alive()
                        || !pet_unit.world().object().is_in_world()
                        || !pet_unit.world().in_same_phase(owner_world)
                        || !unit_within_area_radius_like_cpp(owner_pos, eff.radius, pet_unit)
                    {
                        continue;
                    }
                    let pet_owner = pet.owner_guid();
                    let friendly = pet_owner == owner_guid
                        || raid_members.is_some_and(|m| m.contains(&pet_owner))
                        || unit_matches_target_relation_like_cpp(
                            owner_guid,
                            owner_unit,
                            Some(owner_player),
                            None,
                            pet_guid,
                            pet_unit,
                            None,
                            TargetCheckRelationLikeCpp::Ally,
                            raid_members,
                            faction_templates,
                        );
                    let matches = match relation {
                        TargetCheckRelationLikeCpp::Ally => friendly,
                        TargetCheckRelationLikeCpp::Enemy => !friendly,
                        _ => false,
                    };
                    if matches {
                        *targets.entry(pet_guid).or_insert(0) |= bit;
                    }
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET => {
                if owner_unit.is_alive() {
                    *targets.entry(owner_guid).or_insert(0) |= bit;
                }
                if let Some(master_guid) = owner_unit.subsystems().control.charmer_or_owner_guid()
                    && unit_guid_in_range_and_phase_like_cpp(
                        map,
                        owner_world,
                        owner_pos,
                        eff.radius,
                        master_guid,
                    )
                {
                    *targets.entry(master_guid).or_insert(0) |= bit;
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER => {
                if let Some(master_guid) = owner_unit.subsystems().control.charmer_or_owner_guid()
                    && unit_guid_in_range_and_phase_like_cpp(
                        map,
                        owner_world,
                        owner_pos,
                        eff.radius,
                        master_guid,
                    )
                {
                    *targets.entry(master_guid).or_insert(0) |= bit;
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AURA_ON_PET => {
                // C++ `SpellAuras.cpp:2563-2567`: same-map pet, no distance cap.
                if let Some(pet_guid) = owner_pet_guid
                    && !pet_guid.is_empty()
                    && let Some(pet) = map.get_typed_pet(pet_guid)
                {
                    let pet_unit = pet.creature().unit();
                    if pet_unit.is_alive()
                        && pet_unit.world().object().is_in_world()
                        && pet_unit.world().in_same_phase(owner_world)
                    {
                        *targets.entry(pet_guid).or_insert(0) |= bit;
                    }
                }
            }
            spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS => {
                if owner_unit.is_alive() {
                    *targets.entry(owner_guid).or_insert(0) |= bit;
                }
                for cand_guid in map.collect_alive_units_in_radius_like_cpp(owner_pos, eff.radius) {
                    if !cand_guid.is_creature_or_vehicle() {
                        continue;
                    }
                    let Some(c) = map.get_typed_creature(cand_guid) else {
                        continue;
                    };
                    let summoner = c.temp_summon_state_like_cpp().map(|s| s.summoner_guid);
                    let ctrl_owner = c.unit().subsystems().control.owner_guid;
                    if (summoner == Some(owner_guid) || ctrl_owner == Some(owner_guid))
                        && c.unit().world().in_same_phase(owner_world)
                        && unit_within_area_radius_like_cpp(owner_pos, eff.radius, c.unit())
                    {
                        *targets.entry(cand_guid).or_insert(0) |= bit;
                    }
                }
                for &pet_guid in &pet_guids {
                    let Some(pet) = map.get_typed_pet(pet_guid) else {
                        continue;
                    };
                    let pet_unit = pet.creature().unit();
                    if pet.owner_guid() == owner_guid
                        && pet_unit.is_alive()
                        && pet_unit.world().object().is_in_world()
                        && pet_unit.world().in_same_phase(owner_world)
                        && unit_within_area_radius_like_cpp(owner_pos, eff.radius, pet_unit)
                    {
                        *targets.entry(pet_guid).or_insert(0) |= bit;
                    }
                }
            }
            _ => {}
        }
    }

    targets
}

#[allow(clippy::too_many_arguments)]
fn collect_group_area_targets_like_cpp<
    Terrain: wow_map::TerrainGridLoader,
    Lifecycle: wow_map::GridLifecycle,
>(
    map: &wow_map::Map<Terrain, Lifecycle>,
    owner_guid: ObjectGuid,
    owner_unit: &Unit,
    owner_pos: Position,
    radius: f32,
    allowed_members: Option<&[ObjectGuid]>,
    pet_guids: &[ObjectGuid],
    bit: u32,
    targets: &mut HashMap<ObjectGuid, u32>,
) {
    let owner_world = owner_unit.world();
    if owner_unit.is_alive() {
        *targets.entry(owner_guid).or_insert(0) |= bit;
    }
    let members: &[ObjectGuid] = allowed_members.unwrap_or(&[]);
    for &member_guid in members {
        if member_guid == owner_guid {
            continue;
        }
        let Some(member) = map.get_typed_player(member_guid) else {
            continue;
        };
        let member_unit = member.unit();
        if !member_unit.is_alive()
            || !member_unit.world().object().is_in_world()
            || !member_unit.world().in_same_phase(owner_world)
        {
            continue;
        }
        if unit_within_area_radius_like_cpp(owner_pos, radius, member_unit) {
            *targets.entry(member_guid).or_insert(0) |= bit;
        }
    }
    for &pet_guid in pet_guids {
        let Some(pet) = map.get_typed_pet(pet_guid) else {
            continue;
        };
        let pet_owner = pet.owner_guid();
        if pet_owner != owner_guid && !members.contains(&pet_owner) {
            continue;
        }
        let pet_unit = pet.creature().unit();
        if pet_unit.is_alive()
            && pet_unit.world().object().is_in_world()
            && pet_unit.world().in_same_phase(owner_world)
            && unit_within_area_radius_like_cpp(owner_pos, radius, pet_unit)
        {
            *targets.entry(pet_guid).or_insert(0) |= bit;
        }
    }
}

fn unit_within_area_radius_like_cpp(owner_pos: Position, radius: f32, target: &Unit) -> bool {
    let pos = target.world().position();
    let reach = target.data().bounding_radius.max(0.0);
    owner_pos.distance(&pos) <= radius + reach
}

fn unit_guid_in_range_and_phase_like_cpp<
    Terrain: wow_map::TerrainGridLoader,
    Lifecycle: wow_map::GridLifecycle,
>(
    map: &wow_map::Map<Terrain, Lifecycle>,
    owner_world: &wow_entities::WorldObject,
    owner_pos: Position,
    radius: f32,
    target_guid: ObjectGuid,
) -> bool {
    let unit = if target_guid.is_player() {
        map.get_typed_player(target_guid).map(|p| p.unit())
    } else if target_guid.is_pet() {
        map.get_typed_pet(target_guid).map(|p| p.creature().unit())
    } else if target_guid.is_creature_or_vehicle() {
        map.get_typed_creature(target_guid).map(|c| c.unit())
    } else {
        None
    };
    let Some(u) = unit else {
        return false;
    };
    u.is_alive()
        && u.world().object().is_in_world()
        && u.world().in_same_phase(owner_world)
        && unit_within_area_radius_like_cpp(owner_pos, radius, u)
}
