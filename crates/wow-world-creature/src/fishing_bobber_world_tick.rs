// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production world-loop driver for canonical `GAMEOBJECT_TYPE_FISHING_NODE`
//! fishing bobbers (`GameObject::Update`, `GameObject.cpp:1297-1310, 1354-1366`,
//! Wave P2.218 / `#48`).

use std::collections::{HashMap, HashSet};

use wow_core::{ObjectGuid, Position};
use wow_entities::{GAMEOBJECT_TYPE_FISHING_NODE, LootState, PhaseShift};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{FishEscaped, GameObjectCustomAnim};
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerRegistry;

use crate::creature_area_aura_tick::{
    AreaAuraBroadcastLikeCpp, deliver_area_aura_broadcasts_like_cpp,
};

/// C++ `FISHING_BOBBER_READY_TIME` (`GameObject.h:158`): 5 seconds catch window.
pub const FISHING_BOBBER_READY_TIME_SECS_LIKE_CPP: i64 = 5;
const RELATIVE_RESPAWN_SECS_THRESHOLD_LIKE_CPP: i64 = 86_400 * 365;

/// Production entry point called from `deliver_admitted_creature_lifecycle_talks_like_cpp`:
/// advances all active canonical `GAMEOBJECT_TYPE_FISHING_NODE` bobbers across all maps.
pub fn tick_live_fishing_bobbers_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    diff_ms: u32,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    if diff_ms == 0 {
        return 0;
    }
    tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
        manager,
        registry,
        group_for_player,
        None,
        dirty_maps,
    )
}

/// Deterministic sibling accepting a `now_unix_override` for unit/integration tests.
pub fn tick_live_fishing_bobbers_on_maps_at_unix_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: &dyn Fn(ObjectGuid) -> Option<ObjectGuid>,
    now_unix_override: Option<i64>,
    dirty_maps: &mut Vec<(u16, u32)>,
) -> usize {
    let now_unix = now_unix_override.unwrap_or_else(unix_now);
    let recipients = registry.creature_text_recipients(group_for_player);
    let mut instance_broadcasts: Vec<AreaAuraBroadcastLikeCpp> = Vec::new();
    let mut realm_escapes: Vec<ObjectGuid> = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        map_guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map = managed.map_mut();

            let mut scan_origins: Vec<Position> = Vec::new();
            for r in &recipients {
                if r.is_in_world
                    && r.map_id == map_id
                    && r.instance_id == instance_id
                    && let Some(p) = map.get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, p.unit().world().phase_shift().clone());
                    scan_origins.push(p.unit().world().position());
                }
            }
            for guid in map.typed_combat_unit_guids_like_cpp() {
                if guid.is_player()
                    && !recipient_phases.contains_key(&guid)
                    && let Some(p) = map.get_typed_player(guid)
                    && p.unit().world().object().is_in_world()
                {
                    scan_origins.push(p.unit().world().position());
                }
            }
            if scan_origins.is_empty() {
                return;
            }

            let vis_range = map.visibility_range();
            let mut bobber_set: HashSet<ObjectGuid> = HashSet::new();
            for origin in &scan_origins {
                let nearby = map.nearby_cell_guids_like_cpp(origin.x, origin.y, vis_range);
                for go_guid in nearby.grid.gameobjects {
                    if map.get_typed_game_object(go_guid).is_some_and(|go| {
                        go.world().object().is_in_world()
                            && go.data().type_id == GAMEOBJECT_TYPE_FISHING_NODE as i8
                    }) {
                        bobber_set.insert(go_guid);
                    }
                }
            }
            let mut bobber_guids: Vec<ObjectGuid> = bobber_set.into_iter().collect();
            bobber_guids.sort_by_key(ObjectGuid::to_raw_bytes);

            let mut map_dirty = false;
            for go_guid in bobber_guids {
                let Some((owner_guid, loot_state, respawn_time, pos, phase)) =
                    map.get_typed_game_object_mut(go_guid).map(|go| {
                        if go.respawn_time() > 0
                            && go.respawn_time() <= RELATIVE_RESPAWN_SECS_THRESHOLD_LIKE_CPP
                        {
                            go.set_respawn_time(now_unix.saturating_add(go.respawn_time()));
                        }
                        (
                            go.owner_guid(),
                            go.loot_state(),
                            go.respawn_time(),
                            go.world().position(),
                            go.world().phase_shift().clone(),
                        )
                    })
                else {
                    continue;
                };

                let owner_present = !owner_guid.is_empty()
                    && map
                        .get_typed_player(owner_guid)
                        .is_some_and(|p| p.unit().world().object().is_in_world());

                match loot_state {
                    LootState::JustDeactivated => {
                        let _ = map.remove_from_map_like_cpp(go_guid, true);
                        map_dirty = true;
                    }
                    LootState::NotReady => {
                        if !owner_present {
                            let _ = map.remove_from_map_like_cpp(go_guid, true);
                            map_dirty = true;
                            continue;
                        }
                        // C++ `GameObject.cpp:1300-1309`: splash & transition to `GO_READY`
                        // when `GameTime::GetGameTime() > m_respawnTime - FISHING_BOBBER_READY_TIME`.
                        if respawn_time > 0
                            && now_unix
                                > respawn_time
                                    .saturating_sub(FISHING_BOBBER_READY_TIME_SECS_LIKE_CPP)
                        {
                            if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                                go.set_loot_state(LootState::Ready, None);
                            }
                            let bytes = GameObjectCustomAnim {
                                object_guid: go_guid,
                                custom_anim: 0,
                                play_as_despawn: false,
                            }
                            .to_bytes();
                            instance_broadcasts.push(AreaAuraBroadcastLikeCpp {
                                map_id,
                                instance_id,
                                origin: pos,
                                phase,
                                direct_player: None,
                                bytes,
                            });
                        }
                    }
                    LootState::Ready => {
                        if !owner_present {
                            let _ = map.remove_from_map_like_cpp(go_guid, true);
                            map_dirty = true;
                            continue;
                        }
                        // C++ `GameObject.cpp:1354-1365`: timer expired -> remove bobber and
                        // send `SMSG_FISH_ESCAPED` (`0x26D0`, `CONNECTION_TYPE_REALM`) to owner.
                        if respawn_time > 0 && respawn_time <= now_unix {
                            if let Some(go) = map.get_typed_game_object_mut(go_guid) {
                                go.set_loot_state(LootState::JustDeactivated, None);
                            }
                            let _ = map.remove_from_map_like_cpp(go_guid, true);
                            map_dirty = true;
                            realm_escapes.push(owner_guid);
                        }
                    }
                    LootState::Activated => {
                        if !owner_present {
                            let _ = map.remove_from_map_like_cpp(go_guid, true);
                            map_dirty = true;
                        }
                    }
                }
            }

            if map_dirty && !dirty_maps.contains(&(map_id, instance_id)) {
                dirty_maps.push((map_id, instance_id));
            }
        });
    }

    let mut delivered = deliver_area_aura_broadcasts_like_cpp(
        &instance_broadcasts,
        &recipients,
        &recipient_phases,
        registry,
    );

    if !realm_escapes.is_empty() {
        let escaped_bytes = FishEscaped.to_bytes();
        for owner_guid in realm_escapes {
            if let Some(r) = recipients.iter().find(|r| r.guid == owner_guid)
                && registry
                    .try_send_current_realm_packet(r.registration, escaped_bytes.clone())
                    .is_ok()
            {
                delivered += 1;
            }
        }
    }

    delivered
}
