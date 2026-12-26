// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.207 outer per-tick `MotionTransport` runtime driver (`Transport.cpp:179-281, 610-704`):
//! - Ensures loaded continent maps have spawned all registered global transports;
//! - Drains canonical `Map::drain_transport_runtime_outputs_like_cpp` under one brief
//!   `MapManager` lock (relocating on-board passengers and flipping `InWorld` on map crossings);
//! - Strictly OUTSIDE the `MapManager` lock:
//!   - Pushes `ArrivalEventID`/`DepartureEventID` triggers for `sEventScripts`/`OnEventTrigger`;
//!   - Queues `PendingTransportTeleportLikeCpp` (`TELE_TO_NOT_LEAVE_TRANSPORT`) for aboard players;
//!   - Delivers `SMSG_UPDATE_OBJECT` `CreateObject` (entering new map) and `OutOfRange` (leaving
//!     old map) to non-passenger viewers while updating `committed_visible_transports`.

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_entities::GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT;
use wow_map::{
    LiveTransportSnapshotLikeCpp, PendingTransportGameEventLikeCpp,
    PendingTransportTeleportLikeCpp, push_pending_transport_game_events_like_cpp,
    queue_pending_transport_teleport_like_cpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::update::{GameObjectCreateData, UpdateBlock, UpdateObject};
use wow_world_core::session::directory::{PlayerRegistration, PlayerRegistry};
use wow_world_core::session::{SharedCanonicalMapManager, game_time_ms_like_cpp};

fn transport_create_block_from_snapshot_like_cpp(
    snapshot: &LiveTransportSnapshotLikeCpp,
    now_ms: u32,
) -> UpdateBlock {
    let path_progress =
        ((snapshot.timer_ms as f32 / snapshot.period_ms.max(1) as f32) * 65535.0) as u32;
    let create_data = GameObjectCreateData {
        guid: snapshot.guid,
        entry: snapshot.entry,
        dynamic_flags: path_progress << 16,
        display_id: snapshot.display_id,
        go_type: GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT,
        position: snapshot.position,
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        state: if snapshot.allow_stopping {
            wow_entities::GoState::Active as i8
        } else {
            wow_entities::GoState::Ready as i8
        },
        art_kit: 0,
        created_by: ObjectGuid::EMPTY,
        faction_template: snapshot.metadata.faction_template,
        gameobject_flags: snapshot.metadata.gameobject_flags | 0x0010_0028,
        world_effect_id: 0,
        scale: snapshot.scale,
        level: snapshot.period_ms,
        parent_rotation: [0.0, 0.0, 0.0, 1.0],
        smooth_phasing: None,
        server_time_ms: None,
        pause_times: Vec::new(),
    };
    UpdateObject::create_transport_block(create_data, now_ms)
}

/// Drain post-tick `MotionTransport` events, visibility updates (`CreateObject`/`OutOfRange`),
/// and cross-map/same-map passenger teleports (`TELE_TO_NOT_LEAVE_TRANSPORT`) strictly outside
/// the `MapManager` lock.
pub fn tick_live_transports_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
) -> usize {
    let now_ms = game_time_ms_like_cpp();
    let recipients = registry.runtime_recipients();

    let (events, transitions, player_transports_by_guid) = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let _ = guard.ensure_continent_transports_spawned_like_cpp(now_ms);

        let mut all_events: Vec<PendingTransportGameEventLikeCpp> = Vec::new();
        let mut all_transitions = Vec::new();
        let mut player_transports = std::collections::HashMap::<ObjectGuid, ObjectGuid>::new();

        guard.do_for_all_maps_mut(|managed| {
            let m_id = managed.map_id();
            let inst_id = managed.instance_id();
            let map = managed.map_mut();
            let drained = map.drain_transport_runtime_outputs_like_cpp();
            if !drained.triggered_events.is_empty() {
                all_events.extend(drained.triggered_events);
            }
            if !drained.leg_transitions.is_empty() {
                for r in &recipients {
                    if r.is_in_world
                        && u32::from(r.map_id) == m_id
                        && r.instance_id == inst_id
                        && let Some(p) = map.get_typed_player(r.guid)
                        && let Some(st) = p.gameplay_state().transport.as_ref()
                        && !st.guid.is_empty()
                    {
                        player_transports.insert(r.guid, st.guid);
                    }
                }
                all_transitions.extend(drained.leg_transitions);
            }
        });
        (all_events, all_transitions, player_transports)
    };

    if !events.is_empty() {
        push_pending_transport_game_events_like_cpp(events);
    }

    if transitions.is_empty() {
        return 0;
    }

    let mut packets_to_send: Vec<(PlayerRegistration, Vec<u8>)> = Vec::new();

    for tr in transitions {
        let passenger_set: HashSet<ObjectGuid> = tr
            .passenger_destinations
            .iter()
            .map(|(guid, _)| *guid)
            .collect();

        for (player_guid, dest_pos) in tr.passenger_destinations {
            queue_pending_transport_teleport_like_cpp(PendingTransportTeleportLikeCpp {
                player_guid,
                transport_guid: tr.transport_guid,
                transport_entry: tr.transport_entry,
                origin_map_id: tr.old_map_id,
                destination_map_id: tr.new_map_id,
                destination: dest_pos,
            });
        }

        if tr.old_map_id == tr.new_map_id {
            continue;
        }

        if tr.entering_this_map {
            let create_block =
                transport_create_block_from_snapshot_like_cpp(&tr.snapshot, now_ms);
            let bytes =
                UpdateObject::create_world_objects(vec![create_block], tr.map_id).to_bytes();
            for r in &recipients {
                if !r.is_in_world || r.map_id != tr.map_id || r.instance_id != tr.instance_id {
                    continue;
                }
                if passenger_set.contains(&r.guid)
                    || player_transports_by_guid.get(&r.guid) == Some(&tr.transport_guid)
                {
                    continue;
                }
                if r.committed_visible_transports.insert(tr.transport_guid) {
                    packets_to_send.push((r.registration, bytes.clone()));
                }
            }
        } else {
            let bytes =
                UpdateObject::out_of_range_objects(vec![tr.transport_guid], tr.map_id).to_bytes();
            for r in &recipients {
                if !r.is_in_world || r.map_id != tr.map_id || r.instance_id != tr.instance_id {
                    continue;
                }
                if passenger_set.contains(&r.guid)
                    || player_transports_by_guid.get(&r.guid) == Some(&tr.transport_guid)
                {
                    continue;
                }
                if r.committed_visible_transports.remove(&tr.transport_guid) {
                    packets_to_send.push((r.registration, bytes.clone()));
                }
            }
        }
    }

    let mut delivered = 0usize;
    for (registration, bytes) in packets_to_send {
        if registry.send_current_packet(registration, bytes).is_ok() {
            delivered += 1;
        }
    }
    delivered
}
