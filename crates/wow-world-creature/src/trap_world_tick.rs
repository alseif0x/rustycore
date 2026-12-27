// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for canonical `GAMEOBJECT_TYPE_TRAP` Hunter traps,
//! bombs, and dungeon/raid environmental traps (`GameObject::Update`,
//! `GameObject.cpp:1276-1669`, Wave P2.215 / `#48`).

use std::collections::{HashMap, HashSet};

use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::{SpellClassOptionsStore, SpellRadiusStore};
use wow_entities::{LootState, PhaseShift, Unit};
use wow_map::Map;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    SharedCanonicalMapManager, SmartCombatHookEventLikeCpp, game_time_ms_like_cpp,
    unix_now_ms_like_cpp,
};

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp, units_are_hostile_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::trap_spell_effects::{
    execute_trap_spell_like_cpp, tick_active_trap_dynobjs_on_map_like_cpp,
};

const BOMB_ARMING_DELAY_MS_LIKE_CPP: i64 = 10_000;
const DEFAULT_TRAP_COOLDOWN_SECS_LIKE_CPP: u32 = 4;
const RELATIVE_RESPAWN_SECS_THRESHOLD_LIKE_CPP: i64 = 86_400 * 365;

struct PendingTrapLootStateEvent {
    map_id: u16,
    instance_id: u32,
    go_guid: ObjectGuid,
    loot_state: u32,
    unit_guid: Option<ObjectGuid>,
}

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances all active canonical `GAMEOBJECT_TYPE_TRAP` objects and trap-owned
/// `DynamicObject` persistent area auras across all maps by `diff_ms`.
pub fn tick_live_traps_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    tick_live_traps_on_maps_with_stores_like_cpp(
        catalogs,
        None,
        None,
        None,
        manager,
        registry,
        group_for_player,
        diff_ms,
        None,
        None,
        dirty_maps,
    )
}

