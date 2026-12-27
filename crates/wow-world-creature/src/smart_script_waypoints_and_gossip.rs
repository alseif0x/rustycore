// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.39 SmartAI Waypoint runner (`SMART_ACTION_WP_START`/`PAUSE`/
//! `STOP`/`RESUME`, `SMART_EVENT_WAYPOINT_REACHED`/`ENDED`) and Gossip script
//! dispatcher (`SMART_EVENT_GOSSIP_HELLO`/`SELECT`, `SMART_ACTION_SEND_GOSSIP_MENU`/
//! `CLOSE_GOSSIP`, L7 / #48).

use std::collections::HashMap;

use wow_ai::{
    SmartActionOutput, SmartEventContext, SmartEventType, SmartScriptRuntime, SmartScriptStore,
};
use wow_core::{ObjectGuid, Position};
use wow_movement::{WaypointMoveType, WaypointMovementGenerator, WaypointNode, WaypointPath};
use wow_persistence::{
    CanonicalSpawnCatalogLoadOutcomeLikeCpp, CanonicalSpawnCatalogPersistencePortLikeCpp,
    WaypointPathCatalogLikeCpp,
};

/// `WAYPOINT_PATH_FLAG_FOLLOW_PATH_BACKWARDS_FROM_END_TO_START` (`WaypointDefines.h`).
pub const SMART_WAYPOINT_FLAG_FOLLOW_BACKWARDS_LIKE_CPP: u8 = 0x01;

/// Per-path metadata loaded from 3.4.3 `waypoint_path` (`MoveType`, `Flags`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartWaypointPathMetaLikeCpp {
    pub move_type: WaypointMoveType,
    pub flags: u8,
    pub follow_backwards: bool,
}

impl Default for SmartWaypointPathMetaLikeCpp {
    fn default() -> Self {
        Self {
            move_type: WaypointMoveType::Walk,
            flags: 0,
            follow_backwards: false,
        }
    }
}

/// Summary report produced when hydrating [`SmartWaypointPathCatalogLikeCpp`] from
/// 3.4.3 `waypoint_path` / `waypoint_path_node` DB rows (`WaypointManager.cpp:42-145`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SmartWaypointPathLoadReportLikeCpp {
    pub path_rows: usize,
    pub paths_loaded: usize,
    pub skipped_invalid_move_type: usize,
    pub node_rows: usize,
    pub nodes_loaded: usize,
    pub skipped_missing_path: usize,
    pub empty_paths: usize,
}

/// One waypoint node in a SmartAI waypoint path (`waypoint_path_node` table in 3.4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartWaypointNodeLikeCpp {
    pub point_id: u32,
    pub position: Position,
    pub delay_ms: u32,
}

/// Catalog of SmartAI waypoint paths keyed by `path_id` (`sWaypointMgr` in 3.4.3 `SmartAI.cpp:82`).
#[derive(Debug, Clone, Default)]
pub struct SmartWaypointPathCatalogLikeCpp {
    paths: HashMap<u32, Vec<SmartWaypointNodeLikeCpp>>,
    meta: HashMap<u32, SmartWaypointPathMetaLikeCpp>,
    node_orientations: HashMap<(u32, u32), f32>,
}

impl SmartWaypointPathCatalogLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_path_like_cpp(&mut self, path_id: u32, mut nodes: Vec<SmartWaypointNodeLikeCpp>) {
        nodes.sort_by_key(|n| n.point_id);
        self.paths.insert(path_id, nodes);
        self.meta.entry(path_id).or_default();
    }

    pub fn insert_path_with_meta_like_cpp(
        &mut self,
        path_id: u32,
        meta: SmartWaypointPathMetaLikeCpp,
        mut nodes: Vec<SmartWaypointNodeLikeCpp>,
    ) {
        nodes.sort_by_key(|n| n.point_id);
        self.paths.insert(path_id, nodes);
        self.meta.insert(path_id, meta);
    }

    /// Hydrate from SQLx-free `waypoint_path` + `waypoint_path_node` persistence rows,
    /// mirroring C++ 3.4.3 `WaypointMgr::Load` (`WaypointManager.cpp:42-145`).
    #[must_use]
    pub fn from_persistence_catalog_like_cpp(
        catalog: &WaypointPathCatalogLikeCpp,
    ) -> (Self, SmartWaypointPathLoadReportLikeCpp) {
        let mut out = Self::new();
        let mut report = SmartWaypointPathLoadReportLikeCpp::default();

        for row in &catalog.paths {
            report.path_rows += 1;
            let Some(move_type) = WaypointMoveType::from_u8_like_cpp(row.move_type) else {
                report.skipped_invalid_move_type += 1;
                continue;
            };
            let meta = SmartWaypointPathMetaLikeCpp {
                move_type,
                flags: row.flags,
                follow_backwards: (row.flags & SMART_WAYPOINT_FLAG_FOLLOW_BACKWARDS_LIKE_CPP) != 0,
            };
            out.paths.insert(row.path_id, Vec::new());
            out.meta.insert(row.path_id, meta);
            report.paths_loaded += 1;
        }

        for row in &catalog.nodes {
            report.node_rows += 1;
            let Some(nodes) = out.paths.get_mut(&row.path_id) else {
                report.skipped_missing_path += 1;
                continue;
            };
            let mut x = row.x;
            let mut y = row.y;
            wow_map::normalize_map_coord(&mut x);
            wow_map::normalize_map_coord(&mut y);
            nodes.push(SmartWaypointNodeLikeCpp {
                point_id: row.node_id,
                position: Position::new(x, y, row.z, row.orientation.unwrap_or(0.0)),
                delay_ms: row.delay,
            });
            if let Some(o) = row.orientation {
                out.node_orientations.insert((row.path_id, row.node_id), o);
            }
            report.nodes_loaded += 1;
        }

        for nodes in out.paths.values_mut() {
            nodes.sort_by_key(|n| n.point_id);
            if nodes.is_empty() {
                report.empty_paths += 1;
            }
        }

        (out, report)
    }

    /// Build directly from already-loaded canonical [`WaypointPath`] definitions (e.g.
    /// `WaypointPathStoreLikeCpp`) without re-querying MariaDB.
    #[must_use]
    pub fn from_movement_paths_like_cpp<'a>(
        paths: impl IntoIterator<Item = &'a WaypointPath>,
    ) -> Self {
        let mut out = Self::new();
        for path in paths {
            let back = path.follow_path_backwards_from_end_to_start;
            let meta = SmartWaypointPathMetaLikeCpp {
                move_type: path.move_type,
                flags: u8::from(back) * SMART_WAYPOINT_FLAG_FOLLOW_BACKWARDS_LIKE_CPP,
                follow_backwards: back,
            };
            let mut nodes = Vec::with_capacity(path.nodes.len());
            for node in &path.nodes {
                let p = node.position;
                let o = node.orientation.unwrap_or(p.orientation);
                if let Some(explicit) = node.orientation {
                    out.node_orientations.insert((path.id, node.id), explicit);
                }
                nodes.push(SmartWaypointNodeLikeCpp {
                    point_id: node.id,
                    position: Position::new(p.x, p.y, p.z, o),
                    delay_ms: u32::try_from(node.delay_ms.max(0)).unwrap_or(0),
                });
            }
            out.insert_path_with_meta_like_cpp(path.id, meta, nodes);
        }
        out
    }

    #[must_use]
    pub fn path(&self, path_id: u32) -> Option<&[SmartWaypointNodeLikeCpp]> {
        self.paths.get(&path_id).map(Vec::as_slice)
    }

    #[must_use]
    pub fn path_meta(&self, path_id: u32) -> Option<SmartWaypointPathMetaLikeCpp> {
        self.meta.get(&path_id).copied()
    }

    #[must_use]
    pub fn to_waypoint_generator_like_cpp(
        &self,
        path_id: u32,
        run: bool,
        repeat: bool,
    ) -> Option<WaypointMovementGenerator> {
        let raw = self.paths.get(&path_id).filter(|v| !v.is_empty())?;
        let m = self.meta.get(&path_id).copied().unwrap_or_default();
        let mut nodes = Vec::with_capacity(raw.len());
        for n in raw {
            let (id, p, d) = (n.point_id, n.position, n.delay_ms);
            let o = self.node_orientations.get(&(path_id, id)).copied();
            nodes.push(WaypointNode::from_parts_like_cpp(id, p, o, d, m.move_type));
        }
        let p = WaypointPath::with_meta_like_cpp(path_id, nodes, m.move_type, m.follow_backwards);
        let wp = WaypointMovementGenerator::from_smart_path_like_cpp(p, run, repeat);
        Some(wp)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }
}

