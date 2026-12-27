// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.44 Wintergrasp & Battleground (SotA / IoC) siege vehicle and
//! capturable/destructible GameObject spawn hooks wired to canonical `Map`
//! storage (L16 / #48).
//!
//! C++ 3.4.3 anchors (`/home/server/woltk-trinity-legacy`):
//! - `src/server/scripts/Battlefield/BattlefieldWG.h`
//! - `src/server/game/Battlegrounds/Zones/BattlegroundSA.{h,cpp}`
//! - `src/server/game/Battlegrounds/Zones/BattlegroundIC.{h,cpp}`

use std::collections::HashMap;

use wow_core::{ObjectGuid, Position};
use wow_entities::{Creature, GoState, MapObjectRecord};
use wow_map::Map;

use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::bg_objectives_sota_ioc::{IocNodeLikeCpp, SotaGateLikeCpp};
use crate::wintergrasp::{WG_MAP_ID_LIKE_CPP, WintergraspStateLikeCpp};

// ── Wintergrasp (BattlefieldWG.h:171-174, 458) ───────────────────────────────

pub const NPC_WG_CATAPULT_LIKE_CPP: u32 = 27_881;
pub const NPC_WG_DEMOLISHER_LIKE_CPP: u32 = 28_094;
pub const NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP: u32 = 28_312;
pub const NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP: u32 = 32_627;
pub const GO_WG_TITANS_RELIC_LIKE_CPP: u32 = 192_829;

// ── Strand of the Ancients (BattlegroundSA.h:91, 440) ────────────────────────

pub const NPC_SA_DEMOLISHER_LIKE_CPP: u32 = 28_781;
pub const GO_SA_TITAN_RELIC_LIKE_CPP: u32 = 192_834;
pub const SA_BEACH_DEMOLISHERS_PER_ROUND_LIKE_CPP: usize = 4;
pub const SA_WORKSHOP_DEMOLISHERS_PER_CAPTURE_LIKE_CPP: usize = 2;

// ── Isle of Conquest (BattlegroundIC.h:38-43) ────────────────────────────────

pub const NPC_IC_DEMOLISHER_LIKE_CPP: u32 = 34_775;
pub const NPC_IC_SIEGE_ENGINE_ALLIANCE_LIKE_CPP: u32 = 34_776;
pub const NPC_IC_SIEGE_ENGINE_HORDE_LIKE_CPP: u32 = 35_069;
pub const NPC_IC_GLAIVE_THROWER_ALLIANCE_LIKE_CPP: u32 = 34_802;
pub const NPC_IC_GLAIVE_THROWER_HORDE_LIKE_CPP: u32 = 35_273;
pub const NPC_IC_CATAPULT_LIKE_CPP: u32 = 34_793;
pub const IC_DOCKS_GLAIVE_COUNT_LIKE_CPP: usize = 2;
pub const IC_DOCKS_CATAPULT_COUNT_LIKE_CPP: usize = 4;
pub const IC_WORKSHOP_DEMOLISHER_COUNT_LIKE_CPP: usize = 4;

/// Logical kind of Wintergrasp siege vehicle requested from a workshop NPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WgVehicleKindLikeCpp {
    Catapult,
    Demolisher,
    SiegeEngine,
}

impl WgVehicleKindLikeCpp {
    #[must_use]
    pub const fn creature_entry_for_team_like_cpp(self, team: BgTeamLikeCpp) -> u32 {
        match self {
            Self::Catapult => NPC_WG_CATAPULT_LIKE_CPP,
            Self::Demolisher => NPC_WG_DEMOLISHER_LIKE_CPP,
            Self::SiegeEngine => match team {
                BgTeamLikeCpp::Alliance => NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
                BgTeamLikeCpp::Horde => NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP,
            },
        }
    }
}

/// One live PvP siege vehicle tracked on a canonical `Map`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PvpSpawnedVehicleLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub team: BgTeamLikeCpp,
    pub source_node_id: u8,
    pub spawn_pos: Position,
}

