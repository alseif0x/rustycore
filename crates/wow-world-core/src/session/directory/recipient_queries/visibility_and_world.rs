// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest, vehicle, aggro, and visibility-create recipient queries over [`PlayerRegistry`].

use super::super::*;

#[allow(clippy::too_many_arguments)]
fn player_visibility_snapshot_from_projection(
    guid: ObjectGuid,
    summon: ObjectGuid,
    identity: PlayerDirectoryIdentityLikeCpp,
    position: Position,
    level: u8,
    vitals: crate::canonical_player_access::CanonicalPlayerVitalsLikeCpp,
    party_member_party_type: [u8; 2],
    presentation: crate::canonical_player_access::CanonicalPlayerPresentationLikeCpp,
    transport: Option<TransportInfo>,
    aura_state: u32,
    unit_flags2: u32,
    update_field_flags: u8,
    quest_log: Vec<(u32, u32, i64, [u16; 24])>,
) -> PlayerVisibilityCreateSnapshot {
    let (display_id, visible_items, _, zone_id, customizations) = presentation;
    PlayerVisibilityCreateSnapshot {
        guid,
        summon,
        position,
        race: identity.race,
        class: identity.class,
        sex: identity.sex,
        level,
        display_id,
        zone_id,
        current_health: vitals.current_health,
        max_health: vitals.max_health,
        aura_state,
        unit_flags2,
        power_type: vitals.power_type,
        current_power: vitals.current_power,
        max_power: vitals.max_power,
        base_mana: vitals.base_mana,
        transport,
        visible_items: Arc::new(visible_items),
        customizations: Arc::new(
            customizations
                .into_iter()
                .map(
                    |(option_id, choice_id)| ChrCustomizationChoiceValuesUpdate {
                        option_id,
                        choice_id,
                    },
                )
                .collect(),
        ),
        party_member_party_type,
        update_field_flags,
        quest_log,
    }
}

impl PlayerRegistry {
    /// Read one connected player's active status for an exact shared quest.
    #[must_use]
    pub fn quest_active_status(&self, guid: ObjectGuid, quest_id: u32) -> Option<Option<u8>> {
        let (map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (entry.placement.map_id, entry.placement.instance_id)
        };
        self.canonical_at(guid, map_id, instance_id, |player| {
            player
                .gameplay_state()
                .quests
                .statuses_like_cpp()
                .get(&quest_id)
                .map(|status| status.status)
        })
    }