/// Deterministic sibling accepting optional store and clock overrides for tests.
#[allow(clippy::too_many_arguments)]
pub fn tick_live_traps_on_maps_with_stores_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    faction_templates: Option<&FactionTemplateStore>,
    spell_radius_store: Option<&SpellRadiusStore>,
    spell_class_options_store: Option<&SpellClassOptionsStore>,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    now_ms_override: Option<i64>,
    now_unix_override: Option<i64>,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let now_ms = now_ms_override.unwrap_or_else(|| i64::from(game_time_ms_like_cpp()));
    let now_unix = now_unix_override.unwrap_or_else(unix_now);
    let now_dr_ms = u64::try_from(now_ms).unwrap_or_else(|_| unix_now_ms_like_cpp());
    let diff_i32 = diff_ms.min(i32::MAX as u32) as i32;

    let spell_store = catalogs.spell_store.as_deref();
    let diff_store = catalogs.difficulty_store.as_deref();
    let duration_store = catalogs.spell_duration_store.as_deref();
    let summon_templates = catalogs.summon_templates.as_ref();

    let recipients = registry.creature_text_recipients(group_for_player);
    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let mut loot_state_events: Vec<PendingTrapLootStateEvent> = Vec::new();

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

            let mut scan_origins: Vec<Position> = Vec::new();
            for r in &recipients {
                if r.is_in_world
                    && r.map_id == map_id
                    && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                    scan_origins.push(p.unit().world().position());
                }
            }
            for guid in map.typed_combat_unit_guids_like_cpp() {
                if guid.is_player()
                    && !recipient_phases.contains_key(&guid)
                    && let Some(p) = map.get_typed_player(guid)
                    && p.unit().world().object().is_in_world()
                {
                    scan_origins.push(p.unit().world().position());
                }
            }

            let mut map_dirty = tick_active_trap_dynobjs_on_map_like_cpp(
                map,
                map_id,
                instance_id,
                diff_i32,
                spell_store,
                diff_store,
                faction_templates,
                group_for_player,
                &mut broadcasts,
            );

            if scan_origins.is_empty() {
                if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                    dirty_maps.push((map_id, instance_id));
                }
                return;
            }

            let vis_range = map.visibility_range();
            let mut trap_set: HashSet<ObjectGuid> = HashSet::new();
            for origin in &scan_origins {
                let nearby = map.nearby_cell_guids_like_cpp(origin.x, origin.y, vis_range);
                for go_guid in nearby.grid.gameobjects {
                    if map.get_typed_game_object(go_guid).is_some_and(|go| {
                        go.world().object().is_in_world()
                            && go.represented_trap_use_source_like_cpp().is_some()
                    }) {
                        trap_set.insert(go_guid);
                    }
                }
            }
            let mut trap_guids: Vec<ObjectGuid> = trap_set.into_iter().collect();
            trap_guids.sort_by_key(ObjectGuid::to_raw_bytes);

            for trap_guid in trap_guids {
                let Some((source, owner_guid, spawned_by_default, initial_loot_state, go_spell_id)) =
                    map.get_typed_game_object_mut(trap_guid).and_then(|go| {
                        let source = go.represented_trap_use_source_like_cpp()?;
                        if !go.spawned_by_default()
                            && go.respawn_time() > 0
                            && go.respawn_time() <= RELATIVE_RESPAWN_SECS_THRESHOLD_LIKE_CPP
                        {
                            go.set_respawn_time(now_unix.saturating_add(go.respawn_time()));
                        }
                        Some((
                            source,
                            go.owner_guid(),
                            go.spawned_by_default(),
                            go.loot_state(),
                            go.spell_id(),
                        ))
                    })
                else {
                    continue;
                };

                // A. `GO_JUST_DEACTIVATED` (`GameObject.cpp:1625-1669`).
                if initial_loot_state == LootState::JustDeactivated {
                    if !owner_guid.is_empty() || go_spell_id != 0 || !spawned_by_default {
                        despawn_trap_on_map_like_cpp(map, trap_guid, owner_guid);
                    } else if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                        go.set_loot_state(LootState::NotReady, None);
                        let delay = go.respawn_delay_time();
                        if delay > 0 {
                            go.set_respawn_time(now_unix.saturating_add(i64::from(delay)));
                        }
                    }
                    map_dirty = true;
                    continue;
                }

                // B. `GO_NOT_READY -> GO_READY` arming (`GameObject.cpp:1282-1296`, fallthrough).
                if initial_loot_state == LootState::NotReady {
                    let owner_in_combat =
                        !owner_guid.is_empty() && unit_is_in_combat_on_map(map, owner_guid);
                    if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                        if source.charges == 2 {
                            go.set_cooldown_time(
                                now_ms.saturating_add(BOMB_ARMING_DELAY_MS_LIKE_CPP),
                            );
                        } else if owner_in_combat && source.start_delay_secs > 0 {
                            go.set_cooldown_time(
                                now_ms.saturating_add(i64::from(source.start_delay_secs) * 1_000),
                            );
                        }
                        go.set_loot_state(LootState::Ready, None);
                    }
                    loot_state_events.push(PendingTrapLootStateEvent {
                        map_id,
                        instance_id,
                        go_guid: trap_guid,
                        loot_state: LootState::Ready as u32,
                        unit_guid: None,
                    });
                }

                // C. `GO_READY` expiry / owner-absent check + proximity trigger (`GameObject.cpp:1330-1451`).
                let Some((
                    mut loot_state,
                    respawn_time,
                    cooldown_time,
                    is_spawned,
                    trap_pos,
                    trap_phase,
                    trap_faction,
                    trap_level,
                )) = map.get_typed_game_object(trap_guid).map(|go| {
                    (
                        go.loot_state(),
                        go.respawn_time(),
                        go.cooldown_time(),
                        go.is_spawned_like_cpp(),
                        go.world().position(),
                        go.world().phase_shift().clone(),
                        go.data().faction_template.max(0) as u32,
                        go.data().level.max(0) as u32,
                    )
                })
                else {
                    continue;
                };

                if loot_state == LootState::Ready {
                    let expired =
                        !spawned_by_default && respawn_time > 0 && now_unix >= respawn_time;
                    let owner_gone = !spawned_by_default
                        && !owner_guid.is_empty()
                        && unit_ref_on_map(map, owner_guid)
                            .is_none_or(|u| !u.world().object().is_in_world());
                    if expired || owner_gone {
                        if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                            go.set_respawn_time(0);
                            go.set_loot_state(LootState::JustDeactivated, None);
                        }
                        loot_state_events.push(PendingTrapLootStateEvent {
                            map_id,
                            instance_id,
                            go_guid: trap_guid,
                            loot_state: LootState::JustDeactivated as u32,
                            unit_guid: None,
                        });
                        despawn_trap_on_map_like_cpp(map, trap_guid, owner_guid);
                        map_dirty = true;
                        continue;
                    }

                    if is_spawned && cooldown_time <= now_ms {
                        if source.charges == 2 {
                            if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                                go.set_loot_state(LootState::Activated, None);
                            }
                            loot_state = LootState::Activated;
                            loot_state_events.push(PendingTrapLootStateEvent {
                                map_id,
                                instance_id,
                                go_guid: trap_guid,
                                loot_state: LootState::Activated as u32,
                                unit_guid: None,
                            });
                        } else if source.radius > 0 {
                            let activation_radius = source.radius as f32 / 2.0;
                            let effective_faction =
                                resolve_trap_faction_like_cpp(map, owner_guid, trap_faction);
                            let target_guid = if !owner_guid.is_empty() || source.check_all_units {
                                select_trap_hostile_target_like_cpp(
                                    map,
                                    owner_guid,
                                    trap_pos,
                                    &trap_phase,
                                    effective_faction,
                                    activation_radius,
                                    source.ignore_totems,
                                    faction_templates,
                                    group_for_player,
                                )
                            } else {
                                select_trap_any_player_target_like_cpp(
                                    map,
                                    trap_pos,
                                    &trap_phase,
                                    activation_radius,
                                )
                            };
                            if let Some(target_guid) = target_guid {
                                if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                                    go.set_loot_state(LootState::Activated, Some(target_guid));
                                }
                                loot_state = LootState::Activated;
                                loot_state_events.push(PendingTrapLootStateEvent {
                                    map_id,
                                    instance_id,
                                    go_guid: trap_guid,
                                    loot_state: LootState::Activated as u32,
                                    unit_guid: Some(target_guid),
                                });
                            }
                        }
                    }
                }

                // D. `GO_ACTIVATED` spell execution + cooldown + state transition (`GameObject.cpp:1543-1569`).
                if loot_state == LootState::Activated {
                    let target_guid = map
                        .get_typed_game_object(trap_guid)
                        .map(|go| go.loot_state_unit_guid())
                        .unwrap_or(ObjectGuid::EMPTY);
                    let valid_activation = source.charges == 2
                        || (!target_guid.is_empty()
                            && unit_ref_on_map(map, target_guid).is_some_and(Unit::is_alive));
                    if valid_activation {
                        if source.spell_id != 0
                            && let Ok(spell_id) = i32::try_from(source.spell_id)
                        {
                            let effective_faction =
                                resolve_trap_faction_like_cpp(map, owner_guid, trap_faction);
                            let effective_level =
                                resolve_trap_level_like_cpp(map, owner_guid, trap_level);
                            if execute_trap_spell_like_cpp(
                                map,
                                map_id,
                                instance_id,
                                map_difficulty_id,
                                trap_guid,
                                owner_guid,
                                target_guid,
                                trap_pos,
                                &trap_phase,
                                effective_faction,
                                effective_level,
                                spell_id,
                                source,
                                now_ms,
                                now_unix,
                                now_dr_ms,
                                spell_store,
                                diff_store,
                                duration_store,
                                spell_radius_store,
                                spell_class_options_store,
                                faction_templates,
                                summon_templates,
                                group_for_player,
                                &mut broadcasts,
                            ) {
                                map_dirty = true;
                            }
                        }

                        let next_state = if source.charges == 2 {
                            LootState::JustDeactivated
                        } else {
                            let cd_secs = if source.cooldown_secs != 0 {
                                source.cooldown_secs
                            } else {
                                DEFAULT_TRAP_COOLDOWN_SECS_LIKE_CPP
                            };
                            if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                                go.set_cooldown_time(
                                    now_ms.saturating_add(i64::from(cd_secs) * 1_000),
                                );
                            }
                            if source.charges == 1 {
                                LootState::JustDeactivated
                            } else {
                                LootState::Ready
                            }
                        };
                        if let Some(go) = map.get_typed_game_object_mut(trap_guid) {
                            go.set_loot_state(next_state, None);
                        }
                        loot_state_events.push(PendingTrapLootStateEvent {
                            map_id,
                            instance_id,
                            go_guid: trap_guid,
                            loot_state: next_state as u32,
                            unit_guid: None,
                        });
                    }
                }
            }

            if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        });
    }

    let mut delivered = deliver_area_aura_broadcasts_like_cpp(
        &broadcasts,
        &recipients,
        &recipient_phases,
        registry,
    );

    // Dispatch `SmartGameObjectAI::OnLootStateChanged` strictly outside `MapManager`.
    for ev in loot_state_events {
        let summary = crate::smart_script_combat::dispatch_combat_smart_ai_like_cpp(
            ev.map_id,
            ev.instance_id,
            SmartCombatHookEventLikeCpp::GoLootStateChanged {
                go_guid: ev.go_guid,
                loot_state: ev.loot_state,
                unit_guid: ev.unit_guid,
            },
            catalogs,
            manager,
            registry,
            group_for_player,
        );
        delivered += summary.packets_delivered;
    }

    delivered
}

