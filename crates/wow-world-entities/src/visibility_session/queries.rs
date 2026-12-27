// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! The visible-object queries behind the visibility bodies (#1363 slice 10a;
//! moved from the World `session/world_entities/{gameobject_query,gameobject,creature_query,aggro}.rs`
//! and, for the per-viewer GoState projection, from
//! `wow_world_quest::quest::visibility::gameobject_flags`): the nearby
//! gameobject and creature candidates of `Player::UpdateVisibilityForPlayer`
//! with their canonical create data, and the seer's combat reach that widens
//! the `WorldObject::CanSeeOrDetect` range.

use std::time::Instant;

use wow_core::ObjectGuid;
use wow_entities::GoState;

use super::VisibilitySessionHostLikeCpp;
use crate::RepresentedGameObjectUseState;
use crate::world_entities_host::WorldEntitiesHostLikeCpp;

pub fn visible_gameobjects_from_canonical_map_like_cpp<H: VisibilitySessionHostLikeCpp>(
    host: &H,
    map_id: u16,
    position: &wow_core::Position,
    visibility_radius: f32,
) -> Option<Vec<wow_packet::packets::update::GameObjectCreateData>> {
    let requested_map_id = u32::from(map_id);
    let player_map_key = host.core().current_canonical_player_map_key_like_cpp();
    let source_combat_reach = represented_visibility_source_combat_reach_like_cpp(host);
    // Resolve Player-owned phase state before entering the map. The
    // canonical Player handle uses this same manager mutex, so consulting
    // it from the entity read scope would recursively lock the manager.
    let viewer_phase_shift = host.represented_player_phase_shift_like_cpp();
    let viewer_guid = host.player_guid();
    let candidates = {
        let manager = host.core().canonical_map_manager.as_ref()?;
        let Ok(manager) = manager.lock() else {
            return None;
        };
        let viewer_unit = host
            .core()
            .player_handle_like_cpp
            .and_then(|handle| manager.with_player_like_cpp(handle, |p| p.unit().clone()));
        let map = match player_map_key {
            Some(key) if key.map_id == requested_map_id => {
                manager.find_map(key.map_id, key.instance_id)?
            }
            Some(_) => return None,
            None => manager.find_map(requested_map_id, 0)?,
        };
        let nearby = map.map().nearby_cell_guids_like_cpp(
            position.x,
            position.y,
            visibility_radius + source_combat_reach,
        );
        nearby
            .grid
            .gameobjects
            .into_iter()
            .filter_map(|guid| {
                map.map()
                    .with_game_object_like_cpp(guid, |gameobject| {
                        // C++ `GameObject::Create` (`GameObject.cpp:1091-1103`) &
                        // `WorldObject::CanSeeOrDetect` (`Object.cpp:1646-1744`): hide
                        // stealthed/invisible traps from non-owners who cannot detect them.
                        let has_stealth_or_invis = gameobject.stealth_flags_like_cpp() != 0
                            || gameobject.invisibility_flags_like_cpp() != 0;
                        if has_stealth_or_invis
                            && viewer_guid != Some(gameobject.owner_guid())
                            && let Some(viewer) = viewer_unit.as_ref()
                        {
                            let owner_guid = gameobject.owner_guid();
                            let owner_level = (!owner_guid.is_empty())
                                .then(|| {
                                    map.map()
                                        .get_typed_player(owner_guid)
                                        .map(|p| p.unit().data().level)
                                        .or_else(|| {
                                            map.map()
                                                .get_typed_creature(owner_guid)
                                                .map(|c| c.unit().data().level)
                                        })
                                })
                                .flatten();
                            if !viewer.can_see_or_detect_gameobject_like_cpp(
                                gameobject,
                                owner_level,
                                true,
                            ) {
                                return None;
                            }
                        }
                        Some((guid, gameobject.clone()))
                    })
                    .flatten()
            })
            .collect::<Vec<_>>()
    };
    let now = Instant::now();
    let viewer_guid = host.player_guid();
    let mut gameobjects = Vec::new();

    for (guid, gameobject) in candidates {
        let object = gameobject.world();
        if !object.object().is_in_world()
            || object.map_id() != u32::from(map_id)
            || super::canonical_objects::is_hidden_by_smooth_phasing_like_cpp(object, viewer_guid)
            || !wow_core::visibility_distance_allows_like_cpp(
                position,
                source_combat_reach,
                &object.position(),
                object.combat_reach(),
                visibility_radius,
            )
        {
            continue;
        }
        let phase_shift = host
            .world_entities()
            .represented_gameobject_phase_shift_like_cpp(guid)
            .unwrap_or_else(|| object.phase_shift());
        if !viewer_phase_shift
            .as_ref()
            .is_some_and(|viewer| viewer.can_see(phase_shift))
        {
            continue;
        }
        let state = host
            .world_entities()
            .represented_gameobject_use_state_like_cpp(guid);
        if state.is_some_and(|state| {
            state
                .per_player_despawn_until
                .is_some_and(|until| until > now)
        }) {
            continue;
        }

        let create_data = if let Some(state) = state {
            let Some(display_id) = state.display_id else {
                continue;
            };
            let Some(go_type) = state.go_type else {
                continue;
            };
            let state_for_viewer =
                represented_gameobject_go_state_for_viewer_like_cpp(state, host.player_guid(), now);

            wow_packet::packets::update::GameObjectCreateData {
                guid,
                entry: object.object().entry(),
                dynamic_flags: host.represented_gameobject_dynamic_flags_for_player_like_cpp(
                    object.object().entry(),
                    state,
                ),
                display_id,
                go_type,
                position: object.position(),
                rotation: state.rotation,
                anim_progress: 255,
                state: state_for_viewer as i8,
                art_kit: gameobject.data().art_kit,
                created_by: state.owner_guid.unwrap_or(ObjectGuid::EMPTY),
                faction_template: state.faction_template.unwrap_or(0) as i32,
                gameobject_flags: state.gameobject_flags,
                world_effect_id: 0,
                scale: state.scale,
                level: 0, // non-transport GameObject: Level unused (period via AnimationData)
                parent_rotation: if state.parent_rotation.map(f32::to_bits)
                    != [0.0_f32, 0.0, 0.0, 1.0].map(f32::to_bits)
                {
                    state.parent_rotation
                } else {
                    gameobject.parent_rotation()
                },
                smooth_phasing: super::canonical_objects::smooth_phasing_info_for_viewer_like_cpp(
                    object,
                    viewer_guid,
                ),
                server_time_ms: (go_type == wow_entities::GAMEOBJECT_TYPE_TRANSPORT as u8)
                    .then(wow_world_core::session::game_time_ms_like_cpp),
                pause_times: gameobject.static_transport_pause_times_like_cpp().to_vec(),
            }
        } else {
            let Some(create_data) = gameobject_create_data_from_canonical_like_cpp(
                host,
                guid,
                &gameobject,
                viewer_guid,
            ) else {
                continue;
            };
            create_data
        };

        gameobjects.push(create_data);
    }

    Some(gameobjects)
}

