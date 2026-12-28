// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Runtime Taxi node discovery, available-node menu, `FlightPathMovementGenerator`
//! launch, and early landing (#40).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/TaxiHandler.cpp:34-239` (`HandleEnableTaxiNodeOpcode`,
//!   `SendTaxiStatus`, `HandleTaxiQueryAvailableNodesOpcode`, `SendTaxiMenu`,
//!   `SendDoFlight`, `SendLearnNewTaxiNode`, `HandleActivateTaxiOpcode`,
//!   `HandleTaxiRequestEarlyLanding`)
//! - `Entities/Player/Player.cpp:21810-21993` (`Player::ActivateTaxiPathTo`)
//! - `Movement/MovementGenerators/FlightPathMovementGenerator.cpp:63-160`

use std::sync::atomic::{AtomicU32, Ordering};

use tracing::debug;
use wow_constants::{Team, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    TAXI_NODE_FLAG_USE_PLAYER_FAVORITE_MOUNT, TAXI_PATH_NODE_FLAG_TELEPORT,
    TaxiNetworkCatalogLikeCpp,
};
use wow_entities::{Player, PlayerTaxiFlightNodeLikeCpp};
use wow_movement::{
    FlightMovementAction, FlightPathMovementGenerator, MoveSplineFlag, TaxiPathNode,
    TaxiPathSegment,
};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    ActivateTaxiReply, ERR_TAXINOSUCHPATH_LIKE_CPP, ERR_TAXINOTENOUGHMONEY_LIKE_CPP,
    ERR_TAXINOTVISITED_LIKE_CPP, ERR_TAXIOK_LIKE_CPP, ERR_TAXIPLAYERBUSY_LIKE_CPP,
    ERR_TAXIUNSPECIFIEDSERVERERROR_LIKE_CPP, NewTaxiPath, ShowTaxiNodes, ShowTaxiNodesWindowInfo,
    TaxiNodeStatusPkt,
};
use wow_packet::packets::movement::{MonsterMove, MovementMonsterSpline, MovementSpline};
use wow_world_core::session::{HubMut, HubRef, player_team_for_race_cpp};

pub const UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP: u32 = 0x2000;
const GRIMWING_EBON_HOLD_ENTRY_LIKE_CPP: u32 = 29_480;
const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;
const ACHERUS_TAXI_NODE_LIKE_CPP: u32 = 315;
const FALLBACK_TAXI_MOUNT_DISPLAY_ALLIANCE: u32 = 1_149; // Gryphon
const FALLBACK_TAXI_MOUNT_DISPLAY_HORDE: u32 = 2_224; // Wind Rider

/// Taxi node status values (`TaxiHandler.cpp:61-66`).
pub const TAXI_STATUS_NONE_LIKE_CPP: u8 = 0;
pub const TAXI_STATUS_LEARNED_LIKE_CPP: u8 = 1;
pub const TAXI_STATUS_UNLEARNED_LIKE_CPP: u8 = 2;
pub const TAXI_STATUS_NOT_ELIGIBLE_LIKE_CPP: u8 = 3;

static NEXT_TAXI_SPLINE_ID: AtomicU32 = AtomicU32::new(100_000);

fn next_taxi_spline_id() -> u32 {
    NEXT_TAXI_SPLINE_ID.fetch_add(1, Ordering::Relaxed).max(1)
}

#[derive(Debug, Clone, Copy)]
pub struct FlightMasterSnapshotLikeCpp {
    pub entry: u32,
    pub position: Position,
    pub map_id: u32,
    pub is_hostile: bool,
}

fn player_is_alliance_like_cpp(hub: HubRef<'_>) -> bool {
    let race = hub
        .core
        .with_owned_player_like_cpp(|player| player.unit().data().race)
        .unwrap_or(1);
    player_team_for_race_cpp(race) == Team::Alliance
}

