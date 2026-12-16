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

/// One waypoint node in a SmartAI waypoint path (`waypoints` table).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmartWaypointNodeLikeCpp {
    pub point_id: u32,
    pub position: Position,
    pub delay_ms: u32,
}

/// Catalog of SmartAI waypoint paths keyed by `path_id`.
#[derive(Debug, Clone, Default)]
pub struct SmartWaypointPathCatalogLikeCpp {
    paths: HashMap<u32, Vec<SmartWaypointNodeLikeCpp>>,
}

impl SmartWaypointPathCatalogLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_path_like_cpp(&mut self, path_id: u32, mut nodes: Vec<SmartWaypointNodeLikeCpp>) {
        nodes.sort_by_key(|n| n.point_id);
        self.paths.insert(path_id, nodes);
    }

    #[must_use]
    pub fn path(&self, path_id: u32) -> Option<&[SmartWaypointNodeLikeCpp]> {
        self.paths.get(&path_id).map(Vec::as_slice)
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
    pub pause_remaining_ms: u32,
    pub paused_indefinitely: bool,
}

/// One tick outcome produced by [`SmartWaypointRunnerLikeCpp::tick_like_cpp`].
#[derive(Debug, Clone, Default)]
pub struct SmartWaypointTickOutcomeLikeCpp {
    pub new_position: Option<Position>,
    pub reached_points: Vec<u32>,
    pub path_ended: bool,
    pub emitted_actions: Vec<SmartActionOutput>,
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
        self.pause_remaining_ms = 0;
        self.paused_indefinitely = false;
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

            if target.delay_ms > 0 && self.active && !self.paused_indefinitely {
                self.pause_remaining_ms = self.pause_remaining_ms.max(target.delay_ms);
            }

            if self.next_index + 1 < nodes.len() {
                self.next_index += 1;
            } else if self.repeat && self.active {
                self.next_index = 0;
            } else {
                self.active = false;
                out.path_ended = true;
                let end_actions =
                    runtime.process_events_for(SmartEventType::WaypointEnded, &ctx, store);
                out.emitted_actions.extend(end_actions);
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
        let gossip_out = dispatch_smart_gossip_select_like_cpp(&mut rt, player, 500, 1, Some(&store));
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
}
