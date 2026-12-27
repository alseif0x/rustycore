// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Global `TransportMgr` catalog and canonical `Map`/`MapManager` live `MotionTransport`
//! runtime helpers (`TransportMgr.cpp:269-656`, `Transport.cpp:103-740`, Wave P2.207).
//!
//! Kept outside `crates/wow-map/src/map/` so canonical map hotspot files do not grow.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, OnceLock, RwLock};

use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    MapObjectRecord, Transport, TransportCreateInfo, TransportMetadataLikeCpp, TransportTemplate,
    calculate_passenger_position,
};

use crate::{GridLifecycle, Map, MapManager, TerrainGridLoader};

/// One loaded `world.transports` + `gameobject_template` (`type = 15`) continent transport
/// spawn definition with its pre-generated Catmull-Rom `TransportTemplate`.
#[derive(Debug, Clone)]
pub struct TransportSpawnDefinitionLikeCpp {
    pub spawn_id: u64,
    pub entry: u32,
    pub display_id: u32,
    pub scale: f32,
    pub name: String,
    pub allow_stopping: bool,
    pub metadata: TransportMetadataLikeCpp,
    pub template: TransportTemplate,
}

/// Read-only snapshot of a canonical `Transport` on a `Map` for `SendInitTransports`,
/// `SendInitSelf`, and cross-map `CreateObject` fanout.
#[derive(Debug, Clone, PartialEq)]
pub struct LiveTransportSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub guid_low: u32,
    pub entry: u32,
    pub display_id: u32,
    pub scale: f32,
    pub map_id: u16,
    pub position: Position,
    pub timer_ms: u32,
    pub period_ms: u32,
    pub allow_stopping: bool,
    pub in_world: bool,
    pub metadata: TransportMetadataLikeCpp,
}

/// One transport leg transition drained from a `Map` after `Map::update_transports_like_cpp`.
#[derive(Debug, Clone)]
pub struct LiveTransportLegTransitionLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub transport_guid: ObjectGuid,
    pub transport_entry: u32,
    pub old_map_id: u32,
    pub new_map_id: u32,
    pub destination: Position,
    /// `true` when `new_map_id == map_id && old_map_id != new_map_id` (entering this map);
    /// `false` when leaving this map or performing a same-map teleport leg jump.
    pub entering_this_map: bool,
    /// Player passengers aboard this transport paired with their computed world destination.
    pub passenger_destinations: Vec<(ObjectGuid, Position)>,
    pub snapshot: LiveTransportSnapshotLikeCpp,
}

/// Output drained from one `Map` for outer-runtime transport visibility, passenger teleports,
/// and `ArrivalEventID`/`DepartureEventID` event-script dispatch strictly outside locks.
#[derive(Debug, Default)]
pub struct MapTransportRuntimeDrainLikeCpp {
    pub triggered_events: Vec<PendingTransportGameEventLikeCpp>,
    pub leg_transitions: Vec<LiveTransportLegTransitionLikeCpp>,
    pub relocated_passengers: usize,
}

/// Queued delayed passenger teleport produced by `Transport::TeleportPassengersAndHideTransport`
/// (`Transport.cpp:692`: `TeleportTo(..., TELE_TO_NOT_LEAVE_TRANSPORT)`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PendingTransportTeleportLikeCpp {
    pub player_guid: ObjectGuid,
    pub transport_guid: ObjectGuid,
    pub transport_entry: u32,
    pub origin_map_id: u32,
    pub destination_map_id: u32,
    pub destination: Position,
}

/// Queued `ArrivalEventID`/`DepartureEventID` fired by `Transport::Update`
/// (`Transport.cpp:210-222`: `GameEvents::Trigger(eventId, this, this)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingTransportGameEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub transport_guid: ObjectGuid,
    pub event_id: u32,
}

#[derive(Default)]
struct GlobalTransportCatalogLikeCpp {
    by_spawn_id: BTreeMap<u64, TransportSpawnDefinitionLikeCpp>,
    spawns_by_map: HashMap<u32, Vec<u64>>,
}

static GLOBAL_TRANSPORT_CATALOG_LIKE_CPP: OnceLock<RwLock<GlobalTransportCatalogLikeCpp>> =
    OnceLock::new();