/// Canonical tracker for live Wintergrasp / SotA / IoC siege vehicles and
/// objective GameObject synchronization on a `Map`.
#[derive(Debug, Default)]
pub struct PvpVehiclePoolLikeCpp {
    next_counter: i64,
    vehicles: HashMap<ObjectGuid, PvpSpawnedVehicleLikeCpp>,
}

impl PvpVehiclePoolLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_counter: 900_000,
            vehicles: HashMap::new(),
        }
    }

    #[must_use]
    pub fn total_active(&self) -> usize {
        self.vehicles.len()
    }

    #[must_use]
    pub fn active_count_for_team(&self, team: BgTeamLikeCpp) -> usize {
        self.vehicles.values().filter(|v| v.team == team).count()
    }

    #[must_use]
    pub fn active_count_for_node(&self, source_node_id: u8) -> usize {
        self.vehicles
            .values()
            .filter(|v| v.source_node_id == source_node_id)
            .count()
    }

    #[must_use]
    pub fn get(&self, guid: ObjectGuid) -> Option<&PvpSpawnedVehicleLikeCpp> {
        self.vehicles.get(&guid)
    }

    /// Spawn a PvP siege vehicle onto `map` and track it under `(team, source_node_id)`.
    pub fn spawn_vehicle_on_map_like_cpp(
        &mut self,
        map: &mut Map,
        entry: u32,
        team: BgTeamLikeCpp,
        source_node_id: u8,
        pos: Position,
    ) -> Option<ObjectGuid> {
        self.next_counter = self.next_counter.saturating_add(1);
        let map_id_u16 = u16::try_from(map.map_id()).unwrap_or(0);
        let guid = ObjectGuid::create_creature_like_cpp(1, map_id_u16, entry, self.next_counter);
        let mut creature = Creature::new(false);
        creature.unit_mut().world_mut().object_mut().create(guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(entry);
        let _ = creature
            .unit_mut()
            .world_mut()
            .set_map(map.map_id(), map.instance_id());
        creature.unit_mut().world_mut().relocate(pos);
        let record = MapObjectRecord::new_creature(creature).ok()?;
        map.add_map_object_record_to_map_like_cpp(record).ok()?;
        self.vehicles.insert(
            guid,
            PvpSpawnedVehicleLikeCpp {
                guid,
                entry,
                team,
                source_node_id,
                spawn_pos: pos,
            },
        );
        Some(guid)
    }

    /// Remove a destroyed siege vehicle from `map` and free its team/node slot.
    pub fn remove_vehicle_from_map_like_cpp(
        &mut self,
        map: &mut Map,
        guid: ObjectGuid,
    ) -> Option<PvpSpawnedVehicleLikeCpp> {
        let info = self.vehicles.remove(&guid)?;
        let _ = map.remove_map_object(guid);
        Some(info)
    }

    /// Despawn all live siege vehicles owned by `source_node_id` on `map`
    /// (e.g. when Docks/Workshop flips in IoC or on SotA round reset).
    pub fn despawn_node_vehicles_on_map_like_cpp(
        &mut self,
        map: &mut Map,
        source_node_id: u8,
    ) -> usize {
        let guids: Vec<ObjectGuid> = self
            .vehicles
            .values()
            .filter(|v| v.source_node_id == source_node_id)
            .map(|v| v.guid)
            .collect();
        for guid in &guids {
            let _ = self.vehicles.remove(guid);
            let _ = map.remove_map_object(*guid);
        }
        guids.len()
    }

    /// Despawn all tracked siege vehicles on `map` (e.g., end of Wintergrasp battle or SotA round swap).
    pub fn despawn_all_on_map_like_cpp(&mut self, map: &mut Map) -> usize {
        let guids: Vec<ObjectGuid> = self.vehicles.keys().copied().collect();
        for guid in &guids {
            let _ = self.vehicles.remove(guid);
            let _ = map.remove_map_object(*guid);
        }
        guids.len()
    }

    /// Enforce Wintergrasp workshop vehicle caps (`4 * controlled_workshops`, max 16 per team)
    /// and spawn the requested vehicle onto the live Northrend (`571`) map.
    pub fn try_spawn_wintergrasp_vehicle_on_map_like_cpp(
        &mut self,
        map: &mut Map,
        wg: &WintergraspStateLikeCpp,
        team: BgTeamLikeCpp,
        workshop_index: u8,
        kind: WgVehicleKindLikeCpp,
        pos: Position,
    ) -> Result<ObjectGuid, &'static str> {
        if map.map_id() != u32::from(WG_MAP_ID_LIKE_CPP) {
            return Err("not on Wintergrasp map");
        }
        if !wg.war_time {
            return Err("Wintergrasp battle is not active");
        }
        let cap = wg.max_vehicles_for_team_like_cpp(team) as usize;
        if self.active_count_for_team(team) >= cap {
            return Err("faction vehicle cap reached for controlled workshops");
        }
        let entry = kind.creature_entry_for_team_like_cpp(team);
        self.spawn_vehicle_on_map_like_cpp(map, entry, team, workshop_index, pos)
            .ok_or("failed to register Wintergrasp vehicle on map")
    }

    /// Spawn Strand of the Ancients attacking Demolishers (4 beach demolishers for a new round,
    /// or 2 additional demolishers when an East/West workshop is captured).
    pub fn spawn_sota_demolishers_on_map_like_cpp(
        &mut self,
        map: &mut Map,
        attackers: BgTeamLikeCpp,
        source_node_id: u8,
        positions: &[Position],
    ) -> Vec<ObjectGuid> {
        let mut spawned = Vec::with_capacity(positions.len());
        for &pos in positions {
            if let Some(guid) = self.spawn_vehicle_on_map_like_cpp(
                map,
                NPC_SA_DEMOLISHER_LIKE_CPP,
                attackers,
                source_node_id,
                pos,
            ) {
                spawned.push(guid);
            }
        }
        spawned
    }

    /// Handle an Isle of Conquest Docks or Workshop capture on `map`:
    /// despawns the previous owner's vehicles at that node and spawns the new owner's
    /// Glaive Throwers + Catapults (Docks) or Demolishers + Siege Engine (Workshop).
    pub fn on_ioc_node_captured_on_map_like_cpp(
        &mut self,
        map: &mut Map,
        node: IocNodeLikeCpp,
        new_owner: BgTeamLikeCpp,
        origin: Position,
    ) -> (usize, Vec<ObjectGuid>) {
        let node_id = node as u8;
        let despawned = self.despawn_node_vehicles_on_map_like_cpp(map, node_id);
        let mut spawned = Vec::new();
        match node {
            IocNodeLikeCpp::Docks => {
                let glaive = match new_owner {
                    BgTeamLikeCpp::Alliance => NPC_IC_GLAIVE_THROWER_ALLIANCE_LIKE_CPP,
                    BgTeamLikeCpp::Horde => NPC_IC_GLAIVE_THROWER_HORDE_LIKE_CPP,
                };
                for idx in 0..IC_DOCKS_GLAIVE_COUNT_LIKE_CPP {
                    let pos = Position::new(
                        origin.x + (idx as f32) * 5.0,
                        origin.y,
                        origin.z,
                        origin.orientation,
                    );
                    if let Some(g) =
                        self.spawn_vehicle_on_map_like_cpp(map, glaive, new_owner, node_id, pos)
                    {
                        spawned.push(g);
                    }
                }
                for idx in 0..IC_DOCKS_CATAPULT_COUNT_LIKE_CPP {
                    let pos = Position::new(
                        origin.x + (idx as f32) * 4.0,
                        origin.y + 8.0,
                        origin.z,
                        origin.orientation,
                    );
                    if let Some(g) = self.spawn_vehicle_on_map_like_cpp(
                        map,
                        NPC_IC_CATAPULT_LIKE_CPP,
                        new_owner,
                        node_id,
                        pos,
                    ) {
                        spawned.push(g);
                    }
                }
            }
            IocNodeLikeCpp::Workshop => {
                for idx in 0..IC_WORKSHOP_DEMOLISHER_COUNT_LIKE_CPP {
                    let pos = Position::new(
                        origin.x + (idx as f32) * 5.0,
                        origin.y,
                        origin.z,
                        origin.orientation,
                    );
                    if let Some(g) = self.spawn_vehicle_on_map_like_cpp(
                        map,
                        NPC_IC_DEMOLISHER_LIKE_CPP,
                        new_owner,
                        node_id,
                        pos,
                    ) {
                        spawned.push(g);
                    }
                }
                let siege = match new_owner {
                    BgTeamLikeCpp::Alliance => NPC_IC_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
                    BgTeamLikeCpp::Horde => NPC_IC_SIEGE_ENGINE_HORDE_LIKE_CPP,
                };
                let pos = Position::new(origin.x, origin.y + 10.0, origin.z, origin.orientation);
                if let Some(g) =
                    self.spawn_vehicle_on_map_like_cpp(map, siege, new_owner, node_id, pos)
                {
                    spawned.push(g);
                }
            }
            _ => {}
        }
        (despawned, spawned)
    }
}

