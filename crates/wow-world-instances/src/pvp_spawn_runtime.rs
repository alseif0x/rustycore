// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.146 live map-tick bridge wiring [`crate::bg_wg_spawns`]
//! (`PvpVehiclePoolLikeCpp`, Wintergrasp / SotA / IoC siege vehicles and objective
//! GameObjects) into canonical `MapManager` ticks (`L16` / `#48`).
//!
//! **Lock discipline:** `GLOBAL_PVP_SPAWN_RUNTIME` is NEVER nested with `MapManager`,
//! `BG_MATCH_REGISTRY`, or `GLOBAL_OUTDOOR_PVP_RUNTIME`. Pending actions are drained
//! under one brief lock, and pool state is updated cleanly alongside `MapManager`
//! without holding `GLOBAL_PVP_SPAWN_RUNTIME` across network I/O.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::{ObjectGuid, Position};
use wow_world_core::session::SharedCanonicalMapManager;

use crate::bg_match_tracker::{
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, BgTeamLikeCpp,
};
use crate::bg_objectives_sota_ioc::{IocNodeLikeCpp, SotaGateLikeCpp};
use crate::bg_wg_spawns::{
    PvpVehiclePoolLikeCpp, WgVehicleKindLikeCpp, reset_sota_gate_gos_on_map_like_cpp,
    sync_pvp_objective_go_state_on_map_like_cpp,
};
use crate::outdoor_pvp_runtime::global_outdoor_pvp_snapshot_like_cpp;
use crate::wintergrasp::WG_MAP_ID_LIKE_CPP;

/// Default SotA 4 beach Demolisher spawn positions (`BattlegroundSA.cpp:120-127`).
fn sota_beach_demolisher_positions_like_cpp() -> [Position; 4] {
    [
        Position::new(1611.598, -117.27, 8.87, 3.1415),
        Position::new(1575.562, -105.91, 8.48, 3.1415),
        Position::new(1371.056, 317.07, 35.01, 1.94),
        Position::new(1353.140, 223.74, 35.26, 4.34),
    ]
}
/// Default SotA 2 workshop Demolisher spawn positions per East/West graveyard capture.
fn sota_workshop_demolisher_positions_like_cpp() -> [Position; 2] {
    [
        Position::new(1358.19, 195.53, 31.01, 4.17),
        Position::new(1371.12, -317.85, 35.01, 1.94),
    ]
}
/// Default IoC Docks and Workshop vehicle spawn origins (`BattlegroundIC.cpp:648-779`).
fn ioc_docks_origin_like_cpp() -> Position {
    Position::new(770.0, -370.0, 12.0, 0.0)
}
fn ioc_workshop_origin_like_cpp() -> Position {
    Position::new(775.0, -804.0, 7.0, 0.0)
}

/// Typed map-level spawn/despawn/GO-sync action emitted by Wintergrasp, SotA, or IoC
/// state transitions and executed against `MapManager` on the next admitted world tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PvpMapSpawnActionLikeCpp {
    DespawnAllVehicles {
        map_id: u16,
        instance_id: u32,
    },
    SpawnSotaBeachDemolishers {
        instance_id: u32,
        attackers: BgTeamLikeCpp,
    },
    SpawnSotaWorkshopDemolishers {
        instance_id: u32,
        attackers: BgTeamLikeCpp,
        source_node_id: u8,
    },
    SyncSotaGateGo {
        instance_id: u32,
        gate: SotaGateLikeCpp,
        open: bool,
    },
    ResetSotaRoundGos {
        instance_id: u32,
    },
    IocNodeCaptured {
        instance_id: u32,
        node: IocNodeLikeCpp,
        new_owner: BgTeamLikeCpp,
    },
    SyncWgTitanRelic {
        open: bool,
    },
    DespawnWgVehicles,
    SyncBgDoors {
        map_id: u16,
        instance_id: u32,
        open: bool,
    },
}

