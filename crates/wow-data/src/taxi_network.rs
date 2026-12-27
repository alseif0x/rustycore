// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://github.com/TrinityCore/TrinityCore

//! Runtime Taxi network catalog and shortest-path graph (#40).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `DataStores/DB2Stores.cpp:1501-1555` (`sTaxiNodesMask`, `sAllianceTaxiNodesMask`, `sHordeTaxiNodesMask`)
//! - `Entities/Taxi/TaxiPathGraph.cpp:163-258` (`Initialize`, `GetCompleteNodeRoute`, `GetReachableNodesMask`)
//! - `Globals/ObjectMgr.cpp:6680-6774` (`GetNearestTaxiNode`, `GetTaxiPath`, `GetTaxiMountDisplayId`)

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use crate::{
    TaxiNodesDb2Entry, TaxiNodesDb2Store, TaxiPathEntry, TaxiPathNodeEntry, TaxiPathNodeStore,
    TaxiPathStore,
};

/// C++ `TaxiNodeFlags` (`DataStores/DBCEnums.h:2098-2108`).
pub const TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP: i32 = 0x0000_0001;
pub const TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP: i32 = 0x0000_0002;
pub const TAXI_NODE_FLAG_USE_PLAYER_FAVORITE_MOUNT: i32 = 0x0000_0010;
pub const TAXI_NODE_FLAG_IGNORE_FOR_FIND_NEAREST: i32 = 0x0000_0040;

/// C++ `TaxiPathNodeFlags` (`DataStores/DBCEnums.h:2112-2116`).
pub const TAXI_PATH_NODE_FLAG_TELEPORT: i32 = 0x1;
pub const TAXI_PATH_NODE_FLAG_STOP: i32 = 0x2;

#[derive(Debug, Clone)]
struct TaxiGraphEdge {
    to_node_id: u32,
    distance: u32,
}

/// Precomputed runtime catalog wrapping `TaxiNodes.db2`, `TaxiPath.db2`,
/// `TaxiPathNode.db2`, faction/network bitmasks, and directed `TaxiPathGraph`.
#[derive(Debug, Clone, Default)]
pub struct TaxiNetworkCatalogLikeCpp {
    nodes: HashMap<u32, TaxiNodesDb2Entry>,
    paths_by_pair: HashMap<(u32, u32), TaxiPathEntry>,
    path_nodes_by_path: HashMap<u32, Vec<TaxiPathNodeEntry>>,
    adjacency: HashMap<u32, Vec<TaxiGraphEdge>>,
    all_nodes_mask: Vec<u8>,
    alliance_nodes_mask: Vec<u8>,
    horde_nodes_mask: Vec<u8>,
}

fn node_is_part_of_taxi_network_like_cpp(node: &TaxiNodesDb2Entry) -> bool {
    (node.flags & (TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP | TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP)) != 0
        || matches!(
            node.id,
            1985 | 1986 | 1987 | 2627 | 2628 | 2732 | 2835 | 2843
        )
}

fn set_mask_bit(mask: &mut Vec<u8>, node_id: u32) {
    let Some(index) = node_id.checked_sub(1) else {
        return;
    };
    let byte_idx = (index / 8) as usize;
    let bit = 1u8 << (index % 8);
    if mask.len() <= byte_idx {
        mask.resize(byte_idx + 1, 0);
    }
    mask[byte_idx] |= bit;
}

fn pad_mask_to_u64_blocks(mask: &mut Vec<u8>, min_len: usize) {
    let target = mask.len().max(min_len);
    let aligned = target.div_ceil(8) * 8;
    let aligned = aligned.max(8);
    if mask.len() < aligned {
        mask.resize(aligned, 0);
    }
}