/// Resolve a flightmaster creature on the player's current map, enforcing
/// `UNIT_NPC_FLAG_FLIGHTMASTER` and optional interaction range.
pub fn resolve_flightmaster_like_cpp(
    hub: HubRef<'_>,
    unit_guid: ObjectGuid,
    require_interact_distance: bool,
) -> Option<FlightMasterSnapshotLikeCpp> {
    if require_interact_distance {
        let can_interact = hub
            .represented_npc_can_interact_with_like_cpp(
                unit_guid,
                UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP,
                0,
            )
            .is_some()
            || hub
                .core
                .with_represented_creature_like_cpp(unit_guid, |creature| {
                    creature.npc_flags() & UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP != 0
                })
                .unwrap_or(false);
        if !can_interact {
            return None;
        }
    }

    let map_id = u32::from(hub.core.player_map_id_like_cpp());
    let player_is_alliance = player_is_alliance_like_cpp(hub);
    hub.core
        .with_represented_creature_like_cpp(unit_guid, |creature| {
            if creature.npc_flags() & UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP == 0 {
                return None;
            }
            let faction_template_id = creature.unit().data().faction_template.max(0) as u32;
            // Faction template 14 / 16 are unconditionally hostile monsters;
            // opposite-faction city templates are checked via FactionTemplateStore
            // when available.
            let is_hostile = hub
                .catalogs
                .factions
                .template_store
                .as_ref()
                .and_then(|store| {
                    let player_faction_id = if player_is_alliance { 1 } else { 2 };
                    let a = store.get(player_faction_id)?;
                    let b = store.get(faction_template_id)?;
                    Some((a.enemy_group & b.faction_group) != 0)
                })
                .unwrap_or(faction_template_id == 14 || faction_template_id == 16);
            Some(FlightMasterSnapshotLikeCpp {
                entry: creature.entry(),
                position: creature.unit().world().position(),
                map_id,
                is_hostile,
            })
        })
        .flatten()
}

fn nearest_node_for_flightmaster(
    catalog: &TaxiNetworkCatalogLikeCpp,
    fm: FlightMasterSnapshotLikeCpp,
    is_alliance: bool,
) -> Option<u32> {
    catalog.nearest_taxi_node_like_cpp(
        fm.position.x,
        fm.position.y,
        fm.position.z,
        fm.map_id,
        is_alliance,
    )
}

/// C++ `WorldSession::SendTaxiStatus` (`TaxiHandler.cpp:45-69`).
///
/// Resolves the flightmaster creature, hostility, nearest taxi node, and the
/// player's canonical `PlayerTaxiState` mask. Preserves the legacy fallback
/// when no `TaxiNetworkCatalogLikeCpp` is installed in minimal unit fixtures.
pub fn send_taxi_node_status_like_cpp(hub: &mut HubMut<'_>, unit_guid: ObjectGuid) {
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        let is_flight_master = hub
            .core
            .mutate_world_creature(unit_guid, |creature| {
                creature.npc_flags() & UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP != 0
            })
            .unwrap_or(false);
        let status = if is_flight_master {
            TAXI_STATUS_UNLEARNED_LIKE_CPP
        } else {
            TAXI_STATUS_NONE_LIKE_CPP
        };
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&TaxiNodeStatusPkt { unit_guid, status });
        return;
    };

    let Some(fm) = resolve_flightmaster_like_cpp(hub.shared(), unit_guid, false) else {
        return;
    };
    if fm.is_hostile {
        return;
    }

    let is_alliance = player_is_alliance_like_cpp(hub.shared());
    let nearest = nearest_node_for_flightmaster(&catalog, fm, is_alliance);
    let status = match nearest {
        None => TAXI_STATUS_NONE_LIKE_CPP,
        Some(node_id) => {
            let known = hub
                .shared()
                .core
                .with_owned_player_like_cpp(|player| {
                    player
                        .gameplay_state()
                        .taxi
                        .is_taximask_node_known_like_cpp(node_id)
                })
                .unwrap_or(false);
            if known {
                TAXI_STATUS_LEARNED_LIKE_CPP
            } else {
                TAXI_STATUS_UNLEARNED_LIKE_CPP
            }
        }
    };

    debug!(
        account = hub.shared().core.account_id,
        ?unit_guid,
        nearest = ?nearest,
        status,
        "SendTaxiStatus"
    );
    hub.shared()
        .core
        .packet_publication_access_like_cpp()
        .send_packet(&TaxiNodeStatusPkt { unit_guid, status });
}

/// C++ `WorldSession::SendLearnNewTaxiNode` (`TaxiHandler.cpp:138-159`).
///
/// Returns `true` when the node was newly learned (or when no nearest node
/// exists, matching C++ line 144 to suppress opening an empty taxi menu).
pub fn send_learn_new_taxi_node_like_cpp(hub: &mut HubMut<'_>, unit_guid: ObjectGuid) -> bool {
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        return false;
    };
    let Some(fm) = resolve_flightmaster_like_cpp(hub.shared(), unit_guid, true) else {
        return false;
    };
    if fm.is_hostile {
        return false;
    }
    let is_alliance = player_is_alliance_like_cpp(hub.shared());
    let Some(curloc) = nearest_node_for_flightmaster(&catalog, fm, is_alliance) else {
        return true;
    };

    let newly_learned = hub
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .gameplay_state_mut()
                .taxi
                .set_taximask_node_like_cpp(curloc)
        })
        .unwrap_or(false);
    if newly_learned {
        let publisher = hub.shared().core.packet_publication_access_like_cpp();
        publisher.send_packet(&NewTaxiPath);
        publisher.send_packet(&TaxiNodeStatusPkt {
            unit_guid,
            status: TAXI_STATUS_LEARNED_LIKE_CPP,
        });
        return true;
    }
    false
}

