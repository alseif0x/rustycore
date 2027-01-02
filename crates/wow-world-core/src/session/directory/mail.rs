// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Bounded online mail recipient resolution and delivery on [`PlayerRegistry`] (#37).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Mails/Mail.cpp` (`MailDraft::SendMailTo` online receiver `AddNewMailDeliverTime` /
//!   `AddMail` / `AddMItem` + `SendNotifyReceivedMail`)

use super::*;
use wow_entities::{Item, PlayerMailRecord};
use wow_packet::ServerPacket;
use wow_packet::packets::mail::NotifyReceivedMail;

/// Owned projection for an online mail recipient resolved from [`PlayerRegistry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineMailRecipientLikeCpp {
    pub guid: ObjectGuid,
    pub account_id: u32,
    pub race: u8,
    pub name: String,
    pub mail_count: usize,
    pub registration: PlayerRegistration,
}

/// Owned projection for an online guild/calendar invite target resolved from [`PlayerRegistry`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineGuildTargetLikeCpp {
    pub guid: ObjectGuid,
    pub name: String,
    pub race: u8,
    pub level: u8,
    pub auto_decline_guild_invites: bool,
    pub ignore_guids: Vec<ObjectGuid>,
    pub ignored_accounts: Vec<ObjectGuid>,
    pub registration: PlayerRegistration,
}

impl OnlineGuildTargetLikeCpp {
    /// C++ `PlayerSocial::HasIgnore(ignore_guid, ignore_account_guid)` (`SocialMgr.cpp:189-192`).
    #[must_use]
    pub fn has_ignore_like_cpp(
        &self,
        ignore_guid: ObjectGuid,
        ignore_account_guid: ObjectGuid,
    ) -> bool {
        (!ignore_guid.is_empty() && self.ignore_guids.contains(&ignore_guid))
            || (!ignore_account_guid.is_empty()
                && self.ignored_accounts.contains(&ignore_account_guid))
    }
}

/// Owned projection for an online player returned to `/who`, `/whois`, friend broadcasts, and PvP log/AFK handlers.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlineWhoPlayerSnapshotLikeCpp {
    pub guid: ObjectGuid,
    pub account_id: u32,
    pub battlenet_account_id: u32,
    pub recruiter_id: u32,
    pub name: String,
    pub locale: String,
    pub race: u8,
    pub sex: u8,
    pub class: u8,
    pub level: u8,
    pub map_id: u16,
    pub instance_id: u32,
    pub zone_id: u32,
    pub position: Position,
    pub is_gm: bool,
    pub is_gm_visible: bool,
    pub security: u8,
    pub can_see_all_sec_levels_in_who: bool,
    pub can_two_side_who_list: bool,
    pub is_afk: bool,
    pub is_dnd: bool,
    pub is_in_world: bool,
}

fn live_account_has_rbac_permission_like_cpp(
    account_id: u32,
    security: u8,
    fallback: bool,
    permission_id: u32,
) -> bool {
    if let Some(perms) =
        wow_data::RbacAccountPermissionsLikeCpp::account_live_permissions_like_cpp(account_id)
    {
        return perms.has_permission_like_cpp(permission_id);
    }
    if security > 0 {
        let catalog = wow_data::RbacCatalogLikeCpp::global_live_catalog_like_cpp();
        return wow_data::RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(
            security,
            &[],
            catalog.as_ref(),
        )
        .has_permission_like_cpp(permission_id);
    }
    fallback
}

/// Record one online mail's `deliver_time` against `now_secs`, matching C++
/// `Player::AddNewMailDeliverTime` (`Player.cpp:2623-2635`).
///
/// Returns `true` when the mail is already due (`deliver_time <= now_secs`) and
/// `SMSG_NOTIFY_RECEIVED_MAIL` should be sent immediately. When delayed
/// (`deliver_time > now_secs`), updates `next_mail_deliver_time_secs` to the
/// earliest pending future delivery timestamp and returns `false` so premature
/// notification is suppressed until `Player::Update` reaches `deliver_time`.
pub(crate) fn record_mail_deliver_time_like_cpp(
    next_mail_deliver_time_secs: &mut i64,
    deliver_time: i64,
    now_secs: i64,
) -> bool {
    if deliver_time > now_secs {
        if *next_mail_deliver_time_secs <= 0 || deliver_time < *next_mail_deliver_time_secs {
            *next_mail_deliver_time_secs = deliver_time;
        }
        false
    } else {
        true
    }
}