fn despawn_trap_on_map_like_cpp(map: &mut Map, trap_guid: ObjectGuid, owner_guid: ObjectGuid) {
    if !owner_guid.is_empty()
        && let Some(owner_unit) = unit_mut_on_map(map, owner_guid)
    {
        let _ = owner_unit
            .subsystems_mut()
            .control
            .clear_gameobject_slot_for_guid_like_cpp(trap_guid);
    }
    let _ = map.remove_from_map_like_cpp(trap_guid, true);
}

fn resolve_trap_faction_like_cpp(map: &Map, owner_guid: ObjectGuid, trap_faction: u32) -> u32 {
    if !owner_guid.is_empty()
        && let Some(owner) = unit_ref_on_map(map, owner_guid)
    {
        let f = u32::try_from(owner.data().faction_template).unwrap_or(0);
        if f != 0 {
            return f;
        }
    }
    trap_faction
}

fn resolve_trap_level_like_cpp(map: &Map, owner_guid: ObjectGuid, trap_level: u32) -> u8 {
    if !owner_guid.is_empty()
        && let Some(owner) = unit_ref_on_map(map, owner_guid)
    {
        return owner.data().level.clamp(1, i32::from(u8::MAX)) as u8;
    }
    trap_level.min(u32::from(u8::MAX)) as u8
}

