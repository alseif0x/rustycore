// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Read-only Player snapshots and spatial recipient queries over the directory.

use super::*;

#[path = "recipient_queries/visibility_and_world.rs"]
mod visibility_and_world;

/// Read canonical LFG eligibility facts (`Player::GetAverageItemLevel`, auras `71041`/`71328`/
/// `9454`, achievements, rewarded quests, and bag/equipped item IDs) from one locked `Player`.
#[allow(clippy::type_complexity)]
pub fn player_lfg_canonical_facts_like_cpp(
    player: &wow_entities::Player,
    item_stats_store: Option<&wow_data::ItemStatsStore>,
) -> (
    u8,
    bool,
    u32,
    bool,
    bool,
    bool,
    f32,
    HashSet<u32>,
    HashSet<u32>,
    HashSet<u32>,
) {
    use wow_entities::{
        EQUIPMENT_SLOT_BODY, EQUIPMENT_SLOT_END, EQUIPMENT_SLOT_OFFHAND, EQUIPMENT_SLOT_RANGED,
        EQUIPMENT_SLOT_TABARD, ItemSearchLocation,
    };
    const LFG_DESERTER_SPELL: i32 = 71_041;
    const LFG_COOLDOWN_SPELL: i32 = 71_328;
    const GM_FREEZE_SPELL: i32 = 9_454;

    let level = player.level_like_cpp();
    let is_alive = player.unit().is_alive();
    let gs = player.gameplay_state();
    let area_id = gs.world_local.area_id_like_cpp();
    let auras = &player.unit().subsystems().auras;
    let has_aura = |spell_id: i32| -> bool {
        auras
            .runtime_applications_like_cpp()
            .values()
            .any(|a| a.spell_id == spell_id)
            || auras
                .applied_auras
                .iter()
                .any(|a| a.spell_id == spell_id as u32)
    };
    let has_deserter = has_aura(LFG_DESERTER_SPELL);
    let has_cooldown = has_aura(LFG_COOLDOWN_SPELL);
    let has_freeze = has_aura(GM_FREEZE_SPELL);

    let inv = player.inventory_runtime_like_cpp();
    // C++ `Player::GetAverageItemLevel` (`Player.cpp:27909-27927`): 15 slots (0..19 excluding
    // BODY=3, OFFHAND=16, RANGED=17, TABARD=18).
    let avg_item_level = if let Some(stats) = item_stats_store {
        let mut sum = 0.0_f32;
        let mut count = 0_u32;
        for slot in 0..EQUIPMENT_SLOT_END {
            if matches!(
                slot,
                EQUIPMENT_SLOT_BODY
                    | EQUIPMENT_SLOT_OFFHAND
                    | EQUIPMENT_SLOT_RANGED
                    | EQUIPMENT_SLOT_TABARD
            ) {
                continue;
            }
            if let Some(rec) = inv.inventory_items().get(&slot)
                && let Some(entry) = stats.random_property_template(rec.entry_id)
            {
                sum += f32::from(entry.item_level);
            }
            count += 1;
        }
        if count > 0 { sum / (count as f32) } else { 0.0 }
    } else {
        0.0
    };

    let achievements: HashSet<u32> = gs.achievements.iter().map(|a| a.achievement_id).collect();
    let rewarded_quests: HashSet<u32> = gs
        .quests
        .rewarded_quest_ids_like_cpp()
        .iter()
        .copied()
        .collect();
    let mut item_ids: HashSet<u32> = HashSet::new();
    if let Some(counts) = player.item_counts_for_location_like_cpp(ItemSearchLocation::DEFAULT) {
        for (id, qty) in counts {
            if qty > 0 {
                item_ids.insert(id);
            }
        }
    }
    for rec in inv.inventory_items().values() {
        if rec.entry_id != 0 {
            item_ids.insert(rec.entry_id);
        }
    }

    (
        level,
        is_alive,
        area_id,
        has_deserter,
        has_cooldown,
        has_freeze,
        avg_item_level,
        achievements,
        rewarded_quests,
        item_ids,
    )
}