impl PlayerRegistry {
    /// Resolve one connected guild-invite target by case-insensitive character name.
    #[must_use]
    pub fn guild_invite_target_by_name_like_cpp(
        &self,
        player_name: &str,
    ) -> Option<OnlineGuildTargetLikeCpp> {
        let found = self.entries.iter().find_map(|entry| {
            entry
                .identity
                .player_name
                .eq_ignore_ascii_case(player_name)
                .then(|| {
                    (
                        *entry.key(),
                        entry.generation,
                        entry.identity.player_name.clone(),
                        entry.identity.race,
                        entry.placement.level,
                        entry.placement.map_id,
                        entry.placement.instance_id,
                    )
                })
        })?;
        let (guid, generation, name, race, fallback_level, map_id, instance_id) = found;
        const PLAYER_FLAGS_AUTO_DECLINE_GUILD: u32 = 0x0800_0000;
        let (auto_decline_guild_invites, level, ignore_guids, ignored_accounts) = self
            .canonical_at(guid, map_id, instance_id, |player| {
                let gs = player.gameplay_state();
                let mut ignore_guids = gs.social.ignore_guids.clone();
                for &ignored in gs.social_ignored_entries_like_cpp.keys() {
                    if !ignore_guids.contains(&ignored) {
                        ignore_guids.push(ignored);
                    }
                }
                let ignored_accounts: Vec<ObjectGuid> = gs
                    .social_ignored_accounts_like_cpp
                    .iter()
                    .copied()
                    .collect();
                (
                    player.has_player_flag(PLAYER_FLAGS_AUTO_DECLINE_GUILD),
                    player.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8,
                    ignore_guids,
                    ignored_accounts,
                )
            })
            .unwrap_or((false, fallback_level, Vec::new(), Vec::new()));
        Some(OnlineGuildTargetLikeCpp {
            guid,
            name,
            race,
            level,
            auto_decline_guild_invites,
            ignore_guids,
            ignored_accounts,
            registration: PlayerRegistration { guid, generation },
        })
    }

    /// Broadcast pre-serialized realm-socket packet bytes to online players in `guids`.
    pub fn send_realm_packet_to_guids_like_cpp(&self, guids: &[ObjectGuid], bytes: &[u8]) {
        let senders: Vec<flume::Sender<Vec<u8>>> = guids
            .iter()
            .filter_map(|guid| self.entries.get(guid).map(|e| e.realm_send_tx.clone()))
            .collect();
        for tx in senders {
            let _ = tx.send(bytes.to_vec());
        }
    }

    /// Snapshot all currently online players for `/who`, `/whois`, friend broadcasts, and PvP log/AFK queries.
    #[must_use]
    pub fn online_who_players_like_cpp(&self) -> Vec<OnlineWhoPlayerSnapshotLikeCpp> {
        let raw: Vec<_> = self
            .entries
            .iter()
            .map(|entry| {
                (
                    *entry.key(),
                    entry.identity.account_id,
                    entry.identity.battlenet_account_id,
                    entry.identity.recruiter_id,
                    entry.identity.player_name.clone(),
                    entry.identity.locale.clone(),
                    entry.identity.race,
                    entry.identity.sex,
                    entry.identity.class,
                    entry.placement.level,
                    entry.placement.map_id,
                    entry.placement.instance_id,
                    entry.placement.position,
                    entry.placement.is_in_world,
                    entry.identity.security,
                    entry.identity.can_see_all_sec_levels_in_who,
                    entry.identity.can_two_side_who_list,
                )
            })
            .collect();
        raw.into_iter()
            .map(
                |(
                    guid,
                    account_id,
                    battlenet_account_id,
                    recruiter_id,
                    name,
                    locale,
                    race,
                    sex,
                    class,
                    level,
                    map_id,
                    instance_id,
                    position,
                    is_in_world,
                    security,
                    fallback_see_all_sec,
                    fallback_two_side_who,
                )| {
                    let (zone_id, is_gm, is_gm_visible, is_afk, is_dnd) = self
                        .canonical_at(guid, map_id, instance_id, |player| {
                            (
                                player.gameplay_state().world_local.zone_id_like_cpp(),
                                player.is_game_master_like_cpp(),
                                player.gameplay_state().gm_cheats.gm_visible,
                                player.has_player_flag(crate::session::PLAYER_FLAGS_AFK_LIKE_CPP),
                                player.has_player_flag(crate::session::PLAYER_FLAGS_DND_LIKE_CPP),
                            )
                        })
                        .unwrap_or((0, false, true, false, false));
                    let can_see_all_sec_levels_in_who = live_account_has_rbac_permission_like_cpp(
                        account_id,
                        security,
                        fallback_see_all_sec,
                        wow_data::RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS,
                    );
                    let can_two_side_who_list = live_account_has_rbac_permission_like_cpp(
                        account_id,
                        security,
                        fallback_two_side_who,
                        wow_data::RBAC_PERM_TWO_SIDE_WHO_LIST,
                    );
                    OnlineWhoPlayerSnapshotLikeCpp {
                        guid,
                        account_id,
                        battlenet_account_id,
                        recruiter_id,
                        name,
                        locale,
                        race,
                        sex,
                        class,
                        level,
                        map_id,
                        instance_id,
                        zone_id,
                        position,
                        is_gm,
                        is_gm_visible,
                        security,
                        can_see_all_sec_levels_in_who,
                        can_two_side_who_list,
                        is_afk,
                        is_dnd,
                        is_in_world,
                    }
                },
            )
            .collect()
    }