#[derive(Debug, Default)]
struct GlobalPvpSpawnRuntimeStateLikeCpp {
    pools: HashMap<(u16, u32), PvpVehiclePoolLikeCpp>,
    wg_relic_go: Option<ObjectGuid>,
    sota_gate_gos: HashMap<u32, [Option<ObjectGuid>; 6]>,
    sota_relic_go: HashMap<u32, ObjectGuid>,
    bg_prep_doors: HashMap<(u16, u32), Vec<ObjectGuid>>,
    pending_actions: Vec<PvpMapSpawnActionLikeCpp>,
}

static GLOBAL_PVP_SPAWN_RUNTIME: LazyLock<Mutex<GlobalPvpSpawnRuntimeStateLikeCpp>> =
    LazyLock::new(|| Mutex::new(GlobalPvpSpawnRuntimeStateLikeCpp::default()));

/// Enqueue a typed Wintergrasp / SotA / IoC map spawn or GO-sync action.
pub fn enqueue_pvp_map_spawn_action_like_cpp(action: PvpMapSpawnActionLikeCpp) {
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        state.pending_actions.push(action);
    }
}

/// Register the live Wintergrasp Titan Relic GameObject GUID (`192829`) on map `571`.
pub fn register_wg_titan_relic_go_like_cpp(go_guid: ObjectGuid) {
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        state.wg_relic_go = Some(go_guid);
    }
}

/// Register the 6 SotA gate GameObject GUIDs and optional Titan Relic GUID (`192834`)
/// for a Strand of the Ancients `instance_id`.
pub fn register_sota_objective_gos_like_cpp(
    instance_id: u32,
    gate_gos: [Option<ObjectGuid>; 6],
    relic_go: Option<ObjectGuid>,
) {
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        state.sota_gate_gos.insert(instance_id, gate_gos);
        if let Some(relic) = relic_go {
            state.sota_relic_go.insert(instance_id, relic);
        }
    }
}

/// Register starting-gate door GameObject GUIDs for a Battleground or Arena instance.
pub fn register_bg_prep_doors_like_cpp(map_id: u16, instance_id: u32, door_guids: Vec<ObjectGuid>) {
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        state
            .bg_prep_doors
            .insert((map_id, instance_id), door_guids);
    }
}

/// Spawn a Wintergrasp siege vehicle on Northrend (`map_id = 571`, `instance_id = 0`)
/// enforcing the live workshop cap (`4 * controlled_workshops`, max 16 per team).
pub fn spawn_wg_workshop_vehicle_on_manager_like_cpp(
    manager: &SharedCanonicalMapManager,
    team: BgTeamLikeCpp,
    workshop_index: u8,
    kind: WgVehicleKindLikeCpp,
    pos: Position,
) -> Result<ObjectGuid, &'static str> {
    let wg = global_outdoor_pvp_snapshot_like_cpp()
        .ok_or("OutdoorPvP runtime unavailable")?
        .wintergrasp;
    let mut pool = {
        let mut state = GLOBAL_PVP_SPAWN_RUNTIME
            .lock()
            .map_err(|_| "PvP spawn runtime poisoned")?;
        state
            .pools
            .remove(&(WG_MAP_ID_LIKE_CPP, 0))
            .unwrap_or_else(PvpVehiclePoolLikeCpp::new)
    };
    let result = {
        let mut mgr = manager.lock().map_err(|_| "MapManager poisoned")?;
        if let Some(entry) = mgr.find_map_mut(u32::from(WG_MAP_ID_LIKE_CPP), 0) {
            pool.try_spawn_wintergrasp_vehicle_on_map_like_cpp(
                entry.map_mut(),
                &wg,
                team,
                workshop_index,
                kind,
                pos,
            )
        } else {
            Err("Wintergrasp map 571 not loaded")
        }
    };
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        state.pools.insert((WG_MAP_ID_LIKE_CPP, 0), pool);
    }
    result
}