/// C++ `WorldSession::SendTaxiMenu` (`TaxiHandler.cpp:92-124`).
pub fn send_taxi_menu_like_cpp(hub: &mut HubMut<'_>, unit_guid: ObjectGuid) {
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        return;
    };
    let Some(fm) = resolve_flightmaster_like_cpp(hub.shared(), unit_guid, true) else {
        return;
    };
    if fm.is_hostile {
        return;
    }
    let is_alliance = player_is_alliance_like_cpp(hub.shared());
    let Some(curloc) = nearest_node_for_flightmaster(&catalog, fm, is_alliance) else {
        return;
    };

    let reachable = catalog.reachable_nodes_mask_like_cpp(curloc);
    // C++ `WorldSession::SendTaxiMenu` (`TaxiHandler.cpp:99-119`): honor both
    // Grimwing (Ebon Hold) and `.cheat taxi on` (`Player::isTaxiCheater()`).
    let (is_taxi_cheater, player_known_mask) = hub
        .shared()
        .core
        .with_owned_player_like_cpp(|player| {
            let state = player.gameplay_state();
            (
                state.gm_cheats.taxi,
                state.taxi.known_node_mask_like_cpp().to_vec(),
            )
        })
        .unwrap_or_default();
    let mut known_mask = if is_taxi_cheater || fm.entry == GRIMWING_EBON_HOLD_ENTRY_LIKE_CPP {
        catalog.all_nodes_mask_like_cpp().to_vec()
    } else {
        player_known_mask
    };

    let target_len = reachable.len().max(known_mask.len()).div_ceil(8).max(1) * 8;
    known_mask.resize(target_len, 0);
    for (idx, byte) in known_mask.iter_mut().enumerate() {
        let reach_byte = reachable.get(idx).copied().unwrap_or(0);
        *byte &= reach_byte;
    }

    hub.shared()
        .core
        .packet_publication_access_like_cpp()
        .send_packet(&ShowTaxiNodes {
            window_info: Some(ShowTaxiNodesWindowInfo {
                unit_guid,
                current_node: curloc,
            }),
            can_land_nodes: known_mask.clone(),
            can_use_nodes: known_mask,
        });
}

fn resolve_taxi_mount_display_id_like_cpp(
    hub: HubRef<'_>,
    catalog: &TaxiNetworkCatalogLikeCpp,
    source_node_id: u32,
    is_alliance: bool,
    player_class: u8,
    preferred_mount_display: u32,
) -> u32 {
    if let Some(node) = catalog.node(source_node_id) {
        if (node.flags & TAXI_NODE_FLAG_USE_PLAYER_FAVORITE_MOUNT) != 0
            && preferred_mount_display != 0
        {
            return preferred_mount_display;
        }
    }

    let allow_alt_team =
        source_node_id == ACHERUS_TAXI_NODE_LIKE_CPP && player_class == CLASS_DEATH_KNIGHT_LIKE_CPP;
    let mount_creature_entry =
        catalog.mount_creature_id_for_node_like_cpp(source_node_id, is_alliance, allow_alt_team);
    if mount_creature_entry != 0 {
        if let Some(display_id) = hub
            .catalogs
            .creatures
            .template_mount_store
            .as_ref()
            .and_then(|store| store.get(mount_creature_entry))
            .and_then(|entry| entry.models.first().map(|model| model.display_id))
            .filter(|&display_id| display_id != 0)
        {
            return display_id;
        }
    }

    if preferred_mount_display != 0 {
        return preferred_mount_display;
    }
    if is_alliance {
        FALLBACK_TAXI_MOUNT_DISPLAY_ALLIANCE
    } else {
        FALLBACK_TAXI_MOUNT_DISPLAY_HORDE
    }
}