impl PlayerRegistry {
    /// Return this registration's locale only while its generation still owns
    /// the expected canonical Player incarnation.
    #[must_use]
    pub fn current_player_locale(
        &self,
        registration: PlayerRegistration,
        expected_handle: wow_map::PlayerHandle,
    ) -> Option<String> {
        let entry = self.entries.get(&registration.guid)?;
        if entry.generation != registration.generation
            || entry.player_handle != Some(expected_handle)
        {
            return None;
        }
        Some(entry.identity.locale.clone())
    }

    /// Project the current directory endpoint for one map-selected aura
    /// recipient. This runs only after the producer has released MapManager.
    #[must_use]
    pub fn selected_aura_recipient(
        &self,
        guid: ObjectGuid,
        expected_handle: PlayerHandle,
        expected_map: wow_map::MapKey,
    ) -> Option<(PlayerRegistration, SharedClientVisibleGuidsLikeCpp)> {
        let entry = self.entries.get(&guid)?;
        if entry.player_handle != Some(expected_handle)
            || !entry.placement.is_in_world
            || u32::from(entry.placement.map_id) != expected_map.map_id
            || entry.placement.instance_id != expected_map.instance_id
        {
            return None;
        }
        Some((
            PlayerRegistration {
                guid,
                generation: entry.generation,
            },
            entry.client_visible_guids_like_cpp.clone(),
        ))
    }

    /// Resolve a frozen Player packet receipt for direct packet delivery. The
    /// map residence revision is checked before the caller queues bytes, and
    /// the registration/HaveAtClient snapshot is rechecked after releasing
    /// MapManager so no directory access happens under the map guard.
    pub fn selected_packet_recipient_at_residence(
        &self,
        guid: ObjectGuid,
        expected_handle: PlayerHandle,
        expected_map: wow_map::MapKey,
        expected_residence_revision: u64,
        visible_source: Option<ObjectGuid>,
    ) -> Option<(PlayerRegistration, SharedClientVisibleGuidsLikeCpp)> {
        let manager = self.canonical_map_manager_like_cpp()?;
        if manager
            .lock()
            .ok()?
            .player_active_residence_revision_like_cpp(expected_handle)
            != Some((expected_map, expected_residence_revision))
        {
            return None;
        }

        let (registration, visibility) =
            self.selected_aura_recipient(guid, expected_handle, expected_map)?;
        if visible_source.is_some_and(|source| !visibility.contains(&source)) {
            return None;
        }
        Some((registration, visibility))
    }

    /// Snapshot the bounded facts used by runtime recipient selection.
    #[must_use]
    pub fn runtime_recipients(&self) -> Vec<PlayerRuntimeRecipient> {
        let guids: Vec<_> = self.entries.iter().map(|entry| *entry.key()).collect();
        guids
            .into_iter()
            .filter_map(|guid| self.runtime_recipient(guid))
            .collect()
    }

    /// Resolve one current runtime recipient without exposing directory storage.
    #[must_use]
    pub fn runtime_recipient(&self, guid: ObjectGuid) -> Option<PlayerRuntimeRecipient> {
        let (registration, placement, account_id, logging, visibility, transports) = {
            let entry = self.entries.get(&guid)?;
            (
                PlayerRegistration {
                    guid,
                    generation: entry.generation,
                },
                entry.placement,
                entry.identity.account_id,
                entry
                    .advanced_combat_logging_enabled_like_cpp
                    .load(Ordering::Relaxed),
                entry.client_visible_guids_like_cpp.clone(),
                entry.client_visible_transports_like_cpp.clone(),
            )
        };
        let (combat_reach, in_combat, liquid_status) =
            self.canonical_at(guid, placement.map_id, placement.instance_id, |p| {
                (
                    p.unit().world().combat_reach(),
                    p.unit()
                        .unit_flags_like_cpp()
                        .contains(UnitFlags::IN_COMBAT),
                    p.gameplay_state().liquid_status,
                )
            })?;
        Some(PlayerRuntimeRecipient {
            registration,
            guid,
            map_id: placement.map_id,
            instance_id: placement.instance_id,
            position: placement.position,
            combat_reach,
            liquid_status,
            is_in_world: placement.is_in_world,
            is_alive: placement.is_alive,
            account_id,
            in_combat,
            advanced_combat_logging: logging,
            committed_visibility: visibility,
            committed_visible_transports: transports,
        })
    }