fn gameobject_create_data_from_canonical_like_cpp<H: VisibilitySessionHostLikeCpp>(
    host: &H,
    guid: ObjectGuid,
    gameobject: &wow_entities::GameObject,
    viewer_guid: Option<ObjectGuid>,
) -> Option<wow_packet::packets::update::GameObjectCreateData> {
    let object = gameobject.world();
    let data = gameobject.data();
    let display_id = u32::try_from(data.display_id).ok()?;
    if display_id == 0 {
        return None;
    }
    let go_type = u8::try_from(data.type_id).ok()?;
    let go_state = match data.state {
        0 => Some(wow_entities::GoState::Active),
        1 => Some(wow_entities::GoState::Ready),
        2 => Some(wow_entities::GoState::Destroyed),
        24 => Some(wow_entities::GoState::TransportActive),
        25 => Some(wow_entities::GoState::TransportStopped),
        _ => None,
    };

    let is_static_transport = u32::from(go_type) == wow_entities::GAMEOBJECT_TYPE_TRANSPORT;
    Some(wow_packet::packets::update::GameObjectCreateData {
        guid,
        entry: object.object().entry(),
        dynamic_flags: host.represented_gameobject_dynamic_flags_for_player_like_cpp(
            object.object().entry(),
            &RepresentedGameObjectUseState {
                go_type: Some(go_type),
                go_state,
                dynamic_flags: object.object().dynamic_flags(),
                ..Default::default()
            },
        ),
        display_id,
        go_type,
        position: if is_static_transport {
            gameobject.stationary_position()
        } else {
            object.position()
        },
        rotation: gameobject.local_rotation_like_cpp(),
        anim_progress: gameobject.go_anim_progress_like_cpp(),
        state: data.state,
        art_kit: data.art_kit,
        created_by: data.created_by,
        faction_template: data.faction_template,
        gameobject_flags: data.flags,
        world_effect_id: 0,
        scale: object.object().scale(),
        level: if is_static_transport {
            data.level as u32
        } else {
            0
        },
        parent_rotation: gameobject.parent_rotation(),
        smooth_phasing: super::canonical_objects::smooth_phasing_info_for_viewer_like_cpp(
            object,
            viewer_guid,
        ),
        server_time_ms: is_static_transport.then(wow_world_core::session::game_time_ms_like_cpp),
        pause_times: gameobject.static_transport_pause_times_like_cpp().to_vec(),
    })
}

