// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live WotLK 3.4.3 `CalendarHandler.cpp` & `CalendarMgr.cpp` operations
//! backed by canonical `CalendarRegistryLikeCpp` and `CalendarPersistencePortLikeCpp`
//! (Wave P2.204 / `#48`).

use std::collections::HashSet;
use std::sync::Arc;

use wow_core::{GameTime, ObjectGuid};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    CalendarAddEvent, CalendarClearPendingAction, CalendarCommandResult, CalendarCommunityInvite,
    CalendarCommunityInviteEntry, CalendarCommunityInviteResult, CalendarCopyEvent,
    CalendarEventInviteInfo, CalendarEventRemovedAlert, CalendarEventSignUp,
    CalendarEventUpdatedAlert, CalendarGetEvent, CalendarInvite, CalendarInviteAdded,
    CalendarInviteAlert, CalendarInviteRemoved, CalendarInviteRemovedAlert, CalendarInviteStatus,
    CalendarModeratorStatus, CalendarModeratorStatusQuery, CalendarRemoveEvent,
    CalendarRemoveInvite, CalendarRsvp, CalendarSendCalendar, CalendarSendCalendarEventInfo,
    CalendarSendCalendarInviteInfo, CalendarSendCalendarRaidLockoutInfo, CalendarSendEvent,
    CalendarSendNumPending, CalendarStatus, CalendarUpdateEvent,
};
use wow_persistence::CalendarPersistencePortLikeCpp;
use wow_social::calendar::{
    CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP, CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP,
    CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP, CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP,
    CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP, CALENDAR_ERROR_INTERNAL_LIKE_CPP,
    CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP, CALENDAR_ERROR_NO_INVITE_LIKE_CPP,
    CALENDAR_ERROR_NOT_ALLIED_LIKE_CPP, CALENDAR_ERROR_PLAYER_NOT_FOUND_LIKE_CPP,
    CALENDAR_RANK_PLAYER_LIKE_CPP, CALENDAR_SENDTYPE_ADD_LIKE_CPP, CALENDAR_SENDTYPE_COPY_LIKE_CPP,
    CALENDAR_SENDTYPE_GET_LIKE_CPP, CALENDAR_STATUS_INVITED_LIKE_CPP,
    CALENDAR_STATUS_NOT_SIGNED_UP_LIKE_CPP, CALENDAR_STATUS_REMOVED_LIKE_CPP,
    CALENDAR_STATUS_SIGNED_UP_LIKE_CPP, CALENDAR_STATUS_TENTATIVE_LIKE_CPP,
    CalendarEventRecordLikeCpp, CalendarInviteRecordLikeCpp, CalendarNewInviteSeedLikeCpp,
    CalendarRegistryLikeCpp, unpack_wow_time_to_utc_unix_like_cpp,
};
use wow_world_core::session::directory::{
    guild_invite_target_by_name_from_core_like_cpp, online_who_players_from_core_like_cpp,
    send_realm_packet_to_guids_from_core_like_cpp,
};
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;

use crate::calendar_handlers::CalendarHandlerCxLikeCpp;
use crate::calendar_persistence::{
    accept_or_rollback_outcome, event_to_persist_row, invite_to_persist_row, pack_calendar_time,
};
use crate::social_contacts_handlers::normalize_player_name_like_cpp;