    /// Snapshot connected in-world players for `CreatureTextMgr` multi-recipient
    /// delivery across `Normal`/`Area`/`Zone`/`Map`/`World`/`Personal`/`Party` (#27).
    #[must_use]
    pub fn creature_text_recipients(
        &self,
        group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    ) -> Vec<PlayerCreatureTextRecipientLikeCpp> {
        self.creature_text_recipients_with_world_lookup(
            group_for_player,
            |guid, map_id, instance_id| {
                self.canonical_at(guid, map_id, instance_id, |player| {
                    (
                        player.gameplay_state().world_local.zone_id_like_cpp(),
                        player.gameplay_state().world_local.area_id_like_cpp(),
                        player.is_game_master_like_cpp(),
                    )
                })
                .unwrap_or((0, 0, false))
            },
        )
    }

    /// Non-reentrant sibling of [`Self::creature_text_recipients`] for callers
    /// that already hold `&MapManager` (e.g. `GameEventMgr::RunSmartAIScripts`),
    /// avoiding a recursive `canonical_map_manager` mutex lock.
    pub fn creature_text_recipients_with_map_manager(
        &self,
        manager: &wow_map::MapManager,
        group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
    ) -> Vec<PlayerCreatureTextRecipientLikeCpp> {
        self.creature_text_recipients_with_world_lookup(
            group_for_player,
            |guid, map_id, instance_id| {
                manager
                    .find_map(u32::from(map_id), instance_id)
                    .and_then(|entry| entry.map().get_typed_player(guid))
                    .map(|player| {
                        (
                            player.gameplay_state().world_local.zone_id_like_cpp(),
                            player.gameplay_state().world_local.area_id_like_cpp(),
                            player.is_game_master_like_cpp(),
                        )
                    })
                    .unwrap_or((0, 0, false))
            },
        )
    }

    fn creature_text_recipients_with_world_lookup(
        &self,
        group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
        world_lookup: impl Fn(ObjectGuid, u16, u32) -> (u32, u32, bool),
    ) -> Vec<PlayerCreatureTextRecipientLikeCpp> {
        let guids: Vec<_> = self.entries.iter().map(|entry| *entry.key()).collect();
        guids
            .into_iter()
            .filter_map(|guid| {
                let (
                    registration,
                    placement,
                    account_id,
                    battlenet_account_id,
                    timezone_offset_minutes,
                    name,
                    locale,
                    race,
                    can_be_game_master,
                    active_expansion,
                    advanced_combat_logging,
                    committed_visibility,
                ) = {
                    let entry = self.entries.get(&guid)?;
                    if !entry.placement.is_in_world {
                        return None;
                    }
                    (
                        PlayerRegistration {
                            guid,
                            generation: entry.generation,
                        },
                        entry.placement,
                        entry.identity.account_id,
                        entry.identity.battlenet_account_id,
                        entry.identity.timezone_offset_minutes,
                        entry.identity.player_name.clone(),
                        entry.identity.locale.clone(),
                        entry.identity.race,
                        entry.identity.can_be_game_master,
                        entry.identity.active_expansion,
                        entry
                            .advanced_combat_logging_enabled_like_cpp
                            .load(Ordering::Relaxed),
                        entry.client_visible_guids_like_cpp.clone(),
                    )
                };
                let (zone_id, area_id, is_game_master) =
                    world_lookup(guid, placement.map_id, placement.instance_id);
                let group_guid = group_for_player(guid);
                Some(PlayerCreatureTextRecipientLikeCpp {
                    registration,
                    guid,
                    account_id,
                    battlenet_account_id,
                    timezone_offset_minutes,
                    name,
                    locale,
                    map_id: placement.map_id,
                    instance_id: placement.instance_id,
                    zone_id,
                    area_id,
                    position: placement.position,
                    team: crate::session::player_team_for_race_cpp(race),
                    is_game_master,
                    can_be_game_master,
                    active_expansion,
                    is_in_world: placement.is_in_world,
                    group_guid,
                    advanced_combat_logging,
                    committed_visibility,
                })
            })
            .collect()
    }