static PENDING_TRANSPORT_TELEPORTS_LIKE_CPP: OnceLock<
    Mutex<HashMap<ObjectGuid, PendingTransportTeleportLikeCpp>>,
> = OnceLock::new();
static PENDING_TRANSPORT_GAME_EVENTS_LIKE_CPP: OnceLock<
    Mutex<Vec<PendingTransportGameEventLikeCpp>>,
> = OnceLock::new();

fn catalog_lock() -> &'static RwLock<GlobalTransportCatalogLikeCpp> {
    GLOBAL_TRANSPORT_CATALOG_LIKE_CPP.get_or_init(|| RwLock::new(Default::default()))
}

fn teleport_queue_lock() -> &'static Mutex<HashMap<ObjectGuid, PendingTransportTeleportLikeCpp>> {
    PENDING_TRANSPORT_TELEPORTS_LIKE_CPP.get_or_init(|| Mutex::new(HashMap::new()))
}

fn event_queue_lock() -> &'static Mutex<Vec<PendingTransportGameEventLikeCpp>> {
    PENDING_TRANSPORT_GAME_EVENTS_LIKE_CPP.get_or_init(|| Mutex::new(Vec::new()))
}

/// Replace the process-wide `TransportMgr` catalog loaded from `world.transports` + `TaxiPathNode.db2`.
pub fn install_global_transport_catalog_like_cpp(
    spawns: impl IntoIterator<Item = TransportSpawnDefinitionLikeCpp>,
) -> usize {
    let mut cat = GlobalTransportCatalogLikeCpp::default();
    for def in spawns {
        let spawn_id = def.spawn_id;
        for &map_id in &def.template.map_ids {
            cat.spawns_by_map.entry(map_id).or_default().push(spawn_id);
        }
        cat.by_spawn_id.insert(spawn_id, def);
    }
    let count = cat.by_spawn_id.len();
    if let Ok(mut guard) = catalog_lock().write() {
        *guard = cat;
    }
    count
}

/// Insert or replace a single transport spawn definition (useful in tests and hot-reloads).
pub fn upsert_global_transport_spawn_like_cpp(def: TransportSpawnDefinitionLikeCpp) {
    if let Ok(mut guard) = catalog_lock().write() {
        let spawn_id = def.spawn_id;
        if let Some(prev) = guard.by_spawn_id.remove(&spawn_id) {
            for &map_id in &prev.template.map_ids {
                if let Some(list) = guard.spawns_by_map.get_mut(&map_id) {
                    list.retain(|&id| id != spawn_id);
                }
            }
        }
        for &map_id in &def.template.map_ids {
            let list = guard.spawns_by_map.entry(map_id).or_default();
            if !list.contains(&spawn_id) {
                list.push(spawn_id);
            }
        }
        guard.by_spawn_id.insert(spawn_id, def);
    }
}

/// Remove a single transport spawn definition from the global catalog.
pub fn remove_global_transport_spawn_like_cpp(spawn_id: u64) {
    if let Ok(mut guard) = catalog_lock().write()
        && let Some(prev) = guard.by_spawn_id.remove(&spawn_id)
    {
        for &map_id in &prev.template.map_ids {
            if let Some(list) = guard.spawns_by_map.get_mut(&map_id) {
                list.retain(|&id| id != spawn_id);
            }
        }
    }
}

/// Clone all registered continent transport definitions whose route visits `map_id`.
#[must_use]
pub fn global_transport_spawns_for_map_like_cpp(
    map_id: u32,
) -> Vec<TransportSpawnDefinitionLikeCpp> {
    let Ok(guard) = catalog_lock().read() else {
        return Vec::new();
    };
    let Some(ids) = guard.spawns_by_map.get(&map_id) else {
        return Vec::new();
    };
    ids.iter()
        .filter_map(|id| guard.by_spawn_id.get(id).cloned())
        .collect()
}

/// Lookup one registered transport definition by `transports.guid` (`spawn_id`).
#[must_use]
pub fn global_transport_spawn_by_guid_low_like_cpp(
    spawn_id: u64,
) -> Option<TransportSpawnDefinitionLikeCpp> {
    catalog_lock()
        .read()
        .ok()?
        .by_spawn_id
        .get(&spawn_id)
        .cloned()
}