/// Synchronize a PvP objective GameObject (Wintergrasp Titan Relic, SotA Gate/Relic,
/// or IoC Keep Gate) on a canonical `Map` (`GoState::Active` = open/usable, `GoState::Ready` = closed).
pub fn sync_pvp_objective_go_state_on_map_like_cpp(
    map: &mut Map,
    go_guid: ObjectGuid,
    open_or_active: bool,
) -> bool {
    let target = if open_or_active {
        GoState::Active
    } else {
        GoState::Ready
    };
    map.set_gameobject_go_state_like_cpp(go_guid, target)
        .new_state
        .is_some()
}

/// Reset all SotA gates and the Titan Relic GO on `map` when swapping to Round 2.
pub fn reset_sota_gate_gos_on_map_like_cpp(
    map: &mut Map,
    gate_guids: &[(SotaGateLikeCpp, ObjectGuid)],
    relic_guid: Option<ObjectGuid>,
) -> usize {
    let mut updated = 0usize;
    for &(_, guid) in gate_guids {
        if sync_pvp_objective_go_state_on_map_like_cpp(map, guid, false) {
            updated += 1;
        }
    }
    if let Some(relic) = relic_guid
        && sync_pvp_objective_go_state_on_map_like_cpp(map, relic, false)
    {
        updated += 1;
    }
    updated
}