/// Nearby creature candidates for one represented player position.
///
/// #1263 F6-8B/F6-8E. The canonical creature on the canonical map is the
/// one authority for the movement/visibility transition, so the
/// spline-bearing candidate set is selected from it, with its own phase and
/// `CanSeeOrDetect` filtering.
/// Visible canonical creature/pet candidate plus viewer-specific CREATE extras.
pub(super) struct VisibleUnitCandidateLikeCpp {
    pub(super) creature: wow_entities::Creature,
    pub(super) extras: Option<wow_packet::packets::update::UnitCreateExtrasLikeCpp>,
}

fn unit_create_extras_for_viewer_like_cpp(
    map: &wow_map::Map,
    creature: &wow_entities::Creature,
    pet: Option<&wow_entities::Pet>,
    owner: Option<ObjectGuid>,
    viewer_guid: ObjectGuid,
) -> Option<wow_packet::packets::update::UnitCreateExtrasLikeCpp> {
    let unit = creature.unit();
    let data = unit.data();
    let control = &unit.subsystems().control;
    let mut flags = unit.update_field_flags_for_like_cpp(viewer_guid);
    if owner == Some(viewer_guid) {
        flags |= wow_entities::UpdateFieldVisibilityFlags::OWNER;
    }
    let owner_guid = control.owner_guid.or(owner).unwrap_or(ObjectGuid::EMPTY);
    let (pet_number, pet_experience, pet_next_level_experience, created_by_spell) =
        if let Some(pet) = pet {
            (
                control.charm_info.as_ref().map_or(0, |c| c.pet_number),
                pet.pet_experience(),
                pet.pet_next_level_experience(),
                pet.created_by_spell_id_like_cpp() as i32,
            )
        } else {
            (0, 0, 0, data.created_by_spell)
        };
    let transport = unit.subsystems().vehicle.vehicle_guid.map(|vehicle_guid| {
        let seat = unit.subsystems().vehicle.seat_id.unwrap_or(-1);
        let seat_offset = map
            .get_typed_player(vehicle_guid)
            .and_then(|v| {
                v.unit()
                    .subsystems()
                    .vehicle
                    .kit
                    .as_ref()
                    .and_then(|kit| kit.vehicle())
                    .and_then(|veh| veh.seats().get(&seat))
                    .map(|s| {
                        (
                            s.seat_info.attachment_offset,
                            s.seat_addon.seat_orientation_offset,
                        )
                    })
            })
            .or_else(|| {
                map.with_creature_or_pet_like_cpp(vehicle_guid, |v, _| {
                    v.unit()
                        .subsystems()
                        .vehicle
                        .kit
                        .as_ref()
                        .and_then(|kit| kit.vehicle())
                        .and_then(|veh| veh.seats().get(&seat))
                        .map(|s| {
                            (
                                s.seat_info.attachment_offset,
                                s.seat_addon.seat_orientation_offset,
                            )
                        })
                })
                .flatten()
            });
        let (offset, o_offset) = seat_offset.unwrap_or((wow_core::Position::ZERO, 0.0));
        wow_packet::packets::movement::TransportInfo {
            guid: vehicle_guid,
            x: offset.x,
            y: offset.y,
            z: offset.z,
            o: offset.orientation + o_offset,
            seat,
            time: 0,
            prev_time: None,
            vehicle_id: None,
        }
    });
    let extras = wow_packet::packets::update::UnitCreateExtrasLikeCpp {
        update_field_flags: flags.bits(),
        dynamic_flags: unit.world().object().dynamic_flags(),
        charm: control.charmed_guid.unwrap_or(ObjectGuid::EMPTY),
        summon: data.summon,
        critter: data.critter,
        charmed_by: control.charmer_guid.unwrap_or(ObjectGuid::EMPTY),
        summoned_by: if !data.summoned_by.is_empty() {
            data.summoned_by
        } else {
            owner_guid
        },
        created_by: if !data.created_by.is_empty() {
            data.created_by
        } else {
            owner_guid
        },
        demon_creator: ObjectGuid::EMPTY,
        look_at_controller_target: ObjectGuid::EMPTY,
        target: data.target,
        battle_pet_companion_guid: data.battle_pet_companion_guid,
        pet_number,
        pet_name_timestamp: 0,
        pet_experience,
        pet_next_level_experience,
        created_by_spell,
        pet_flags: data.pet_flags,
        shapeshift_form: data.shapeshift_form,
        transport,
        smooth_phasing: unit
            .world()
            .smooth_phasing_like_cpp()
            .and_then(|sp| sp.info_for_seer_like_cpp(viewer_guid).copied()),
        ..Default::default()
    };
    (!extras.is_default_like_cpp()).then_some(extras)
}