fn build_flight_segments_like_cpp(
    catalog: &TaxiNetworkCatalogLikeCpp,
    route_nodes: &[u32],
) -> Option<(Vec<TaxiPathSegment>, u64, u64)> {
    if route_nodes.len() < 2 {
        return None;
    }
    let mut segments = Vec::with_capacity(route_nodes.len() - 1);
    let mut total_cost = 0u64;
    let mut first_cost = 0u64;

    for idx in 1..route_nodes.len() {
        let from = route_nodes[idx - 1];
        let to = route_nodes[idx];
        let (path_id, cost) = catalog.get_taxi_path_like_cpp(from, to)?;
        let raw_nodes = catalog.path_nodes_like_cpp(path_id);
        let nodes: Vec<TaxiPathNode> = if raw_nodes.is_empty() {
            // Synthesize endpoints from TaxiNodes when TaxiPathNode is empty in minimal fixtures.
            let from_node = catalog.node(from)?;
            let to_node = catalog.node(to)?;
            vec![
                TaxiPathNode {
                    id: 0,
                    path_id: path_id as u16,
                    node_index: 0,
                    continent_id: from_node.continent_id as u16,
                    position: Position::new(
                        from_node.pos.x,
                        from_node.pos.y,
                        from_node.pos.z,
                        from_node.facing,
                    ),
                    flags: 0,
                    delay_ms: 0,
                    arrival_event_id: 0,
                    departure_event_id: 0,
                },
                TaxiPathNode {
                    id: 0,
                    path_id: path_id as u16,
                    node_index: 1,
                    continent_id: to_node.continent_id as u16,
                    position: Position::new(
                        to_node.pos.x,
                        to_node.pos.y,
                        to_node.pos.z,
                        to_node.facing,
                    ),
                    flags: 0,
                    delay_ms: 0,
                    arrival_event_id: 0,
                    departure_event_id: 0,
                },
            ]
        } else {
            raw_nodes
                .iter()
                .map(|pn| TaxiPathNode {
                    id: pn.id,
                    path_id: pn.path_id,
                    node_index: pn.node_index,
                    continent_id: pn.continent_id,
                    position: Position::new(pn.loc.x, pn.loc.y, pn.loc.z, 0.0),
                    flags: pn.flags as u32,
                    delay_ms: pn.delay.saturating_mul(1000),
                    arrival_event_id: pn.arrival_event_id,
                    departure_event_id: pn.departure_event_id,
                })
                .collect()
        };

        total_cost = total_cost.saturating_add(u64::from(cost));
        if idx == 1 {
            first_cost = u64::from(cost);
        }
        segments.push(TaxiPathSegment::new(path_id, cost, nodes));
    }

    Some((segments, total_cost, first_cost))
}

fn taxi_path_nodes_from_entries_like_cpp(raw: &[wow_data::TaxiPathNodeEntry]) -> Vec<TaxiPathNode> {
    raw.iter()
        .map(|pn| TaxiPathNode {
            id: pn.id,
            path_id: pn.path_id,
            node_index: pn.node_index,
            continent_id: pn.continent_id,
            position: Position::new(pn.loc.x, pn.loc.y, pn.loc.z, 0.0),
            flags: pn.flags as u32,
            delay_ms: pn.delay.saturating_mul(1000),
            arrival_event_id: pn.arrival_event_id,
            departure_event_id: pn.departure_event_id,
        })
        .collect()
}

fn launch_flight_spline_from_segments_like_cpp(
    hub: &mut HubMut<'_>,
    route_nodes: &[u32],
    segments: &[TaxiPathSegment],
    mount_display_id: u32,
    discount: f32,
) -> bool {
    launch_flight_spline_from_segments_with_start_like_cpp(
        hub,
        route_nodes,
        segments,
        mount_display_id,
        discount,
        0,
    )
}