#[cfg(test)]
mod tests {
    use wow_entities::GameObject;

    use super::*;
    use crate::bg_match_tracker::{
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    };
    use crate::wintergrasp::WgWorkshopLikeCpp;

    #[test]
    fn wintergrasp_vehicle_caps_and_titan_relic_sync_match_cpp() {
        let mut map = Map::new(
            u32::from(WG_MAP_ID_LIKE_CPP),
            0,
            Default::default(),
            300_000,
        );
        let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Horde);
        wg.start_battle_like_cpp();

        // Give Alliance exactly 1 workshop (SunkenRingNe -> cap = 4 vehicles).
        wg.workshops = [BgTeamLikeCpp::Horde; 6];
        wg.workshops[WgWorkshopLikeCpp::SunkenRingNe as usize] = BgTeamLikeCpp::Alliance;

        let mut pool = PvpVehiclePoolLikeCpp::new();
        let mut spawned = Vec::new();
        for i in 0..4 {
            let g = pool
                .try_spawn_wintergrasp_vehicle_on_map_like_cpp(
                    &mut map,
                    &wg,
                    BgTeamLikeCpp::Alliance,
                    WgWorkshopLikeCpp::SunkenRingNe as u8,
                    WgVehicleKindLikeCpp::SiegeEngine,
                    Position::new(4500.0 + i as f32 * 5.0, 2800.0, 390.0, 0.0),
                )
                .unwrap();
            spawned.push(g);
        }
        // 5th vehicle rejected because Alliance only owns 1 workshop (cap 4).
        assert!(
            pool.try_spawn_wintergrasp_vehicle_on_map_like_cpp(
                &mut map,
                &wg,
                BgTeamLikeCpp::Alliance,
                WgWorkshopLikeCpp::SunkenRingNe as u8,
                WgVehicleKindLikeCpp::Catapult,
                Position::new(4525.0, 2800.0, 390.0, 0.0),
            )
            .is_err()
        );