    /// Snapshot the exact receiver facts used by represented quest sharing.
    /// The projection cannot grow outside the retirement ledger in issue #196.
    #[must_use]
    /// Resolve one quest-share receiver.
    ///
    /// Reputation standings are read off the receiver's canonical `Player`
    /// (#252) rather than mirrored. The registry guard is dropped before the
    /// canonical mutex is taken, so the two are never held together.
    pub fn quest_sharing_snapshot(
        &self,
        guid: ObjectGuid,
        canonical_map_manager: Option<&SharedCanonicalMapManager>,
    ) -> Option<PlayerQuestSharingSnapshot> {
        let (mut snapshot, map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (
                PlayerQuestSharingSnapshot {
                    registration: PlayerRegistration {
                        guid,
                        generation: entry.generation,
                    },
                    pending_quest_sharing: None,
                    is_alive: entry.placement.is_alive,
                    rewarded_quests: HashSet::new(),
                    active_quest_statuses: HashMap::new(),
                    df_quests: HashSet::new(),
                    daily_quests_completed: HashSet::new(),
                    weekly_quests_completed: HashSet::new(),
                    monthly_quests_completed: HashSet::new(),
                    seasonal_quests: std::collections::BTreeMap::new(),
                    has_active_timed_quest: false,
                    skill_values: HashMap::new(),
                    level: entry.placement.level,
                    class: entry.identity.class,
                    race: entry.identity.race,
                    reputation_standings: None,
                    active_expansion: entry.identity.active_expansion,
                },
                entry.placement.map_id,
                entry.placement.instance_id,
            )
        };

        if let Some(manager) = canonical_map_manager {
            let (gameplay, skill_values, reputation_standings) = with_canonical_player_at_like_cpp(
                manager,
                guid,
                u32::from(map_id),
                instance_id,
                |player| {
                    let skills = player
                        .skill_records_like_cpp()
                        .iter()
                        .filter(|record| {
                            record.state != wow_entities::PlayerSkillLoadState::Deleted
                        })
                        .filter_map(|record| {
                            u16::try_from(record.skill_line_id)
                                .ok()
                                .map(|id| (id, record.current_value))
                        })
                        .collect::<HashMap<u16, u16>>();
                    let standings = canonical_player_reputation_standings_like_cpp(player);
                    (player.gameplay_state().clone(), skills, standings)
                },
            )?;
            snapshot.pending_quest_sharing = gameplay.quests.pending_share_like_cpp();
            snapshot.rewarded_quests = gameplay
                .quests
                .rewarded_quest_ids_like_cpp()
                .iter()
                .copied()
                .collect();
            snapshot.active_quest_statuses = gameplay
                .quests
                .statuses_like_cpp()
                .values()
                .map(|status| (status.quest_id, status.status))
                .collect();
            snapshot.has_active_timed_quest = gameplay
                .quests
                .statuses_like_cpp()
                .values()
                .any(|status| status.end_time_secs > 0);
            snapshot.df_quests = gameplay
                .quests
                .df_quest_ids_like_cpp()
                .iter()
                .copied()
                .collect();
            snapshot.daily_quests_completed = gameplay
                .quests
                .daily_quest_ids_like_cpp()
                .iter()
                .copied()
                .collect();
            snapshot.weekly_quests_completed = gameplay
                .quests
                .weekly_quest_ids_like_cpp()
                .iter()
                .copied()
                .collect();
            snapshot.monthly_quests_completed = gameplay
                .quests
                .monthly_quest_ids_like_cpp()
                .iter()
                .copied()
                .collect();
            snapshot.seasonal_quests = gameplay
                .quests
                .seasonal_quests_like_cpp()
                .iter()
                .map(|(&event_id, bucket)| (event_id, bucket.keys().copied().collect()))
                .collect();
            snapshot.skill_values = skill_values;
            snapshot.reputation_standings = Some(reputation_standings);
        }

        Some(snapshot)
    }

    /// Read one connected player's effective team for PvP quest credit.
    #[must_use]
    pub fn quest_credit_effective_team(&self, guid: ObjectGuid) -> Option<wow_constants::Team> {
        self.entries.get(&guid).map(|entry| {
            let player_flags_ex = self
                .canonical_map_manager
                .get()
                .and_then(|manager| {
                    with_canonical_player_at_like_cpp(
                        manager,
                        guid,
                        entry.placement.map_id.into(),
                        entry.placement.instance_id,
                        |player| player.data().player_flags_ex,
                    )
                })
                .unwrap_or(0);
            crate::session::state::hub_support::player_effective_team_for_race_and_flags_cpp(
                entry.identity.race,
                player_flags_ex,
            )
        })
    }

    /// Snapshot one player target for represented vehicle interaction.
    #[must_use]
    pub fn vehicle_interaction_snapshot(
        &self,
        guid: ObjectGuid,
    ) -> Option<PlayerVehicleInteractionSnapshot> {
        let entry = self.entries.get(&guid)?;
        let placement = entry.placement;
        drop(entry);
        let has_vehicle_kit =
            self.canonical_at(guid, placement.map_id, placement.instance_id, |player| {
                player.gameplay_state().mount_vehicle_kit.is_some()
            })?;
        Some(PlayerVehicleInteractionSnapshot {
            map_id: placement.map_id,
            instance_id: placement.instance_id,
            position: placement.position,
            has_vehicle_kit,
        })
    }

