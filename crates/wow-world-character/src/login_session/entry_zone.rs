use crate::CharacterLoginHostLikeCpp;
use tracing::{info, warn};
use wow_core::Position;

/// Applies the currently represented post-add zone/rest effects without publishing packets.
/// Terrain reads are synchronous file I/O, outside Player/map guards. This is not
/// the complete C++ UpdateZone operation (Player.cpp:7298,7356).
/// False preserves the missing seeded-state early exit; true is not terrain authority proof.
pub fn apply_post_add_zone_from_terrain_like_cpp<H: CharacterLoginHostLikeCpp>(
    host: &mut H,
    map_id: i32,
    position: &Position,
) -> bool {
    // C++ `WorldObject::UpdatePositionData` (`Object.cpp:999-1015`, `TerrainMgr.cpp:325-472`):
    // when live terrain / static VMap is wired, resolve WMO area, outdoors state, and `.map`
    // terrain in a single pass strictly outside `MapManager` locks without publishing packets.
    if let Some(live_terrain) = host.core().live_terrain.clone() {
        let status = {
            let hub = host.hub_ref();
            live_terrain.full_terrain_status_like_cpp(
                map_id as u32,
                position.x,
                position.y,
                position.z,
                wow_entities::LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP
                    | wow_entities::LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP,
                2.031_28,
                hub.catalogs.area_table_store().map(|store| store.as_ref()),
                hub.catalogs.liquid_type_store.as_deref(),
                |mid| {
                    hub.catalogs
                        .map_store()
                        .as_deref()
                        .map(|store| u32::from(store.area_table_id_like_cpp(mid)))
                        .unwrap_or(0)
                },
            )
        };
        host.hub_mut()
            .set_represented_is_outdoors_like_cpp(status.outdoors);
        if status.has_terrain_area_authority {
            host.update_zone_represented_without_rest_update_packet_like_cpp(
                status.zone_id,
                status.area_id,
            );
            host.set_player_zone_area_authority_complete_like_cpp(
                status.zone_id != 0 && status.area_id != 0,
            );
            info!(
                map_id,
                x = position.x,
                y = position.y,
                z = position.z,
                zone_id = status.zone_id,
                area_id = status.area_id,
                outdoors = status.outdoors,
                "Resolved player zone/area/outdoors from live VMap+terrain before InitWorldStates"
            );
            return true;
        }
    }

    let terrain_area_authority_complete =
        wow_world_core::terrain::terrain_grid_area_id_for_position_like_cpp(
            &host
                .hub_ref()
                .config
                .mmap_runtime_config_like_cpp()
                .data_dir,
            map_id as u32,
            position.x,
            position.y,
        )
        .is_ok_and(|area_id| area_id.is_some_and(|area_id| area_id != 0));

    match wow_world_core::terrain::zone_and_area_for_position_like_cpp(
        &host
            .hub_ref()
            .config
            .mmap_runtime_config_like_cpp()
            .data_dir,
        map_id as u32,
        position.x,
        position.y,
        host.hub_ref()
            .catalogs
            .area_table_store()
            .map(|store| store.as_ref()),
        |map_id| {
            host.hub_ref()
                .catalogs
                .map_store()
                .as_deref()
                .map(|store| u32::from(store.area_table_id_like_cpp(map_id)))
                .unwrap_or(0)
        },
    ) {
        Ok((resolved_zone_id, resolved_area_id)) => {
            host.update_zone_represented_without_rest_update_packet_like_cpp(
                resolved_zone_id,
                resolved_area_id,
            );
            host.set_player_zone_area_authority_complete_like_cpp(
                terrain_area_authority_complete && resolved_zone_id != 0 && resolved_area_id != 0,
            );
            info!(
                map_id,
                x = position.x,
                y = position.y,
                zone_id = resolved_zone_id,
                area_id = resolved_area_id,
                "Resolved player zone/area like C++ terrain before InitWorldStates"
            );
        }
        Err(error) => {
            warn!(
                map_id,
                x = position.x,
                y = position.y,
                %error,
                "failed to resolve C++ terrain zone/area before InitWorldStates; using DB-seeded zone/area"
            );
            let Some((seeded_zone_id, seeded_area_id)) = host.hub_ref().player_zone_area_like_cpp()
            else {
                return false;
            };
            host.update_zone_represented_without_rest_update_packet_like_cpp(
                seeded_zone_id,
                seeded_area_id,
            );
            host.set_player_zone_area_authority_complete_like_cpp(false);
        }
    }
    true
}