    /// Resolve one connected mail recipient by case-insensitive character name.
    #[must_use]
    pub fn online_mail_recipient_by_name_like_cpp(
        &self,
        player_name: &str,
    ) -> Option<OnlineMailRecipientLikeCpp> {
        let found = self.entries.iter().find_map(|entry| {
            entry
                .identity
                .player_name
                .eq_ignore_ascii_case(player_name)
                .then(|| {
                    (
                        *entry.key(),
                        entry.generation,
                        entry.identity.account_id,
                        entry.identity.race,
                        entry.identity.player_name.clone(),
                        entry.placement.map_id,
                        entry.placement.instance_id,
                    )
                })
        })?;
        let (guid, generation, account_id, race, name, map_id, instance_id) = found;
        let mail_count = self
            .canonical_at(guid, map_id, instance_id, |player| {
                player.mails_like_cpp().len()
            })
            .unwrap_or(0);
        Some(OnlineMailRecipientLikeCpp {
            guid,
            account_id,
            race,
            name,
            mail_count,
            registration: PlayerRegistration { guid, generation },
        })
    }

    /// Resolve one connected mail recipient by GUID.
    #[must_use]
    pub fn online_mail_recipient_by_guid_like_cpp(
        &self,
        guid: ObjectGuid,
    ) -> Option<OnlineMailRecipientLikeCpp> {
        let found = {
            let entry = self.entries.get(&guid)?;
            (
                entry.generation,
                entry.identity.account_id,
                entry.identity.race,
                entry.identity.player_name.clone(),
                entry.placement.map_id,
                entry.placement.instance_id,
            )
        };
        let (generation, account_id, race, name, map_id, instance_id) = found;
        let mail_count = self
            .canonical_at(guid, map_id, instance_id, |player| {
                player.mails_like_cpp().len()
            })
            .unwrap_or(0);
        Some(OnlineMailRecipientLikeCpp {
            guid,
            account_id,
            race,
            name,
            mail_count,
            registration: PlayerRegistration { guid, generation },
        })
    }

    /// Deliver one committed mail (and its attached item instances) onto an
    /// online recipient's canonical `Player` and, when immediately due
    /// (`deliver_time <= now`), notify them via `SMSG_NOTIFY_RECEIVED_MAIL` on
    /// the realm socket (`Mail.cpp:251-285`, `Player.cpp:2623-2635`).
    ///
    /// For delayed mails (`deliver_time > now`), updates
    /// `next_mail_deliver_time_secs_like_cpp` and suppresses premature
    /// `SMSG_NOTIFY_RECEIVED_MAIL` until `Player::Update` reaches `deliver_time`.
    ///
    /// Returns `true` when the recipient was online and their canonical
    /// `Player` received the mail.
    pub fn deliver_online_mail_like_cpp(
        &self,
        receiver_guid: ObjectGuid,
        mail: PlayerMailRecord,
        items: Vec<Item>,
        notify_delay_secs: f32,
    ) -> bool {
        let Some((registration, map_id, instance_id)) =
            self.entries.get(&receiver_guid).map(|entry| {
                (
                    PlayerRegistration {
                        guid: receiver_guid,
                        generation: entry.generation,
                    },
                    entry.placement.map_id,
                    entry.placement.instance_id,
                )
            })
        else {
            return false;
        };

        let now_secs = crate::session::connection_identity::unix_now();
        let deliver_time = i64::try_from(mail.deliver_time).unwrap_or(i64::MAX);
        // Callers passing `notify_delay_secs <= 0.0` (e.g. immediate GM/AH-expiry mails,
        // including tests running with a synthetic future clock) expect immediate delivery.
        let effective_now = if notify_delay_secs > 0.0 {
            now_secs
        } else {
            now_secs.max(deliver_time)
        };
        let mut notify_now = false;

        let delivered = self
            .canonical_at_mut(receiver_guid, map_id, instance_id, |player| {
                for item in items {
                    let item_guid = item.object().guid().counter() as u64;
                    player.add_mail_item_like_cpp(item_guid, item);
                }
                player.add_mail_like_cpp(mail);
                notify_now = record_mail_deliver_time_like_cpp(
                    &mut player
                        .gameplay_state_mut()
                        .next_mail_deliver_time_secs_like_cpp,
                    deliver_time,
                    effective_now,
                );
            })
            .is_some();

        if delivered && notify_now {
            let bytes = NotifyReceivedMail {
                delay: notify_delay_secs,
            }
            .to_bytes();
            let _ = self.send_current_realm_packet(registration, bytes);
        }
        delivered
    }