fn launch_flight_spline_from_segments_with_start_like_cpp(
    hub: &mut HubMut<'_>,
    route_nodes: &[u32],
    segments: &[TaxiPathSegment],
    mount_display_id: u32,
    discount: f32,
    start_node: u32,
) -> bool {
    let Some(player_guid) = hub.shared().core.player_guid() else {
        return false;
    };
    let Some(player_pos) = hub.shared().player_position_like_cpp() else {
        return false;
    };
    let map_id = hub.shared().core.player_map_id_like_cpp();

    let mut generator = FlightPathMovementGenerator::new();
    generator.load_path_from_segments_like_cpp(segments, discount, start_node);
    let FlightMovementAction::Launch { launch, .. } = generator.initialize_like_cpp(player_pos)
    else {
        return false;
    };
    if launch.path.len() < 2 {
        return false;
    }

    let mut total_dist = 0.0_f32;
    for pair in launch.path.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        let dz = pair[1].z - pair[0].z;
        total_dist += (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let velocity = launch.velocity.max(1.0);
    let move_time_ms = ((total_dist / velocity) * 1000.0).round().max(1.0) as u32;
    let destination = *launch.path.last().expect("path len >= 2 checked above");
    let spline_id = next_taxi_spline_id();

    let gen_path = generator.path();
    let last_in_segment = gen_path
        .get((launch.path.len() - 2).min(gen_path.len().saturating_sub(1)))
        .copied();
    let teleport_flag = last_in_segment
        .is_some_and(|node| (node.flags & (TAXI_PATH_NODE_FLAG_TELEPORT as u32)) != 0);
    let current_node = PlayerTaxiFlightNodeLikeCpp {
        map_id: last_in_segment
            .map(|n| n.continent_id)
            .unwrap_or(map_id as u16),
        position: destination,
        teleport_flag,
    };
    let node_after_teleport = if teleport_flag {
        gen_path
            .get(launch.path.len() - 1)
            .map(|next| PlayerTaxiFlightNodeLikeCpp {
                map_id: next.continent_id,
                position: next.position,
                teleport_flag: false,
            })
    } else {
        None
    };

    let taxi_flags = launch.set_unit_flags;
    let taxi_unit_flags = UnitFlags::from_bits_retain(taxi_flags);
    let player_update = hub.core.with_owned_player_mut_like_cpp(|player| {
        let before_flags = player.unit().unit_flags_like_cpp();
        let before_mount = player.unit().data().mount_display_id.max(0) as u32;
        let after_flags = before_flags | taxi_unit_flags;
        player.unit_mut().set_unit_flags_like_cpp(after_flags);
        if mount_display_id != 0 {
            player.unit_mut().set_mount_display_id(mount_display_id);
        }
        let after_mount = player.unit().data().mount_display_id.max(0) as u32;

        let taxi = &mut player.gameplay_state_mut().taxi;
        taxi.replace_destinations_like_cpp(route_nodes.to_vec());
        taxi.begin_taxi_flight_like_cpp(current_node, node_after_teleport);
        taxi.set_active_spline_id_like_cpp(Some(spline_id));
        taxi.set_taxi_cleanup_state_like_cpp(taxi_flags, mount_display_id != 0);

        let mut delta = Player::new(None, false);
        delta.unit_mut().set_unit_flags_like_cpp(before_flags);
        delta.unit_mut().set_mount_display_id(before_mount);
        delta.clear_data_changes();
        delta.unit_mut().set_unit_flags_like_cpp(after_flags);
        delta.unit_mut().set_mount_display_id(after_mount);
        delta.values_update(true)
    });

    if let Some(update) = player_update {
        hub.shared()
            .core
            .send_player_values_update_like_cpp(&update);
    }
    // C++ `Player::UnsummonPetTemporaryIfAny` on taxi takeoff (`Player.cpp:26250`).
    let _ = crate::pet_temporary_lifecycle::run_temporary_pet_transition_from_core_like_cpp(
        hub.shared().core,
        true,
    );

    let spline_flags =
        (MoveSplineFlag::FLYING | MoveSplineFlag::CATMULLROM | MoveSplineFlag::UNCOMPRESSED_PATH)
            .bits();
    let monster_move = MonsterMove {
        mover_guid: player_guid,
        current_pos: player_pos,
        spline: MovementMonsterSpline {
            id: spline_id,
            destination,
            movement: MovementSpline {
                flags: spline_flags,
                move_time: move_time_ms,
                points: launch.path[1..].to_vec(),
                ..MovementSpline::default()
            },
            ..MovementMonsterSpline::default()
        },
    };
    hub.shared()
        .core
        .packet_publication_access_like_cpp()
        .send_packet(&monster_move);
    true
}

/// C++ `HandleActivateTaxiOpcode` + `Player::ActivateTaxiPathTo`
/// (`TaxiHandler.cpp:167-220`, `Player.cpp:21810-21993`).
///
/// Returns `true` if the runtime `TaxiNetworkCatalogLikeCpp` handled the
/// activation (accepted or rejected with `ActivateTaxiReply`), or `false` if
/// no runtime catalog is installed (allowing minimal fixture tests to keep the
/// represented recording path).
pub fn activate_taxi_with_network_like_cpp(
    hub: &mut HubMut<'_>,
    vendor_guid: ObjectGuid,
    destination_node: u32,
    preferred_mount_display: u32,
) -> bool {
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        return false;
    };
    let Some(fm) = resolve_flightmaster_like_cpp(hub.shared(), vendor_guid, true) else {
        return true;
    };
    if fm.is_hostile {
        return true;
    }

    let is_alliance = player_is_alliance_like_cpp(hub.shared());
    let Some(curloc) = nearest_node_for_flightmaster(&catalog, fm, is_alliance) else {
        return true;
    };
    if catalog.node(destination_node).is_none() {
        return true;
    }

    let Some((taxi_cheater, src_known, dst_known, busy, money, player_class)) =
        hub.shared().core.with_owned_player_like_cpp(|player| {
            let state = player.gameplay_state();
            let taxi = &state.taxi;
            let unit_flags = player.unit().unit_flags_like_cpp();
            let in_combat = player.unit().subsystems().combat.has_combat();
            let busy = in_combat
                || unit_flags.contains(UnitFlags::STUNNED)
                || unit_flags.contains(UnitFlags::REMOVE_CLIENT_CONTROL);
            (
                state.gm_cheats.taxi,
                taxi.is_taximask_node_known_like_cpp(curloc),
                taxi.is_taximask_node_known_like_cpp(destination_node),
                busy,
                player.money(),
                player.unit().data().class_id,
            )
        })
    else {
        return true;
    };

    // C++ `WorldSession::HandleActivateTaxiOpcode` (`TaxiHandler.cpp:186-193`):
    // skip visited-node check when `.cheat taxi on` (`Player::isTaxiCheater()`) is active.
    if !taxi_cheater && (!src_known || !dst_known) {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXINOTVISITED_LIKE_CPP,
            });
        return true;
    }

    let route = catalog.complete_node_route_like_cpp(curloc, destination_node, is_alliance);
    if route.len() < 2 {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXINOSUCHPATH_LIKE_CPP,
            });
        return true;
    }

    if busy {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXIPLAYERBUSY_LIKE_CPP,
            });
        return true;
    }

    let Some((segments, total_cost, first_cost)) = build_flight_segments_like_cpp(&catalog, &route)
    else {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXINOSUCHPATH_LIKE_CPP,
            });
        return true;
    };

    let mount_display_id = resolve_taxi_mount_display_id_like_cpp(
        hub.shared(),
        &catalog,
        curloc,
        is_alliance,
        player_class,
        preferred_mount_display,
    );
    if mount_display_id == 0 {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXIUNSPECIFIEDSERVERERROR_LIKE_CPP,
            });
        return true;
    }

    if money < total_cost {
        hub.shared()
            .core
            .packet_publication_access_like_cpp()
            .send_packet(&ActivateTaxiReply {
                reply: ERR_TAXINOTENOUGHMONEY_LIKE_CPP,
            });
        return true;
    }

    // Debit first-hop cost (C++ `Player.cpp:21987`: `ModifyMoney(-int64(firstcost))`).
    if first_cost > 0 {
        let money_update = hub.core.with_owned_player_mut_like_cpp(|player| {
            let before = player.money();
            let _ = player.modify_money(-(first_cost as i64));
            let after = player.money();
            let mut delta = Player::new(None, false);
            delta.set_money(before);
            delta.clear_data_changes();
            delta.set_money(after);
            delta.values_update(true)
        });
        if let Some(update) = money_update {
            hub.shared()
                .core
                .send_player_values_update_like_cpp(&update);
        }
    }

    hub.shared()
        .core
        .packet_publication_access_like_cpp()
        .send_packet(&ActivateTaxiReply {
            reply: ERR_TAXIOK_LIKE_CPP,
        });

    let _ =
        launch_flight_spline_from_segments_like_cpp(hub, &route, &segments, mount_display_id, 1.0);
    true
}