/// Async loader hydrating [`SmartWaypointPathCatalogLikeCpp`] from the canonical SQLx-free
/// `CanonicalSpawnCatalogPersistencePortLikeCpp` (`waypoint_path` + `waypoint_path_node`).
pub async fn load_smart_waypoint_catalog_from_port_like_cpp(
    port: &dyn CanonicalSpawnCatalogPersistencePortLikeCpp,
) -> Result<
    (
        SmartWaypointPathCatalogLikeCpp,
        SmartWaypointPathLoadReportLikeCpp,
    ),
    String,
> {
    match port.load_waypoint_paths_like_cpp().await {
        CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(catalog) => {
            Ok(SmartWaypointPathCatalogLikeCpp::from_persistence_catalog_like_cpp(&catalog))
        }
        CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => Err(reason),
    }
}

/// Per-creature active SmartAI waypoint traversal state (`SmartAI::StartPath`, `SmartAI.cpp`).
#[derive(Debug, Clone, Default)]
pub struct SmartWaypointRunnerLikeCpp {
    pub active: bool,
    pub path_id: u32,
    pub run: bool,
    pub repeat: bool,
    pub quest_id: u32,
    pub despawn_time_ms: u32,
    pub next_index: usize,
    pub reversing: bool,
    pub pause_remaining_ms: u32,
    pub paused_indefinitely: bool,
}

/// One tick outcome produced by [`SmartWaypointRunnerLikeCpp::tick_like_cpp`].
#[derive(Debug, Clone, Default)]
pub struct SmartWaypointTickOutcomeLikeCpp {
    pub new_position: Option<Position>,
    pub reached_points: Vec<u32>,
    pub path_ended: bool,
    pub updated_home_position: Option<Position>,
    pub emitted_actions: Vec<SmartActionOutput>,
}

impl SmartWaypointTickOutcomeLikeCpp {
    pub fn sync_home_position_on_creature_like_cpp(
        &self,
        creature: &mut wow_entities::Creature,
        on_transport: bool,
    ) {
        if self.path_ended
            && !on_transport
            && let Some(pos) = self.updated_home_position
        {
            creature.set_ai_home_position(pos);
        }
    }
}

impl SmartWaypointRunnerLikeCpp {
    pub fn start_path_like_cpp(
        &mut self,
        path_id: u32,
        run: bool,
        repeat: bool,
        quest_id: u32,
        despawn_time_ms: u32,
    ) {
        self.active = true;
        self.path_id = path_id;
        self.run = run;
        self.repeat = repeat;
        self.quest_id = quest_id;
        self.despawn_time_ms = despawn_time_ms;
        self.next_index = 0;
        self.reversing = false;
        self.pause_remaining_ms = 0;
        self.paused_indefinitely = false;
    }

    /// Start a SmartAI waypoint path validated against `catalog`, optionally beginning at
    /// `start_node_id` (`SmartAI::StartPath(pathId, repeat, invoker, nodeId)`, `SmartAI.cpp:48-91`).
    /// Returns `false` when `path_id == 0`, missing from `catalog`, or empty.
    #[allow(clippy::too_many_arguments)]
    pub fn start_path_from_node_like_cpp(
        &mut self,
        path_id: u32,
        run_fallback: bool,
        repeat: bool,
        quest_id: u32,
        despawn_time_ms: u32,
        start_node_id: u32,
        catalog: &SmartWaypointPathCatalogLikeCpp,
    ) -> bool {
        if path_id == 0 {
            return false;
        }
        let Some(nodes) = catalog.path(path_id) else {
            return false;
        };
        if nodes.is_empty() {
            return false;
        }
        let run = catalog.path_meta(path_id).map_or(run_fallback, |meta| {
            meta.move_type == WaypointMoveType::Run || run_fallback
        });
        let start_idx = if start_node_id == 0 {
            0
        } else {
            nodes
                .iter()
                .position(|n| n.point_id == start_node_id)
                .unwrap_or(0)
        };
        self.start_path_like_cpp(path_id, run, repeat, quest_id, despawn_time_ms);
        self.next_index = start_idx;
        true
    }