    /// Snapshot of currently connected player low GUIDs for C++
    /// `ObjectMgr::ReturnOrDeleteOldMails(true)` (`ObjectMgr.cpp:6394-6395`).
    #[must_use]
    pub fn connected_player_guid_lows_like_cpp(&self) -> Vec<u64> {
        self.entries
            .iter()
            .map(|entry| entry.key().counter().max(0) as u64)
            .collect()
    }

    /// Snapshot of currently connected player [`ObjectGuid`]s for periodic map resets.
    #[must_use]
    pub fn connected_player_guids_like_cpp(&self) -> Vec<ObjectGuid> {
        self.entries.iter().map(|entry| *entry.key()).collect()
    }

    /// Deliver a serialized server packet directly to an online player session if connected,
    /// routing `CONNECTION_TYPE_REALM` periodic reset opcodes (`SMSG_DAILY_QUESTS_RESET`,
    /// `SMSG_GUILD_MEMBER_DAILY_RESET`, `SMSG_RESET_WEEKLY_CURRENCY`, `SMSG_ARENA_TEAM_STATS`)
    /// over the realm socket matching C++ `Opcodes.cpp`.
    #[must_use]
    pub fn send_packet_to_online_player_like_cpp(&self, guid: ObjectGuid, bytes: Vec<u8>) -> bool {
        let is_realm_opcode = bytes.len() >= 2 && {
            let op = u16::from_le_bytes([bytes[0], bytes[1]]);
            op == wow_constants::ServerOpcodes::DailyQuestsReset as u16
                || op == wow_constants::ServerOpcodes::GuildMemberDailyReset as u16
                || op == wow_constants::ServerOpcodes::ResetWeeklyCurrency as u16
                || op == wow_constants::ServerOpcodes::ArenaTeamStats as u16
        };
        self.current_registration_like_cpp(guid).is_some_and(|reg| {
            if is_realm_opcode {
                self.try_send_current_realm_packet(reg, bytes).is_ok()
            } else {
                self.send_current_packet(reg, bytes).is_ok()
            }
        })
    }

    /// Deliver committed Auction House settlement mails and direct notifications
    /// to online recipients (`AuctionHouseMgr.cpp` / `#39`).
    pub fn deliver_auction_settlement_like_cpp(
        &self,
        mails: Vec<crate::auction::AuctionMailDeliveryLikeCpp>,
        notifications: Vec<crate::auction::AuctionDirectPacketLikeCpp>,
    ) -> (usize, usize) {
        let mut delivered_mails = 0usize;
        for mail in mails {
            if self.deliver_online_mail_like_cpp(
                mail.receiver_guid,
                mail.record,
                mail.items,
                mail.notify_delay_secs,
            ) {
                delivered_mails += 1;
            }
        }
        let mut delivered_packets = 0usize;
        for notif in notifications {
            if self
                .current_registration_like_cpp(notif.receiver_guid)
                .is_some_and(|reg| self.send_current_packet(reg, notif.bytes).is_ok())
            {
                delivered_packets += 1;
            }
        }
        (delivered_mails, delivered_packets)
    }
}

pub fn online_mail_recipient_by_name_from_core_like_cpp(
    core: &crate::session::SessionCore,
    player_name: &str,
) -> Option<OnlineMailRecipientLikeCpp> {
    core.player_registry()?
        .online_mail_recipient_by_name_like_cpp(player_name)
}

pub fn deliver_online_mail_from_core_like_cpp(
    core: &crate::session::SessionCore,
    receiver_guid: ObjectGuid,
    mail: PlayerMailRecord,
    items: Vec<Item>,
    notify_delay_secs: f32,
) -> bool {
    core.player_registry().is_some_and(|reg| {
        reg.deliver_online_mail_like_cpp(receiver_guid, mail, items, notify_delay_secs)
    })
}

