// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for creature- and pet-owned `UnitAura` area auras
//! (`UnitAura::FillTargetMap` / `Aura::UpdateTargetMap`, `SpellAuras.cpp:619-735, 2493-2601`,
//! Wave P2.191 / `#48` — Raid Boss Area Auras, Pet Area Auras, and Passive Shaman Totems).

use std::collections::HashMap;

use wow_constants::UnitState;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::{attributes, spell_effect_types};
use wow_entities::{
    AppliedAuraRef, AuraSubsystem, OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp,
    PhaseShift, UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP, Unit,
};
use wow_map::{Map, MapManager};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_entities::creature_aggro_contracts::CreatureAggroConfigLikeCpp;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_pending_casts::apply_smart_cast_aura_to_unit_state_like_cpp;

const AREA_AURA_BROADCAST_RANGE_LIKE_CPP: f32 = 100.0;

pub(crate) struct AreaAuraBroadcastLikeCpp {
    pub(crate) map_id: u16,
    pub(crate) instance_id: u32,
    pub(crate) origin: Position,
    pub(crate) phase: PhaseShift,
    pub(crate) direct_player: Option<ObjectGuid>,
    pub(crate) bytes: Vec<u8>,
}

/// Register a creature-cast spell's unit area aura effects (`SPELL_EFFECT_APPLY_AREA_AURA_*`
/// and `SPELL_EFFECT_APPLY_AURA_ON_PET`) onto the owning creature's canonical `AuraSubsystem`
/// (`Spell.cpp:3201-3220`, `SpellAuras.cpp:619`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn register_creature_owned_unit_area_aura_like_cpp(
    manager: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    owner_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_id: i32,
    difficulty_id: u8,
    spell_visual_id: u32,
    duration_ms: i32,
    attributes: [u32; 15],
    effective_spell: &wow_data::SpellInfo,
    config: &CreatureAggroConfigLikeCpp,
) -> bool {
    let spell_store = config.spell_store.as_deref();
    let radius_store = config.spell_radius_store.as_deref();
    let mut area_effects = Vec::new();
    for eff in effective_spell.effects() {
        if !spell_effect_types::is_unit_area_aura_effect_like_cpp(eff.effect) {
            continue;
        }
        let r_idx_2 = spell_store.map_or(0, |s| {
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
    let disable_while_dead = (attributes[7] & attributes::SPELL_ATTR7_DISABLE_AURA_WHILE_DEAD) != 0;
    let death_persistent = (attributes[3] & 0x0010_0000) != 0
        || (attributes[0] & attributes::SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD) != 0;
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
        effects: area_effects,
        applied_targets: Vec::new(),
    };
    let Some(managed) = manager.find_map_mut(u32::from(map_id), instance_id) else {
        return false;
    };
    if owner_guid.is_creature()
        && let Some(creature) = managed.map_mut().get_typed_creature_mut(owner_guid)
    {
        let _ = creature
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_owned_unit_area_aura_like_cpp(owned);
        return true;
    }
    if owner_guid.is_pet()
        && let Some(pet) = managed.map_mut().get_typed_pet_mut(owner_guid)
    {
        let _ = pet
            .creature_mut()
            .unit_mut()
            .subsystems_mut()
            .auras
            .register_owned_unit_area_aura_like_cpp(owned);
        return true;
    }
    false
}

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances all creature- and pet-owned `UnitAura` area auras on every map by `diff_ms` and
/// delivers resulting `SMSG_AURA_UPDATE` packets strictly outside `MapManager`.
pub fn tick_creature_owned_unit_area_auras_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
) -> usize {
    tick_creature_owned_unit_area_auras_with_factions_like_cpp(
        catalogs,
        None,
        manager,
        registry,
        group_for_player,
        diff_ms,
    )
}

/// Deterministic sibling taking an optional `FactionTemplateStore` for faction-accurate
/// `APPLY_AREA_AURA_FRIEND` / `APPLY_AREA_AURA_ENEMY` checks.
pub fn tick_creature_owned_unit_area_auras_with_factions_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    faction_templates: Option<&FactionTemplateStore>,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
) -> usize {
    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let spell_store = catalogs.spell_store.as_deref();
    let diff_store = catalogs.difficulty_store.as_deref();
    let recipients = registry.creature_text_recipients(group_for_player);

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
                if r.is_in_world
                    && r.map_id == map_id
                    && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                }
            }

            let mut owner_guids: Vec<ObjectGuid> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(|g| {
                    g.is_creature()
                        && map.get_typed_creature(*g).is_some_and(|c| {
                            !c.unit()
                                .subsystems()
                                .auras
                                .owned_unit_area_auras_like_cpp()
                                .is_empty()
                        })
                })
                .collect();
            owner_guids.sort_by_key(ObjectGuid::to_raw_bytes);
            for pet_guid in map.typed_pet_guids_like_cpp() {
                if map.get_typed_pet(pet_guid).is_some_and(|p| {
                    !p.creature()
                        .unit()
                        .subsystems()
                        .auras
                        .owned_unit_area_auras_like_cpp()
                        .is_empty()
                }) {
                    owner_guids.push(pet_guid);
                }
            }

            for owner_guid in owner_guids {
                reconcile_non_player_owner_area_auras_on_map_like_cpp(
                    map,
                    map_id,
                    instance_id,
                    owner_guid,
                    diff_ms,
                    spell_store,
                    diff_store,
                    faction_templates,
                    group_for_player,
                    &mut broadcasts,
                );
            }
        });
    }

    deliver_area_aura_broadcasts_like_cpp(&broadcasts, &recipients, &recipient_phases, registry)
}