pub fn visible_world_creatures_from_map_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &H,
    map_id: u16,
    _position: &wow_core::Position,
) -> Vec<wow_entities::Creature> {
    // These candidates carry the canonical runtime state, including the
    // live `Unit::movespline` a create block projects. The caller's position
    // is retained for API compatibility; spatial ownership comes from the
    // generation-stamped canonical Player and its actual viewpoint.
    visible_creatures_from_canonical_map_like_cpp(host, map_id, _position).unwrap_or_default()
}

pub fn visible_creatures_from_canonical_map_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &H,
    map_id: u16,
    position: &wow_core::Position,
) -> Option<Vec<wow_entities::Creature>> {
    visible_unit_candidates_from_canonical_map_like_cpp(host, map_id, position)
        .map(|candidates| candidates.into_iter().map(|c| c.creature).collect())
}

pub(super) fn visible_unit_candidates_from_canonical_map_like_cpp<H: WorldEntitiesHostLikeCpp>(
    host: &H,
    map_id: u16,
    _position: &wow_core::Position,
) -> Option<Vec<VisibleUnitCandidateLikeCpp>> {
    let requested_map_id = u32::from(map_id);
    let handle = host.core().player_handle_like_cpp?;
    if host.player_guid()? != handle.guid() {
        return None;
    }
    let client_visible = host
        .core()
        .client_visible_guids_like_cpp
        .snapshot_like_cpp();
    let manager = host.core().canonical_map_manager.as_ref()?;
    let Ok(manager) = manager.lock() else {
        return None;
    };
    let (player_map_key, _residence_revision) =
        manager.player_active_residence_revision_like_cpp(handle)?;
    if player_map_key.map_id != requested_map_id {
        return Some(Vec::new());
    }
    let map = manager.find_map(player_map_key.map_id, player_map_key.instance_id)?;
    let map = map.map();
    let selected = manager.with_player_like_cpp(handle, |player| {
        let player_world = player.unit().world();
        if !player_world.object().is_in_world()
            || player_world.map_id() != player_map_key.map_id
            || player_world.instance_id() != player_map_key.instance_id
        {
            return Vec::new();
        }

        let viewer_guid = player.guid();
        let viewpoint = super::ghost_visibility::canonical_viewpoint(player, map);
        // Map::WorldObjectEnvironment intentionally uses the map's normal
        // visibility range. CinematicMgr::IsOnCinematic (which resolves
        // FlyByCamera rows) is not represented by this map-owned query.
        // Cell::Visit adds the center object's combat reach itself.
        let search_radius = player_world.get_sight_range(None, map) + viewpoint.combat_reach();
        let nearby = map.nearby_cell_guids_like_cpp(
            viewpoint.position().x,
            viewpoint.position().y,
            search_radius,
        );
        // Map::corpse_guid_by_player_like_cpp scans the map's entity records.
        // Resolve the current Player corpse once for this query, then reuse
        // the borrowed canonical Corpse while checking each candidate.
        let corpse = {
            let seer = player.unit();
            (seer.is_dead() && seer.data().health > 0)
                .then(|| {
                    map.corpse_guid_by_player_like_cpp(player.guid())
                        .and_then(|guid| map.get_typed_corpse(guid))
                })
                .flatten()
        };

        let mut candidates = Vec::new();
        for guid in nearby
            .world
            .creatures
            .into_iter()
            .chain(nearby.grid.creatures)
        {
            let Some(candidate) = map
                .with_creature_or_pet_like_cpp(guid, |creature, owner| {
                    let unit = creature.unit();
                    let world = unit.world();
                    if !world.object().is_in_world()
                        || world.map_id() != player_map_key.map_id
                        || world.instance_id() != player_map_key.instance_id
                    {
                        return None;
                    }

                    let context =
                        super::ghost_visibility::unit_context(player, unit, viewpoint, map, corpse);
                    let vehicle_visible = unit
                        .subsystems()
                        .vehicle
                        .vehicle_guid
                        .is_none_or(|vehicle| client_visible.contains(&vehicle));
                    let context = wow_entities::UnitVisibilityContext {
                        distance_allowed: context.distance_allowed && vehicle_visible,
                        ..context
                    };
                    if !player
                        .unit()
                        .can_see_or_detect_unit_with_context(unit, false, true, false, context)
                    {
                        return None;
                    }
                    let pet = map.get_typed_pet(guid);
                    let extras = unit_create_extras_for_viewer_like_cpp(
                        map,
                        creature,
                        pet,
                        owner,
                        viewer_guid,
                    );
                    Some((creature.clone(), extras))
                })
                .flatten()
            else {
                continue;
            };
            candidates.push(candidate);
        }
        candidates
    })?;
    drop(manager);

    Some(
        selected
            .into_iter()
            .map(|(creature, extras)| {
                // #1263 F6-8B: selected candidates carry the canonical runtime
                // state, including the live MoveSpline used by CREATE.
                let create_data =
                    wow_world_core::creature_projection::creature_create_data_like_cpp(&creature);
                VisibleUnitCandidateLikeCpp {
                    creature: wow_world_core::creature_projection::projected_creature_preserving_runtime_like_cpp(
                        creature,
                        &create_data,
                    ),
                    extras,
                }
            })
            .collect(),
    )
}