impl CalendarHandlerCxLikeCpp<'_> {
    fn tz_offset_minutes(&self) -> i32 {
        self.hub.shared().core.account_state.timezone_offset_minutes
    }

    fn calendar_registry(&self) -> Option<Arc<CalendarRegistryLikeCpp>> {
        self.hub.shared().core.directory.calendar_registry.clone()
    }

    fn calendar_persistence(&self) -> Option<Arc<dyn CalendarPersistencePortLikeCpp>> {
        self.hub
            .shared()
            .core
            .directory
            .calendar_persistence
            .clone()
    }

    fn player_guild_id_for_calendar(&self, player_guid: ObjectGuid) -> u64 {
        let shared = self.hub.shared();
        if let Some(guild_id) = shared
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.guild_id_for_player(&player_guid))
        {
            return guild_id;
        }
        crate::resolved_represented_guild_id_like_cpp(&shared, self.social).unwrap_or(0)
    }

    fn guild_id_for_guid(&self, guid: ObjectGuid) -> u64 {
        self.hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.guild_id_for_player(&guid))
            .unwrap_or(0)
    }

    fn resolve_invitee_level(&self, guid: ObjectGuid) -> u8 {
        let shared = self.hub.shared();
        if shared.core.player_guid() == Some(guid) {
            let level = shared.player_level_like_cpp();
            if level > 0 {
                return level;
            }
        }
        if let Some(level) = online_who_players_from_core_like_cpp(shared.core)
            .into_iter()
            .find(|p| p.guid == guid)
            .map(|p| p.level)
            && level > 0
        {
            return level;
        }
        if let Some(guild_reg) = shared.core.directory.guild_registry.as_ref()
            && let Some(guild) = guild_reg.get_by_player(&guid)
            && let Some(member) = guild.member(&guid)
        {
            return member.level;
        }
        1
    }

    fn send_calendar_command_result(&self, result: u8, name: &str) {
        self.hub
            .shared()
            .core
            .send_packet_realm(&CalendarCommandResult {
                command: CalendarCommandResult::COMMAND_LIKE_CPP,
                result,
                name: name.to_owned(),
            });
    }

    fn send_realm_to_guid(&self, target: ObjectGuid, pkt: &impl ServerPacket) {
        let bytes = pkt.to_bytes();
        let core = self.hub.shared().core;
        if core.player_guid() == Some(target) {
            core.send_raw_packet_realm(&bytes);
        } else {
            let _ = send_realm_packet_to_guids_from_core_like_cpp(core, &[target], &bytes);
        }
    }

    fn broadcast_realm_to_guids(&self, targets: &[ObjectGuid], pkt: &impl ServerPacket) {
        let bytes = pkt.to_bytes();
        let core = self.hub.shared().core;
        let self_guid = core.player_guid();
        let mut remote = Vec::with_capacity(targets.len());
        for &guid in targets {
            if Some(guid) == self_guid {
                core.send_raw_packet_realm(&bytes);
            } else {
                remote.push(guid);
            }
        }
        if !remote.is_empty() {
            let _ = send_realm_packet_to_guids_from_core_like_cpp(core, &remote, &bytes);
        }
    }

    /// C++ `CalendarMgr::GetAllEventRelatives` (`CalendarMgr.cpp:743-768`), deduplicated.
    fn event_relative_guids(
        &self,
        ev: &CalendarEventRecordLikeCpp,
        invites: &[CalendarInviteRecordLikeCpp],
    ) -> Vec<ObjectGuid> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        if (ev.is_guild_event() || ev.is_guild_announcement())
            && ev.guild_id != 0
            && let Some(guild) = self
                .hub
                .shared()
                .core
                .directory
                .guild_registry
                .as_ref()
                .and_then(|reg| reg.get_by_id(ev.guild_id))
        {
            for guid in guild.members.keys().copied() {
                if seen.insert(guid) {
                    out.push(guid);
                }
            }
        }
        for inv in invites {
            if seen.insert(inv.invitee_guid) {
                out.push(inv.invitee_guid);
            }
        }
        if !ev.owner_guid.is_empty() && seen.insert(ev.owner_guid) {
            out.push(ev.owner_guid);
        }
        out
    }

    fn send_calendar_event_to_guid(
        &self,
        receiver: ObjectGuid,
        ev: &CalendarEventRecordLikeCpp,
        invites: &[CalendarInviteRecordLikeCpp],
        send_type: u8,
    ) {
        let tz = self.tz_offset_minutes();
        let wire_invites = invites
            .iter()
            .map(|inv| {
                let invitee_guild_id = self.guild_id_for_guid(inv.invitee_guid);
                CalendarEventInviteInfo {
                    guid: inv.invitee_guid,
                    invite_id: inv.invite_id,
                    level: self.resolve_invitee_level(inv.invitee_guid),
                    status: inv.status,
                    moderator: inv.rank,
                    invite_type: u8::from(
                        ev.is_guild_event() && ev.guild_id != 0 && ev.guild_id == invitee_guild_id,
                    ),
                    response_time_packed: pack_calendar_time(inv.response_time_unix, tz),
                    notes: inv.note.clone(),
                }
            })
            .collect();
        self.send_realm_to_guid(
            receiver,
            &CalendarSendEvent {
                send_type,
                owner_guid: ev.owner_guid,
                event_id: ev.event_id,
                event_type: ev.event_type,
                texture_id: ev.texture_id,
                flags: ev.flags,
                date_packed: pack_calendar_time(ev.date_unix, tz),
                lock_date_packed: pack_calendar_time(ev.lock_date_unix, tz),
                event_club_id: ev.guild_id,
                invites: wire_invites,
                event_name: ev.title.clone(),
                description: ev.description.clone(),
            },
        );
    }

    fn publish_invite_added_and_alert(
        &self,
        ev: &CalendarEventRecordLikeCpp,
        all_event_invites: &[CalendarInviteRecordLikeCpp],
        invite: &CalendarInviteRecordLikeCpp,
    ) {
        let tz = self.tz_offset_minutes();
        let relatives = self.event_relative_guids(ev, all_event_invites);
        if !ev.is_guild_announcement() && ev.owner_guid != invite.invitee_guid {
            let added = CalendarInviteAdded {
                invite_guid: invite.invitee_guid,
                event_id: ev.event_id,
                invite_id: invite.invite_id,
                level: self.resolve_invitee_level(invite.invitee_guid),
                status: invite.status,
                invite_type: u8::from(ev.is_guild_event()),
                response_time_packed: pack_calendar_time(invite.response_time_unix, tz),
                clear_pending: !ev.is_guild_event(),
            };
            self.broadcast_realm_to_guids(&relatives, &added);
        }
        if !ev.is_guild_event() || invite.invitee_guid == ev.owner_guid {
            let alert = CalendarInviteAlert {
                event_id: ev.event_id,
                date_packed: pack_calendar_time(ev.date_unix, tz),
                flags: ev.flags,
                event_type: ev.event_type,
                texture_id: ev.texture_id,
                event_club_id: ev.guild_id,
                invite_id: invite.invite_id,
                status: invite.status,
                moderator_status: invite.rank,
                invited_by_guid: invite.sender_guid,
                owner_guid: ev.owner_guid,
                event_name: ev.title.clone(),
            };
            if ev.is_guild_event() || ev.is_guild_announcement() {
                if let Some(guild) = self
                    .hub
                    .shared()
                    .core
                    .directory
                    .guild_registry
                    .as_ref()
                    .and_then(|reg| reg.get_by_id(ev.guild_id))
                {
                    let members: Vec<ObjectGuid> = guild.members.keys().copied().collect();
                    self.broadcast_realm_to_guids(&members, &alert);
                }
            } else if !invite.invitee_guid.is_empty() {
                self.send_realm_to_guid(invite.invitee_guid, &alert);
            }
        }
    }

    pub(crate) async fn live_handle_calendar_get_num_pending(&mut self) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let num_pending = reg.get_player_num_pending(player_guid);
        self.hub
            .shared()
            .core
            .send_packet_realm(&CalendarSendNumPending { num_pending });
    }

    pub(crate) async fn live_handle_calendar_get(&mut self) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let tz = self.tz_offset_minutes();
        let now = GameTime::now().as_secs() as i64;
        let player_guild_id = self.player_guild_id_for_calendar(player_guid);

        let invites = reg
            .get_player_invites(player_guid)
            .into_iter()
            .map(|inv| {
                let is_guild_inv = reg.get_event(inv.event_id).is_some_and(|ev| {
                    ev.is_guild_event() && player_guild_id != 0 && ev.guild_id == player_guild_id
                });
                CalendarSendCalendarInviteInfo {
                    event_id: inv.event_id,
                    invite_id: inv.invite_id,
                    status: inv.status,
                    moderator: inv.rank,
                    invite_type: u8::from(is_guild_inv),
                    inviter_guid: inv.sender_guid,
                    ignore_friend_and_guild_restriction: false,
                }
            })
            .collect();

        let events = reg
            .get_player_events(player_guid, player_guild_id)
            .into_iter()
            .map(|ev| CalendarSendCalendarEventInfo {
                event_id: ev.event_id,
                event_type: ev.event_type,
                date_packed: pack_calendar_time(ev.date_unix, tz),
                flags: ev.flags,
                texture_id: ev.texture_id,
                event_club_id: ev.guild_id,
                owner_guid: ev.owner_guid,
                event_name: ev.title,
            })
            .collect();

        let shared = self.hub.shared();
        let raid_lockouts = shared
            .core
            .instance_lock_manager_access_like_cpp(shared.config)
            .calendar_raid_lockouts_like_cpp(player_guid)
            .into_iter()
            .map(|(instance_id, map_id, difficulty_id, expire_time)| {
                CalendarSendCalendarRaidLockoutInfo {
                    instance_id,
                    map_id,
                    difficulty_id,
                    expire_time,
                }
            })
            .collect();

        self.hub
            .shared()
            .core
            .send_packet_realm(&CalendarSendCalendar {
                server_time_packed: pack_calendar_time(now, tz),
                invites,
                events,
                raid_lockouts,
            });
    }

    pub(crate) async fn live_handle_calendar_get_event(&mut self, query: CalendarGetEvent) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        if let Some(ev) = reg.get_event(query.event_id) {
            let invites = reg.get_event_invites(ev.event_id);
            self.send_calendar_event_to_guid(
                player_guid,
                &ev,
                &invites,
                CALENDAR_SENDTYPE_GET_LIKE_CPP,
            );
        } else {
            self.send_calendar_command_result(CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP, "");
        }
    }

    pub(crate) async fn live_handle_calendar_community_invite(
        &mut self,
        query: CalendarCommunityInvite,
    ) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(guild) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_player(&player_guid))
        else {
            return;
        };
        let mut invites: Vec<CalendarCommunityInviteEntry> = guild
            .members
            .values()
            .filter(|m| {
                m.guid != player_guid
                    && m.level >= query.min_level
                    && m.level <= query.max_level
                    && guild
                        .rank_by_id(m.rank_id)
                        .is_some_and(|rank| rank.rank_order <= query.max_rank_order)
            })
            .map(|m| CalendarCommunityInviteEntry {
                invite_guid: m.guid,
                level: m.level,
            })
            .collect();
        invites.sort_by_key(|entry| entry.invite_guid);
        self.hub
            .shared()
            .core
            .send_packet_realm(&CalendarCommunityInviteResult { invites });
    }

    pub(crate) async fn live_handle_calendar_add_event(&mut self, query: CalendarAddEvent) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let date_unix =
            unpack_wow_time_to_utc_unix_like_cpp(query.time_packed, self.tz_offset_minutes());
        let owner_guild_id = self.player_guild_id_for_calendar(player_guid);
        let seeds: Vec<CalendarNewInviteSeedLikeCpp> = query
            .invites
            .into_iter()
            .map(|inv| CalendarNewInviteSeedLikeCpp {
                invitee_guid: inv.guid,
                status: inv.status,
                rank: inv.moderator,
            })
            .collect();

        let (ev, invites) = match reg.create_event_like_cpp(
            player_guid,
            owner_guild_id,
            query.event_type,
            query.texture_id,
            date_unix,
            query.flags,
            query.title,
            query.description,
            seeds,
            now,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_event_and_invites_like_cpp(
                    event_to_persist_row(&ev),
                    invites.iter().map(invite_to_persist_row).collect(),
                )
                .await;
            if !accept_or_rollback_outcome("CalendarAddEvent", ev.event_id, outcome) {
                let _ = reg.remove_event_like_cpp(ev.event_id);
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        if ev.is_guild_announcement() {
            let dummy = CalendarInviteRecordLikeCpp {
                invite_id: 0,
                event_id: ev.event_id,
                invitee_guid: ObjectGuid::EMPTY,
                sender_guid: player_guid,
                response_time_unix: CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP,
                status: CALENDAR_STATUS_NOT_SIGNED_UP_LIKE_CPP,
                rank: CALENDAR_RANK_PLAYER_LIKE_CPP,
                note: String::new(),
            };
            self.publish_invite_added_and_alert(&ev, &[], &dummy);
        } else {
            for inv in &invites {
                self.publish_invite_added_and_alert(&ev, &invites, inv);
            }
        }
        self.send_calendar_event_to_guid(
            ev.owner_guid,
            &ev,
            &invites,
            CALENDAR_SENDTYPE_ADD_LIKE_CPP,
        );
    }

    pub(crate) async fn live_handle_calendar_update_event(&mut self, query: CalendarUpdateEvent) {
        let Some(reg) = self.calendar_registry() else {
            return;
        };
        let tz = self.tz_offset_minutes();
        let now = GameTime::now().as_secs() as i64;
        let date_unix = unpack_wow_time_to_utc_unix_like_cpp(query.time_packed, tz);
        let prev_ev = reg.get_event(query.event_id);

        let (old_date, updated) = match reg.update_event_like_cpp(
            query.event_id,
            query.event_type,
            query.texture_id as i32,
            date_unix,
            query.flags,
            query.title,
            query.description,
            now,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                // C++ `HandleCalendarUpdateEvent` silently returns on past dates (`CalendarHandler.cpp:201-202`).
                if err.code != CALENDAR_ERROR_EVENT_PASSED_LIKE_CPP {
                    self.send_calendar_command_result(err.code, &err.param);
                }
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_event_and_invites_like_cpp(event_to_persist_row(&updated), Vec::new())
                .await;
            if !accept_or_rollback_outcome("CalendarUpdateEvent", updated.event_id, outcome) {
                if let Some(prev) = prev_ev {
                    reg.restore_event_for_rollback_like_cpp(prev);
                }
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let invites = reg.get_event_invites(updated.event_id);
        for receiver in self.event_relative_guids(&updated, &invites) {
            self.send_realm_to_guid(
                receiver,
                &CalendarEventUpdatedAlert {
                    event_club_id: updated.guild_id,
                    event_id: updated.event_id,
                    original_date_packed: pack_calendar_time(old_date, tz),
                    date_packed: pack_calendar_time(updated.date_unix, tz),
                    lock_date_packed: pack_calendar_time(updated.lock_date_unix, tz),
                    flags: updated.flags,
                    texture_id: updated.texture_id as u32,
                    event_type: updated.event_type,
                    clear_pending: updated.owner_guid == receiver,
                    event_name: updated.title.clone(),
                    description: updated.description.clone(),
                },
            );
        }
    }

    pub(crate) async fn live_handle_calendar_copy_event(&mut self, query: CalendarCopyEvent) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let new_date = unpack_wow_time_to_utc_unix_like_cpp(query.date, self.tz_offset_minutes());
        let actor_guild_id = self.player_guild_id_for_calendar(player_guid);

        let (new_ev, copied_invites) = match reg.copy_event_like_cpp(
            query.event_id,
            player_guid,
            actor_guild_id,
            new_date,
            now,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_event_and_invites_like_cpp(
                    event_to_persist_row(&new_ev),
                    copied_invites.iter().map(invite_to_persist_row).collect(),
                )
                .await;
            if !accept_or_rollback_outcome("CalendarCopyEvent", new_ev.event_id, outcome) {
                let _ = reg.remove_event_like_cpp(new_ev.event_id);
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        self.send_calendar_event_to_guid(
            new_ev.owner_guid,
            &new_ev,
            &copied_invites,
            CALENDAR_SENDTYPE_COPY_LIKE_CPP,
        );
        for inv in &copied_invites {
            self.publish_invite_added_and_alert(&new_ev, &copied_invites, inv);
        }
    }

    pub(crate) async fn live_handle_calendar_remove_event(&mut self, query: CalendarRemoveEvent) {
        let Some(reg) = self.calendar_registry() else {
            return;
        };
        let Some(ev) = reg.get_event(query.event_id) else {
            self.send_calendar_command_result(CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP, "");
            return;
        };
        let invites = reg.get_event_invites(ev.event_id);
        if let Some(port) = self.calendar_persistence() {
            let invite_ids: Vec<u64> = invites.iter().map(|i| i.invite_id).collect();
            let outcome = port
                .delete_event_and_invites_like_cpp(ev.event_id, invite_ids)
                .await;
            if !accept_or_rollback_outcome("CalendarRemoveEvent", ev.event_id, outcome) {
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let Ok((removed_ev, removed_invites)) = reg.remove_event_like_cpp(ev.event_id) else {
            return;
        };
        let tz = self.tz_offset_minutes();
        for receiver in self.event_relative_guids(&removed_ev, &removed_invites) {
            self.send_realm_to_guid(
                receiver,
                &CalendarEventRemovedAlert {
                    event_id: removed_ev.event_id,
                    date_packed: pack_calendar_time(removed_ev.date_unix, tz),
                    clear_pending: removed_ev.owner_guid == receiver,
                },
            );
        }
    }

    pub(crate) async fn live_handle_calendar_invite(&mut self, query: CalendarInvite) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let Some(normalized) = normalize_player_name_like_cpp(&query.name) else {
            return;
        };
        let my_race = self.hub.shared().player_race_like_cpp();
        let my_guild_id = self.player_guild_id_for_calendar(player_guid);
        let Some(target) =
            guild_invite_target_by_name_from_core_like_cpp(self.hub.shared().core, &normalized)
        else {
            self.send_calendar_command_result(CALENDAR_ERROR_PLAYER_NOT_FOUND_LIKE_CPP, "");
            return;
        };
        if player_team_for_race_cpp(my_race) != player_team_for_race_cpp(target.race) {
            self.send_calendar_command_result(CALENDAR_ERROR_NOT_ALLIED_LIKE_CPP, "");
            return;
        }
        if target.has_ignore_like_cpp(
            player_guid,
            wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(
                self.hub.shared().core,
            ),
        ) {
            self.send_calendar_command_result(CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP, &query.name);
            return;
        }
        let target_guild_id = self.guild_id_for_guid(target.guid);

        if query.creating {
            if query.is_sign_up && my_guild_id != 0 && target_guild_id == my_guild_id {
                self.send_calendar_command_result(CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP, "");
                return;
            }
            let _ = reg.next_free_invite_id_like_cpp();
            self.hub
                .shared()
                .core
                .send_packet_realm(&CalendarInviteAdded {
                    invite_guid: target.guid,
                    event_id: 0,
                    invite_id: 0,
                    level: target.level.max(1),
                    status: CALENDAR_STATUS_INVITED_LIKE_CPP,
                    invite_type: 0,
                    response_time_packed: pack_calendar_time(
                        CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP,
                        self.tz_offset_minutes(),
                    ),
                    clear_pending: true,
                });
            return;
        }

        let (ev, invite) = match reg.add_invite_like_cpp(
            query.event_id,
            target.guid,
            target_guild_id,
            player_guid,
            CALENDAR_STATUS_INVITED_LIKE_CPP,
            CALENDAR_RANK_PLAYER_LIKE_CPP,
            CALENDAR_DEFAULT_RESPONSE_TIME_LIKE_CPP,
            false,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if !ev.is_guild_announcement()
            && let Some(port) = self.calendar_persistence()
        {
            let outcome = port
                .upsert_invite_like_cpp(invite_to_persist_row(&invite))
                .await;
            if !accept_or_rollback_outcome("CalendarInvite", invite.invite_id, outcome) {
                reg.force_remove_invite_for_rollback_like_cpp(ev.event_id, invite.invite_id);
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let all_invites = reg.get_event_invites(ev.event_id);
        self.publish_invite_added_and_alert(&ev, &all_invites, &invite);
    }

    pub(crate) async fn live_handle_calendar_event_sign_up(&mut self, query: CalendarEventSignUp) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let player_guild_id = self.player_guild_id_for_calendar(player_guid);
        let status = if query.tentative {
            CALENDAR_STATUS_TENTATIVE_LIKE_CPP
        } else {
            CALENDAR_STATUS_SIGNED_UP_LIKE_CPP
        };
        let now = GameTime::now().as_secs() as i64;

        let (ev, invite) = match reg.add_invite_like_cpp(
            query.event_id,
            player_guid,
            player_guild_id,
            player_guid,
            status,
            CALENDAR_RANK_PLAYER_LIKE_CPP,
            now,
            true,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if !ev.is_guild_announcement()
            && let Some(port) = self.calendar_persistence()
        {
            let outcome = port
                .upsert_invite_like_cpp(invite_to_persist_row(&invite))
                .await;
            if !accept_or_rollback_outcome("CalendarEventSignUp", invite.invite_id, outcome) {
                reg.force_remove_invite_for_rollback_like_cpp(ev.event_id, invite.invite_id);
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let all_invites = reg.get_event_invites(ev.event_id);
        self.publish_invite_added_and_alert(&ev, &all_invites, &invite);
        self.hub
            .shared()
            .core
            .send_packet_realm(&CalendarClearPendingAction);
    }

    pub(crate) async fn live_handle_calendar_rsvp(&mut self, query: CalendarRsvp) {
        let (Some(reg), Some(player_guid)) = (
            self.calendar_registry(),
            self.hub.shared().core.player_guid(),
        ) else {
            return;
        };
        let prev_inv = reg.get_invite(query.invite_id);
        let now = GameTime::now().as_secs() as i64;
        let (ev, updated) = match reg.update_invite_status_like_cpp(
            query.event_id,
            query.invite_id,
            query.status,
            Some(now),
            true,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_invite_like_cpp(invite_to_persist_row(&updated))
                .await;
            if !accept_or_rollback_outcome("CalendarRsvp", updated.invite_id, outcome) {
                if let Some(prev) = prev_inv {
                    reg.restore_invite_for_rollback_like_cpp(prev);
                }
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }
        self.broadcast_invite_status_and_clear_pending(&reg, &ev, &updated, player_guid);
    }

    pub(crate) async fn live_handle_calendar_status(&mut self, query: CalendarStatus) {
        let Some(reg) = self.calendar_registry() else {
            return;
        };
        let prev_inv = reg.get_invite(query.invite_id);
        let (ev, updated) = match reg.update_invite_status_like_cpp(
            query.event_id,
            query.invite_id,
            query.status,
            None,
            false,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_invite_like_cpp(invite_to_persist_row(&updated))
                .await;
            if !accept_or_rollback_outcome("CalendarStatus", updated.invite_id, outcome) {
                if let Some(prev) = prev_inv {
                    reg.restore_invite_for_rollback_like_cpp(prev);
                }
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }
        self.broadcast_invite_status_and_clear_pending(&reg, &ev, &updated, query.guid);
    }

    fn broadcast_invite_status_and_clear_pending(
        &self,
        reg: &CalendarRegistryLikeCpp,
        ev: &CalendarEventRecordLikeCpp,
        invite: &CalendarInviteRecordLikeCpp,
        clear_pending_target: ObjectGuid,
    ) {
        let tz = self.tz_offset_minutes();
        let invites = reg.get_event_invites(ev.event_id);
        for receiver in self.event_relative_guids(ev, &invites) {
            self.send_realm_to_guid(
                receiver,
                &CalendarInviteStatus {
                    invite_guid: invite.invitee_guid,
                    event_id: ev.event_id,
                    date_packed: pack_calendar_time(ev.date_unix, tz),
                    flags: ev.flags,
                    status: invite.status,
                    response_time_packed: pack_calendar_time(invite.response_time_unix, tz),
                    clear_pending: invite.invitee_guid == receiver,
                },
            );
        }
        self.send_realm_to_guid(clear_pending_target, &CalendarClearPendingAction);
    }

    pub(crate) async fn live_handle_calendar_moderator_status(
        &mut self,
        query: CalendarModeratorStatusQuery,
    ) {
        let Some(reg) = self.calendar_registry() else {
            return;
        };
        let prev_inv = reg.get_invite(query.invite_id);
        let (ev, updated) = match reg.update_invite_moderator_rank_like_cpp(
            query.event_id,
            query.invite_id,
            query.status,
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.send_calendar_command_result(err.code, &err.param);
                return;
            }
        };

        if let Some(port) = self.calendar_persistence() {
            let outcome = port
                .upsert_invite_like_cpp(invite_to_persist_row(&updated))
                .await;
            if !accept_or_rollback_outcome("CalendarModeratorStatus", updated.invite_id, outcome) {
                if let Some(prev) = prev_inv {
                    reg.restore_invite_for_rollback_like_cpp(prev);
                }
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let invites = reg.get_event_invites(ev.event_id);
        let relatives = self.event_relative_guids(&ev, &invites);
        // C++ `CalendarMgr::SendCalendarEventModeratorStatusAlert` (`CalendarMgr.cpp:607`) writes
        // `packet.Status = invite.GetStatus()` with `ClearPending = true`.
        self.broadcast_realm_to_guids(
            &relatives,
            &CalendarModeratorStatus {
                invite_guid: updated.invitee_guid,
                event_id: ev.event_id,
                status: updated.status,
                clear_pending: true,
            },
        );
    }

    pub(crate) async fn live_handle_calendar_remove_invite(&mut self, query: CalendarRemoveInvite) {
        let Some(reg) = self.calendar_registry() else {
            return;
        };
        let Some(ev) = reg.get_event(query.event_id) else {
            self.send_calendar_command_result(CALENDAR_ERROR_NO_INVITE_LIKE_CPP, "");
            return;
        };
        if ev.owner_guid == query.guid {
            self.send_calendar_command_result(CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP, "");
            return;
        }
        let invites_before = reg.get_event_invites(ev.event_id);
        if !invites_before
            .iter()
            .any(|i| i.invite_id == query.invite_id)
        {
            self.send_calendar_command_result(CALENDAR_ERROR_NO_INVITE_LIKE_CPP, "");
            return;
        }

        if let Some(port) = self.calendar_persistence() {
            let outcome = port.delete_invite_like_cpp(query.invite_id).await;
            if !accept_or_rollback_outcome("CalendarRemoveInvite", query.invite_id, outcome) {
                self.send_calendar_command_result(CALENDAR_ERROR_INTERNAL_LIKE_CPP, "");
                return;
            }
        }

        let Ok((ev, removed)) =
            reg.remove_invite_like_cpp(query.event_id, query.invite_id, query.guid)
        else {
            return;
        };
        if !ev.is_guild_event() {
            self.send_realm_to_guid(
                removed.invitee_guid,
                &CalendarInviteRemovedAlert {
                    event_id: ev.event_id,
                    date_packed: pack_calendar_time(ev.date_unix, self.tz_offset_minutes()),
                    flags: ev.flags,
                    status: CALENDAR_STATUS_REMOVED_LIKE_CPP,
                },
            );
        }
        let relatives = self.event_relative_guids(&ev, &invites_before);
        self.broadcast_realm_to_guids(
            &relatives,
            &CalendarInviteRemoved {
                invite_guid: removed.invitee_guid,
                event_id: ev.event_id,
                flags: ev.flags,
                clear_pending: true,
            },
        );
    }
}