/// C++ `WorldSession::HandleTaxiRequestEarlyLanding` (`TaxiHandler.cpp:229-239`).
pub fn request_taxi_early_landing_like_cpp(hub: &mut HubMut<'_>) -> bool {
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        return false;
    };
    let shortened_route = hub.core.with_owned_player_mut_like_cpp(|player| {
        let taxi = &mut player.gameplay_state_mut().taxi;
        if !taxi.is_in_flight_like_cpp() {
            return None;
        }
        let dests = taxi.destinations_like_cpp();
        if dests.len() <= 2 {
            return None;
        }
        let stop_index = dests
            .iter()
            .enumerate()
            .skip(1)
            .find_map(|(idx, &node_id)| {
                taxi.is_taximask_node_known_like_cpp(node_id).then_some(idx)
            })
            .unwrap_or(1);
        if stop_index + 1 >= dests.len() {
            return None;
        }
        let shortened = dests[..=stop_index].to_vec();
        taxi.replace_destinations_like_cpp(shortened.clone());
        Some((
            shortened,
            player.unit().data().mount_display_id.max(0) as u32,
        ))
    });
    let Some(Some((route, mount_display_id))) = shortened_route else {
        return false;
    };
    let Some((segments, _, _)) = build_flight_segments_like_cpp(&catalog, &route) else {
        return false;
    };
    launch_flight_spline_from_segments_like_cpp(hub, &route, &segments, mount_display_id, 1.0)
}

