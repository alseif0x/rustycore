// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.230 per-tick `StaticTransport` (`GAMEOBJECT_TYPE_TRANSPORT = 11`) runtime driver
//! (`GameObject.cpp:180-418`, `Object.cpp:396-432`).
//!
//! Advances animated elevators, lifts, and trams on a `50ms` cadence using the loaded
//! `TransportAnimation.db2` / `TransportRotation.db2` catalog, relocates aboard passengers,
//! pushes `Reached1stfloor..Reached10thfloor` `GameEvents::Trigger` events, and broadcasts
//! dirty `GameObject` VALUES diffs strictly outside `MapManager` locks.

use std::collections::HashMap;

use wow_core::{ObjectGuid, Position};
use wow_data::{TransportAnimationCatalogLikeCpp, TransportAnimationInfoLikeCpp};
use wow_entities::{PhaseShift, StaticTransportAnimSamplerLikeCpp};
use wow_map::{PendingTransportGameEventLikeCpp, push_pending_transport_game_events_like_cpp};
use wow_packet::ServerPacket;
use wow_world_core::entity_update_bridge::game_object_values_update_to_update_object;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{SharedCanonicalMapManager, game_time_ms_like_cpp};

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp,
};

struct TransportAnimationInfoSampler<'a>(&'a TransportAnimationInfoLikeCpp);

impl StaticTransportAnimSamplerLikeCpp for TransportAnimationInfoSampler<'_> {
    fn total_time(&self) -> u32 {
        self.0.total_time
    }

    fn prev_pos(&self, time: u32) -> Option<(u32, [f32; 3])> {
        self.0
            .get_prev_anim_node(time)
            .map(|e| (e.time_index, [e.pos.x, e.pos.y, e.pos.z]))
    }

    fn next_pos(&self, time: u32) -> Option<(u32, [f32; 3])> {
        self.0
            .get_next_anim_node(time)
            .map(|e| (e.time_index, [e.pos.x, e.pos.y, e.pos.z]))
    }

    fn prev_rot(&self, time: u32) -> Option<(u32, [f32; 4])> {
        self.0
            .get_prev_anim_rotation(time)
            .map(|e| (e.time_index, e.rot))
    }

    fn next_rot(&self, time: u32) -> Option<(u32, [f32; 4])> {
        self.0
            .get_next_anim_rotation(time)
            .map(|e| (e.time_index, e.rot))
    }
}

/// Tick every in-world canonical `GAMEOBJECT_TYPE_TRANSPORT` (`StaticTransport`) on all maps.
///
/// Lock order: acquires `MapManager` briefly to advance transforms, relocate passengers, and
/// snapshot dirty `VALUES` updates; pushes floor events, syncs `PlayerRegistry` placements,
/// and sends packets strictly outside `MapManager`.
pub fn tick_static_transports_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
    now_ms_override: Option<u32>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    let Some(anim_catalog) = TransportAnimationCatalogLikeCpp::global_live_store_like_cpp() else {
        return 0;
    };
    let now_ms = now_ms_override.unwrap_or_else(game_time_ms_like_cpp);
    let recipients = registry.creature_text_recipients(|_| None);

    let mut triggered_events: Vec<PendingTransportGameEventLikeCpp> = Vec::new();
    let mut broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut relocated_players: Vec<(ObjectGuid, Position)> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();

    {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };

        guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map = managed.map_mut();

            let go_guids = map.typed_game_object_guids_like_cpp();
            if go_guids.is_empty() {
                return;
            }

            let mut any_broadcast = false;
            for go_guid in go_guids {
                let entry = match map.get_typed_game_object(go_guid) {
                    Some(go)
                        if go.world().object().is_in_world()
                            && go.static_transport_like_cpp().is_some() =>
                    {
                        go.world().object().entry()
                    }
                    _ => continue,
                };
                let Some(anim_info) = anim_catalog.get(entry) else {
                    continue;
                };
                let sampler = TransportAnimationInfoSampler(anim_info);
                let tick_out = match map.get_typed_game_object_mut(go_guid) {
                    Some(go) => go.tick_static_transport_like_cpp(diff_ms, now_ms, &sampler),
                    None => continue,
                };

                if let Some(event_id) = tick_out.reached_floor_event_id {
                    triggered_events.push(PendingTransportGameEventLikeCpp {
                        map_id,
                        instance_id,
                        transport_guid: go_guid,
                        event_id,
                    });
                }

                if tick_out.relocated && !tick_out.passengers.is_empty() {
                    let transport_pos = map
                        .get_typed_game_object(go_guid)
                        .map(|go| go.world().position());
                    if let Some(t_pos) = transport_pos {
                        for p_guid in &tick_out.passengers {
                            if p_guid.is_player()
                                && let Some(player) = map.get_typed_player_mut(*p_guid)
                                && let Some(local) = player
                                    .gameplay_state()
                                    .transport
                                    .as_ref()
                                    .filter(|st| st.guid == go_guid)
                                    .map(|st| Position::new(st.x, st.y, st.z, st.orientation))
                            {
                                let world_pos =
                                    wow_entities::calculate_passenger_position(local, t_pos);
                                player.unit_mut().world_mut().relocate(world_pos);
                                relocated_players.push((*p_guid, world_pos));
                            }
                        }
                    }
                }

                if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                    let update = go.values_update();
                    if let Some(pkt) =
                        game_object_values_update_to_update_object(go_guid, map_id, &update)
                    {
                        broadcasts.push(AreaAuraBroadcastLikeCpp {
                            map_id,
                            instance_id,
                            origin: go.world().position(),
                            phase: go.world().phase_shift().clone(),
                            direct_player: None,
                            bytes: pkt.to_bytes(),
                        });
                        any_broadcast = true;
                    }
                    go.clear_game_object_data_changes();
                    go.world_mut().object_mut().clear_update_mask(false);
                }
            }

            if any_broadcast {
                for r in &recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && let Some(p) = map.get_typed_player(r.guid)
                    {
                        recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                    }
                }
            }
        });
    }

    if !triggered_events.is_empty() {
        push_pending_transport_game_events_like_cpp(triggered_events);
    }
    for (p_guid, world_pos) in relocated_players {
        registry.update_placement_position_like_cpp(p_guid, world_pos);
    }
    if broadcasts.is_empty() {
        0
    } else {
        deliver_area_aura_broadcasts_like_cpp(&broadcasts, &recipients, &recipient_phases, registry)
    }
}