/// Queue a pending `TELE_TO_NOT_LEAVE_TRANSPORT` passenger teleport for a player.
pub fn queue_pending_transport_teleport_like_cpp(tp: PendingTransportTeleportLikeCpp) {
    if let Ok(mut guard) = teleport_queue_lock().lock() {
        guard.insert(tp.player_guid, tp);
    }
}

/// Drain any pending transport-triggered teleport for `player_guid`.
#[must_use]
pub fn take_pending_transport_teleport_for_player_like_cpp(
    player_guid: ObjectGuid,
) -> Option<PendingTransportTeleportLikeCpp> {
    teleport_queue_lock().lock().ok()?.remove(&player_guid)
}

/// Clear all pending transport teleports (deterministic test isolation).
pub fn clear_pending_transport_teleports_for_tests_like_cpp() {
    if let Ok(mut guard) = teleport_queue_lock().lock() {
        guard.clear();
    }
}

/// Push triggered `ArrivalEventID`/`DepartureEventID` events for outer `sEventScripts` dispatch.
pub fn push_pending_transport_game_events_like_cpp(
    events: impl IntoIterator<Item = PendingTransportGameEventLikeCpp>,
) {
    if let Ok(mut guard) = event_queue_lock().lock() {
        guard.extend(events);
    }
}

/// Drain all pending transport game events.
#[must_use]
pub fn take_pending_transport_game_events_like_cpp() -> Vec<PendingTransportGameEventLikeCpp> {
    event_queue_lock()
        .lock()
        .map(|mut guard| std::mem::take(&mut *guard))
        .unwrap_or_default()
}

/// Clear all pending transport game events (deterministic test isolation).
pub fn clear_pending_transport_game_events_for_tests_like_cpp() {
    if let Ok(mut guard) = event_queue_lock().lock() {
        guard.clear();
    }
}

fn snapshot_from_transport_like_cpp(
    transport: &Transport,
    map_id: u32,
) -> LiveTransportSnapshotLikeCpp {
    let period_ms = transport.get_transport_period().max(1);
    let timer_ms = transport.path_progress_ms() % period_ms;
    let guid = transport.world().object().guid();
    LiveTransportSnapshotLikeCpp {
        guid,
        guid_low: guid.counter() as u32,
        entry: transport.world().object().entry(),
        display_id: transport.game_object().data().display_id.max(0) as u32,
        scale: transport.world().object().scale(),
        map_id: map_id as u16,
        position: transport.world().position(),
        timer_ms,
        period_ms,
        allow_stopping: transport.allow_stopping(),
        in_world: transport.world().object().is_in_world(),
        metadata: transport.metadata_like_cpp(),
    }
}

impl<Terrain: TerrainGridLoader, Lifecycle: GridLifecycle> Map<Terrain, Lifecycle> {
    /// C++ `TransportMgr::CreateTransport` + `Transport::Create` (`TransportMgr.cpp:581-638`,
    /// `Transport.cpp:103-165`): spawn one canonical `Transport` on this map if not already
    /// present. Marks `in_world` iff the transport's initial active leg matches `self.map_id`.
    pub fn spawn_transport_from_definition_like_cpp(
        &mut self,
        def: &TransportSpawnDefinitionLikeCpp,
        now_ms: u32,
    ) -> Option<ObjectGuid> {
        if !def.template.map_ids.contains(&self.map_id()) || def.template.total_path_time_ms == 0 {
            return None;
        }
        let guid = ObjectGuid::create_transport(HighGuid::Transport, def.spawn_id as i64);
        if self.entity_world.get(&guid).is_some() {
            return Some(guid);
        }

        let total_time = def.template.total_path_time_ms;
        let path_progress_ms = if !def.allow_stopping {
            now_ms % total_time
        } else {
            0
        };
        let computed = def.template.compute_position_like_cpp(path_progress_ms)?;

        let mut transport = Transport::with_template(def.template.clone());
        transport.world_mut().object_mut().create(guid);
        let _ = transport
            .world_mut()
            .set_map(self.map_id(), self.instance_id());
        transport.initialize_created_state(TransportCreateInfo {
            entry: def.entry,
            display_id: def.display_id,
            object_scale: def.scale,
            name: def.name.clone(),
            period_ms: total_time,
            path_progress_ms,
            allow_stopping: def.allow_stopping,
        });
        transport.set_metadata_like_cpp(def.metadata);
        transport.set_current_path_leg(computed.leg_index);
        transport.update_position(computed.position);
        transport.set_movement_state(computed.movement_state);

        // Suppress stale already-elapsed events in the initial mid-cycle spawn window;
        // cycle wrap resets all events back to `true` (`Transport.cpp:200-204`).
        let initial_timer = path_progress_ms % total_time;
        for idx in 0..def.template.events.len() {
            if def.template.events[idx].timestamp_ms < initial_timer {
                transport.mark_event_triggered(idx);
            }
        }

        let starts_on_this_map = computed.map_id == self.map_id();
        if starts_on_this_map {
            transport.world_mut().object_mut().add_to_world();
        }

        let record = MapObjectRecord::new_transport(transport).ok()?;
        if starts_on_this_map {
            self.add_map_object_record_to_map_like_cpp(record).ok()?;
        } else {
            self.insert_map_object_record(record).ok()?;
        }
        Some(guid)
    }