    /// Snapshot one connected player's LFG eligibility & lock-evaluation facts (`LFGMgr.cpp:453-477,
    /// 1726-1799`). Strictly non-nesting: copies and drops the `DashMap` guard before briefly
    /// locking `MapManager` via `canonical_at`.
    #[must_use]
    pub fn lfg_member_directory_snapshot_like_cpp(
        &self,
        guid: ObjectGuid,
        item_stats_store: Option<&wow_data::ItemStatsStore>,
        map_store: Option<&wow_data::MapStore>,
    ) -> Option<PlayerLfgDirectorySnapshotLikeCpp> {
        let (placement, name, active_expansion, race, can_join_dungeon_finder) = {
            let entry = self.entries.get(&guid)?;
            if !entry.placement.is_in_world {
                return None;
            }
            (
                entry.placement,
                entry.identity.player_name.clone(),
                entry.identity.active_expansion,
                entry.identity.race,
                entry.identity.can_join_dungeon_finder,
            )
        };
        let in_bg_or_arena_map = map_store
            .and_then(|s| s.get(u32::from(placement.map_id)))
            .is_some_and(|m| m.is_battleground() || m.instance_type == wow_data::map::MAP_ARENA);
        let canonical =
            self.canonical_at(guid, placement.map_id, placement.instance_id, |player| {
                player_lfg_canonical_facts_like_cpp(player, item_stats_store)
            });
        let (
            level,
            is_alive,
            area_id,
            has_deserter_aura,
            has_cooldown_aura,
            has_freeze_aura,
            avg_item_level,
            achievements,
            rewarded_quests,
            item_ids,
        ) = canonical.unwrap_or_else(|| {
            (
                placement.level,
                placement.is_alive,
                0,
                false,
                false,
                false,
                0.0,
                HashSet::new(),
                HashSet::new(),
                HashSet::new(),
            )
        });
        Some(PlayerLfgDirectorySnapshotLikeCpp {
            guid,
            name,
            active_expansion,
            level,
            team: crate::session::player_team_for_race_cpp(race),
            can_join_dungeon_finder,
            map_id: placement.map_id,
            area_id,
            is_alive,
            in_battleground_or_arena: in_bg_or_arena_map,
            has_deserter_aura,
            has_cooldown_aura,
            has_freeze_aura,
            avg_item_level,
            achievements,
            rewarded_quests,
            item_ids,
        })
    }

    /// Snapshot every requested LFG party member in one non-nesting directory pass.
    #[must_use]
    pub fn lfg_member_directory_snapshots_like_cpp(
        &self,
        guids: &[ObjectGuid],
        item_stats_store: Option<&wow_data::ItemStatsStore>,
        map_store: Option<&wow_data::MapStore>,
    ) -> Vec<(ObjectGuid, Option<PlayerLfgDirectorySnapshotLikeCpp>)> {
        guids
            .iter()
            .map(|&guid| {
                (
                    guid,
                    self.lfg_member_directory_snapshot_like_cpp(guid, item_stats_store, map_store),
                )
            })
            .collect()
    }