/// Inspect active vehicle count tracked for `(map_id, instance_id)`.
#[must_use]
pub fn active_pvp_vehicle_count_like_cpp(map_id: u16, instance_id: u32) -> usize {
    GLOBAL_PVP_SPAWN_RUNTIME
        .lock()
        .ok()
        .and_then(|s| {
            s.pools
                .get(&(map_id, instance_id))
                .map(PvpVehiclePoolLikeCpp::total_active)
        })
        .unwrap_or(0)
}

/// Drain and apply all pending Wintergrasp / SotA / IoC siege vehicle and objective GO
/// actions against `MapManager`. Never holds `GLOBAL_PVP_SPAWN_RUNTIME` and `MapManager`
/// simultaneously. Returns `(map_id, instance_id)` keys whose map objects mutated.
#[must_use]
pub fn apply_pending_pvp_map_spawn_actions_like_cpp(
    manager: &SharedCanonicalMapManager,
) -> Vec<(u16, u32)> {
    let (actions, wg_relic_go, sota_gate_gos, sota_relic_go, bg_prep_doors, mut pools) = {
        let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() else {
            return Vec::new();
        };
        if state.pending_actions.is_empty() {
            return Vec::new();
        }
        let actions = std::mem::take(&mut state.pending_actions);
        let pools = std::mem::take(&mut state.pools);
        (
            actions,
            state.wg_relic_go,
            state.sota_gate_gos.clone(),
            state.sota_relic_go.clone(),
            state.bg_prep_doors.clone(),
            pools,
        )
    };

    let mut dirty_maps = Vec::new();
    if let Ok(mut mgr) = manager.lock() {
        for action in actions {
            match action {
                PvpMapSpawnActionLikeCpp::DespawnAllVehicles {
                    map_id,
                    instance_id,
                } => {
                    if let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id)
                        && let Some(pool) = pools.get_mut(&(map_id, instance_id))
                        && pool.despawn_all_on_map_like_cpp(entry.map_mut()) > 0
                    {
                        dirty_maps.push((map_id, instance_id));
                    }
                }
                PvpMapSpawnActionLikeCpp::DespawnWgVehicles => {
                    if let Some(entry) = mgr.find_map_mut(u32::from(WG_MAP_ID_LIKE_CPP), 0)
                        && let Some(pool) = pools.get_mut(&(WG_MAP_ID_LIKE_CPP, 0))
                        && pool.despawn_all_on_map_like_cpp(entry.map_mut()) > 0
                    {
                        dirty_maps.push((WG_MAP_ID_LIKE_CPP, 0));
                    }
                }
                PvpMapSpawnActionLikeCpp::SyncWgTitanRelic { open } => {
                    if let Some(relic) = wg_relic_go
                        && let Some(entry) = mgr.find_map_mut(u32::from(WG_MAP_ID_LIKE_CPP), 0)
                        && sync_pvp_objective_go_state_on_map_like_cpp(entry.map_mut(), relic, open)
                    {
                        dirty_maps.push((WG_MAP_ID_LIKE_CPP, 0));
                    }
                }
                PvpMapSpawnActionLikeCpp::SpawnSotaBeachDemolishers {
                    instance_id,
                    attackers,
                } => {
                    let map_id = BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP;
                    if let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id) {
                        let pool = pools
                            .entry((map_id, instance_id))
                            .or_insert_with(PvpVehiclePoolLikeCpp::new);
                        let positions = sota_beach_demolisher_positions_like_cpp();
                        let spawned = pool.spawn_sota_demolishers_on_map_like_cpp(
                            entry.map_mut(),
                            attackers,
                            0,
                            &positions,
                        );
                        if !spawned.is_empty() {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                PvpMapSpawnActionLikeCpp::SpawnSotaWorkshopDemolishers {
                    instance_id,
                    attackers,
                    source_node_id,
                } => {
                    let map_id = BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP;
                    if let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id) {
                        let pool = pools
                            .entry((map_id, instance_id))
                            .or_insert_with(PvpVehiclePoolLikeCpp::new);
                        let positions = sota_workshop_demolisher_positions_like_cpp();
                        let spawned = pool.spawn_sota_demolishers_on_map_like_cpp(
                            entry.map_mut(),
                            attackers,
                            source_node_id,
                            &positions,
                        );
                        if !spawned.is_empty() {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                PvpMapSpawnActionLikeCpp::SyncSotaGateGo {
                    instance_id,
                    gate,
                    open,
                } => {
                    let map_id = BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP;
                    if let Some(gates) = sota_gate_gos.get(&instance_id)
                        && let Some(go_guid) = gates[gate as usize]
                        && let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id)
                        && sync_pvp_objective_go_state_on_map_like_cpp(
                            entry.map_mut(),
                            go_guid,
                            open,
                        )
                    {
                        dirty_maps.push((map_id, instance_id));
                    }
                }
                PvpMapSpawnActionLikeCpp::ResetSotaRoundGos { instance_id } => {
                    let map_id = BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP;
                    if let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id) {
                        let gate_kinds = [
                            SotaGateLikeCpp::Green,
                            SotaGateLikeCpp::Yellow,
                            SotaGateLikeCpp::Blue,
                            SotaGateLikeCpp::Red,
                            SotaGateLikeCpp::Purple,
                            SotaGateLikeCpp::Ancient,
                        ];
                        let gate_pairs: Vec<(SotaGateLikeCpp, ObjectGuid)> = sota_gate_gos
                            .get(&instance_id)
                            .map(|gates| {
                                gate_kinds
                                    .into_iter()
                                    .zip(gates.iter())
                                    .filter_map(|(k, g)| g.map(|guid| (k, guid)))
                                    .collect()
                            })
                            .unwrap_or_default();
                        let relic = sota_relic_go.get(&instance_id).copied();
                        if reset_sota_gate_gos_on_map_like_cpp(entry.map_mut(), &gate_pairs, relic)
                            > 0
                        {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                PvpMapSpawnActionLikeCpp::IocNodeCaptured {
                    instance_id,
                    node,
                    new_owner,
                } => {
                    let map_id = BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP;
                    if let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id) {
                        let origin = match node {
                            IocNodeLikeCpp::Docks => ioc_docks_origin_like_cpp(),
                            IocNodeLikeCpp::Workshop => ioc_workshop_origin_like_cpp(),
                            _ => Position::new(0.0, 0.0, 0.0, 0.0),
                        };
                        let pool = pools
                            .entry((map_id, instance_id))
                            .or_insert_with(PvpVehiclePoolLikeCpp::new);
                        let (desp, sp) = pool.on_ioc_node_captured_on_map_like_cpp(
                            entry.map_mut(),
                            node,
                            new_owner,
                            origin,
                        );
                        if desp > 0 || !sp.is_empty() {
                            dirty_maps.push((map_id, instance_id));
                        }
                    }
                }
                PvpMapSpawnActionLikeCpp::SyncBgDoors {
                    map_id,
                    instance_id,
                    open,
                } => {
                    if let Some(doors) = bg_prep_doors.get(&(map_id, instance_id))
                        && let Some(entry) = mgr.find_map_mut(u32::from(map_id), instance_id)
                        && doors.iter().fold(false, |acc, &g| {
                            sync_pvp_objective_go_state_on_map_like_cpp(entry.map_mut(), g, open)
                                || acc
                        })
                    {
                        dirty_maps.push((map_id, instance_id));
                    }
                }
            }
        }
    }

    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        for (k, pool) in pools {
            state.pools.entry(k).or_insert(pool);
        }
    }

    dirty_maps.sort_unstable();
    dirty_maps.dedup();
    dirty_maps
}

/// Clear all tracked PvP vehicle pools and objective GO bindings (for deterministic tests).
pub fn reset_global_pvp_spawn_runtime_for_tests_like_cpp() {
    if let Ok(mut state) = GLOBAL_PVP_SPAWN_RUNTIME.lock() {
        *state = GlobalPvpSpawnRuntimeStateLikeCpp::default();
    }
}
