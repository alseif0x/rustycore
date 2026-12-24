// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.197 authoritative map-loop creature threat network sync driver
//! (`ThreatManager::Update` / `UpdateVictim` / `SendThreatListToClients` /
//! `SendRemoveToClients` / `SendClearAllThreatToClients`,
//! `ThreatManager.cpp:211-222, 571-584, 811-856`).

use std::collections::HashMap;

use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_entities::{
    PendingCreatureThreatPacketLikeCpp, serialize_pending_threat_sync_packets_like_cpp,
};

/// Advance every map creature's `THREAT_UPDATE_INTERVAL` (`1_000 ms`) client-update
/// timer and drain all pending `SMSG_THREAT_CLEAR` (`REALM`), `SMSG_THREAT_REMOVE`,
/// `SMSG_HIGHEST_THREAT_UPDATE`, and throttled `SMSG_THREAT_UPDATE` (`INSTANCE`)
/// packets under one brief `MapManager` lock, then deliver outside the lock.
pub fn tick_creature_threat_network_sync_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    diff_ms: u32,
) -> usize {
    let recipients = registry.runtime_recipients();
    let (packets, recipient_phases) = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let mut phases = HashMap::new();
        let mut out: Vec<PendingCreatureThreatPacketLikeCpp> = Vec::new();
        guard.do_for_all_maps_mut(|managed| {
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
                    phases.insert(r.guid, p.unit().world().phase_shift().clone());
                }
            }
            let creature_guids: Vec<_> = map
                .typed_combat_unit_guids_like_cpp()
                .into_iter()
                .filter(|g| g.is_creature())
                .collect();
            for c_guid in creature_guids {
                let Some(creature) = map.get_typed_creature_mut(c_guid) else {
                    continue;
                };
                let origin = creature.position();
                let range = creature.visibility_range_like_cpp();
                let phase = creature.phase_shift().clone();
                let sync = creature
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .take_pending_threat_broadcasts_like_cpp(diff_ms, false);
                if !sync.is_empty() {
                    serialize_pending_threat_sync_packets_like_cpp(
                        c_guid,
                        map_id,
                        instance_id,
                        origin,
                        range,
                        &phase,
                        sync,
                        &mut out,
                    );
                }
            }
        });
        (out, phases)
    };

    registry.deliver_phase_filtered_packets_like_cpp(&packets, &recipient_phases)
}
