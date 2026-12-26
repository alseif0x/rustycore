//! Session consumption of map-owned `Map::SendObjectUpdates` snapshots.

use std::hash::{Hash, Hasher};

use wow_core::ObjectGuid;
use wow_entities::{
    PlayerValuesUpdate, TYPEID_ACTIVE_PLAYER, TYPEID_OBJECT, TYPEID_PLAYER, TYPEID_UNIT,
    UnitValuesUpdate, UpdateFieldSectionKind, UpdateFieldVisibilityFlags, filter_disallowed_fields,
};
use wow_packet::{ServerPacket, packets::update::UpdateObject};
use wow_world_core::entity_update_bridge::{
    item_values_update_to_update_object, player_values_update_to_update_object,
    unit_values_update_to_update_object,
};
use wow_world_core::session::HubMut;

use crate::VisibilityState;

pub fn represented_dynamic_object_values_update_delivery_fingerprint_like_cpp(
    guid: ObjectGuid,
    bytes: &[u8],
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    guid.hash(&mut hasher);
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn filter_unit_values_update_for_target_like_cpp(
    update: &mut UnitValuesUpdate,
    flags: UpdateFieldVisibilityFlags,
) {
    if let Some(unit_data) = update.unit_data.as_mut() {
        filter_disallowed_fields(UpdateFieldSectionKind::UnitData, &mut unit_data.mask, flags);
        if !unit_data.mask.is_any_set() {
            update.unit_data = None;
        }
    }
    update.changed_object_type_mask = update
        .object_data
        .as_ref()
        .map(|_| 1_u32 << TYPEID_OBJECT)
        .unwrap_or(0)
        | update
            .unit_data
            .as_ref()
            .map(|_| 1_u32 << TYPEID_UNIT)
            .unwrap_or(0);
}

fn filter_player_values_update_for_target_like_cpp(
    update: &mut PlayerValuesUpdate,
    flags: UpdateFieldVisibilityFlags,
    include_active_player: bool,
) {
    if let Some(unit_data) = update.unit_data.as_mut() {
        filter_disallowed_fields(UpdateFieldSectionKind::UnitData, &mut unit_data.mask, flags);
        if !unit_data.mask.is_any_set() {
            update.unit_data = None;
        }
    }
    if let Some(player_data) = update.player_data.as_mut() {
        filter_disallowed_fields(
            UpdateFieldSectionKind::PlayerData,
            &mut player_data.mask,
            flags,
        );
        if !player_data.mask.is_any_set() {
            update.player_data = None;
        }
    }
    if !include_active_player {
        update.active_player_data = None;
    }
    update.changed_object_type_mask = update
        .object_data
        .as_ref()
        .map(|_| 1_u32 << TYPEID_OBJECT)
        .unwrap_or(0)
        | update
            .unit_data
            .as_ref()
            .map(|_| 1_u32 << TYPEID_UNIT)
            .unwrap_or(0)
        | update
            .player_data
            .as_ref()
            .map(|_| 1_u32 << TYPEID_PLAYER)
            .unwrap_or(0)
        | update
            .active_player_data
            .as_ref()
            .map(|_| 1_u32 << TYPEID_ACTIVE_PLAYER)
            .unwrap_or(0);
}

fn source_is_in_current_group_like_cpp(
    active_group: Option<&(u64, Vec<ObjectGuid>)>,
    source_guid: ObjectGuid,
    source_group_guid: Option<u64>,
) -> bool {
    active_group.is_some_and(|(group_guid, members)| {
        source_group_guid == Some(*group_guid) && members.contains(&source_guid)
    })
}

impl VisibilityState {
    /// Deliver the Player and Unit VALUES snapshots captured by the canonical
    /// map's `Map::SendObjectUpdates` phase.
    ///
    /// C++ `WorldObject::BuildUpdate` (`Object.cpp:3722-3729`) builds one
    /// viewer-specific block for every nearby player that already has the
    /// source in `m_clientGUIDs`.  The map snapshot is immutable by the time
    /// this function runs, so the session performs the same final map,
    /// instance, incarnation, phase, distance and `HaveAtClient` checks before
    /// sending.  Player self updates retain ActivePlayerData; observer updates
    /// strip that owner-only section, matching `BuildValuesUpdate`'s target
    /// flags.  Creature/Pet values use the existing shared Unit update bridge;
    /// viewer-dependent loot projections remain owned by their dedicated
    /// producer paths.
    pub fn send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp(
        &mut self,
        hub: &mut HubMut<'_>,
    ) -> usize {
        let Some(key) = hub.core.current_canonical_player_map_key_like_cpp() else {
            return 0;
        };
        let Ok(packet_map_id) = u16::try_from(key.map_id) else {
            return 0;
        };
        let Some(manager) = hub.core.canonical_map_manager.as_ref() else {
            return 0;
        };
        let Some(viewer_guid) = hub.core.player_guid() else {
            return 0;
        };
        let party_group = hub
            .core
            .player_group_owner_access_like_cpp()
            .party_group_for_values_update_like_cpp();

        let mut packets = Vec::new();
        let update_generation;
        {
            let Ok(manager) = manager.lock() else {
                return 0;
            };
            let Some(managed_map) = manager.find_map(key.map_id, key.instance_id) else {
                return 0;
            };
            let map = managed_map.map();
            let Some(viewer) = map.get_typed_player(viewer_guid) else {
                return 0;
            };
            if !viewer.unit().world().object().is_in_world() {
                return 0;
            }
            let viewer_is_current_owner = hub.core.player_handle_like_cpp.is_some_and(|handle| {
                handle.guid() == viewer_guid
                    && manager
                        .with_player_like_cpp(handle, |owned| std::ptr::eq(owned, viewer))
                        .unwrap_or(false)
            });
            let viewer_world = viewer.unit().world();
            let viewer_phase = viewer_world.phase_shift().clone();
            let viewer_position = viewer_world.position();
            let visibility_range = map.visibility_range();
            update_generation = managed_map.last_send_object_updates_generation_like_cpp();
            let summary = managed_map.last_send_object_updates_summary_like_cpp();

            for represented_update in summary.player_values_updates {
                let source_guid = represented_update.guid;
                let source_is_viewer = source_guid == viewer_guid;
                let (source_visible, source_flags) = if source_is_viewer {
                    (
                        true,
                        viewer.update_field_flags_for_like_cpp(viewer_guid, true),
                    )
                } else if hub
                    .core
                    .client_visible_guids_like_cpp
                    .contains(&source_guid)
                {
                    map.get_typed_player(source_guid).map_or(
                        (false, UpdateFieldVisibilityFlags::empty()),
                        |source| {
                            let source_world = source.unit().world();
                            let visible = source_world.object().is_in_world()
                                && viewer_phase.can_see(source_world.phase_shift())
                                && source_world
                                    .position()
                                    .is_within_dist_2d(&viewer_position, visibility_range);
                            let source_group_guid = source
                                .gameplay_state()
                                .group
                                .as_ref()
                                .map(|group| group.group_guid.counter() as u64);
                            let same_group = source_is_in_current_group_like_cpp(
                                party_group.as_ref(),
                                source_guid,
                                source_group_guid,
                            );
                            (
                                visible,
                                source.update_field_flags_for_like_cpp(viewer_guid, same_group),
                            )
                        },
                    )
                } else {
                    (false, UpdateFieldVisibilityFlags::empty())
                };
                if !source_visible {
                    continue;
                }

                let mut values_update = represented_update.values_update;
                if let Some(unit) = values_update.unit_data.as_mut() {
                    unit.project_aura_state_for_target_like_cpp(viewer_guid);
                }
                // `BuildValuesUpdate` filters UnitData/PlayerData by the
                // receiver's `GetUpdateFieldFlagsFor` flags (`OWNER`,
                // `PARTY_MEMBER`, `EMPATH`) and exposes `ActivePlayerData`
                // only to the owner. The map snapshot is captured once with
                // complete masks, so apply the receiver-specific filter here.
                filter_player_values_update_for_target_like_cpp(
                    &mut values_update,
                    source_flags,
                    source_is_viewer,
                );
                let mut blocks = Vec::new();
                if source_is_viewer && viewer_is_current_owner {
                    for (item_guid, item_update) in represented_update.owned_item_durability_updates
                    {
                        let current_item = viewer
                            .inventory_runtime_like_cpp()
                            .item_objects()
                            .get(&item_guid);
                        if !current_item.is_some_and(|item| {
                            item.object().guid() == item_guid && item.owner_guid() == viewer_guid
                        }) {
                            continue;
                        }
                        if let Some(update) = item_values_update_to_update_object(
                            item_guid,
                            packet_map_id,
                            &item_update,
                        ) {
                            blocks.extend(update.blocks);
                        }
                    }
                }
                if let Some(update) = player_values_update_to_update_object(
                    source_guid,
                    packet_map_id,
                    &values_update,
                ) {
                    blocks.extend(update.blocks);
                }
                if blocks.is_empty() {
                    continue;
                }
                let update = UpdateObject {
                    map_id: packet_map_id,
                    num_updates: blocks.len() as u32,
                    blocks,
                    destroy_guids: Vec::new(),
                    out_of_range_guids: Vec::new(),
                };
                packets.push((source_guid, update.to_bytes()));
            }

            for represented_update in summary.unit_values_updates {
                let source_guid = represented_update.guid;
                if !hub
                    .core
                    .client_visible_guids_like_cpp
                    .contains(&source_guid)
                {
                    continue;
                }
                let (source_visible, source_flags) = map
                    .with_creature_or_pet_like_cpp(source_guid, |source, owner| {
                        let source_world = source.unit().world();
                        let visible = source_world.object().is_in_world()
                            && viewer_phase.can_see(source_world.phase_shift())
                            && source_world
                                .position()
                                .is_within_dist_2d(&viewer_position, visibility_range);
                        let mut flags = source.unit().update_field_flags_for_like_cpp(viewer_guid);
                        if owner == Some(viewer_guid) {
                            flags |= UpdateFieldVisibilityFlags::OWNER;
                        }
                        (visible, flags)
                    })
                    .unwrap_or((false, UpdateFieldVisibilityFlags::empty()));
                if !source_visible {
                    continue;
                }
                let mut values_update = represented_update.values_update;
                if let Some(unit) = values_update.unit_data.as_mut() {
                    unit.project_aura_state_for_target_like_cpp(viewer_guid);
                }
                filter_unit_values_update_for_target_like_cpp(&mut values_update, source_flags);
                let Some(update) =
                    unit_values_update_to_update_object(source_guid, packet_map_id, &values_update)
                else {
                    continue;
                };
                packets.push((source_guid, update.to_bytes()));
            }
        }

        // A session can change instance while the map lock is released.  The
        // snapshot is scoped to the admitted map key; fail closed before any
        // packet leaves the Session if that key is no longer current.
        if hub.core.current_canonical_player_map_key_like_cpp() != Some(key) {
            return 0;
        }

        let mut sent = 0;
        for (source_guid, bytes) in packets {
            // Recheck `HaveAtClient` after dropping the map lock.  A queued
            // visibility transition may have retired the source meanwhile.
            if source_guid != viewer_guid
                && !hub
                    .core
                    .client_visible_guids_like_cpp
                    .contains(&source_guid)
            {
                continue;
            }
            let fingerprint =
                represented_dynamic_object_values_update_delivery_fingerprint_like_cpp(
                    source_guid,
                    &bytes,
                );
            if !self
                .represented_player_unit_values_updates_delivered_like_cpp
                .insert((
                    key.map_id,
                    key.instance_id,
                    update_generation,
                    source_guid,
                    fingerprint,
                ))
            {
                continue;
            }
            hub.core.send_raw_packet(&bytes);
            sent += 1;
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_entities::{Player, PlayerEffectiveCombatStatsLikeCpp};

    #[test]
    fn derived_stat_fields_remain_owner_only_while_health_stays_public() {
        let mut player = Player::new(Some(7), false);
        player.unit_mut().set_max_health(100);
        player.clear_data_changes();
        player.unit_mut().set_health(50);
        player.replace_effective_combat_stats_for_values(PlayerEffectiveCombatStatsLikeCpp {
            stats: [1, 0, 0, 0, 0],
            mainhand_expertise: 1.0,
            ..Default::default()
        });
        let complete_update = player.values_update(true);

        let mut owner_update = complete_update.clone();
        filter_player_values_update_for_target_like_cpp(
            &mut owner_update,
            UpdateFieldVisibilityFlags::OWNER | UpdateFieldVisibilityFlags::PARTY_MEMBER,
            true,
        );
        let owner_unit = owner_update.unit_data.as_ref().unwrap();
        assert!(owner_unit.mask.is_set(5), "Health is present for the owner");
        assert!(
            owner_unit.mask.is_set(175),
            "derived Stats are present for the owner"
        );
        assert!(owner_update.active_player_data.is_some());
        assert!(
            owner_update
                .active_player_data
                .as_ref()
                .unwrap()
                .mask
                .is_set(36)
        );

        let mut observer_update = complete_update;
        filter_player_values_update_for_target_like_cpp(
            &mut observer_update,
            UpdateFieldVisibilityFlags::empty(),
            false,
        );
        let observer_unit = observer_update.unit_data.as_ref().unwrap();
        assert!(
            observer_unit.mask.is_set(5),
            "public Health remains visible"
        );
        assert!(
            !observer_unit.mask.is_set(175),
            "derived Stats are owner-only"
        );
        assert!(observer_update.active_player_data.is_none());
        assert_eq!(
            observer_update.changed_object_type_mask & (1 << TYPEID_ACTIVE_PLAYER),
            0
        );
    }

    #[test]
    fn empath_and_unit_all_flags_filter_player_and_unit_values_updates_like_cpp() {
        let mut player = Player::new(Some(8), false);
        player.clear_data_changes();
        player.replace_effective_combat_stats_for_values(PlayerEffectiveCombatStatsLikeCpp {
            stats: [10, 0, 0, 0, 0],
            min_damage: 12.0,
            max_damage: 24.0,
            weapon_damage: [[12.0, 24.0], [0.0, 0.0], [0.0, 0.0]],
            resistances: [150, 10, 0, 0, 0, 0, 0],
            mana_regen: 5.0,
            ..Default::default()
        });
        let complete_player = player.values_update(true);

        let mut empath_player = complete_player.clone();
        filter_player_values_update_for_target_like_cpp(
            &mut empath_player,
            UpdateFieldVisibilityFlags::EMPATH,
            false,
        );
        let empath_unit = empath_player.unit_data.as_ref().unwrap();
        assert!(empath_unit.mask.is_set(52), "EMPATH exposes MinDamage");
        assert!(empath_unit.mask.is_set(53), "EMPATH exposes MaxDamage");
        assert!(empath_unit.mask.is_set(191), "EMPATH exposes Resistances");
        assert!(
            !empath_unit.mask.is_set(175),
            "EMPATH hides owner-only Stats"
        );
        assert!(
            empath_player.active_player_data.is_none(),
            "EMPATH never exposes ActivePlayerData"
        );

        let mut unrelated_unit_update = UnitValuesUpdate {
            changed_object_type_mask: 1 << TYPEID_UNIT,
            object_data: None,
            unit_data: complete_player.unit_data.clone(),
        };
        filter_unit_values_update_for_target_like_cpp(
            &mut unrelated_unit_update,
            UpdateFieldVisibilityFlags::empty(),
        );
        assert!(
            unrelated_unit_update
                .unit_data
                .as_ref()
                .is_none_or(|unit| !unit.mask.is_set(52) && !unit.mask.is_set(191)),
            "unrelated viewer hides EMPATH damage/resistances"
        );

        let mut empath_unit_update = UnitValuesUpdate {
            changed_object_type_mask: 1 << TYPEID_UNIT,
            object_data: None,
            unit_data: complete_player.unit_data.clone(),
        };
        filter_unit_values_update_for_target_like_cpp(
            &mut empath_unit_update,
            UpdateFieldVisibilityFlags::EMPATH,
        );
        let empath_only = empath_unit_update.unit_data.as_ref().unwrap();
        assert!(empath_only.mask.is_set(52));
        assert!(empath_only.mask.is_set(191));
        assert!(!empath_only.mask.is_set(175));

        let mut unit_all_update = UnitValuesUpdate {
            changed_object_type_mask: 1 << TYPEID_UNIT,
            object_data: None,
            unit_data: complete_player.unit_data,
        };
        filter_unit_values_update_for_target_like_cpp(
            &mut unit_all_update,
            UpdateFieldVisibilityFlags::UNIT_ALL,
        );
        let unit_all = unit_all_update.unit_data.as_ref().unwrap();
        assert!(
            unit_all.mask.is_set(117),
            "UNIT_ALL exposes PowerRegenFlatModifier"
        );
        assert!(!unit_all.mask.is_set(52), "UNIT_ALL hides MinDamage");
        assert!(!unit_all.mask.is_set(175), "UNIT_ALL hides Stats");
    }

    #[test]
    fn quest_log_fields_are_visible_to_self_and_authoritative_current_group_only() {
        let mut player = Player::new(None, false);
        player.clear_data_changes();
        assert!(player.set_quest_slot_like_cpp(0, 1234));
        let complete_update = player.values_update(false);
        let player_data = complete_update.player_data.as_ref().unwrap();
        assert!(player_data.mask.is_set(35));
        assert!(player_data.mask.is_set(36));
        assert_eq!(player_data.quest_log[0].change_mask(), (1 << 29) - 1);

        let mut self_update = complete_update.clone();
        filter_player_values_update_for_target_like_cpp(
            &mut self_update,
            UpdateFieldVisibilityFlags::OWNER | UpdateFieldVisibilityFlags::PARTY_MEMBER,
            true,
        );
        assert!(self_update.player_data.as_ref().unwrap().mask.is_set(36));

        let mut party_update = complete_update.clone();
        filter_player_values_update_for_target_like_cpp(
            &mut party_update,
            UpdateFieldVisibilityFlags::PARTY_MEMBER,
            false,
        );
        assert!(party_update.player_data.as_ref().unwrap().mask.is_set(36));
        assert!(party_update.active_player_data.is_none());

        let mut unrelated_update = complete_update;
        filter_player_values_update_for_target_like_cpp(
            &mut unrelated_update,
            UpdateFieldVisibilityFlags::empty(),
            false,
        );
        assert!(unrelated_update.player_data.is_none());
    }

    #[test]
    fn current_group_visibility_requires_matching_source_snapshot_and_registry_member() {
        let active_group_guid = 77;
        let source = ObjectGuid::create_player(1, 7302);
        let members = vec![ObjectGuid::create_player(1, 7301), source];
        let active_group = (active_group_guid, members);

        assert!(source_is_in_current_group_like_cpp(
            Some(&active_group),
            source,
            Some(active_group_guid),
        ));
        assert!(!source_is_in_current_group_like_cpp(
            Some(&active_group),
            source,
            Some(active_group_guid + 1),
        ));
        assert!(!source_is_in_current_group_like_cpp(
            Some(&active_group),
            ObjectGuid::create_player(1, 7303),
            Some(active_group_guid),
        ));
    }
}