impl TaxiNetworkCatalogLikeCpp {
    /// Build the runtime taxi network from loaded DB2 stores (`DB2Stores.cpp:1501-1555`
    /// and `TaxiPathGraph.cpp:163-188`).
    #[must_use]
    pub fn from_stores_like_cpp(
        nodes_store: &TaxiNodesDb2Store,
        paths_store: &TaxiPathStore,
        path_nodes_store: &TaxiPathNodeStore,
    ) -> Self {
        let mut nodes = HashMap::new();
        let mut all_nodes_mask = Vec::new();
        let mut alliance_nodes_mask = Vec::new();
        let mut horde_nodes_mask = Vec::new();

        for node in nodes_store.entries() {
            if node.id == 0 {
                continue;
            }
            nodes.insert(node.id, node.clone());
            if node_is_part_of_taxi_network_like_cpp(node) {
                set_mask_bit(&mut all_nodes_mask, node.id);
                if (node.flags & TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP) != 0 {
                    set_mask_bit(&mut alliance_nodes_mask, node.id);
                }
                if (node.flags & TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP) != 0 {
                    set_mask_bit(&mut horde_nodes_mask, node.id);
                }
            }
        }

        let max_len = all_nodes_mask
            .len()
            .max(alliance_nodes_mask.len())
            .max(horde_nodes_mask.len());
        pad_mask_to_u64_blocks(&mut all_nodes_mask, max_len);
        pad_mask_to_u64_blocks(&mut alliance_nodes_mask, max_len);
        pad_mask_to_u64_blocks(&mut horde_nodes_mask, max_len);

        let mut path_nodes_by_path: HashMap<u32, Vec<TaxiPathNodeEntry>> = HashMap::new();
        for pn in path_nodes_store.entries() {
            path_nodes_by_path
                .entry(u32::from(pn.path_id))
                .or_default()
                .push(pn.clone());
        }
        for list in path_nodes_by_path.values_mut() {
            list.sort_by_key(|pn| pn.node_index);
        }

        let mut paths_by_pair = HashMap::new();
        let mut adjacency: HashMap<u32, Vec<TaxiGraphEdge>> = HashMap::new();

        for path in paths_store.entries() {
            let from_id = u32::from(path.from_taxi_node);
            let to_id = u32::from(path.to_taxi_node);
            paths_by_pair.insert((from_id, to_id), path.clone());

            if from_id == to_id {
                continue;
            }
            let (Some(from_node), Some(to_node)) = (nodes.get(&from_id), nodes.get(&to_id)) else {
                continue;
            };
            if !node_is_part_of_taxi_network_like_cpp(from_node)
                || !node_is_part_of_taxi_network_like_cpp(to_node)
            {
                continue;
            }

            let distance = compute_edge_distance(path_nodes_by_path.get(&path.id));
            adjacency.entry(from_id).or_default().push(TaxiGraphEdge {
                to_node_id: to_id,
                distance,
            });
        }

        Self {
            nodes,
            paths_by_pair,
            path_nodes_by_path,
            adjacency,
            all_nodes_mask,
            alliance_nodes_mask,
            horde_nodes_mask,
        }
    }

    #[must_use]
    pub fn node(&self, node_id: u32) -> Option<&TaxiNodesDb2Entry> {
        self.nodes.get(&node_id)
    }

    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    #[must_use]
    pub fn all_nodes_mask_like_cpp(&self) -> &[u8] {
        &self.all_nodes_mask
    }

    #[must_use]
    pub fn faction_nodes_mask_like_cpp(&self, is_alliance: bool) -> &[u8] {
        if is_alliance {
            &self.alliance_nodes_mask
        } else {
            &self.horde_nodes_mask
        }
    }

    #[must_use]
    pub fn is_network_node_like_cpp(&self, node_id: u32) -> bool {
        let Some(index) = node_id.checked_sub(1) else {
            return false;
        };
        let byte_idx = (index / 8) as usize;
        let bit = 1u8 << (index % 8);
        self.all_nodes_mask
            .get(byte_idx)
            .is_some_and(|b| (b & bit) == bit)
    }