    /// Resolve one connected chat/social identity by case-insensitive player
    /// name without exposing the directory iterator.
    #[must_use]
    pub fn social_recipient_by_name(
        &self,
        player_name: &str,
    ) -> Option<PlayerSocialRecipientSnapshot> {
        self.entries.iter().find_map(|entry| {
            entry
                .identity
                .player_name
                .eq_ignore_ascii_case(player_name)
                .then(|| self.social_snapshot(entry.key(), entry.value()))?
        })
    }

    /// Resolve one connected chat/social identity by GUID.
    #[must_use]
    pub fn social_recipient(&self, guid: ObjectGuid) -> Option<PlayerSocialRecipientSnapshot> {
        let entry = self.entries.get(&guid)?;
        self.social_snapshot(&guid, &entry)
    }

    fn social_snapshot(
        &self,
        guid: &ObjectGuid,
        entry: &PlayerRegistryEntry,
    ) -> Option<PlayerSocialRecipientSnapshot> {
        let (is_afk, is_dnd, is_game_master, is_gm_visible, dungeon_difficulty_id, zone_id, level) =
            self.canonical_at(
                *guid,
                entry.placement.map_id,
                entry.placement.instance_id,
                |player| {
                    (
                        player.has_player_flag(crate::session::PLAYER_FLAGS_AFK_LIKE_CPP),
                        player.has_player_flag(crate::session::PLAYER_FLAGS_DND_LIKE_CPP),
                        player.is_game_master_like_cpp(),
                        player.gameplay_state().gm_cheats.gm_visible,
                        player.dungeon_difficulty_id_like_cpp(),
                        player.gameplay_state().world_local.zone_id_like_cpp(),
                        player.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                    )
                },
            )?;
        Some(PlayerSocialRecipientSnapshot {
            registration: PlayerRegistration {
                guid: *guid,
                generation: entry.generation,
            },
            guid: *guid,
            account_id: entry.identity.account_id,
            recruiter_id: entry.identity.recruiter_id,
            player_name: entry.identity.player_name.clone(),
            race: entry.identity.race,
            class: entry.identity.class,
            level,
            zone_id,
            map_id: entry.placement.map_id,
            instance_id: entry.placement.instance_id,
            dungeon_difficulty_id,
            security: entry.identity.security,
            is_game_master,
            is_gm_visible,
            is_afk,
            is_dnd,
        })
    }

    #[must_use]
    pub fn social_auto_reply(&self, guid: ObjectGuid) -> Option<String> {
        let (map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (entry.placement.map_id, entry.placement.instance_id)
        };
        self.canonical_at(guid, map_id, instance_id, |player| {
            player
                .gameplay_state()
                .social
                .auto_reply_msg_like_cpp
                .clone()
        })
    }