    /// C++ `TransportMgr::CreateTransportsForMap(Map*)` (`TransportMgr.cpp:640-651`).
    pub fn spawn_registered_transports_for_map_like_cpp(&mut self, now_ms: u32) -> usize {
        let defs = global_transport_spawns_for_map_like_cpp(self.map_id());
        let mut spawned = 0usize;
        for def in &defs {
            let guid = ObjectGuid::create_transport(HighGuid::Transport, def.spawn_id as i64);
            if self.entity_world.get(&guid).is_none()
                && self
                    .spawn_transport_from_definition_like_cpp(def, now_ms)
                    .is_some()
            {
                spawned += 1;
            }
        }
        spawned
    }

    /// Snapshot all currently in-world canonical `Transport` objects on this map
    /// (for `Map::SendInitTransports` and `Map::SendInitSelf`).
    #[must_use]
    pub fn in_world_transports_snapshot_like_cpp(&self) -> Vec<LiveTransportSnapshotLikeCpp> {
        let map_id = self.map_id();
        let mut out: Vec<_> = self
            .entity_world
            .values()
            .filter_map(|record| {
                let transport = record.transport()?;
                transport
                    .world()
                    .object()
                    .is_in_world()
                    .then(|| snapshot_from_transport_like_cpp(transport, map_id))
            })
            .collect();
        out.sort_by_key(|snap| snap.guid);
        out
    }

    /// Snapshot one canonical `Transport` by GUID on this map.
    #[must_use]
    pub fn live_transport_snapshot_by_guid_like_cpp(
        &self,
        guid: ObjectGuid,
    ) -> Option<LiveTransportSnapshotLikeCpp> {
        let transport = self.entity_world.get(&guid)?.transport()?;
        Some(snapshot_from_transport_like_cpp(transport, self.map_id()))
    }