    /// Snapshot only the live player facts the creature aggro phase needs.
    #[must_use]
    pub fn aggro_candidates(&self) -> Vec<PlayerAggroCandidateSnapshot> {
        let candidates: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let entry = entry.value();
                (entry.placement.is_in_world && entry.placement.is_alive)
                    .then_some((guid, entry.placement))
            })
            .collect();
        candidates
            .into_iter()
            .filter_map(|(guid, placement)| {
                let (
                    combat_reach,
                    ranks,
                    (
                        unit_flags,
                        unit_state,
                        is_game_master,
                        faction_template_id,
                        gray_level,
                        liquid_status,
                    ),
                ) = self.canonical_at(guid, placement.map_id, placement.instance_id, |player| {
                    (
                        player.unit().world().combat_reach(),
                        player
                            .reputation_like_cpp()
                            .forced_reactions_like_cpp()
                            .collect(),
                        canonical_player_aggro_unit_state_like_cpp(player),
                    )
                })?;
                Some(PlayerAggroCandidateSnapshot {
                    player_guid: guid,
                    map_id: placement.map_id,
                    instance_id: placement.instance_id,
                    position: placement.position,
                    combat_reach,
                    liquid_status,
                    level: placement.level,
                    gray_level,
                    unit_flags,
                    unit_state,
                    is_game_master,
                    faction_template_id,
                    forced_reputation_ranks: ranks,
                })
            })
            .collect()
    }

    /// Select player CREATE candidates by directory-owned presence and spatial facts.
    #[must_use]
    pub fn player_visibility_create_candidates(
        &self,
        excluded_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        source_position: Position,
        source_combat_reach: f32,
        visibility_radius: f32,
    ) -> Vec<PlayerVisibilityCreateSnapshot> {
        let candidates: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let entry = entry.value();
                if guid == excluded_guid
                    || !entry.placement.is_in_world
                    || entry.placement.map_id != map_id
                    || entry.placement.instance_id != instance_id
                {
                    return None;
                }
                Some((guid, entry.identity.clone(), entry.placement))
            })
            .collect();

        candidates
            .into_iter()
            .filter_map(|(guid, identity, placement)| {
                let target_reach =
                    self.canonical_at(guid, placement.map_id, placement.instance_id, |p| {
                        p.unit().world().combat_reach()
                    })?;
                let dx = placement.position.x - source_position.x;
                let dy = placement.position.y - source_position.y;
                let reach =
                    visibility_radius + source_combat_reach.max(0.0) + target_reach.max(0.0);
                if dx * dx + dy * dy >= reach * reach {
                    return None;
                }
                let (
                    vitals,
                    party_type,
                    presentation,
                    summon,
                    aura_state,
                    unit_flags2,
                    update_field_flags,
                    quest_log,
                ) = self.create_state(
                    guid,
                    placement.map_id,
                    placement.instance_id,
                    excluded_guid,
                )?;
                let transport = self
                    .canonical_at(guid, placement.map_id, placement.instance_id, |player| {
                        player.gameplay_state().transport.clone()
                    })?
                    .map(|transport| TransportInfo {
                        guid: transport.guid,
                        x: transport.x,
                        y: transport.y,
                        z: transport.z,
                        o: transport.orientation,
                        seat: transport.seat,
                        time: transport.time,
                        prev_time: transport.prev_time,
                        vehicle_id: transport.vehicle_id,
                    });
                Some(player_visibility_snapshot_from_projection(
                    guid,
                    summon,
                    identity,
                    placement.position,
                    placement.level,
                    vitals,
                    party_type,
                    presentation,
                    transport,
                    aura_state,
                    unit_flags2,
                    update_field_flags,
                    quest_log,
                ))
            })
            .collect()
    }

    /// Project a selected Player only while the same session registration,
    /// canonical incarnation and active residence remain current.
    #[must_use]
    pub fn player_visibility_create_snapshot_for_candidate(
        &self,
        registration: PlayerRegistration,
        expected_handle: PlayerHandle,
        expected_map: wow_map::MapKey,
        expected_residence_revision: u64,
        viewer_guid: ObjectGuid,
    ) -> Option<PlayerVisibilityCreateSnapshot> {
        if registration.guid() != expected_handle.guid() {
            return None;
        }
        let identity = {
            let entry = self.entries.get(&registration.guid())?;
            if entry.generation != registration.generation
                || entry.player_handle != Some(expected_handle)
                || !entry.placement.is_in_world
                || u32::from(entry.placement.map_id) != expected_map.map_id
                || entry.placement.instance_id != expected_map.instance_id
            {
                return None;
            }
            entry.identity.clone()
        };
        let manager = self.canonical_map_manager_like_cpp()?;
        let projection = {
            let manager = manager.lock().ok()?;
            if manager.player_active_residence_revision_like_cpp(expected_handle)
                != Some((expected_map, expected_residence_revision))
            {
                return None;
            }
            let viewer_group = (!viewer_guid.is_empty())
                .then(|| {
                    manager
                        .find_map(expected_map.map_id, expected_map.instance_id)
                        .and_then(|m| m.map().get_typed_player(viewer_guid))
                        .and_then(|viewer| {
                            viewer.gameplay_state().group.as_ref().map(|g| g.group_guid)
                        })
                })
                .flatten();
            manager.with_player_like_cpp(expected_handle, |player| {
                let world = player.unit().world();
                if !world.object().is_in_world()
                    || world.map_id() != expected_map.map_id
                    || world.instance_id() != expected_map.instance_id
                {
                    return None;
                }
                let transport =
                    player
                        .gameplay_state()
                        .transport
                        .clone()
                        .map(|transport| TransportInfo {
                            guid: transport.guid,
                            x: transport.x,
                            y: transport.y,
                            z: transport.z,
                            o: transport.orientation,
                            seat: transport.seat,
                            time: transport.time,
                            prev_time: transport.prev_time,
                            vehicle_id: transport.vehicle_id,
                        });
                let target_group = player.gameplay_state().group.as_ref().map(|g| g.group_guid);
                let same_group = viewer_group.is_some() && viewer_group == target_group;
                let flags = player.update_field_flags_for_like_cpp(viewer_guid, same_group);
                let quest_log =
                    if flags.contains(wow_entities::UpdateFieldVisibilityFlags::PARTY_MEMBER) {
                        player
                            .quest_log_values_like_cpp()
                            .into_iter()
                            .map(|row| {
                                (
                                    row.quest_id() as u32,
                                    row.state_flags(),
                                    row.end_time(),
                                    *row.objective_progress(),
                                )
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                Some((
                    world.position(),
                    u8::try_from(player.unit().data().level).unwrap_or_default(),
                    canonical_player_vitals_like_cpp(player),
                    player.data().party_type,
                    canonical_player_presentation_like_cpp(player),
                    transport,
                    player.unit().data().summon,
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .build_aura_state_update_for_target(viewer_guid),
                    player.unit().data().flags2,
                    flags.bits(),
                    quest_log,
                ))
            })??
        };
        let entry = self.entries.get(&registration.guid())?;
        if entry.generation != registration.generation
            || entry.player_handle != Some(expected_handle)
            || !entry.placement.is_in_world
            || u32::from(entry.placement.map_id) != expected_map.map_id
            || entry.placement.instance_id != expected_map.instance_id
        {
            return None;
        }
        let (
            position,
            level,
            vitals,
            party_type,
            presentation,
            transport,
            summon,
            aura_state,
            unit_flags2,
            update_field_flags,
            quest_log,
        ) = projection;
        Some(player_visibility_snapshot_from_projection(
            registration.guid(),
            summon,
            identity,
            position,
            level,
            vitals,
            party_type,
            presentation,
            transport,
            aura_state,
            unit_flags2,
            update_field_flags,
            quest_log,
        ))
    }
}
