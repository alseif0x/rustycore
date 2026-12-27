// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for canonical non-trap/non-bobber `GameObject::Update`
//! (`GameObject.cpp:1215-1695`, `2296-2320`, `1766-1772`, Wave P2.220 / `#48`).
//!
//! Handles `m_despawnDelay`, `GAMEOBJECT_TYPE_CHEST` restock & partial-loot restock,
//! `GAMEOBJECT_TYPE_DOOR` / `GAMEOBJECT_TYPE_BUTTON` timer auto-reset,
//! `GAMEOBJECT_TYPE_GOOBER` cooldown/`GO_FLAG_IN_USE`/delayed `m_unique_users` spell/reset,
//! `GAMEOBJECT_TYPE_FISHING_HOLE` respawn `MaxOpens`, `GetCharges()` expiry,
//! `CONNECTION_TYPE_REALM` `SMSG_GAME_OBJECT_DESPAWN` (`0x25C5`), `UpdateObject` VALUES
//! sync, `SmartGameObjectAI::OnLootStateChanged`, and `dirty_maps` visibility refresh
//! strictly outside `MapManager` locks.

use std::collections::HashMap;

use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types;
use wow_entities::{
    GAMEOBJECT_TYPE_BUTTON, GAMEOBJECT_TYPE_CHEST, GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING,
    GAMEOBJECT_TYPE_DOOR, GAMEOBJECT_TYPE_FISHING_HOLE, GAMEOBJECT_TYPE_FISHING_NODE,
    GAMEOBJECT_TYPE_GOOBER, GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT, GAMEOBJECT_TYPE_TRANSPORT,
    GAMEOBJECT_TYPE_TRAP, GO_FLAG_IN_USE, GO_FLAG_NODESPAWN, GameObjectUpdateStatusLikeCpp,
    GoState, LootState, PhaseShift,
};
use wow_map::{RespawnInfoLikeCpp, SpawnObjectType, compute_grid_coord};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate, GameObjectDespawn,
};
use wow_packet::packets::spell::{SpellCastVisual, SpellGoPkt, SpellTargetData};
use wow_world_core::entity_update_bridge::game_object_values_update_to_update_object;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    SharedCanonicalMapManager, SmartCombatHookEventLikeCpp, game_time_ms_like_cpp,
};

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_pending_casts::{
    apply_smart_cast_aura_to_unit_state_like_cpp, next_smart_cast_guid_like_cpp,
};

struct PendingGoDespawnBroadcast {
    map_id: u16,
    instance_id: u32,
    origin: Position,
    phase: PhaseShift,
    bytes: Vec<u8>,
}

struct PendingGoLootStateEvent {
    map_id: u16,
    instance_id: u32,
    go_guid: ObjectGuid,
    loot_state: u32,
}

struct PendingGooberUserCast {
    map_id: u16,
    instance_id: u32,
    user_guid: ObjectGuid,
    spell_id: u32,
}

fn is_handled_by_other_driver(go_type: u32) -> bool {
    matches!(
        go_type,
        GAMEOBJECT_TYPE_TRAP
            | GAMEOBJECT_TYPE_FISHING_NODE
            | GAMEOBJECT_TYPE_TRANSPORT
            | GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING
    ) || go_type == u32::from(GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT)
}

fn push_values_update_broadcast(
    go: &mut wow_entities::GameObject,
    go_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    instance_broadcasts: &mut Vec<AreaAuraBroadcastLikeCpp>,
) {
    let update = go.values_update();
    if let Some(pkt) = game_object_values_update_to_update_object(go_guid, map_id, &update) {
        instance_broadcasts.push(AreaAuraBroadcastLikeCpp {
            map_id,
            instance_id,
            origin: go.world().position(),
            phase: go.world().phase_shift().clone(),
            direct_player: None,
            bytes: pkt.to_bytes(),
        });
    }
    go.clear_game_object_data_changes();
}

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances all canonical non-trap/non-bobber GameObjects across all maps.
pub fn tick_live_gameobjects_on_maps_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    tick_live_gameobjects_on_maps_at_clock_like_cpp(
        catalogs,
        manager,
        registry,
        group_for_player,
        diff_ms,
        None,
        None,
        dirty_maps,
    )
}