    /// Post-tick canonical transport reconciliation (`Transport.cpp:210-272, 534-715`):
    /// 1. Drains triggered `ArrivalEventID`/`DepartureEventID` events;
    /// 2. Relocates in-world player passengers when the transport's world position moved;
    /// 3. Applies `AddToWorld`/`RemoveFromWorld` for cross-map leg transitions and collects
    ///    passenger destinations for outer `OutOfRange`/`CreateObject`/`TeleportTo` delivery.
    pub fn drain_transport_runtime_outputs_like_cpp(&mut self) -> MapTransportRuntimeDrainLikeCpp {
        let map_id_u32 = self.map_id();
        let map_id = map_id_u32 as u16;
        let instance_id = self.instance_id();
        let transport_guids: Vec<ObjectGuid> = self
            .entity_world
            .iter()
            .filter_map(|(&guid, rec)| rec.transport().map(|_| guid))
            .collect();

        let mut out = MapTransportRuntimeDrainLikeCpp::default();
        let mut passenger_relocations: Vec<(ObjectGuid, Position)> = Vec::new();
        let mut transitions_raw: Vec<(
            ObjectGuid,
            wow_entities::TransportLegTransitionLikeCpp,
            Vec<ObjectGuid>,
            LiveTransportSnapshotLikeCpp,
        )> = Vec::new();

        for guid in transport_guids {
            let Some(transport) = self
                .entity_world
                .get_mut(&guid)
                .and_then(MapObjectRecord::transport_mut)
            else {
                continue;
            };
            for event_id in transport.take_pending_triggered_events_like_cpp() {
                out.triggered_events.push(PendingTransportGameEventLikeCpp {
                    map_id,
                    instance_id,
                    transport_guid: guid,
                    event_id,
                });
            }

            let moved = transport.take_position_changed_like_cpp();
            let transition = transport.take_pending_leg_transition_like_cpp();

            if let Some(tr) = transition {
                if tr.old_map_id != tr.new_map_id {
                    if tr.new_map_id == map_id_u32 {
                        transport.update_position(tr.destination);
                        transport.world_mut().object_mut().add_to_world();
                        let snap = snapshot_from_transport_like_cpp(transport, map_id_u32);
                        transitions_raw.push((guid, tr, Vec::new(), snap));
                    } else {
                        let passengers: Vec<ObjectGuid> =
                            transport.passengers().iter().copied().collect();
                        for &p in &passengers {
                            let _ = transport.remove_passenger(p);
                        }
                        transport.world_mut().object_mut().remove_from_world();
                        let snap = snapshot_from_transport_like_cpp(transport, map_id_u32);
                        transitions_raw.push((guid, tr, passengers, snap));
                    }
                } else {
                    let passengers: Vec<ObjectGuid> =
                        transport.passengers().iter().copied().collect();
                    let snap = snapshot_from_transport_like_cpp(transport, map_id_u32);
                    transitions_raw.push((guid, tr, passengers, snap));
                }
            } else if moved && transport.world().object().is_in_world() {
                let transport_pos = transport.world().position();
                let passengers: Vec<ObjectGuid> = transport.passengers().iter().copied().collect();
                for p in passengers {
                    passenger_relocations.push((p, transport_pos));
                }
            }
        }

        // Relocate active player passengers on this map using their canonical transport offset.
        for (player_guid, transport_pos) in passenger_relocations {
            let Some(dest) = self.get_typed_player(player_guid).and_then(|player| {
                let st = player.gameplay_state().transport.as_ref()?;
                let offset = Position::new(st.x, st.y, st.z, st.orientation);
                Some(calculate_passenger_position(offset, transport_pos))
            }) else {
                continue;
            };
            if self.relocate_map_object_like_cpp(player_guid, dest).is_ok() {
                out.relocated_passengers += 1;
            }
        }

        for (transport_guid, tr, passengers, snapshot) in transitions_raw {
            let passenger_destinations = passengers
                .into_iter()
                .filter(|g| g.is_player())
                .map(|player_guid| {
                    let offset = self
                        .get_typed_player(player_guid)
                        .and_then(|p| p.gameplay_state().transport.as_ref())
                        .map(|st| Position::new(st.x, st.y, st.z, st.orientation))
                        .unwrap_or(Position::ZERO);
                    (
                        player_guid,
                        calculate_passenger_position(offset, tr.destination),
                    )
                })
                .collect();
            let entering_this_map = tr.old_map_id != tr.new_map_id && tr.new_map_id == map_id_u32;
            out.leg_transitions.push(LiveTransportLegTransitionLikeCpp {
                map_id,
                instance_id,
                transport_guid,
                transport_entry: snapshot.entry,
                old_map_id: tr.old_map_id,
                new_map_id: tr.new_map_id,
                destination: tr.destination,
                entering_this_map,
                passenger_destinations,
                snapshot,
            });
        }

        out
    }
}

impl MapManager {
    /// Ensure every loaded world map (`instance_id == 0`) has spawned all registered
    /// continent transports from the global `TransportMgr` catalog (`CreateTransportsForMap`).
    pub fn ensure_continent_transports_spawned_like_cpp(&mut self, now_ms: u32) -> usize {
        let mut total = 0usize;
        for (&key, managed) in &mut self.maps {
            if key.instance_id == 0 {
                total += managed
                    .map_mut()
                    .spawn_registered_transports_for_map_like_cpp(now_ms);
            }
        }
        total
    }
}