fn unit_is_in_combat_on_map(map: &Map, guid: ObjectGuid) -> bool {
    unit_ref_on_map(map, guid).is_some_and(|u| {
        u.attacking().is_some()
            || UnitFlags::from_bits_truncate(u.data().flags).contains(UnitFlags::IN_COMBAT)
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn is_valid_hostile_trap_target_like_cpp(
    map: &Map,
    cand_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    owner_group: Option<ObjectGuid>,
    origin: Position,
    trap_phase: &PhaseShift,
    trap_faction: u32,
    max_radius: f32,
    ignore_totems: bool,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> Option<f32> {
    if cand_guid.is_empty() || cand_guid == owner_guid {
        return None;
    }
    if cand_guid.is_player() {
        let player = map.get_typed_player(cand_guid)?;
        if player.is_game_master_like_cpp() {
            return None;
        }
        if owner_group.is_some() && group_for_player(cand_guid) == owner_group {
            return None;
        }
    } else if cand_guid.is_creature() {
        let creature = map.get_typed_creature(cand_guid)?;
        if creature.is_in_evade_mode_like_cpp()
            || (ignore_totems && creature.is_totem_unit_type_like_cpp())
        {
            return None;
        }
        if !owner_guid.is_empty()
            && (creature.unit().subsystems().control.owner_guid == Some(owner_guid)
                || creature
                    .temp_summon_state_like_cpp()
                    .is_some_and(|s| s.summoner_guid == owner_guid))
        {
            return None;
        }
    } else if cand_guid.is_pet() {
        let pet = map.get_typed_pet(cand_guid)?;
        if !owner_guid.is_empty()
            && (pet.owner_guid() == owner_guid
                || (owner_group.is_some() && group_for_player(pet.owner_guid()) == owner_group))
        {
            return None;
        }
    } else {
        return None;
    }

    let unit = unit_ref_on_map(map, cand_guid)?;
    if !unit.is_alive() || !unit.world().object().is_in_world() {
        return None;
    }
    let flags = UnitFlags::from_bits_truncate(unit.data().flags);
    if flags
        .intersects(UnitFlags::NON_ATTACKABLE | UnitFlags::UNINTERACTIBLE | UnitFlags::IMMUNE_TO_PC)
    {
        return None;
    }
    if !unit.world().phase_shift().can_see(trap_phase) {
        return None;
    }
    let target_faction = u32::try_from(unit.data().faction_template).unwrap_or(0);
    if !units_are_hostile_like_cpp(trap_faction, target_faction, faction_templates) {
        return None;
    }
    let dist = origin.distance(&unit.world().position());
    let reach = unit.data().bounding_radius.max(0.0);
    (dist <= max_radius + reach).then_some(dist)
}

#[allow(clippy::too_many_arguments)]
fn select_trap_hostile_target_like_cpp(
    map: &Map,
    owner_guid: ObjectGuid,
    trap_pos: Position,
    trap_phase: &PhaseShift,
    trap_faction: u32,
    activation_radius: f32,
    ignore_totems: bool,
    faction_templates: Option<&FactionTemplateStore>,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> Option<ObjectGuid> {
    let owner_group = owner_guid
        .is_player()
        .then(|| group_for_player(owner_guid))
        .flatten();
    let mut candidates = map.collect_alive_units_in_radius_like_cpp(trap_pos, activation_radius);
    candidates.extend(map.typed_pet_guids_like_cpp());

    let mut best: Option<(f32, ObjectGuid)> = None;
    let skip_totems = ignore_totems || !owner_guid.is_empty();
    for cand in candidates {
        let Some(dist) = is_valid_hostile_trap_target_like_cpp(
            map,
            cand,
            owner_guid,
            owner_group,
            trap_pos,
            trap_phase,
            trap_faction,
            activation_radius,
            skip_totems,
            faction_templates,
            group_for_player,
        ) else {
            continue;
        };
        let replace = match best {
            None => true,
            Some((bd, bg)) => {
                dist < bd - 0.001
                    || ((dist - bd).abs() <= 0.001 && cand.to_raw_bytes() < bg.to_raw_bytes())
            }
        };
        if replace {
            best = Some((dist, cand));
        }
    }
    best.map(|(_, g)| g)
}

fn select_trap_any_player_target_like_cpp(
    map: &Map,
    trap_pos: Position,
    trap_phase: &PhaseShift,
    activation_radius: f32,
) -> Option<ObjectGuid> {
    let mut best: Option<(f32, ObjectGuid)> = None;
    for cand in map.collect_alive_units_in_radius_like_cpp(trap_pos, activation_radius) {
        if !cand.is_player() {
            continue;
        }
        let Some(player) = map.get_typed_player(cand) else {
            continue;
        };
        if player.is_game_master_like_cpp()
            || !player.unit().is_alive()
            || !player.unit().world().object().is_in_world()
            || !player.unit().world().phase_shift().can_see(trap_phase)
        {
            continue;
        }
        let dist = trap_pos.distance(&player.unit().world().position());
        if dist > activation_radius + player.unit().data().bounding_radius.max(0.0) {
            continue;
        }
        let replace = match best {
            None => true,
            Some((bd, bg)) => {
                dist < bd - 0.001
                    || ((dist - bd).abs() <= 0.001 && cand.to_raw_bytes() < bg.to_raw_bytes())
            }
        };
        if replace {
            best = Some((dist, cand));
        }
    }
    best.map(|(_, g)| g)
}

pub(crate) fn unit_ref_on_map<'a>(map: &'a Map, guid: ObjectGuid) -> Option<&'a Unit> {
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

pub(crate) fn unit_mut_on_map<'a>(map: &'a mut Map, guid: ObjectGuid) -> Option<&'a mut Unit> {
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