#[allow(clippy::too_many_arguments)]
fn reconcile_non_player_owner_area_auras_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    owner_guid: ObjectGuid,
    diff_ms: u32,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let diff_i32 = diff_ms.min(i32::MAX as u32) as i32;
    let (
        owner_alive,
        owner_in_world,
        owner_isolated,
        owner_pos,
        owner_phase,
        owner_faction,
        owner_level,
        master_guid,
        owner_pet_guid,
    ) = {
        let Some(unit) = unit_ref_on_map(map, owner_guid) else {
            return;
        };
        let master = if owner_guid.is_pet() {
            map.get_typed_pet(owner_guid).map(|p| p.owner_guid())
        } else {
            unit.subsystems()
                .control
                .charmer_or_owner_guid()
                .or_else(|| {
                    map.get_typed_creature(owner_guid)
                        .and_then(|c| c.temp_summon_state_like_cpp().map(|s| s.summoner_guid))
                        .filter(|g| !g.is_empty())
                })
        };
        let pet = {
            let g = unit.subsystems().control.pet_guid();
            (!g.is_empty()).then_some(g)
        };
        (
            unit.is_alive(),
            unit.world().object().is_in_world(),
            unit.has_unit_state(UnitState::ISOLATED.bits()),
            unit.world().position(),
            unit.world().phase_shift().clone(),
            u32::try_from(unit.data().faction_template).unwrap_or(0),
            unit.data().level.clamp(1, i32::from(u16::MAX)) as u16,
            master,
            pet,
        )
    };

    // 1. Advance timers and remove expired / dead non-persistent owned area auras.
    let mut expired_strips: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = Vec::new();
    let mut due_auras: Vec<OwnedUnitAreaAuraLikeCpp> = Vec::new();
    if let Some(unit) = unit_mut_on_map(map, owner_guid) {
        let list = unit
            .subsystems_mut()
            .auras
            .owned_unit_area_auras_mut_like_cpp();
        let mut idx = 0;
        while idx < list.len() {
            let dead_drop = !owner_alive && !list[idx].death_persistent;
            let mut expired = dead_drop;
            if !expired && let Some(rem) = list[idx].remaining_ms.as_mut() {
                *rem = rem.saturating_sub(diff_i32);
                if *rem <= 0 {
                    expired = true;
                }
            }
            if expired {
                let removed = list.remove(idx);
                if !removed.applied_targets.is_empty() {
                    expired_strips.push((
                        removed.spell_id,
                        removed.caster_guid,
                        removed
                            .applied_targets
                            .into_iter()
                            .map(|(g, _)| g)
                            .collect(),
                    ));
                }
                continue;
            }
            if list[idx].update_target_map_timer_ms <= diff_ms {
                list[idx].update_target_map_timer_ms = UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP;
                due_auras.push(list[idx].clone());
            } else {
                list[idx].update_target_map_timer_ms =
                    list[idx].update_target_map_timer_ms.saturating_sub(diff_ms);
            }
            idx += 1;
        }
    }

    for (spell_id, caster_guid, targets) in expired_strips {
        for target_guid in targets {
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

    if due_auras.is_empty() {
        return;
    }

    let owner_group = master_guid
        .filter(|g| g.is_player())
        .and_then(group_for_player);
    let pet_guids = map.typed_pet_guids_like_cpp();

    for aura in due_auras {
        let mut desired: HashMap<ObjectGuid, u32> = HashMap::new();
        if owner_in_world && !owner_isolated && !(aura.disable_while_dead && !owner_alive) {
            for eff in &aura.effects {
                let Some(bit) = 1u32.checked_shl(eff.effect_index) else {
                    continue;
                };
                match eff.effect_type {
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PARTY_NONRANDOM
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_RAID => {
                        if owner_alive {
                            *desired.entry(owner_guid).or_insert(0) |= bit;
                        }
                        for cand_guid in
                            map.collect_alive_units_in_radius_like_cpp(owner_pos, eff.radius)
                        {
                            if !cand_guid.is_player() {
                                continue;
                            }
                            let matches_party = master_guid == Some(cand_guid)
                                || (owner_group.is_some()
                                    && group_for_player(cand_guid) == owner_group);
                            if !matches_party {
                                continue;
                            }
                            if let Some(p) = map.get_typed_player(cand_guid)
                                && p.unit().world().phase_shift().can_see(&owner_phase)
                                && within_radius(owner_pos, eff.radius, p.unit())
                            {
                                *desired.entry(cand_guid).or_insert(0) |= bit;
                            }
                        }
                        for &pg in &pet_guids {
                            let Some(pet) = map.get_typed_pet(pg) else {
                                continue;
                            };
                            let po = pet.owner_guid();
                            let matches_party = master_guid == Some(po)
                                || (owner_group.is_some() && group_for_player(po) == owner_group);
                            let pu = pet.creature().unit();
                            if matches_party
                                && pu.is_alive()
                                && pu.world().object().is_in_world()
                                && pu.world().phase_shift().can_see(&owner_phase)
                                && within_radius(owner_pos, eff.radius, pu)
                            {
                                *desired.entry(pg).or_insert(0) |= bit;
                            }
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_FRIEND
                    | spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY => {
                        let want_enemy = eff.effect_type
                            == spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_ENEMY;
                        if !want_enemy && owner_alive {
                            *desired.entry(owner_guid).or_insert(0) |= bit;
                        }
                        for cand_guid in
                            map.collect_alive_units_in_radius_like_cpp(owner_pos, eff.radius)
                        {
                            if cand_guid == owner_guid {
                                continue;
                            }
                            let Some(cu) = unit_ref_on_map(map, cand_guid) else {
                                continue;
                            };
                            if !cu.world().phase_shift().can_see(&owner_phase)
                                || !within_radius(owner_pos, eff.radius, cu)
                            {
                                continue;
                            }
                            let hostile = units_are_hostile_like_cpp(
                                owner_faction,
                                u32::try_from(cu.data().faction_template).unwrap_or(0),
                                faction_templates,
                            );
                            if hostile == want_enemy {
                                *desired.entry(cand_guid).or_insert(0) |= bit;
                            }
                        }
                        for &pg in &pet_guids {
                            if pg == owner_guid {
                                continue;
                            }
                            let Some(pet) = map.get_typed_pet(pg) else {
                                continue;
                            };
                            let pu = pet.creature().unit();
                            if !pu.is_alive()
                                || !pu.world().object().is_in_world()
                                || !pu.world().phase_shift().can_see(&owner_phase)
                                || !within_radius(owner_pos, eff.radius, pu)
                            {
                                continue;
                            }
                            let hostile = units_are_hostile_like_cpp(
                                owner_faction,
                                u32::try_from(pu.data().faction_template).unwrap_or(0),
                                faction_templates,
                            );
                            if hostile == want_enemy {
                                *desired.entry(pg).or_insert(0) |= bit;
                            }
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_PET => {
                        if owner_alive {
                            *desired.entry(owner_guid).or_insert(0) |= bit;
                        }
                        if let Some(mg) = master_guid
                            && let Some(mu) = unit_ref_on_map(map, mg)
                            && mu.is_alive()
                            && mu.world().object().is_in_world()
                            && mu.world().phase_shift().can_see(&owner_phase)
                            && within_radius(owner_pos, eff.radius, mu)
                        {
                            *desired.entry(mg).or_insert(0) |= bit;
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_OWNER => {
                        if let Some(mg) = master_guid
                            && let Some(mu) = unit_ref_on_map(map, mg)
                            && mu.is_alive()
                            && mu.world().object().is_in_world()
                            && mu.world().phase_shift().can_see(&owner_phase)
                            && within_radius(owner_pos, eff.radius, mu)
                        {
                            *desired.entry(mg).or_insert(0) |= bit;
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA_ON_PET => {
                        if let Some(pg) = owner_pet_guid
                            && let Some(pet) = map.get_typed_pet(pg)
                            && pet.creature().unit().is_alive()
                            && pet.creature().unit().world().object().is_in_world()
                            && pet
                                .creature()
                                .unit()
                                .world()
                                .phase_shift()
                                .can_see(&owner_phase)
                        {
                            *desired.entry(pg).or_insert(0) |= bit;
                        }
                    }
                    spell_effect_types::SPELL_EFFECT_APPLY_AREA_AURA_SUMMONS => {
                        if owner_alive {
                            *desired.entry(owner_guid).or_insert(0) |= bit;
                        }
                        let summon_owner = master_guid.unwrap_or(owner_guid);
                        for cand_guid in
                            map.collect_alive_units_in_radius_like_cpp(owner_pos, eff.radius)
                        {
                            if !cand_guid.is_creature() {
                                continue;
                            }
                            let Some(c) = map.get_typed_creature(cand_guid) else {
                                continue;
                            };
                            let s = c.temp_summon_state_like_cpp().map(|st| st.summoner_guid);
                            if (s == Some(summon_owner)
                                || c.unit().subsystems().control.owner_guid == Some(summon_owner))
                                && c.unit().world().phase_shift().can_see(&owner_phase)
                                && within_radius(owner_pos, eff.radius, c.unit())
                            {
                                *desired.entry(cand_guid).or_insert(0) |= bit;
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let prev_map: HashMap<ObjectGuid, u32> = aura.applied_targets.iter().copied().collect();
        for &(prev_guid, prev_mask) in &aura.applied_targets {
            if desired.get(&prev_guid) != Some(&prev_mask) {
                strip_target_area_aura_on_map_like_cpp(
                    map,
                    map_id,
                    instance_id,
                    prev_guid,
                    aura.spell_id,
                    aura.caster_guid,
                    spell_store,
                    diff_store,
                    broadcasts,
                );
            }
        }

        let mut new_applied: Vec<(ObjectGuid, u32)> = aura
            .applied_targets
            .iter()
            .copied()
            .filter(|(g, m)| desired.get(g) == Some(m))
            .collect();

        let is_positive = spell_store
            .and_then(|s| s.get(aura.spell_id))
            .map(wow_data::represented_spell_is_positive_like_cpp)
            .unwrap_or(true);
        let apply_dur = aura.remaining_ms.unwrap_or(-1);
        let mut sorted: Vec<(ObjectGuid, u32)> = desired.into_iter().collect();
        sorted.sort_by_key(|(g, _)| g.to_raw_bytes());

        for (target_guid, effect_mask) in sorted {
            if effect_mask == 0 || prev_map.get(&target_guid) == Some(&effect_mask) {
                continue;
            }
            let Some(target_unit) = unit_mut_on_map(map, target_guid) else {
                continue;
            };
            // C++ `Aura::UpdateTargetMap` (`SpellAuras.cpp:693-708`): `target != owner` non-stack guard.
            if target_guid != owner_guid
                && unit_has_competing_aura_like_cpp(
                    &target_unit.subsystems().auras,
                    aura.spell_id,
                    aura.caster_guid,
                )
            {
                continue;
            }
            let eff_tuples: Vec<(u32, i32, i32, i32)> = aura
                .effects
                .iter()
                .filter(|e| e.effect_index < 32 && (effect_mask & (1u32 << e.effect_index)) != 0)
                .map(|e| (e.effect_index, e.aura_type, e.amount, e.misc_value_1))
                .collect();
            let applied = apply_smart_cast_aura_to_unit_state_like_cpp(
                &mut target_unit.subsystems_mut().auras,
                aura.caster_guid,
                target_guid,
                aura.cast_id,
                aura.spell_id,
                aura.difficulty_id,
                owner_level,
                apply_dur,
                is_positive,
                &eff_tuples,
            );
            if let Some(applied) = applied {
                if !target_guid.is_player()
                    && let Ok(spell_u32) = u32::try_from(aura.spell_id)
                {
                    let aura_ref = wow_entities::AuraRef::new(spell_u32, aura.caster_guid);
                    let auras = &mut target_unit.subsystems_mut().auras;
                    auras.set_loaded_aura_state_like_cpp(
                        aura_ref,
                        wow_entities::LoadedAuraStateLikeCpp::new(apply_dur, apply_dur, 0, 1, 0),
                    );
                    auras.set_visible_with_application_like_cpp(
                        applied.slot,
                        aura_ref,
                        wow_entities::VisibleAuraApplicationLikeCpp::new(0, Vec::new()),
                    );
                }
                wow_world_spell::sync_unit_cc_flags_and_states_from_auras_like_cpp(
                    target_unit,
                    spell_store,
                    diff_store,
                    aura.difficulty_id,
                );
                let pos = target_unit.world().position();
                let phase = target_unit.world().phase_shift().clone();
                let pkt = AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![AuraInfoLikeCpp {
                        slot: applied.slot,
                        aura_data: Some(AuraDataInfoLikeCpp {
                            cast_id: aura.cast_id,
                            spell_id: aura.spell_id,
                            spell_visual_id: aura.spell_visual_id.min(i32::MAX as u32) as i32,
                            flags: applied.aura_flags,
                            active_flags: applied.effect_mask,
                            cast_level: owner_level,
                            applications: 1,
                            caster_guid: aura.caster_guid,
                            duration_ms: (apply_dur > 0).then_some(apply_dur),
                            remaining_ms: (apply_dur > 0).then_some(apply_dur),
                            points: applied.points,
                        }),
                    }],
                };
                broadcasts.push(AreaAuraBroadcastLikeCpp {
                    map_id,
                    instance_id,
                    origin: pos,
                    phase,
                    direct_player: target_guid.is_player().then_some(target_guid),
                    bytes: pkt.to_bytes(),
                });
                new_applied.push((target_guid, effect_mask));
            }
        }

        if let Some(unit) = unit_mut_on_map(map, owner_guid)
            && let Some(slot) = unit
                .subsystems_mut()
                .auras
                .owned_unit_area_auras_mut_like_cpp()
                .iter_mut()
                .find(|a| a.spell_id == aura.spell_id && a.caster_guid == aura.caster_guid)
        {
            slot.applied_targets = new_applied;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn strip_target_area_aura_on_map_like_cpp(
    map: &mut Map,
    map_id: u16,
    instance_id: u32,
    target_guid: ObjectGuid,
    spell_id: i32,
    caster_guid: ObjectGuid,
    spell_store: Option<&wow_data::SpellStore>,
    diff_store: Option<&wow_data::DifficultyStore>,
    broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let Some(unit) = unit_mut_on_map(map, target_guid) else {
        return;
    };
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    let auras = &mut unit.subsystems_mut().auras;
    let slot = auras
        .runtime_applications_like_cpp()
        .values()
        .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
        .map(|a| a.slot)
        .or_else(|| {
            auras
                .visible_auras
                .iter()
                .find(|(_, r)| r.spell_id == spell_u32 && r.caster_guid == caster_guid)
                .map(|(&s, _)| s)
        });
    let Some(slot) = slot else {
        return;
    };
    let matching: Vec<AppliedAuraRef> = auras
        .applied_auras
        .iter()
        .copied()
        .filter(|a| a.spell_id == spell_u32 && a.caster_guid == caster_guid)
        .collect();
    for applied in matching {
        let _ = auras.unapply_aura(applied, 0);
    }
    let _ = auras.clear_visible(slot);
    let _ = auras.remove_runtime_application_like_cpp(slot);
    wow_world_spell::sync_unit_cc_flags_and_states_from_auras_like_cpp(
        unit,
        spell_store,
        diff_store,
        0,
    );
    let pos = unit.world().position();
    let phase = unit.world().phase_shift().clone();
    let pkt = AuraUpdate {
        unit_guid: target_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot,
            aura_data: None,
        }],
    };
    broadcasts.push(AreaAuraBroadcastLikeCpp {
        map_id,
        instance_id,
        origin: pos,
        phase,
        direct_player: target_guid.is_player().then_some(target_guid),
        bytes: pkt.to_bytes(),
    });
}

pub(crate) fn deliver_area_aura_broadcasts_like_cpp(
    broadcasts: &[AreaAuraBroadcastLikeCpp],
    recipients: &[wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp],
    recipient_phases: &HashMap<ObjectGuid, PhaseShift>,
    registry: &PlayerRegistry,
) -> usize {
    if broadcasts.is_empty() {
        return 0;
    }
    let mut delivered = 0usize;
    let range_sq = AREA_AURA_BROADCAST_RANGE_LIKE_CPP * AREA_AURA_BROADCAST_RANGE_LIKE_CPP;
    for b in broadcasts {
        let mut sent_direct = false;
        for r in recipients {
            if !r.is_in_world || r.map_id != b.map_id || r.instance_id != b.instance_id {
                continue;
            }
            let is_direct = b.direct_player == Some(r.guid);
            if !is_direct {
                let dx = r.position.x - b.origin.x;
                let dy = r.position.y - b.origin.y;
                let same_phase = recipient_phases
                    .get(&r.guid)
                    .is_some_and(|rp| rp.can_see(&b.phase));
                if dx * dx + dy * dy > range_sq || !same_phase {
                    continue;
                }
            }
            if registry
                .try_send_current_packet(r.registration, b.bytes.clone())
                .is_ok()
            {
                delivered += 1;
                if is_direct {
                    sent_direct = true;
                }
            }
        }
        if !sent_direct
            && let Some(direct_guid) = b.direct_player
            && registry.send_packet_to_online_player_like_cpp(direct_guid, b.bytes.clone())
        {
            delivered += 1;
        }
    }
    delivered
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

fn unit_mut_on_map<'a>(map: &'a mut Map, guid: ObjectGuid) -> Option<&'a mut Unit> {
    if guid.is_player() {
        map.get_typed_player_mut(guid).map(|p| p.unit_mut())
    } else if guid.is_pet() {
        map.get_typed_pet_mut(guid)
            .map(|p| p.creature_mut().unit_mut())
    } else if guid.is_creature() {
        map.get_typed_creature_mut(guid).map(|c| c.unit_mut())
    } else {
        None
    }
}

fn within_radius(origin: Position, radius: f32, target: &Unit) -> bool {
    let reach = target.data().bounding_radius.max(0.0);
    origin.distance(&target.world().position()) <= radius + reach
}

fn unit_has_competing_aura_like_cpp(
    auras: &AuraSubsystem,
    spell_id: i32,
    caster_guid: ObjectGuid,
) -> bool {
    let spell_u32 = u32::try_from(spell_id).unwrap_or(0);
    auras
        .runtime_applications_like_cpp()
        .values()
        .any(|a| a.spell_id == spell_id && a.caster_guid != caster_guid)
        || auras
            .visible_auras
            .values()
            .any(|r| r.spell_id == spell_u32 && r.caster_guid != caster_guid)
}

pub(crate) fn units_are_hostile_like_cpp(
    owner_faction: u32,
    target_faction: u32,
    faction_templates: Option<&FactionTemplateStore>,
) -> bool {
    if owner_faction == target_faction {
        return false;
    }
    if let Some(store) = faction_templates
        && let (Some(a), Some(b)) = (store.get(owner_faction), store.get(target_faction))
    {
        return a.is_hostile_to_like_cpp(b);
    }
    // Lightweight fallback without DB2 FactionTemplateStore: faction 14 (Monster) is hostile
    // to player/friendly factions (1, 2, 35, etc.), and differing non-35 factions are hostile.
    owner_faction != 35 && target_faction != 35
}