    pub fn pause_like_cpp(&mut self, duration_ms: u32) {
        if !self.active {
            return;
        }
        if duration_ms == 0 {
            self.paused_indefinitely = true;
            self.pause_remaining_ms = 0;
        } else {
            self.paused_indefinitely = false;
            self.pause_remaining_ms = duration_ms;
        }
    }

    pub fn resume_like_cpp(&mut self) {
        self.paused_indefinitely = false;
        self.pause_remaining_ms = 0;
    }

    pub fn stop_like_cpp(&mut self) {
        self.active = false;
        self.paused_indefinitely = false;
        self.pause_remaining_ms = 0;
    }

    /// Apply any waypoint control action emitted by a `SmartScriptRuntime`.
    pub fn apply_action_like_cpp(&mut self, action: &SmartActionOutput) -> bool {
        match *action {
            SmartActionOutput::WpStart {
                run,
                path_id,
                repeat,
                quest_id,
                despawn_time_ms,
                ..
            } => {
                self.start_path_like_cpp(path_id, run, repeat, quest_id, despawn_time_ms);
                true
            }
            SmartActionOutput::WpPause { duration_ms } => {
                self.pause_like_cpp(duration_ms);
                true
            }
            SmartActionOutput::WpResume => {
                self.resume_like_cpp();
                true
            }
            SmartActionOutput::WpStop { .. } => {
                self.stop_like_cpp();
                true
            }
            _ => false,
        }
    }

    /// Advance creature movement along its active SmartAI waypoint path and fire
    /// `SmartEventType::WaypointReached (40)` / `WaypointEnded (58)` into `runtime`.
    pub fn tick_like_cpp(
        &mut self,
        current_pos: Position,
        speed_yards_per_sec: f32,
        diff_ms: u32,
        catalog: &SmartWaypointPathCatalogLikeCpp,
        runtime: &mut SmartScriptRuntime,
        store: Option<&SmartScriptStore>,
    ) -> SmartWaypointTickOutcomeLikeCpp {
        let mut out = SmartWaypointTickOutcomeLikeCpp::default();
        if !self.active || self.paused_indefinitely {
            return out;
        }
        let move_diff_ms = if self.pause_remaining_ms > 0 {
            if diff_ms > self.pause_remaining_ms {
                let leftover = diff_ms - self.pause_remaining_ms;
                self.pause_remaining_ms = 0;
                leftover
            } else {
                self.pause_remaining_ms -= diff_ms;
                return out;
            }
        } else {
            diff_ms
        };
        let Some(nodes) = catalog.path(self.path_id) else {
            self.active = false;
            return out;
        };
        if nodes.is_empty() || self.next_index >= nodes.len() {
            self.active = false;
            return out;
        }

        let target = nodes[self.next_index];
        let dx = target.position.x - current_pos.x;
        let dy = target.position.y - current_pos.y;
        let dz = target.position.z - current_pos.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let max_step = speed_yards_per_sec.max(0.1) * (move_diff_ms as f32 / 1000.0);

        if dist <= max_step + 0.05 {
            out.new_position = Some(target.position);
            out.reached_points.push(target.point_id);
            let ctx = SmartEventContext {
                var0: target.point_id,
                var1: self.path_id,
                ..SmartEventContext::default()
            };
            let reached_actions =
                runtime.process_events_for(SmartEventType::WaypointReached, &ctx, store);
            for act in &reached_actions {
                self.apply_action_like_cpp(act);
            }
            out.emitted_actions.extend(reached_actions);

            // C++ `WaypointMovementGenerator::OnArrived` (`WaypointMovementGenerator.cpp:272`)
            // -> `SmartAI::MovementInform(WAYPOINT_MOTION_TYPE = 2, node.id)` (`SmartAI.cpp:374-380`).
            const WAYPOINT_MOTION_TYPE_LIKE_CPP: u32 = 2;
            let inform_ctx = SmartEventContext {
                var0: WAYPOINT_MOTION_TYPE_LIKE_CPP,
                var1: target.point_id,
                ..SmartEventContext::default()
            };
            let inform_actions =
                runtime.process_events_for(SmartEventType::MovementInform, &inform_ctx, store);
            for act in &inform_actions {
                self.apply_action_like_cpp(act);
            }
            out.emitted_actions.extend(inform_actions);

            if target.delay_ms > 0 && self.active && !self.paused_indefinitely {
                self.pause_remaining_ms = self.pause_remaining_ms.max(target.delay_ms);
            }

            let follow_backwards = catalog
                .path_meta(self.path_id)
                .is_some_and(|meta| meta.follow_backwards && nodes.len() >= 2);
            if follow_backwards && self.reversing {
                if self.next_index > 0 {
                    self.next_index -= 1;
                } else if self.repeat && self.active {
                    self.reversing = false;
                    self.next_index = 1;
                } else {
                    out.path_ended = true;
                }
            } else if self.next_index + 1 < nodes.len() {
                self.next_index += 1;
            } else if follow_backwards && self.active {
                self.reversing = true;
                self.next_index = nodes.len() - 2;
            } else if self.repeat && self.active {
                self.next_index = 0;
            } else {
                out.path_ended = true;
            }
            if out.path_ended {
                self.active = false;
                out.updated_home_position = Some(target.position);
                let end = runtime.process_events_for(SmartEventType::WaypointEnded, &ctx, store);
                out.emitted_actions.extend(end);
            }
        } else {
            let ratio = max_step / dist;
            let orientation = dy.atan2(dx);
            out.new_position = Some(Position::new(
                current_pos.x + dx * ratio,
                current_pos.y + dy * ratio,
                current_pos.z + dz * ratio,
                orientation,
            ));
        }
        out
    }
}