/// C++ `SMART_ACTION_ACTIVATE_TAXI` (`52`, `SmartScript.cpp:1767-1772`, `Player::ActivateTaxiPathTo`):
/// activates a single `taxi_path_id` directly on a canonical `Player` and returns pre-serialized
/// `(optional UpdateObject VALUES bytes, MonsterMove bytes)` so callers drop `MapManager` before
/// pushing wire packets.
pub fn activate_taxi_path_on_player_like_cpp(
    player: &mut Player,
    taxi_path_id: u32,
    catalog: &TaxiNetworkCatalogLikeCpp,
) -> Option<(Option<Vec<u8>>, Vec<u8>)> {
    if taxi_path_id == 0 {
        return None;
    }
    let raw_nodes = catalog.path_nodes_like_cpp(taxi_path_id);
    if raw_nodes.len() < 2 {
        return None;
    }
    let nodes = taxi_path_nodes_from_entries_like_cpp(raw_nodes);
    let segments = [TaxiPathSegment::new(taxi_path_id, 0, nodes)];
    let player_pos = player.unit().world().position();
    let player_guid = player.guid();
    let map_id = player.unit().world().map_id();

    let mut generator = FlightPathMovementGenerator::new();
    generator.load_path_from_segments_like_cpp(&segments, 1.0, 0);
    let FlightMovementAction::Launch { launch, .. } = generator.initialize_like_cpp(player_pos)
    else {
        return None;
    };
    if launch.path.len() < 2 {
        return None;
    }

    let mut total_dist = 0.0_f32;
    for pair in launch.path.windows(2) {
        let dx = pair[1].x - pair[0].x;
        let dy = pair[1].y - pair[0].y;
        let dz = pair[1].z - pair[0].z;
        total_dist += (dx * dx + dy * dy + dz * dz).sqrt();
    }
    let velocity = launch.velocity.max(1.0);
    let move_time_ms = ((total_dist / velocity) * 1000.0).round().max(1.0) as u32;
    let destination = *launch.path.last()?;
    let spline_id = next_taxi_spline_id();

    let is_alliance = player_team_for_race_cpp(player.unit().data().race) == Team::Alliance;
    let mount_display_id = if is_alliance {
        FALLBACK_TAXI_MOUNT_DISPLAY_ALLIANCE
    } else {
        FALLBACK_TAXI_MOUNT_DISPLAY_HORDE
    };

    let gen_path = generator.path();
    let last_in_segment = gen_path
        .get((launch.path.len() - 2).min(gen_path.len().saturating_sub(1)))
        .copied();
    let teleport_flag = last_in_segment
        .is_some_and(|node| (node.flags & (TAXI_PATH_NODE_FLAG_TELEPORT as u32)) != 0);
    let current_node = PlayerTaxiFlightNodeLikeCpp {
        map_id: last_in_segment
            .map(|n| n.continent_id)
            .unwrap_or(map_id as u16),
        position: destination,
        teleport_flag,
    };
    let node_after_teleport = if teleport_flag {
        gen_path
            .get(launch.path.len() - 1)
            .map(|next| PlayerTaxiFlightNodeLikeCpp {
                map_id: next.continent_id,
                position: next.position,
                teleport_flag: false,
            })
    } else {
        None
    };

    let taxi_flags = launch.set_unit_flags;
    let taxi_unit_flags = UnitFlags::from_bits_retain(taxi_flags);
    let before_flags = player.unit().unit_flags_like_cpp();
    let before_mount = player.unit().data().mount_display_id.max(0) as u32;
    let after_flags = before_flags | taxi_unit_flags;
    player.unit_mut().set_unit_flags_like_cpp(after_flags);
    player.unit_mut().set_mount_display_id(mount_display_id);
    let after_mount = player.unit().data().mount_display_id.max(0) as u32;

    let taxi = &mut player.gameplay_state_mut().taxi;
    taxi.begin_taxi_flight_like_cpp(current_node, node_after_teleport);
    taxi.set_active_spline_id_like_cpp(Some(spline_id));
    taxi.set_taxi_cleanup_state_like_cpp(taxi_flags, true);

    let mut delta = Player::new(None, false);
    delta.unit_mut().set_unit_flags_like_cpp(before_flags);
    delta.unit_mut().set_mount_display_id(before_mount);
    delta.clear_data_changes();
    delta.unit_mut().set_unit_flags_like_cpp(after_flags);
    delta.unit_mut().set_mount_display_id(after_mount);
    let values_bytes = wow_world_core::entity_update_bridge::player_values_update_to_update_object(
        player_guid,
        map_id as u16,
        &delta.values_update(true),
    )
    .map(|pkt| pkt.to_bytes());

    let spline_flags =
        (MoveSplineFlag::FLYING | MoveSplineFlag::CATMULLROM | MoveSplineFlag::UNCOMPRESSED_PATH)
            .bits();
    let monster_move_bytes = MonsterMove {
        mover_guid: player_guid,
        current_pos: player_pos,
        spline: MovementMonsterSpline {
            id: spline_id,
            destination,
            movement: MovementSpline {
                flags: spline_flags,
                move_time: move_time_ms,
                points: launch.path[1..].to_vec(),
                ..MovementSpline::default()
            },
            ..MovementMonsterSpline::default()
        },
    }
    .to_bytes();

    Some((values_bytes, monster_move_bytes))
}