    /// C++ `ObjectMgr::GetNearestTaxiNode` (`ObjectMgr.cpp:6680-6717`).
    #[must_use]
    pub fn nearest_taxi_node_like_cpp(
        &self,
        x: f32,
        y: f32,
        z: f32,
        map_id: u32,
        is_alliance: bool,
    ) -> Option<u32> {
        let require_flag = if is_alliance {
            TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP
        } else {
            TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP
        };

        let mut found = false;
        let mut best_dist_sq = 10_000.0_f32;
        let mut best_id = 0u32;

        for node in self.nodes.values() {
            if node.continent_id != map_id
                || (node.flags & require_flag) == 0
                || (node.flags & TAXI_NODE_FLAG_IGNORE_FOR_FIND_NEAREST) != 0
                || !self.is_network_node_like_cpp(node.id)
            {
                continue;
            }
            let dx = node.pos.x - x;
            let dy = node.pos.y - y;
            let dz = node.pos.z - z;
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if !found || dist_sq < best_dist_sq {
                found = true;
                best_dist_sq = dist_sq;
                best_id = node.id;
            }
        }

        found.then_some(best_id)
    }

    /// C++ `ObjectMgr::GetTaxiPath` (`ObjectMgr.cpp:6719-6732`).
    #[must_use]
    pub fn get_taxi_path_like_cpp(&self, source: u32, destination: u32) -> Option<(u32, u32)> {
        self.paths_by_pair
            .get(&(source, destination))
            .map(|entry| (entry.id, entry.cost))
    }