        // Destroying 1 frees a slot so a Catapult can spawn.
        assert!(
            pool.remove_vehicle_from_map_like_cpp(&mut map, spawned[0])
                .is_some()
        );
        let cat = pool
            .try_spawn_wintergrasp_vehicle_on_map_like_cpp(
                &mut map,
                &wg,
                BgTeamLikeCpp::Alliance,
                WgWorkshopLikeCpp::SunkenRingNe as u8,
                WgVehicleKindLikeCpp::Catapult,
                Position::new(4530.0, 2800.0, 390.0, 0.0),
            )
            .unwrap();
        assert_eq!(pool.get(cat).unwrap().entry, NPC_WG_CATAPULT_LIKE_CPP);

        // Titan Relic GO opens when Vault Gate breaches.
        let relic_guid = ObjectGuid::create_gameobject_like_cpp(
            1,
            WG_MAP_ID_LIKE_CPP,
            GO_WG_TITANS_RELIC_LIKE_CPP,
            801,
        );
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(relic_guid);
        go.world_mut()
            .set_map(u32::from(WG_MAP_ID_LIKE_CPP), 0)
            .unwrap();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
        assert!(sync_pvp_objective_go_state_on_map_like_cpp(
            &mut map, relic_guid, true
        ));
        assert_eq!(
            map.get_typed_game_object(relic_guid).unwrap().data().state,
            GoState::Active as i8
        );
    }

    #[test]
    fn ioc_node_flip_despawns_enemy_vehicles_and_sota_round_reset_cleans_up() {
        let mut ioc_map = Map::new(
            u32::from(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP),
            10,
            Default::default(),
            300_000,
        );
        let mut pool = PvpVehiclePoolLikeCpp::new();
        let origin = Position::new(750.0, -800.0, 12.0, 0.0);

        // Alliance captures Docks -> 2 Alliance Glaive Throwers + 4 Catapults = 6 vehicles.
        let (desp1, sp1) = pool.on_ioc_node_captured_on_map_like_cpp(
            &mut ioc_map,
            IocNodeLikeCpp::Docks,
            BgTeamLikeCpp::Alliance,
            origin,
        );
        assert_eq!(desp1, 0);
        assert_eq!(sp1.len(), 6);
        assert_eq!(pool.active_count_for_team(BgTeamLikeCpp::Alliance), 6);

        // Horde flips Docks -> despawns all 6 Alliance vehicles and spawns 6 Horde vehicles.
        let (desp2, sp2) = pool.on_ioc_node_captured_on_map_like_cpp(
            &mut ioc_map,
            IocNodeLikeCpp::Docks,
            BgTeamLikeCpp::Horde,
            origin,
        );
        assert_eq!(desp2, 6);
        assert_eq!(sp2.len(), 6);
        assert_eq!(pool.active_count_for_team(BgTeamLikeCpp::Alliance), 0);
        assert_eq!(pool.active_count_for_team(BgTeamLikeCpp::Horde), 6);

        // SotA beach Demolishers spawn & clear cleanly on round swap.
        let mut sota_map = Map::new(
            u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP),
            20,
            Default::default(),
            300_000,
        );
        let mut sota_pool = PvpVehiclePoolLikeCpp::new();
        let demos = sota_pool.spawn_sota_demolishers_on_map_like_cpp(
            &mut sota_map,
            BgTeamLikeCpp::Alliance,
            0,
            &[
                Position::new(1600.0, 100.0, 8.0, 0.0),
                Position::new(1600.0, 110.0, 8.0, 0.0),
            ],
        );
        assert_eq!(demos.len(), 2);
        assert_eq!(sota_pool.despawn_all_on_map_like_cpp(&mut sota_map), 2);
        assert_eq!(sota_pool.total_active(), 0);
    }
}