    /// Resolve connected presence facts for one Group member.
    #[must_use]
    pub fn group_presence(&self, guid: ObjectGuid) -> Option<PlayerGroupPresenceSnapshot> {
        let (registration, placement, account_id, recruiter_id, has_active_loot_rolls) = {
            let entry = self.entries.get(&guid)?;
            (
                PlayerRegistration {
                    guid,
                    generation: entry.generation,
                },
                entry.placement,
                entry.identity.account_id,
                entry.identity.recruiter_id,
                !entry.active_loot_rolls.is_empty(),
            )
        };
        let in_combat = self.canonical_at(guid, placement.map_id, placement.instance_id, |p| {
            p.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::IN_COMBAT)
        })?;
        Some(PlayerGroupPresenceSnapshot {
            registration,
            guid,
            map_id: placement.map_id,
            instance_id: placement.instance_id,
            position: placement.position,
            is_in_world: placement.is_in_world,
            is_alive: placement.is_alive,
            level: placement.level,
            account_id,
            recruiter_id,
            in_combat,
            has_active_loot_rolls,
        })
    }

    /// Resolve connected Group members in the authoritative input order.
    #[must_use]
    pub fn group_presences_in_order(
        &self,
        member_guids: &[ObjectGuid],
    ) -> Vec<PlayerGroupPresenceSnapshot> {
        member_guids
            .iter()
            .filter_map(|guid| self.group_presence(*guid))
            .collect()
    }

    /// Resolve the connected projection used to build PartyUpdate payloads.
    #[must_use]
    pub fn party_member(&self, guid: ObjectGuid) -> Option<PlayerPartyMemberSnapshot> {
        let (registration, identity, placement) = {
            let entry = self.entries.get(&guid)?;
            (
                PlayerRegistration {
                    guid,
                    generation: entry.generation,
                },
                entry.identity.clone(),
                entry.placement,
            )
        };
        let state = self.party_state(guid, placement.map_id, placement.instance_id)?;
        let (in_vehicle, vehicle_seat, phase, auras, pet) =
            self.party_gameplay_projection(guid, placement.map_id, placement.instance_id)?;
        let vitals = state.vitals;
        Some(PlayerPartyMemberSnapshot {
            registration,
            guid,
            player_name: identity.player_name,
            race: identity.race,
            class: identity.class,
            position: placement.position,
            is_pvp: state.is_pvp,
            is_alive: vitals.is_alive,
            is_ghost: state.is_ghost,
            is_ffa_pvp: state.is_ffa_pvp,
            is_afk: state.is_afk,
            is_dnd: state.is_dnd,
            in_vehicle,
            power_type: vitals.power_type,
            current_health: vitals.current_health,
            max_health: vitals.max_health,
            current_power: vitals.current_power,
            max_power: vitals.max_power,
            level: placement.level,
            spec_id: state.spec_id,
            zone_id: state.zone_id,
            party_member_vehicle_seat: vehicle_seat,
            party_member_party_type: state.party_type,
            party_member_phase_states: phase,
            party_member_auras: auras,
            party_member_pet_stats: pet,
        })
    }

    /// Resolve connected PartyUpdate projections in authoritative Group order.
    #[must_use]
    pub fn party_members_in_order(
        &self,
        member_guids: &[ObjectGuid],
    ) -> Vec<PlayerPartyMemberSnapshot> {
        member_guids
            .iter()
            .filter_map(|guid| self.party_member(*guid))
            .collect()
    }

    /// Query the temporary connected-session achievement mirror through a
    /// bounded semantic operation.
    #[must_use]
    pub fn connected_player_has_achievement(&self, guid: ObjectGuid, achievement_id: u32) -> bool {
        let Some((map_id, instance_id)) = self
            .entries
            .get(&guid)
            .map(|entry| (entry.placement.map_id, entry.placement.instance_id))
        else {
            return false;
        };
        self.canonical_at(guid, map_id, instance_id, |player| {
            player
                .gameplay_state()
                .achievements
                .iter()
                .any(|record| record.achievement_id == achievement_id)
        })
        .unwrap_or(false)
    }

    /// Resolve the bounded connected-player view required by inspect handlers.
    #[must_use]
    /// Resolve one inspect target's directory-owned identity and placement.
    ///
    /// Takes no canonical manager: the honor block moved to
    /// [`Self::inspect_honor_stats`] (#252), so the inspect and achievement
    /// opcodes — neither of which reads honor — no longer serialize with the
    /// canonical map update loop to populate a block they discard.
    pub fn inspect_snapshot(&self, guid: ObjectGuid) -> Option<PlayerInspectSnapshot> {
        let (identity, placement) = {
            let entry = self.entries.get(&guid)?;
            (entry.identity.clone(), entry.placement)
        };
        let presentation = self.canonical_at(
            guid,
            placement.map_id,
            placement.instance_id,
            canonical_player_presentation_like_cpp,
        )?;
        Some(PlayerInspectSnapshot {
            guid,
            map_id: placement.map_id,
            position: placement.position,
            faction_template_id: presentation.2,
            player_name: identity.player_name,
            race: identity.race,
            class: identity.class,
            sex: identity.sex,
            level: placement.level,
            visible_items: Arc::new(presentation.1),
        })
    }

    /// Read one target's honor block off its canonical `Player`.
    ///
    /// `None` means unknown, not zero, and a caller must not substitute a
    /// default. During a far teleport the canonical `Player` is removed from the
    /// old map before the destination world-port response lands, so a target
    /// mid-transfer has no resident owner. C++ `HandleInspectHonorStats` answers
    /// nothing when it cannot resolve the target; fabricating zeros would report
    /// a real honor level as lost rather than as unavailable.
    ///
    /// The registry guard is dropped before the canonical mutex is taken.
    pub fn inspect_honor_stats(
        &self,
        guid: ObjectGuid,
        canonical_map_manager: Option<&SharedCanonicalMapManager>,
    ) -> Option<HonorStatsLikeCpp> {
        let (map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (entry.placement.map_id, entry.placement.instance_id)
        };

        with_canonical_player_at_like_cpp(
            canonical_map_manager?,
            guid,
            u32::from(map_id),
            instance_id,
            canonical_player_honor_stats_like_cpp,
        )
    }

    /// Read full canonical inspect details (`InspectHandler.cpp:45-78`) for one
    /// target player without holding the directory guard across the map lock.
    pub fn inspect_canonical_details(
        &self,
        guid: ObjectGuid,
        canonical_map_manager: Option<&SharedCanonicalMapManager>,
        item_stats_store: Option<&wow_data::ItemStatsStore>,
    ) -> Option<crate::canonical_player_access::CanonicalInspectDetailsLikeCpp> {
        let (map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (entry.placement.map_id, entry.placement.instance_id)
        };
        if let Some(mgr) = canonical_map_manager {
            with_canonical_player_at_like_cpp(mgr, guid, u32::from(map_id), instance_id, |player| {
                crate::canonical_player_access::canonical_player_inspect_details_like_cpp(
                    player,
                    item_stats_store,
                )
            })
        } else {
            self.canonical_at(guid, map_id, instance_id, |player| {
                crate::canonical_player_access::canonical_player_inspect_details_like_cpp(
                    player,
                    item_stats_store,
                )
            })
        }
    }

    /// Read one target's canonical earned achievements & criteria progress for
    /// `SMSG_RESPOND_INSPECT_ACHIEVEMENTS` (`InspectHandler.cpp:98`).
    pub fn inspect_achievements(
        &self,
        guid: ObjectGuid,
        canonical_map_manager: Option<&SharedCanonicalMapManager>,
        virtual_realm_address: u32,
        timezone_offset_minutes: i32,
    ) -> Option<wow_packet::packets::misc::AllAchievementData> {
        let (map_id, instance_id) = {
            let entry = self.entries.get(&guid)?;
            (entry.placement.map_id, entry.placement.instance_id)
        };
        if let Some(mgr) = canonical_map_manager {
            with_canonical_player_at_like_cpp(mgr, guid, u32::from(map_id), instance_id, |player| {
                crate::canonical_player_access::canonical_player_inspect_achievements_like_cpp(
                    player,
                    guid,
                    virtual_realm_address,
                    timezone_offset_minutes,
                )
            })
        } else {
            self.canonical_at(guid, map_id, instance_id, |player| {
                crate::canonical_player_access::canonical_player_inspect_achievements_like_cpp(
                    player,
                    guid,
                    virtual_realm_address,
                    timezone_offset_minutes,
                )
            })
        }
    }

    /// Resolve in-world recipients inside one exact map-instance radius.
    #[must_use]
    pub fn movement_recipients_within_range(
        &self,
        excluded_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        source_position: Position,
        range: f32,
    ) -> Vec<PlayerRegistration> {
        let range_sq = range * range;
        self.entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let value = entry.value();
                if guid == excluded_guid
                    || !value.placement.is_in_world
                    || value.placement.map_id != map_id
                    || value.placement.instance_id != instance_id
                {
                    return None;
                }
                let dx = value.placement.position.x - source_position.x;
                let dy = value.placement.position.y - source_position.y;
                (dx * dx + dy * dy <= range_sq).then_some(PlayerRegistration {
                    guid,
                    generation: entry.value().generation,
                })
            })
            .collect()
    }

    /// Resolve every other in-world movement recipient in one map instance.
    #[must_use]
    pub fn same_map_movement_recipients(
        &self,
        excluded_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
    ) -> Vec<PlayerRegistration> {
        self.entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let value = entry.value();
                (guid != excluded_guid
                    && value.placement.is_in_world
                    && value.placement.map_id == map_id
                    && value.placement.instance_id == instance_id)
                    .then_some(PlayerRegistration {
                        guid,
                        generation: entry.value().generation,
                    })
            })
            .collect()
    }

    /// Resolve spell-pull observers using the represented C++ combat-reach radius.
    #[must_use]
    pub fn spell_pull_recipients(
        &self,
        excluded_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        source_position: Position,
        source_combat_reach: f32,
        visibility_range: f32,
    ) -> Vec<PlayerRegistration> {
        let candidates: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let value = entry.value();
                if guid == excluded_guid
                    || !value.placement.is_in_world
                    || value.placement.map_id != map_id
                    || value.placement.instance_id != instance_id
                {
                    return None;
                }
                Some((guid, value.generation, value.placement))
            })
            .collect();
        candidates
            .into_iter()
            .filter_map(|(guid, generation, placement)| {
                let target_reach =
                    self.canonical_at(guid, placement.map_id, placement.instance_id, |p| {
                        p.unit().world().combat_reach()
                    })?;
                let dx = placement.position.x - source_position.x;
                let dy = placement.position.y - source_position.y;
                let reach = visibility_range + source_combat_reach.max(0.0) + target_reach.max(0.0);
                (dx * dx + dy * dy < reach * reach)
                    .then_some(PlayerRegistration { guid, generation })
            })
            .collect()
    }

    /// Snapshot fellow passengers needed by C++ `Map::SendInitSelf` CREATE blocks.
    #[must_use]
    pub fn fellow_transport_passengers(
        &self,
        excluded_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        transport_guid: ObjectGuid,
    ) -> Vec<PlayerVisibilityCreateSnapshot> {
        let candidates: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let guid = *entry.key();
                let value = entry.value();
                if guid == excluded_guid
                    || !value.placement.is_in_world
                    || value.placement.map_id != map_id
                    || value.placement.instance_id != instance_id
                {
                    return None;
                }
                Some((guid, value.identity.clone(), value.placement))
            })
            .collect();

        candidates
            .into_iter()
            .filter_map(|(guid, identity, placement)| {
                let transport =
                    self.canonical_at(guid, placement.map_id, placement.instance_id, |player| {
                        player.gameplay_state().transport.clone()
                    })??;
                if transport.guid != transport_guid {
                    return None;
                }
                let (
                    vitals,
                    party_type,
                    (display_id, visible_items, _, zone_id, customizations),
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
                Some(PlayerVisibilityCreateSnapshot {
                    guid,
                    summon,
                    position: placement.position,
                    race: identity.race,
                    class: identity.class,
                    sex: identity.sex,
                    level: placement.level,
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
                    transport: Some(TransportInfo {
                        guid: transport.guid,
                        x: transport.x,
                        y: transport.y,
                        z: transport.z,
                        o: transport.orientation,
                        seat: transport.seat,
                        time: transport.time,
                        prev_time: transport.prev_time,
                        vehicle_id: transport.vehicle_id,
                    }),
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
                    party_member_party_type: party_type,
                    update_field_flags,
                    quest_log,
                })
            })
            .collect()
    }
}