pub fn represented_visibility_source_combat_reach_like_cpp<H: VisibilitySessionHostLikeCpp>(
    host: &H,
) -> f32 {
    let Some(player_guid) = host.player_guid() else {
        return 0.0;
    };
    let seer_guid = host
        .current_seer_guid_like_cpp()
        .filter(|guid| !guid.is_empty())
        .unwrap_or(player_guid);

    if let (Some(key), Some(manager)) = (
        host.core().current_canonical_player_map_key_like_cpp(),
        host.core().canonical_map_manager.as_ref(),
    ) && let Ok(manager) = manager.lock()
        && let Some(reach) = manager
            .find_map(key.map_id, key.instance_id)
            .and_then(|managed| {
                managed.map().with_world_object_by_kinds_like_cpp(
                    seer_guid,
                    wow_entities::represented_seer_kinds_like_cpp(),
                    |object| object.combat_reach(),
                )
            })
    {
        return reach.max(0.0);
    }

    host.core()
        .canonical_player_combat_reach_snapshot_like_cpp()
        .max(0.0)
}

/// Resolve per-player state with the original viewer identity and expiry checks.
pub fn represented_gameobject_go_state_for_viewer_like_cpp(
    state: &RepresentedGameObjectUseState,
    player_guid: Option<ObjectGuid>,
    now: Instant,
) -> GoState {
    if state.per_player_state_player_guid == player_guid
        && state
            .per_player_go_state_until
            .is_none_or(|until| until > now)
        && let Some(per_player_go_state) = state.per_player_go_state
    {
        return per_player_go_state;
    }

    state.go_state.unwrap_or(GoState::Ready)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::Position;
    use wow_core::guid::HighGuid;
    use wow_entities::{
        AppliedAuraRef, Creature, MapObjectRecord, Pet, PetType, SPELL_AURA_EMPATHY_LIKE_CPP,
        UNIT_DYNFLAG_SPECIALINFO_LIKE_CPP, UpdateFieldVisibilityFlags, VehicleSeatAddon,
        VehicleSeatInfo,
    };

    #[test]
    fn unit_create_extras_projects_pet_owner_empath_and_vehicle_seat_offset_like_cpp() {
        let mut map = wow_map::Map::new(0, 0, 0, 0);
        let owner_guid = ObjectGuid::create_player(1, 100);
        let empath_guid = ObjectGuid::create_player(1, 101);
        let stranger_guid = ObjectGuid::create_player(1, 102);

        // Plain wild creature yields None (zero overhead, byte-identical legacy path).
        let mut wild = Creature::new(true);
        wild.unit_mut()
            .world_mut()
            .object_mut()
            .create(ObjectGuid::create_creature_like_cpp(1, 0, 50, 1));
        assert!(
            unit_create_extras_for_viewer_like_cpp(&map, &wild, None, None, stranger_guid)
                .is_none()
        );

        // Owned Pet with EMPATH aura from another player.
        let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 416, 42);
        let mut pet = Pet::new(owner_guid, PetType::Hunter);
        pet.set_created_by_spell_id_like_cpp(688);
        pet.set_pet_experience(150);
        pet.set_pet_next_level_experience(500);
        {
            let unit = pet.creature_mut().unit_mut();
            unit.world_mut().object_mut().create(pet_guid);
            unit.world_mut()
                .object_mut()
                .set_dynamic_flag(UNIT_DYNFLAG_SPECIALINFO_LIKE_CPP);
            unit.replace_all_pet_flags_like_cpp(0x03);
            unit.subsystems_mut().control.init_charm_info().pet_number = 42;
            unit.subsystems_mut()
                .auras
                .register_applied_aura_type_like_cpp(
                    AppliedAuraRef::new(1462, empath_guid, 0, 1),
                    SPELL_AURA_EMPATHY_LIKE_CPP,
                );
        }

        let owner_extras = unit_create_extras_for_viewer_like_cpp(
            &map,
            pet.creature(),
            Some(&pet),
            Some(owner_guid),
            owner_guid,
        )
        .expect("pet owner extras");
        assert_eq!(
            owner_extras.update_field_flags,
            UpdateFieldVisibilityFlags::OWNER.bits()
        );
        assert_eq!(owner_extras.summoned_by, owner_guid);
        assert_eq!(owner_extras.created_by, owner_guid);
        assert_eq!(owner_extras.pet_number, 42);
        assert_eq!(owner_extras.pet_experience, 150);
        assert_eq!(owner_extras.pet_next_level_experience, 500);
        assert_eq!(owner_extras.created_by_spell, 688);
        assert_eq!(owner_extras.pet_flags, 0x03);

        let empath_extras = unit_create_extras_for_viewer_like_cpp(
            &map,
            pet.creature(),
            Some(&pet),
            Some(owner_guid),
            empath_guid,
        )
        .expect("empath extras");
        assert_eq!(
            empath_extras.update_field_flags,
            UpdateFieldVisibilityFlags::EMPATH.bits()
        );
        assert_eq!(empath_extras.summoned_by, owner_guid);

        let stranger_extras = unit_create_extras_for_viewer_like_cpp(
            &map,
            pet.creature(),
            Some(&pet),
            Some(owner_guid),
            stranger_guid,
        )
        .expect("stranger pet extras");
        assert_eq!(stranger_extras.update_field_flags, 0);
        assert_eq!(stranger_extras.pet_number, 42);

        // Vehicle with seat attachment offset and seated passenger creature.
        let vehicle_guid = ObjectGuid::create_creature_like_cpp(1, 0, 9000, 2);
        let mut vehicle = Creature::new(true);
        vehicle
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(vehicle_guid);
        vehicle.unit_mut().world_mut().set_map(0, 0).unwrap();
        let seat_info = VehicleSeatInfo {
            id: 2443,
            attachment_offset: Position::new(1.5, -2.0, 0.5, 0.25),
            can_enter_or_exit: true,
            usable_by_override: false,
            can_control: false,
            can_switch_from_seat: true,
            ejectable: true,
            disables_gravity: false,
            passenger_not_selectable: false,
            keep_pet: false,
        };
        let seat_addon = VehicleSeatAddon {
            seat_orientation_offset: 0.5,
            ..Default::default()
        };
        vehicle
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .create_vehicle_kit_like_cpp(
                vehicle_guid,
                Position::ZERO,
                Some(156),
                9000,
                false,
                Some(vec![(1, seat_info, seat_addon)]),
            );
        map.insert_map_object_record(MapObjectRecord::new_creature(vehicle).unwrap())
            .unwrap();

        let mut passenger = Creature::new(true);
        passenger
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(ObjectGuid::create_creature_like_cpp(1, 0, 9001, 3));
        passenger
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .enter_vehicle(vehicle_guid, Some(1));
        let passenger_extras =
            unit_create_extras_for_viewer_like_cpp(&map, &passenger, None, None, stranger_guid)
                .expect("passenger vehicle extras");
        let transport = passenger_extras
            .transport
            .expect("passenger should carry vehicle TransportInfo");
        assert_eq!(transport.guid, vehicle_guid);
        assert_eq!(transport.seat, 1);
        assert!((transport.x - 1.5).abs() < 1e-6);
        assert!((transport.y + 2.0).abs() < 1e-6);
        assert!((transport.z - 0.5).abs() < 1e-6);
        assert!((transport.o - 0.75).abs() < 1e-6);

        // `SmoothPhasing::GetInfoForSeer` populates per-viewer extras (including `disabled: true`).
        let mut phased = Creature::new(true);
        let phased_guid = ObjectGuid::create_creature_like_cpp(1, 0, 9002, 4);
        let replace_guid = ObjectGuid::create_creature_like_cpp(1, 0, 9002, 5);
        phased
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(phased_guid);
        let info = wow_entities::SmoothPhasingInfoLikeCpp {
            replace_object: Some(replace_guid),
            replace_active: true,
            stop_anim_kits: false,
            disabled: true,
        };
        phased
            .unit_mut()
            .world_mut()
            .get_or_create_smooth_phasing_like_cpp()
            .set_viewer_dependent_info_like_cpp(owner_guid, info);
        let owner_sp =
            unit_create_extras_for_viewer_like_cpp(&map, &phased, None, None, owner_guid)
                .expect("seer with SmoothPhasing entry receives extras");
        assert_eq!(owner_sp.smooth_phasing, Some(info));
        assert!(
            unit_create_extras_for_viewer_like_cpp(&map, &phased, None, None, stranger_guid)
                .is_none(),
            "unrelated viewer gets no SmoothPhasing extras"
        );
    }
}