/// Deterministic sibling accepting explicit `now_ms_override` and `now_unix_override` for tests.
#[allow(clippy::too_many_arguments)]
pub fn tick_live_gameobjects_on_maps_at_clock_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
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
    for key in wow_map::take_pending_corpse_decay_dirty_maps_like_cpp() {
        if !dirty_maps.contains(&key) {
            dirty_maps.push(key);
        }
    }
    let now_ms = now_ms_override.unwrap_or_else(|| i64::from(game_time_ms_like_cpp()));
    let now_unix = now_unix_override.unwrap_or_else(unix_now);
    let recipients = registry.creature_text_recipients(group_for_player);
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
    let mut instance_broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut realm_despawns: Vec<PendingGoDespawnBroadcast> = Vec::new();
    let mut loot_state_events: Vec<PendingGoLootStateEvent> = Vec::new();
    let mut goober_casts: Vec<PendingGooberUserCast> = Vec::new();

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

            let go_guids = map.typed_game_object_guids_like_cpp();
            if go_guids.is_empty() {
                return;
            }

            let mut map_dirty = false;
            for go_guid in go_guids {
                let Some((go_type, is_in_world, respawn_compat, respawn_time)) =
                    map.get_typed_game_object(go_guid).map(|go| {
                        (
                            go.data().type_id as u32,
                            go.world().object().is_in_world(),
                            go.respawn_compatibility_mode(),
                            go.respawn_time(),
                        )
                    })
                else {
                    continue;
                };
                if is_handled_by_other_driver(go_type) {
                    continue;
                }
                // Dormant records only tick while waiting for a compatibility-mode respawn.
                if !is_in_world && !(respawn_compat && respawn_time > 0) {
                    continue;
                }

                // 1. C++ `GameObject.cpp:1224-1233`: `m_despawnDelay` countdown.
                let despawn_expired = map.get_typed_game_object_mut(go_guid).is_some_and(|go| {
                    go.despawn_delay() > 0
                        && go.update_like_cpp(diff_ms).status
                            == GameObjectUpdateStatusLikeCpp::DespawnRequested
                });
                if despawn_expired {
                    let snapshot = map.get_typed_game_object_mut(go_guid).map(|go| {
                        let force_respawn = go.despawn_respawn_time();
                        let delay = if force_respawn > 0 {
                            force_respawn
                        } else {
                            go.respawn_delay_time()
                        };
                        let spawn_id = go.spawn_id();
                        let entry = go.world().object().entry();
                        let pos = go.world().position();
                        let phase = go.world().phase_shift().clone();
                        let compat = go.respawn_compatibility_mode();
                        let spawned_by_default = go.spawned_by_default();
                        go.set_loot_state(LootState::NotReady, None);
                        go.set_go_state(GoState::Ready);
                        let _ = go.restore_represented_baseline_flags_like_cpp();
                        (
                            delay,
                            spawn_id,
                            entry,
                            pos,
                            phase,
                            compat,
                            spawned_by_default,
                        )
                    });
                    if let Some((delay, spawn_id, entry, pos, phase, compat, spawned_by_default)) =
                        snapshot
                    {
                        realm_despawns.push(PendingGoDespawnBroadcast {
                            map_id,
                            instance_id,
                            origin: pos,
                            phase,
                            bytes: GameObjectDespawn {
                                object_guid: go_guid,
                            }
                            .to_bytes(),
                        });
                        if spawned_by_default && delay > 0 {
                            let next_respawn = now_unix.saturating_add(i64::from(delay));
                            if compat {
                                if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                                    go.set_respawn_time(next_respawn);
                                    go.world_mut().object_mut().remove_from_world();
                                }
                            } else {
                                if spawn_id != 0 {
                                    let grid = compute_grid_coord(pos.x, pos.y);
                                    let _ = map.add_respawn_info_like_cpp(RespawnInfoLikeCpp {
                                        object_type: SpawnObjectType::GameObject,
                                        spawn_id,
                                        entry,
                                        respawn_time: next_respawn,
                                        grid_id: grid.get_id(),
                                    });
                                }
                                let _ = map.remove_from_map_like_cpp(go_guid, true);
                            }
                        } else {
                            let pool_handled = compat
                                && spawn_id != 0
                                && catalogs
                                    .compat_go_pool_update_hook
                                    .as_deref()
                                    .is_some_and(|hook| hook(map, go_guid, true));
                            if !pool_handled {
                                let _ = map.remove_from_map_like_cpp(go_guid, true);
                            }
                        }
                        map_dirty = true;
                    }
                    continue;
                }

                // 2. C++ `GameObject.cpp:1278-1325`: `GO_NOT_READY` (fallthrough to `GO_READY`).
                let mut current_loot_state = match map.get_typed_game_object(go_guid) {
                    Some(go) => go.loot_state(),
                    None => continue,
                };
                if current_loot_state == LootState::NotReady {
                    if go_type == GAMEOBJECT_TYPE_CHEST {
                        let restock_time = map
                            .get_typed_game_object(go_guid)
                            .map_or(0, |go| go.restock_time());
                        if restock_time > now_unix {
                            continue;
                        }
                        if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                            go.set_restock_time_like_cpp(0);
                            go.set_loot_state(LootState::Ready, None);
                            go.clear_loot_like_cpp();
                        }
                        loot_state_events.push(PendingGoLootStateEvent {
                            map_id,
                            instance_id,
                            go_guid,
                            loot_state: LootState::Ready as u32,
                        });
                        map_dirty = true;
                        current_loot_state = LootState::Ready;
                    } else {
                        if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                            go.set_loot_state(LootState::Ready, None);
                        }
                        current_loot_state = LootState::Ready;
                    }
                }

                // 3. `GO_READY`, `GO_ACTIVATED`, `GO_JUST_DEACTIVATED`.
                match current_loot_state {
                    LootState::NotReady => {}
                    LootState::Ready => {
                        let mut became_just_deactivated = false;
                        let mut compat_respawn_ready_spawn_id: Option<u64> = None;
                        if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                            if go.respawn_compatibility_mode()
                                && go.respawn_time() > 0
                                && go.respawn_time() <= now_unix
                            {
                                go.set_respawn_time(0);
                                go.reset_use_times_like_cpp();
                                match go_type {
                                    GAMEOBJECT_TYPE_DOOR | GAMEOBJECT_TYPE_BUTTON => {
                                        if go.data().state != GoState::Ready as i8
                                            && go.reset_door_or_button_like_cpp()
                                        {
                                            push_values_update_broadcast(
                                                go,
                                                go_guid,
                                                map_id,
                                                instance_id,
                                                &mut instance_broadcasts,
                                            );
                                            became_just_deactivated = true;
                                        }
                                    }
                                    GAMEOBJECT_TYPE_FISHING_HOLE => {
                                        let seed = (now_unix as u64)
                                            .wrapping_add(go_guid.counter() as u64);
                                        let _ = go.roll_fishing_hole_max_opens_like_cpp(seed);
                                    }
                                    _ => {}
                                }
                                if !go.spawned_by_default() {
                                    go.set_loot_state(LootState::JustDeactivated, None);
                                    loot_state_events.push(PendingGoLootStateEvent {
                                        map_id,
                                        instance_id,
                                        go_guid,
                                        loot_state: LootState::JustDeactivated as u32,
                                    });
                                    became_just_deactivated = true;
                                } else {
                                    compat_respawn_ready_spawn_id = Some(go.spawn_id());
                                    map_dirty = true;
                                }
                            } else if go.is_spawned_like_cpp() {
                                let max_charges = go.max_charges_like_cpp();
                                if max_charges > 0 && go.use_times() >= max_charges {
                                    go.reset_use_times_like_cpp();
                                    go.set_loot_state(LootState::JustDeactivated, None);
                                    loot_state_events.push(PendingGoLootStateEvent {
                                        map_id,
                                        instance_id,
                                        go_guid,
                                        loot_state: LootState::JustDeactivated as u32,
                                    });
                                    became_just_deactivated = true;
                                }
                            }
                        }
                        if let Some(spawn_id) = compat_respawn_ready_spawn_id {
                            // C++ `GameObject::Update` (`GameObject.cpp:1394-1398`):
                            // pooled compatibility-mode GameObjects run `PoolMgr::UpdatePool`,
                            // otherwise re-enter world directly (`GetMap()->AddToMap(this)`).
                            let pool_handled = spawn_id != 0
                                && catalogs
                                    .compat_go_pool_update_hook
                                    .as_deref()
                                    .is_some_and(|hook| hook(map, go_guid, false));
                            if !pool_handled
                                && let Some(go) = map.get_typed_game_object_mut(go_guid)
                                && !go.world().object().is_in_world()
                            {
                                go.world_mut().object_mut().add_to_world();
                            }
                        }
                        if became_just_deactivated {
                            map_dirty = true;
                        }
                    }
                    LootState::Activated => {
                        if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                            match go_type {
                                GAMEOBJECT_TYPE_DOOR | GAMEOBJECT_TYPE_BUTTON => {
                                    let cd = go.cooldown_time();
                                    if cd > 0 && now_ms >= cd && go.reset_door_or_button_like_cpp()
                                    {
                                        push_values_update_broadcast(
                                            go,
                                            go_guid,
                                            map_id,
                                            instance_id,
                                            &mut instance_broadcasts,
                                        );
                                        loot_state_events.push(PendingGoLootStateEvent {
                                            map_id,
                                            instance_id,
                                            go_guid,
                                            loot_state: LootState::JustDeactivated as u32,
                                        });
                                        map_dirty = true;
                                    }
                                }
                                GAMEOBJECT_TYPE_GOOBER => {
                                    let cd = go.cooldown_time();
                                    if now_ms >= cd {
                                        let new_flags = go.data().flags & !GO_FLAG_IN_USE;
                                        go.set_flags(new_flags);
                                        go.set_loot_state(LootState::JustDeactivated, None);
                                        go.set_cooldown_time(0);
                                        push_values_update_broadcast(
                                            go,
                                            go_guid,
                                            map_id,
                                            instance_id,
                                            &mut instance_broadcasts,
                                        );
                                        loot_state_events.push(PendingGoLootStateEvent {
                                            map_id,
                                            instance_id,
                                            go_guid,
                                            loot_state: LootState::JustDeactivated as u32,
                                        });
                                        map_dirty = true;
                                    }
                                }
                                GAMEOBJECT_TYPE_CHEST => {
                                    let restock_due = go
                                        .represented_chest_loot_source_like_cpp()
                                        .is_some_and(|src| !src.chest_consumable)
                                        && go.restock_time() > 0
                                        && now_unix >= go.restock_time();
                                    if restock_due {
                                        go.set_restock_time_like_cpp(0);
                                        go.set_loot_state(LootState::Ready, None);
                                        go.clear_loot_like_cpp();
                                        loot_state_events.push(PendingGoLootStateEvent {
                                            map_id,
                                            instance_id,
                                            go_guid,
                                            loot_state: LootState::Ready as u32,
                                        });
                                        map_dirty = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                    LootState::JustDeactivated => {
                        let linked_trap_guid = map
                            .get_typed_game_object(go_guid)
                            .map_or(ObjectGuid::EMPTY, |go| go.linked_trap_guid_like_cpp());
                        if !linked_trap_guid.is_empty() && linked_trap_guid != go_guid {
                            if let Some(trap_pos_phase) = map
                                .get_typed_game_object(linked_trap_guid)
                                .map(|t| (t.world().position(), t.world().phase_shift().clone()))
                            {
                                realm_despawns.push(PendingGoDespawnBroadcast {
                                    map_id,
                                    instance_id,
                                    origin: trap_pos_phase.0,
                                    phase: trap_pos_phase.1,
                                    bytes: GameObjectDespawn {
                                        object_guid: linked_trap_guid,
                                    }
                                    .to_bytes(),
                                });
                                let _ = map.remove_from_map_like_cpp(linked_trap_guid, true);
                                map_dirty = true;
                            }
                        }

                        if go_type == GAMEOBJECT_TYPE_GOOBER {
                            let mut nodespawn_early_return = false;
                            if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                                if let Some(src) = go.represented_goober_use_source_like_cpp() {
                                    if src.spell_id != 0 {
                                        let users = go.unique_users_snapshot_like_cpp();
                                        if !users.is_empty() {
                                            for user_guid in users {
                                                goober_casts.push(PendingGooberUserCast {
                                                    map_id,
                                                    instance_id,
                                                    user_guid,
                                                    spell_id: src.spell_id,
                                                });
                                            }
                                            go.clear_unique_users_and_reset_use_times_like_cpp();
                                        }
                                    }
                                    if src.lock_id != 0 || src.auto_close_ms != 0 {
                                        go.set_go_state(GoState::Ready);
                                        push_values_update_broadcast(
                                            go,
                                            go_guid,
                                            map_id,
                                            instance_id,
                                            &mut instance_broadcasts,
                                        );
                                        map_dirty = true;
                                    }
                                }
                                if go.data().flags & GO_FLAG_NODESPAWN != 0 {
                                    nodespawn_early_return = true;
                                }
                            }
                            if nodespawn_early_return {
                                continue;
                            }
                        }

                        enum DeactivateAction {
                            StayInWorld,
                            RemoveImmediate {
                                emit_despawn: bool,
                                pos: Position,
                                phase: PhaseShift,
                                compat: bool,
                                spawn_id: u64,
                            },
                            ScheduleRespawn {
                                emit_despawn: bool,
                                pos: Position,
                                phase: PhaseShift,
                                delay_secs: u32,
                                compat: bool,
                                spawn_id: u64,
                                entry: u32,
                            },
                        }

                        let action = if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                            go.clear_loot_like_cpp();
                            let owner_guid = go.owner_guid();
                            let spell_id = go.spell_id();
                            let is_summoned_and_expired =
                                (!owner_guid.is_empty() || spell_id != 0) && go.respawn_time() == 0;
                            let is_despawn_at_action = match go_type {
                                GAMEOBJECT_TYPE_CHEST => go
                                    .represented_chest_loot_source_like_cpp()
                                    .is_none_or(|s| s.chest_consumable),
                                GAMEOBJECT_TYPE_GOOBER => go
                                    .represented_goober_use_source_like_cpp()
                                    .is_some_and(|s| s.consumable),
                                _ => false,
                            };

                            if matches!(go_type, GAMEOBJECT_TYPE_CHEST | GAMEOBJECT_TYPE_GOOBER)
                                && !is_despawn_at_action
                                && !is_summoned_and_expired
                            {
                                let restock_secs = if go_type == GAMEOBJECT_TYPE_CHEST {
                                    go.represented_chest_loot_source_like_cpp()
                                        .map_or(0, |s| s.chest_restock_time_secs)
                                } else {
                                    0
                                };
                                if restock_secs > 0 {
                                    go.set_restock_time_like_cpp(
                                        now_unix.saturating_add(i64::from(restock_secs)),
                                    );
                                    go.set_loot_state(LootState::NotReady, None);
                                    loot_state_events.push(PendingGoLootStateEvent {
                                        map_id,
                                        instance_id,
                                        go_guid,
                                        loot_state: LootState::NotReady as u32,
                                    });
                                } else {
                                    go.set_loot_state(LootState::Ready, None);
                                    loot_state_events.push(PendingGoLootStateEvent {
                                        map_id,
                                        instance_id,
                                        go_guid,
                                        loot_state: LootState::Ready as u32,
                                    });
                                }
                                map_dirty = true;
                                DeactivateAction::StayInWorld
                            } else if !owner_guid.is_empty() || spell_id != 0 {
                                go.set_respawn_time(0);
                                go.set_loot_state(LootState::NotReady, None);
                                DeactivateAction::RemoveImmediate {
                                    emit_despawn: true,
                                    pos: go.world().position(),
                                    phase: go.world().phase_shift().clone(),
                                    compat: false,
                                    spawn_id: 0,
                                }
                            } else {
                                go.set_loot_state(LootState::NotReady, None);
                                let emit_despawn =
                                    is_despawn_at_action || go.go_anim_progress_like_cpp() > 0;
                                if emit_despawn {
                                    let _ = go.restore_represented_baseline_flags_like_cpp();
                                }
                                let delay_secs = go.respawn_delay_time();
                                if delay_secs == 0 {
                                    DeactivateAction::StayInWorld
                                } else if !go.spawned_by_default() {
                                    go.set_respawn_time(0);
                                    DeactivateAction::RemoveImmediate {
                                        emit_despawn,
                                        pos: go.world().position(),
                                        phase: go.world().phase_shift().clone(),
                                        compat: go.respawn_compatibility_mode(),
                                        spawn_id: go.spawn_id(),
                                    }
                                } else {
                                    DeactivateAction::ScheduleRespawn {
                                        emit_despawn,
                                        pos: go.world().position(),
                                        phase: go.world().phase_shift().clone(),
                                        delay_secs,
                                        compat: go.respawn_compatibility_mode(),
                                        spawn_id: go.spawn_id(),
                                        entry: go.world().object().entry(),
                                    }
                                }
                            }
                        } else {
                            DeactivateAction::StayInWorld
                        };

                        match action {
                            DeactivateAction::StayInWorld => {}
                            DeactivateAction::RemoveImmediate {
                                emit_despawn,
                                pos,
                                phase,
                                compat,
                                spawn_id,
                            } => {
                                if emit_despawn {
                                    realm_despawns.push(PendingGoDespawnBroadcast {
                                        map_id,
                                        instance_id,
                                        origin: pos,
                                        phase,
                                        bytes: GameObjectDespawn {
                                            object_guid: go_guid,
                                        }
                                        .to_bytes(),
                                    });
                                }
                                let pool_handled = compat
                                    && spawn_id != 0
                                    && catalogs
                                        .compat_go_pool_update_hook
                                        .as_deref()
                                        .is_some_and(|hook| hook(map, go_guid, true));
                                if !pool_handled {
                                    let _ = map.remove_from_map_like_cpp(go_guid, true);
                                }
                                map_dirty = true;
                            }
                            DeactivateAction::ScheduleRespawn {
                                emit_despawn,
                                pos,
                                phase,
                                delay_secs,
                                compat,
                                spawn_id,
                                entry,
                            } => {
                                if emit_despawn {
                                    realm_despawns.push(PendingGoDespawnBroadcast {
                                        map_id,
                                        instance_id,
                                        origin: pos,
                                        phase,
                                        bytes: GameObjectDespawn {
                                            object_guid: go_guid,
                                        }
                                        .to_bytes(),
                                    });
                                }
                                let next_respawn = now_unix.saturating_add(i64::from(delay_secs));
                                if compat {
                                    if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                                        go.set_respawn_time(next_respawn);
                                        go.world_mut().object_mut().remove_from_world();
                                    }
                                } else {
                                    if spawn_id != 0 {
                                        let grid = compute_grid_coord(pos.x, pos.y);
                                        let _ = map.add_respawn_info_like_cpp(RespawnInfoLikeCpp {
                                            object_type: SpawnObjectType::GameObject,
                                            spawn_id,
                                            entry,
                                            respawn_time: next_respawn,
                                            grid_id: grid.get_id(),
                                        });
                                    }
                                    let _ = map.remove_from_map_like_cpp(go_guid, true);
                                }
                                map_dirty = true;
                            }
                        }
                    }
                }
            }

            if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        });
    }

    // 4. Execute deferred GOOBER `m_unique_users` self-casts (`owner->CastSpell(owner, spellId, false)`).
    if !goober_casts.is_empty() {
        for cast in goober_casts {
            let spell_id_i32 = cast.spell_id as i32;
            let Some(spell_store) = catalogs.spell_store.as_deref() else {
                continue;
            };
            let Some(spell_info) = spell_store.get(spell_id_i32) else {
                continue;
            };
            let cast_guid =
                next_smart_cast_guid_like_cpp(cast.user_guid.realm_id(), cast.map_id, spell_id_i32);
            let dur_idx = spell_store
                .duration_index_for_difficulty_like_cpp(
                    spell_id_i32,
                    0,
                    catalogs.difficulty_store.as_deref(),
                )
                .unwrap_or(0);
            let dur_ms = if dur_idx > 0 {
                catalogs
                    .spell_duration_store
                    .as_deref()
                    .and_then(|d| d.get(u32::from(dur_idx)))
                    .map_or(10_000, |row| row.duration)
            } else {
                10_000
            };
            let aura_effects: Vec<(u32, i32, i32, i32)> = spell_info
                .effects()
                .iter()
                .filter(|eff| eff.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA)
                .map(|eff| {
                    (
                        eff.effect_index,
                        eff.effect_aura,
                        eff.effect_base_points,
                        eff.effect_misc_value_1,
                    )
                })
                .collect();
            let mut target_pos_phase = None;
            if let Ok(mut guard) = manager.lock()
                && let Some(managed) = guard.find_map_mut(u32::from(cast.map_id), cast.instance_id)
                && let Some(player) = managed.map_mut().get_typed_player_mut(cast.user_guid)
            {
                let pos = player.unit().world().position();
                let phase = player.unit().world().phase_shift().clone();
                let level = player.unit().data().level.clamp(1, i32::from(u16::MAX)) as u16;
                target_pos_phase = Some((pos, phase.clone()));
                if !aura_effects.is_empty()
                    && let Some(app) = apply_smart_cast_aura_to_unit_state_like_cpp(
                        &mut player.unit_mut().subsystems_mut().auras,
                        cast.user_guid,
                        cast.user_guid,
                        cast_guid,
                        spell_id_i32,
                        0,
                        level,
                        dur_ms,
                        true,
                        &aura_effects,
                    )
                {
                    let aura_bytes = AuraUpdate {
                        update_all: false,
                        unit_guid: cast.user_guid,
                        auras: vec![AuraInfoLikeCpp {
                            slot: app.slot,
                            aura_data: Some(AuraDataInfoLikeCpp {
                                cast_id: cast_guid,
                                spell_id: spell_id_i32,
                                spell_visual_id: 0,
                                flags: app.aura_flags,
                                active_flags: app.effect_mask,
                                caster_guid: cast.user_guid,
                                cast_level: app.cast_level,
                                applications: app.stack_count,
                                duration_ms: Some(app.duration_ms),
                                remaining_ms: Some(app.duration_ms),
                                points: app.points,
                            }),
                        }],
                    }
                    .to_bytes();
                    instance_broadcasts.push(AreaAuraBroadcastLikeCpp {
                        map_id: cast.map_id,
                        instance_id: cast.instance_id,
                        origin: pos,
                        phase: phase.clone(),
                        direct_player: Some(cast.user_guid),
                        bytes: aura_bytes,
                    });
                }
            }
            if let Some((pos, phase)) = target_pos_phase {
                let go_bytes = SpellGoPkt {
                    cast_data: Default::default(),
                    caster: cast.user_guid,
                    cast_id: cast_guid,
                    original_cast_id: ObjectGuid::EMPTY,
                    spell_id: spell_id_i32,
                    visual: SpellCastVisual::default(),
                    cast_flags: 0x0000_0100,
                    cast_flags_ex: 0,
                    cast_time_ms: game_time_ms_like_cpp(),
                    hit_targets: vec![cast.user_guid],
                    miss_targets: Vec::new(),
                    target: SpellTargetData {
                        unit: cast.user_guid,
                        ..SpellTargetData::default()
                    },
                }
                .to_bytes();
                instance_broadcasts.push(AreaAuraBroadcastLikeCpp {
                    map_id: cast.map_id,
                    instance_id: cast.instance_id,
                    origin: pos,
                    phase,
                    direct_player: Some(cast.user_guid),
                    bytes: go_bytes,
                });
            }
        }
    }

    // 5. Deliver `INSTANCE` broadcasts (`UpdateObject` VALUES / `SpellGo` / `AuraUpdate`) outside lock.
    let mut delivered = deliver_area_aura_broadcasts_like_cpp(
        &instance_broadcasts,
        &recipients,
        &recipient_phases,
        registry,
    );

    // 6. Deliver `CONNECTION_TYPE_REALM` `SMSG_GAME_OBJECT_DESPAWN` (`0x25C5`) outside lock.
    for despawn in &realm_despawns {
        for r in &recipients {
            if !r.is_in_world || r.map_id != despawn.map_id || r.instance_id != despawn.instance_id
            {
                continue;
            }
            let same_phase = recipient_phases
                .get(&r.guid)
                .is_none_or(|p| p.can_see(&despawn.phase));
            if same_phase
                && r.position.is_within_dist_2d(&despawn.origin, 100.0)
                && registry
                    .try_send_current_realm_packet(r.registration, despawn.bytes.clone())
                    .is_ok()
            {
                delivered += 1;
            }
        }
    }

    // 7. Dispatch `SmartGameObjectAI::OnLootStateChanged` strictly outside lock.
    if !catalogs.smart_scripts.is_empty() {
        for ev in loot_state_events {
            let summary = crate::smart_script_combat::dispatch_combat_smart_ai_like_cpp(
                ev.map_id,
                ev.instance_id,
                SmartCombatHookEventLikeCpp::GoLootStateChanged {
                    go_guid: ev.go_guid,
                    loot_state: ev.loot_state,
                    unit_guid: None,
                },
                catalogs,
                manager,
                registry,
                group_for_player,
            );
            delivered += summary.packets_delivered;
        }
    }

    delivered
}