    /// Ordered `TaxiPathNode.db2` waypoints for a path ID.
    #[must_use]
    pub fn path_nodes_like_cpp(&self, path_id: u32) -> &[TaxiPathNodeEntry] {
        self.path_nodes_by_path
            .get(&path_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// C++ `ObjectMgr::GetTaxiMountDisplayId` creature-entry selector (`ObjectMgr.cpp:6734-6756`):
    /// Alliance reads `MountCreatureID[1]`, Horde reads `MountCreatureID[0]`.
    #[must_use]
    pub fn mount_creature_id_for_node_like_cpp(
        &self,
        node_id: u32,
        is_alliance: bool,
        allow_alt_team: bool,
    ) -> u32 {
        let Some(node) = self.nodes.get(&node_id) else {
            return 0;
        };
        let primary = if is_alliance {
            node.mount_creature_id[1]
        } else {
            node.mount_creature_id[0]
        };
        if primary > 0 {
            return primary as u32;
        }
        if allow_alt_team {
            let alt = if is_alliance {
                node.mount_creature_id[0]
            } else {
                node.mount_creature_id[1]
            };
            if alt > 0 {
                return alt as u32;
            }
        }
        0
    }

    /// C++ `TaxiPathGraph::GetReachableNodesMask` (`TaxiPathGraph.cpp:245-258`).
    /// Returns an 8-byte-aligned bitmask of every node reachable from `from_node_id`.
    #[must_use]
    pub fn reachable_nodes_mask_like_cpp(&self, from_node_id: u32) -> Vec<u8> {
        let mut mask = vec![0u8; self.all_nodes_mask.len().max(8)];
        if !self.nodes.contains_key(&from_node_id) {
            return mask;
        }

        let mut visited = HashSet::new();
        let mut queue = VecDeque::new();
        visited.insert(from_node_id);
        queue.push_back(from_node_id);

        while let Some(current) = queue.pop_front() {
            set_mask_bit(&mut mask, current);
            if let Some(edges) = self.adjacency.get(&current) {
                for edge in edges {
                    if visited.insert(edge.to_node_id) {
                        queue.push_back(edge.to_node_id);
                    }
                }
            }
        }
        pad_mask_to_u64_blocks(&mut mask, self.all_nodes_mask.len());
        mask
    }

    /// C++ `TaxiPathGraph::GetCompleteNodeRoute` (`TaxiPathGraph.cpp:190-243`):
    /// uses a direct path if one exists, otherwise runs Dijkstra over the
    /// directed taxi graph with faction-flag penalty `0xFFFF`.
    #[must_use]
    pub fn complete_node_route_like_cpp(
        &self,
        from_node_id: u32,
        to_node_id: u32,
        is_alliance: bool,
    ) -> Vec<u32> {
        if from_node_id == to_node_id {
            return Vec::new();
        }
        if self
            .get_taxi_path_like_cpp(from_node_id, to_node_id)
            .is_some()
        {
            return vec![from_node_id, to_node_id];
        }
        if !self.nodes.contains_key(&from_node_id) || !self.nodes.contains_key(&to_node_id) {
            return Vec::new();
        }

        let require_flag = if is_alliance {
            TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP
        } else {
            TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP
        };

        let mut dist: HashMap<u32, u32> = HashMap::new();
        let mut prev: HashMap<u32, u32> = HashMap::new();
        let mut heap: BinaryHeap<Reverse<(u32, u32)>> = BinaryHeap::new();

        dist.insert(from_node_id, 0);
        heap.push(Reverse((0, from_node_id)));

        while let Some(Reverse((cost, u))) = heap.pop() {
            if u == to_node_id {
                break;
            }
            if cost > *dist.get(&u).unwrap_or(&u32::MAX) {
                continue;
            }
            let Some(edges) = self.adjacency.get(&u) else {
                continue;
            };
            for edge in edges {
                let edge_weight = match self.nodes.get(&edge.to_node_id) {
                    Some(node) if (node.flags & require_flag) != 0 => edge.distance,
                    _ => u32::from(u16::MAX),
                };
                let next_cost = cost.saturating_add(edge_weight);
                if next_cost < *dist.get(&edge.to_node_id).unwrap_or(&u32::MAX) {
                    dist.insert(edge.to_node_id, next_cost);
                    prev.insert(edge.to_node_id, u);
                    heap.push(Reverse((next_cost, edge.to_node_id)));
                }
            }
        }

        if !prev.contains_key(&to_node_id) {
            return Vec::new();
        }

        let mut route = Vec::new();
        let mut cur = to_node_id;
        route.push(cur);
        while let Some(&parent) = prev.get(&cur) {
            route.push(parent);
            if parent == from_node_id {
                break;
            }
            cur = parent;
        }
        if route.last().copied() != Some(from_node_id) {
            return Vec::new();
        }
        route.reverse();
        route
    }
}

fn compute_edge_distance(nodes: Option<&Vec<TaxiPathNodeEntry>>) -> u32 {
    let Some(nodes) = nodes else {
        return u32::from(u16::MAX);
    };
    if nodes.len() < 2 {
        return u32::from(u16::MAX);
    }
    let (first, last) = if nodes.len() > 2 {
        (1, nodes.len() - 1)
    } else {
        (0, nodes.len())
    };
    let mut total_dist = 0.0_f32;
    for i in (first + 1)..last {
        if (nodes[i - 1].flags & TAXI_PATH_NODE_FLAG_TELEPORT) != 0 {
            continue;
        }
        if nodes[i - 1].continent_id != nodes[i].continent_id {
            continue;
        }
        let dx = nodes[i].loc.x - nodes[i - 1].loc.x;
        let dy = nodes[i].loc.y - nodes[i - 1].loc.y;
        total_dist += (dx * dx + dy * dy).sqrt();
    }
    (total_dist.round() as u32).clamp(1, u32::from(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Db2Position3;

    fn node(id: u32, continent_id: u32, x: f32, y: f32, z: f32, flags: i32) -> TaxiNodesDb2Entry {
        TaxiNodesDb2Entry {
            id,
            name: format!("Node {id}"),
            pos: Db2Position3 { x, y, z },
            continent_id,
            condition_id: 0,
            character_bit_number: 0,
            flags,
            facing: 0.0,
            mount_creature_id: [2224, 541],
        }
    }

    #[test]
    fn nearest_node_reachable_mask_and_dijkstra_route_work_like_cpp() {
        let nodes = TaxiNodesDb2Store::from_entries([
            node(
                2,
                0,
                -8835.0,
                490.0,
                109.6,
                TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            ),
            node(
                6,
                0,
                -4821.0,
                -1152.0,
                502.2,
                TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            ),
            node(
                7,
                0,
                -3793.0,
                -824.0,
                14.0,
                TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            ),
            node(
                23,
                1,
                1676.0,
                -4313.0,
                61.5,
                TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP,
            ),
        ]);
        let paths = TaxiPathStore::from_entries([
            TaxiPathEntry {
                id: 10,
                from_taxi_node: 2,
                to_taxi_node: 6,
                cost: 50,
            },
            TaxiPathEntry {
                id: 11,
                from_taxi_node: 6,
                to_taxi_node: 7,
                cost: 75,
            },
        ]);
        let path_nodes = TaxiPathNodeStore::from_entries([
            TaxiPathNodeEntry {
                id: 1,
                loc: Db2Position3 {
                    x: -8835.0,
                    y: 490.0,
                    z: 109.6,
                },
                path_id: 10,
                node_index: 0,
                continent_id: 0,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
            TaxiPathNodeEntry {
                id: 2,
                loc: Db2Position3 {
                    x: -4821.0,
                    y: -1152.0,
                    z: 502.2,
                },
                path_id: 10,
                node_index: 1,
                continent_id: 0,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
            TaxiPathNodeEntry {
                id: 3,
                loc: Db2Position3 {
                    x: -4821.0,
                    y: -1152.0,
                    z: 502.2,
                },
                path_id: 11,
                node_index: 0,
                continent_id: 0,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
            TaxiPathNodeEntry {
                id: 4,
                loc: Db2Position3 {
                    x: -3793.0,
                    y: -824.0,
                    z: 14.0,
                },
                path_id: 11,
                node_index: 1,
                continent_id: 0,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
        ]);

        let catalog = TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(&nodes, &paths, &path_nodes);
        assert_eq!(
            catalog.nearest_taxi_node_like_cpp(-8830.0, 492.0, 110.0, 0, true),
            Some(2)
        );
        assert_eq!(
            catalog.nearest_taxi_node_like_cpp(-8830.0, 492.0, 110.0, 0, false),
            None
        );
        assert_eq!(
            catalog.complete_node_route_like_cpp(2, 7, true),
            vec![2, 6, 7]
        );
        assert_eq!(
            catalog.mount_creature_id_for_node_like_cpp(2, true, false),
            541
        );
        assert_eq!(
            catalog.mount_creature_id_for_node_like_cpp(2, false, false),
            2224
        );

        let reachable = catalog.reachable_nodes_mask_like_cpp(2);
        assert_eq!(reachable.len() % 8, 0);
        // Bits for nodes 2, 6, 7 are set (1-based: 1, 5, 6); node 23 (Kalimdor Horde) is not.
        assert_ne!(reachable[0] & (1 << 1), 0);
        assert_ne!(reachable[0] & (1 << 5), 0);
        assert_ne!(reachable[0] & (1 << 6), 0);
        assert_eq!(reachable[2] & (1 << 6), 0);
    }

    #[test]
    fn loads_real_343_taxi_db2_stores_when_present() {
        let data_dir = "/home/server/woltk-server-core/Data";
        if !std::path::Path::new(data_dir)
            .join("dbc/enUS/TaxiNodes.db2")
            .exists()
        {
            return;
        }
        let nodes = TaxiNodesDb2Store::load(data_dir, "enUS").expect("TaxiNodes.db2");
        let paths = TaxiPathStore::load(data_dir, "enUS").expect("TaxiPath.db2");
        let path_nodes = TaxiPathNodeStore::load(data_dir, "enUS").expect("TaxiPathNode.db2");
        let catalog = TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(&nodes, &paths, &path_nodes);
        assert!(catalog.node(2).is_some(), "Stormwind taxi node 2 must load");
        assert!(catalog.node(6).is_some(), "Ironforge taxi node 6 must load");
        let route = catalog.complete_node_route_like_cpp(2, 6, true);
        assert!(route.len() >= 2, "expected route 2 -> 6, got {route:?}");
        assert_eq!(route.first().copied(), Some(2));
        assert_eq!(route.last().copied(), Some(6));
    }
}