/// Structured result of dispatching `GossipHello (64)` or `GossipSelect (62)` to SmartAI.
#[derive(Debug, Clone, Default)]
pub struct SmartGossipDispatchOutcomeLikeCpp {
    pub close_gossip: bool,
    pub send_gossip_menu: Option<(u32, u32)>,
    pub actions: Vec<SmartActionOutput>,
}

/// Dispatch `SMART_EVENT_GOSSIP_HELLO (64)` (`SmartAI::OnGossipHello`) on a creature's SmartAI.
pub fn dispatch_smart_gossip_hello_like_cpp(
    runtime: &mut SmartScriptRuntime,
    player_guid: ObjectGuid,
    store: Option<&SmartScriptStore>,
) -> SmartGossipDispatchOutcomeLikeCpp {
    let ctx = SmartEventContext {
        invoker: Some(player_guid),
        ..SmartEventContext::default()
    };
    collect_gossip_outcome(runtime.process_events_for(SmartEventType::GossipHello, &ctx, store))
}

/// Dispatch `SMART_EVENT_GOSSIP_SELECT (62)` (`SmartAI::OnGossipSelect`) on a creature's SmartAI.
pub fn dispatch_smart_gossip_select_like_cpp(
    runtime: &mut SmartScriptRuntime,
    player_guid: ObjectGuid,
    menu_id: u32,
    option_id: u32,
    store: Option<&SmartScriptStore>,
) -> SmartGossipDispatchOutcomeLikeCpp {
    let ctx = SmartEventContext {
        invoker: Some(player_guid),
        var0: menu_id,
        var1: option_id,
        ..SmartEventContext::default()
    };
    collect_gossip_outcome(runtime.process_events_for(SmartEventType::GossipSelect, &ctx, store))
}