/// C++ `Player::ContinueTaxiFlight` (`Player.cpp:22026-22074`): restarts an interrupted
/// taxi segment from the first same-map node `i >= 1` where
/// `dist_sq(player, node[i]) + dist_sq(player, node[i-1]) < dist_sq(node[i-1], node[i])`.
pub fn continue_taxi_flight_like_cpp(
    hub: &mut HubMut<'_>,
    source_node: u32,
    dest_node: u32,
) -> bool {
    if source_node == 0 || dest_node == 0 {
        return false;
    }
    let Some(catalog) = hub.shared().catalogs.taxi_network_catalog.clone() else {
        return false;
    };
    let Some((path_id, cost)) = catalog.get_taxi_path_like_cpp(source_node, dest_node) else {
        return false;
    };
    let raw_nodes = catalog.path_nodes_like_cpp(path_id);
    if raw_nodes.len() < 2 {
        return false;
    }
    let Some(player_pos) = hub.shared().player_position_like_cpp() else {
        return false;
    };
    let map_id = hub.shared().core.player_map_id_like_cpp();
    let dist_sq = |a: Position, b: wow_data::Db2Position3| {
        let (dx, dy, dz) = (a.x - b.x, a.y - b.y, a.z - b.z);
        dx * dx + dy * dy + dz * dz
    };
    let mut start_node = 0u32;
    let mut dist_next = dist_sq(player_pos, raw_nodes[0].loc);
    for i in 1..raw_nodes.len() {
        let (node, prev) = (&raw_nodes[i], &raw_nodes[i - 1]);
        if node.continent_id != map_id {
            continue;
        }
        let dist_prev = dist_next;
        dist_next = dist_sq(player_pos, node.loc);
        let (dx, dy, dz) = (
            node.loc.x - prev.loc.x,
            node.loc.y - prev.loc.y,
            node.loc.z - prev.loc.z,
        );
        if dist_next + dist_prev < (dx * dx + dy * dy + dz * dz) {
            start_node = i as u32;
            break;
        }
    }
    let is_alliance = player_is_alliance_like_cpp(hub.shared());
    let player_class = hub
        .shared()
        .core
        .with_owned_player_like_cpp(|p| p.unit().data().class_id)
        .unwrap_or(0);
    let mount_display_id = resolve_taxi_mount_display_id_like_cpp(
        hub.shared(),
        &catalog,
        source_node,
        is_alliance,
        player_class,
        0,
    );
    let segments = [TaxiPathSegment::new(
        path_id,
        cost,
        taxi_path_nodes_from_entries_like_cpp(raw_nodes),
    )];
    launch_flight_spline_from_segments_with_start_like_cpp(
        hub,
        &[source_node, dest_node],
        &segments,
        mount_display_id,
        1.0,
        start_node,
    )
}

/// C++ `Player::CleanupAfterTaxiFlight` -> `Dismount` -> `ResummonPetTemporaryUnSummonedIfAny`
/// (`Player.cpp:22022`, `Unit.cpp:7887`): resummon stashed pet on taxi arrival outside `MapManager`.
pub fn on_taxi_arrival_resummon_pet_like_cpp(core: &wow_world_core::session::SessionCore) -> bool {
    crate::pet_temporary_lifecycle::run_temporary_pet_transition_from_core_like_cpp(core, false)
}