pub fn send_online_packet_from_core_like_cpp(
    core: &crate::session::SessionCore,
    receiver_guid: ObjectGuid,
    bytes: Vec<u8>,
) -> bool {
    core.player_registry().is_some_and(|reg| {
        reg.current_registration_like_cpp(receiver_guid)
            .is_some_and(|registration| reg.send_current_packet(registration, bytes).is_ok())
    })
}

pub fn guild_invite_target_by_name_from_core_like_cpp(
    core: &crate::session::SessionCore,
    player_name: &str,
) -> Option<OnlineGuildTargetLikeCpp> {
    core.player_registry()?
        .guild_invite_target_by_name_like_cpp(player_name)
}

pub fn send_realm_packet_to_guids_from_core_like_cpp(
    core: &crate::session::SessionCore,
    guids: &[ObjectGuid],
    bytes: &[u8],
) -> bool {
    core.player_registry().is_some_and(|reg| {
        reg.send_realm_packet_to_guids_like_cpp(guids, bytes);
        true
    })
}

pub fn online_who_players_from_core_like_cpp(
    core: &crate::session::SessionCore,
) -> Vec<OnlineWhoPlayerSnapshotLikeCpp> {
    core.player_registry()
        .map(|reg| reg.online_who_players_like_cpp())
        .unwrap_or_default()
}

pub fn player_money_persistence_tracker_from_core_like_cpp(
    core: &crate::session::SessionCore,
    player_guid: ObjectGuid,
) -> Option<std::sync::Arc<crate::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp>> {
    core.player_registry()?
        .player_money_persistence_tracker_like_cpp(player_guid)
}

/// One pre-serialized packet targeted to nearby in-world same-phase players on a map,
/// routing over `CONNECTION_TYPE_REALM` (`realm_connection = true`) or `INSTANCE` (`false`).
#[derive(Debug, Clone)]
pub struct PendingPhaseFilteredPacketLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub origin: Position,
    pub visibility_range: f32,
    pub phase: wow_entities::PhaseShift,
    pub realm_connection: bool,
    pub bytes: Vec<u8>,
}

impl PlayerRegistry {
    /// Deliver pre-serialized phase- and distance-filtered packets strictly outside map locks.
    pub fn deliver_phase_filtered_packets_like_cpp(
        &self,
        packets: &[PendingPhaseFilteredPacketLikeCpp],
        recipient_phases: &std::collections::HashMap<ObjectGuid, wow_entities::PhaseShift>,
    ) -> usize {
        if packets.is_empty() {
            return 0;
        }
        let recipients = self.runtime_recipients();
        let mut delivered = 0usize;
        for pkt in packets {
            let range = pkt.visibility_range.max(1.0);
            let range_sq = range * range;
            for r in &recipients {
                if !r.is_in_world || r.map_id != pkt.map_id || r.instance_id != pkt.instance_id {
                    continue;
                }
                let dx = r.position.x - pkt.origin.x;
                let dy = r.position.y - pkt.origin.y;
                if dx * dx + dy * dy > range_sq {
                    continue;
                }
                if let Some(rp) = recipient_phases.get(&r.guid)
                    && !rp.can_see(&pkt.phase)
                {
                    continue;
                }
                let res = if pkt.realm_connection {
                    self.try_send_current_realm_packet(r.registration, pkt.bytes.clone())
                } else {
                    self.try_send_current_packet(r.registration, pkt.bytes.clone())
                };
                if res.is_ok() {
                    delivered += 1;
                }
            }
        }
        delivered
    }
}

#[cfg(test)]
mod mail_deliver_time_tests {
    use super::record_mail_deliver_time_like_cpp;

    #[test]
    fn record_mail_deliver_time_tracks_earliest_future_and_notifies_due_mails() {
        let mut next = 0_i64;
        assert!(record_mail_deliver_time_like_cpp(&mut next, 1_000, 1_000));
        assert_eq!(next, 0);

        assert!(!record_mail_deliver_time_like_cpp(&mut next, 4_600, 1_000));
        assert_eq!(next, 4_600);

        // Later future delivery does not overwrite an earlier scheduled timestamp.
        assert!(!record_mail_deliver_time_like_cpp(&mut next, 5_000, 1_000));
        assert_eq!(next, 4_600);

        // Earlier future delivery tightens the scheduled timestamp.
        assert!(!record_mail_deliver_time_like_cpp(&mut next, 2_200, 1_000));
        assert_eq!(next, 2_200);

        // Immediate delivery preserves pending future timestamp while notifying immediately.
        assert!(record_mail_deliver_time_like_cpp(&mut next, 900, 1_000));
        assert_eq!(next, 2_200);
    }
}