fn collect_gossip_outcome(actions: Vec<SmartActionOutput>) -> SmartGossipDispatchOutcomeLikeCpp {
    let mut out = SmartGossipDispatchOutcomeLikeCpp::default();
    for act in actions {
        match act {
            SmartActionOutput::CloseGossip => out.close_gossip = true,
            SmartActionOutput::SendGossipMenu {
                menu_id, option_id, ..
            } => out.send_gossip_menu = Some((menu_id, option_id)),
            other => out.actions.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_ai::{SmartActionType, SmartScriptHolder, SmartScriptType};

    fn holder(
        entry: i64,
        source_type: SmartScriptType,
        event_id: u32,
        event: SmartEventType,
        ep: [u32; 4],
        action: SmartActionType,
        ap: [u32; 6],
    ) -> SmartScriptHolder {
        SmartScriptHolder {
            entry_or_guid: entry,
            source_type,
            event_id,
            link: 0,
            difficulties: Vec::new(),
            event_type: event as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 0,
            event_params: [ep[0], ep[1], ep[2], ep[3], 0],
            event_param_string: String::new(),
            action_type: action as u8,
            action_params: [ap[0], ap[1], ap[2], ap[3], ap[4], ap[5], 0],
            target_type: 1,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        }
    }

    #[test]
    fn smart_gossip_select_starts_waypoint_path_and_fires_reached_and_ended() {
        // GossipSelect(menu=500, option=1) -> CloseGossip (link=1) -> WpStart(run=1, path=900, repeat=0)
        let mut gossip_ev = holder(
            12345,
            SmartScriptType::Creature,
            0,
            SmartEventType::GossipSelect,
            [500, 1, 0, 0],
            SmartActionType::CloseGossip,
            [0; 6],
        );
        gossip_ev.link = 1;
        let wp_link = holder(
            12345,
            SmartScriptType::Creature,
            1,
            SmartEventType::Link,
            [0; 4],
            SmartActionType::WpStart,
            [1, 900, 0, 0, 0, 0],
        );
        // WaypointReached(point=1, path=900) -> WpPause(1000ms)
        let wp_reach = holder(
            12345,
            SmartScriptType::Creature,
            2,
            SmartEventType::WaypointReached,
            [1, 900, 0, 0],
            SmartActionType::WpPause,
            [1000, 0, 0, 0, 0, 0],
        );
        // WaypointEnded(point=2, path=900) -> Talk(text_group=3)
        let wp_end = holder(
            12345,
            SmartScriptType::Creature,
            3,
            SmartEventType::WaypointEnded,
            [2, 900, 0, 0],
            SmartActionType::Talk,
            [3, 0, 0, 0, 0, 0],
        );
        let store = SmartScriptStore::from_rows(vec![gossip_ev, wp_link, wp_reach, wp_end]);
        let mut rt = SmartScriptRuntime::new(store.get_script_for_creature(12345, 0), 1);
        let player = ObjectGuid::create_player(1, 55);
        let gossip_out =
            dispatch_smart_gossip_select_like_cpp(&mut rt, player, 500, 1, Some(&store));
        assert!(gossip_out.close_gossip);
        assert_eq!(gossip_out.actions.len(), 1);

        let mut runner = SmartWaypointRunnerLikeCpp::default();
        assert!(runner.apply_action_like_cpp(&gossip_out.actions[0]));
        assert!(runner.active);

        let mut paths = SmartWaypointPathCatalogLikeCpp::new();
        paths.insert_path_like_cpp(
            900,
            vec![
                SmartWaypointNodeLikeCpp {
                    point_id: 1,
                    position: Position::new(10.0, 0.0, 0.0, 0.0),
                    delay_ms: 0,
                },
                SmartWaypointNodeLikeCpp {
                    point_id: 2,
                    position: Position::new(20.0, 0.0, 0.0, 0.0),
                    delay_ms: 0,
                },
            ],
        );

        // Move 10 yards at 10 yd/s in 1000ms -> reaches point 1 -> triggers WpPause(1000ms).
        let t1 = runner.tick_like_cpp(
            Position::new(0.0, 0.0, 0.0, 0.0),
            10.0,
            1000,
            &paths,
            &mut rt,
            Some(&store),
        );
        assert_eq!(t1.reached_points, vec![1]);
        assert_eq!(runner.pause_remaining_ms, 1000);

        // Next 1000ms consumes the pause without moving.
        let t2 = runner.tick_like_cpp(
            t1.new_position.unwrap(),
            10.0,
            1000,
            &paths,
            &mut rt,
            Some(&store),
        );
        assert!(t2.new_position.is_none());
        assert_eq!(runner.pause_remaining_ms, 0);

        // Next 1000ms reaches point 2 -> ends path & emits Talk(3).
        let t3 = runner.tick_like_cpp(
            t1.new_position.unwrap(),
            10.0,
            1000,
            &paths,
            &mut rt,
            Some(&store),
        );
        assert_eq!(t3.reached_points, vec![2]);
        assert!(t3.path_ended);
        assert!(!runner.active);
        assert!(matches!(
            t3.emitted_actions.first(),
            Some(SmartActionOutput::Talk { group_id: 3, .. })
        ));
    }

    #[test]
    fn loads_smart_waypoints_from_db_persistence_catalog_and_movement_paths_like_cpp() {
        use std::future::Future;
        use std::pin::Pin;
        use std::task::{Context, Poll, Waker};
        use wow_persistence::{
            AreaTriggerSpawnPersistenceRowLikeCpp, CreatureFormationPersistenceRowLikeCpp,
            CreatureSpawnPersistenceRowLikeCpp, GameObjectSpawnPersistenceRowLikeCpp,
            LinkedRespawnPersistenceRowLikeCpp, PersistenceFutureLikeCpp,
            PoolAutospawnCandidatePersistenceRowLikeCpp, PoolMemberKindPersistenceLikeCpp,
            PoolMemberPersistenceRowLikeCpp, PoolTemplatePersistenceRowLikeCpp,
            SpawnGroupMemberPersistenceRowLikeCpp, WaypointPathNodePersistenceRowLikeCpp,
            WaypointPathPersistenceRowLikeCpp,
        };

        struct FakeSpawnPort(Result<WaypointPathCatalogLikeCpp, String>);
        impl CanonicalSpawnCatalogPersistencePortLikeCpp for FakeSpawnPort {
            fn load_creature_spawns_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<CreatureSpawnPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_waypoint_paths_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<WaypointPathCatalogLikeCpp>,
            > {
                let res = self.0.clone();
                Box::pin(async move {
                    match res {
                        Ok(cat) => CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(cat),
                        Err(reason) => CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason },
                    }
                })
            }
            fn load_creature_formations_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<
                    Vec<CreatureFormationPersistenceRowLikeCpp>,
                >,
            > {
                unimplemented!()
            }
            fn load_gameobject_spawns_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<GameObjectSpawnPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_area_trigger_spawns_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<AreaTriggerSpawnPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_linked_respawns_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<LinkedRespawnPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_pool_templates_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolTemplatePersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_pool_members_like_cpp(
                &self,
                _kind: PoolMemberKindPersistenceLikeCpp,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<PoolMemberPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
            fn load_pool_autospawn_candidates_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<
                    Vec<PoolAutospawnCandidatePersistenceRowLikeCpp>,
                >,
            > {
                unimplemented!()
            }
            fn load_spawn_group_members_like_cpp(
                &self,
            ) -> PersistenceFutureLikeCpp<
                '_,
                CanonicalSpawnCatalogLoadOutcomeLikeCpp<Vec<SpawnGroupMemberPersistenceRowLikeCpp>>,
            > {
                unimplemented!()
            }
        }

        fn poll_ready<F: Future>(fut: F) -> F::Output {
            let mut fut = Box::pin(fut);
            let waker = Waker::noop();
            let mut cx = Context::from_waker(waker);
            match Pin::as_mut(&mut fut).poll(&mut cx) {
                Poll::Ready(out) => out,
                Poll::Pending => panic!("fake persistence future unexpectedly returned Pending"),
            }
        }

        // 1. DB catalog with valid backwards Run path (700), empty Walk path (701), invalid move_type (702),
        //    unordered nodes, and orphan node (999).
        let db_catalog = WaypointPathCatalogLikeCpp {
            paths: vec![
                WaypointPathPersistenceRowLikeCpp {
                    path_id: 700,
                    move_type: 1, // Run
                    flags: SMART_WAYPOINT_FLAG_FOLLOW_BACKWARDS_LIKE_CPP,
                },
                WaypointPathPersistenceRowLikeCpp {
                    path_id: 701,
                    move_type: 0, // Walk, empty
                    flags: 0,
                },
                WaypointPathPersistenceRowLikeCpp {
                    path_id: 702,
                    move_type: 9, // invalid
                    flags: 0,
                },
            ],
            nodes: vec![
                WaypointPathNodePersistenceRowLikeCpp {
                    path_id: 700,
                    node_id: 2,
                    x: 20.0,
                    y: 0.0,
                    z: 0.0,
                    orientation: Some(1.5),
                    delay: 0,
                },
                WaypointPathNodePersistenceRowLikeCpp {
                    path_id: 700,
                    node_id: 1,
                    x: 10.0,
                    y: 0.0,
                    z: 0.0,
                    orientation: None,
                    delay: 0,
                },
                WaypointPathNodePersistenceRowLikeCpp {
                    path_id: 999, // orphan
                    node_id: 1,
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                    orientation: None,
                    delay: 0,
                },
            ],
        };
        let port = FakeSpawnPort(Ok(db_catalog));
        let (catalog, report) =
            poll_ready(load_smart_waypoint_catalog_from_port_like_cpp(&port)).unwrap();
        assert_eq!(report.paths_loaded, 2);
        assert_eq!(report.skipped_invalid_move_type, 1);
        assert_eq!(report.nodes_loaded, 2);
        assert_eq!(report.skipped_missing_path, 1);
        assert_eq!(report.empty_paths, 1);
        assert_eq!(catalog.len(), 2);
        assert!(!catalog.is_empty());

        let nodes = catalog.path(700).unwrap();
        assert_eq!(nodes[0].point_id, 1);
        assert_eq!(nodes[1].point_id, 2);
        assert_eq!(
            catalog.path_meta(700).unwrap().move_type,
            WaypointMoveType::Run
        );
        assert!(catalog.path_meta(700).unwrap().follow_backwards);

        // Missing or empty path returns false on start_path_from_node_like_cpp.
        let mut runner = SmartWaypointRunnerLikeCpp::default();
        assert!(!runner.start_path_from_node_like_cpp(0, false, false, 0, 0, 0, &catalog));
        assert!(!runner.start_path_from_node_like_cpp(701, false, false, 0, 0, 0, &catalog));
        assert!(!runner.start_path_from_node_like_cpp(999, false, false, 0, 0, 0, &catalog));

        // Valid backwards path starting at node 2 reverses to node 1 then ends!
        assert!(runner.start_path_from_node_like_cpp(700, false, false, 0, 0, 2, &catalog));
        assert!(runner.run);
        let mut rt = SmartScriptRuntime::new(&[], 1);
        let step1 = runner.tick_like_cpp(
            Position::new(15.0, 0.0, 0.0, 0.0),
            10.0,
            1000,
            &catalog,
            &mut rt,
            None,
        );
        assert_eq!(step1.reached_points, vec![2]);
        assert!(!step1.path_ended);
        assert!(runner.reversing);
        let step2 = runner.tick_like_cpp(
            step1.new_position.unwrap(),
            10.0,
            1500,
            &catalog,
            &mut rt,
            None,
        );
        assert_eq!(step2.reached_points, vec![1]);
        assert!(step2.path_ended);
        assert!(!runner.active);
        let g = catalog.to_waypoint_generator_like_cpp(700, false, false);
        let wp = g.as_ref().unwrap().path_like_cpp().unwrap();
        let n = &wp.nodes;
        assert_eq!(wp.move_type, WaypointMoveType::Run);
        assert_eq!(n[1].move_type, WaypointMoveType::Run);
        assert_eq!((n[0].orientation, n[1].orientation), (None, Some(1.5)));
        let mut c = wow_entities::Creature::new(false);
        step2.sync_home_position_on_creature_like_cpp(&mut c, true);
        assert_eq!(c.home_position(), Position::ZERO);
        step2.sync_home_position_on_creature_like_cpp(&mut c, false);
        assert_eq!(c.home_position(), Position::new(10.0, 0.0, 0.0, 0.0));

        // 2. DB error propagates cleanly.
        let err_port = FakeSpawnPort(Err("db offline".to_string()));
        let err =
            poll_ready(load_smart_waypoint_catalog_from_port_like_cpp(&err_port)).unwrap_err();
        assert_eq!(err, "db offline");

        // 3. Direct movement-path adapter preserves nodes & move type.
        let mut mp = WaypointPath::new(
            888,
            vec![WaypointNode::new(1, 5.0, 6.0, 7.0).with_delay(500)],
        );
        mp.move_type = WaypointMoveType::Run;
        let from_mp = SmartWaypointPathCatalogLikeCpp::from_movement_paths_like_cpp([&mp]);
        assert_eq!(from_mp.path(888).unwrap()[0].delay_ms, 500);
        assert_eq!(
            from_mp.path_meta(888).unwrap().move_type,
            WaypointMoveType::Run
        );
    }
}
