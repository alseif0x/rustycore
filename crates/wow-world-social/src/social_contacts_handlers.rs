// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Social contact and social-list packet handlers.
//!
//! C++ source of truth: `WorldSession::HandleAddFriendOpcode`,
//! `HandleAddIgnoreOpcode`, `HandleDelFriendOpcode`, `HandleDelIgnoreOpcode`,
//! `HandleSetContactNotesOpcode`, `HandleSendContactListOpcode`,
//! `HandleSocialContractRequest`, `HandleAcceptSocialContract` and
//! `HandleAccountNotificationAcknowledged` (`src/server/game/Handlers/SocialHandler.cpp`),
//! plus `PlayerSocial` and its persistence. The family owns the packet bodies and
//! the contact-list persistence reads/writes; the World session only builds the
//! borrowed context from its hub and its social persistence port (#1263 F5).

use std::sync::Arc;

use tracing::{info, warn};
use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;
use wow_data::{
    RBAC_PERM_ALLOW_GM_FRIEND, RBAC_PERM_TWO_SIDE_ADD_FRIEND, RBAC_PERM_TWO_SIDE_WHO_LIST,
    RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS,
};
use wow_handler::{
    DuplicateHandlerRegistrationLikeCpp, HandlerFuture, PacketHandlerEntry, PacketProcessing,
    RegistryBuilder, SessionStatus,
};
use wow_packet::ClientPacket;
use wow_packet::WorldPacket;
use wow_packet::packets::social::{
    AcceptSocialContract, AccountNotificationAcknowledged, AddIgnore, ContactInfo, ContactListPkt,
    DelIgnore, FriendStatusPkt, FriendsResult, SetContactNotes, SocialContractRequest,
    SocialContractRequestResponse,
};
use wow_persistence::{
    PersistenceOutcomeLikeCpp, SocialAddCandidateLoadOutcomeLikeCpp,
    SocialContactListLoadOutcomeLikeCpp, SocialPersistencePortLikeCpp,
    SocialRelationshipKindLikeCpp,
};
use wow_world_core::session::directory::online_who_players_from_core_like_cpp;
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;
use wow_world_core::session::{HubMut, PacketPublicationAccessLikeCpp};

use crate::friend_broadcast::{
    FRIEND_STATUS_AFK_LIKE_CPP, FRIEND_STATUS_DND_LIKE_CPP, FRIEND_STATUS_OFFLINE_LIKE_CPP,
    FRIEND_STATUS_ONLINE_LIKE_CPP, compute_friend_online_status_like_cpp,
    wow_account_guid_like_cpp,
};
use crate::social_ignore::{
    SOCIAL_FLAG_IGNORED_LIKE_CPP, canonical_player_has_ignore_like_cpp,
    sync_player_add_ignore_like_cpp, sync_player_remove_ignore_like_cpp,
    sync_player_social_ignores_from_contact_rows_like_cpp,
};

pub fn normalize_player_name_like_cpp(name: &str) -> Option<String> {
    let mut lowered = String::new();
    for ch in name.chars() {
        lowered.extend(ch.to_lowercase());
    }

    let mut chars = lowered.chars();
    let first = chars.next()?;
    let mut normalized = String::new();
    normalized.extend(first.to_uppercase());
    normalized.extend(chars);
    Some(normalized)
}

/// Borrowed inputs of one social contact handler invocation.
pub struct SocialContactsHandlerCxLikeCpp<'a> {
    hub: HubMut<'a>,
    persistence: Option<Arc<dyn SocialPersistencePortLikeCpp>>,
}

impl<'a> SocialContactsHandlerCxLikeCpp<'a> {
    pub fn new(
        hub: HubMut<'a>,
        persistence: Option<Arc<dyn SocialPersistencePortLikeCpp>>,
    ) -> Self {
        Self { hub, persistence }
    }

    fn publication_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        self.hub.shared().core.packet_publication_access_like_cpp()
    }

    fn friend_status_for_guid_like_cpp(&self, guid: ObjectGuid) -> u8 {
        self.hub
            .shared()
            .core
            .player_registry()
            .and_then(|registry| {
                registry.social_recipient(guid).map(|recipient| {
                    if recipient.is_dnd {
                        FRIEND_STATUS_DND_LIKE_CPP
                    } else if recipient.is_afk {
                        FRIEND_STATUS_AFK_LIKE_CPP
                    } else {
                        FRIEND_STATUS_ONLINE_LIKE_CPP
                    }
                })
            })
            .unwrap_or(FRIEND_STATUS_OFFLINE_LIKE_CPP)
    }

    /// Resolve `SocialMgr::GetFriendInfo` (`SocialMgr.cpp:200-247`) for `guid`:
    /// returns `(status, area_id, level, class_id)` where `area_id/level/class_id` are
    /// live online values if visible online, or `(0, 0, 0, 0)` when offline/hidden.
    fn resolve_friend_info_like_cpp(&self, guid: ObjectGuid) -> (u8, u32, u32, u32) {
        if self.friend_status_for_guid_like_cpp(guid) == FRIEND_STATUS_OFFLINE_LIKE_CPP {
            return (FRIEND_STATUS_OFFLINE_LIKE_CPP, 0, 0, 0);
        }
        let shared = self.hub.shared();
        let Some(viewer_guid) = shared.core.player_guid() else {
            return (FRIEND_STATUS_OFFLINE_LIKE_CPP, 0, 0, 0);
        };
        let viewer_account_id = shared.core.account_id;
        let viewer_recruiter_id = shared.core.account_state.recruiter_id_like_cpp;
        let viewer_race = shared.player_race_like_cpp();
        let viewer_security = shared.core.security;
        let can_see_all_sec = shared.has_rbac_permission_like_cpp(RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS);
        let can_two_side_who = shared.has_rbac_permission_like_cpp(RBAC_PERM_TWO_SIDE_WHO_LIST);
        online_who_players_from_core_like_cpp(shared.core)
            .into_iter()
            .find(|p| p.guid == guid)
            .map(|recipient| {
                let status = compute_friend_online_status_like_cpp(
                    recipient.guid,
                    recipient.account_id,
                    recipient.recruiter_id,
                    recipient.race,
                    recipient.security,
                    recipient.is_gm_visible,
                    recipient.is_afk,
                    recipient.is_dnd,
                    viewer_guid,
                    viewer_account_id,
                    viewer_recruiter_id,
                    viewer_race,
                    viewer_security,
                    can_see_all_sec,
                    can_two_side_who,
                );
                if status == FRIEND_STATUS_OFFLINE_LIKE_CPP {
                    (FRIEND_STATUS_OFFLINE_LIKE_CPP, 0, 0, 0)
                } else {
                    (
                        status,
                        recipient.zone_id,
                        u32::from(recipient.level),
                        u32::from(recipient.class),
                    )
                }
            })
            .unwrap_or((FRIEND_STATUS_OFFLINE_LIKE_CPP, 0, 0, 0))
    }

    pub async fn send_contact_list_like_cpp(&mut self, flags: u32) {
        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => {
                // C++ sends `ContactList` even when the loaded social map is
                // empty; it never follows it with a name-query response.
                self.publication_like_cpp()
                    .send_packet_realm(&ContactListPkt {
                        flags,
                        contacts: Vec::new(),
                    });
                return;
            }
        };

        // C++ `PlayerSocial::SendSocialList` iterates the loaded social map and
        // writes only entries matching the requested `SocialFlag` bitmask.
        let rows = match port.load_contacts_like_cpp(my_guid.counter(), flags).await {
            SocialContactListLoadOutcomeLikeCpp::Loaded(rows) => {
                if (flags & SOCIAL_FLAG_IGNORED_LIKE_CPP) != 0 {
                    sync_player_social_ignores_from_contact_rows_like_cpp(
                        self.hub.shared().core,
                        my_guid,
                        &rows,
                    );
                }
                rows
            }
            SocialContactListLoadOutcomeLikeCpp::Failed { reason } => {
                warn!("SendContactList persistence error: {}", reason);
                Vec::new()
            }
        };

        let vra = self.hub.shared().core.virtual_realm_address();

        let mut contacts: Vec<ContactInfo> = Vec::new();

        for row in rows {
            let friend_guid = ObjectGuid::create_player(0, row.friend_guid);
            let (friend_status, live_area, live_level, live_class) =
                self.resolve_friend_info_like_cpp(friend_guid);
            let (area_id, level, class_id) = if friend_status != FRIEND_STATUS_OFFLINE_LIKE_CPP {
                (live_area, live_level, live_class)
            } else {
                (0, 0, 0)
            };

            contacts.push(ContactInfo {
                guid: friend_guid,
                wow_account_guid: wow_account_guid_like_cpp(row.account_id),
                virtual_realm_address: vra,
                native_realm_address: vra,
                type_flags: row.type_flags,
                note: row.note,
                status: friend_status,
                area_id,
                level,
                class_id,
                is_mobile: false,
            });
        }

        self.publication_like_cpp()
            .send_packet_realm(&ContactListPkt { flags, contacts });
    }

    /// CMSG_ADD_FRIEND (0x36d8)
    ///
    /// Parse: bits(9)=name_len, bits(9)=notes_len, string(name), string(notes)
    pub async fn handle_add_friend(&mut self, mut pkt: wow_packet::WorldPacket) {
        let name_len = match pkt.read_bits(9) {
            Ok(n) => n as usize,
            Err(e) => {
                warn!("AddFriend: failed to read name_len: {}", e);
                return;
            }
        };
        let notes_len = match pkt.read_bits(9) {
            Ok(n) => n as usize,
            Err(e) => {
                warn!("AddFriend: failed to read notes_len: {}", e);
                return;
            }
        };
        let name = match pkt.read_string(name_len) {
            Ok(s) => s,
            Err(e) => {
                warn!("AddFriend: failed to read name: {}", e);
                return;
            }
        };
        let Some(name) = normalize_player_name_like_cpp(&name) else {
            return;
        };
        let notes = match pkt.read_string(notes_len) {
            Ok(s) => s,
            Err(_) => String::new(),
        };

        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => return,
        };

        let vra = self.hub.shared().core.virtual_realm_address();

        macro_rules! send_status {
            ($result:expr, $guid:expr, $account_guid:expr) => {
                self.publication_like_cpp()
                    .send_packet_realm(&FriendStatusPkt {
                        result: $result,
                        guid: $guid,
                        account_guid: $account_guid,
                        virtual_realm_address: vra,
                        status: 0,
                        area_id: 0,
                        level: 0,
                        class_id: 0,
                        notes: String::new(),
                    });
            };
        }

        let candidate = match port
            .load_add_candidate_like_cpp(name.clone(), SocialRelationshipKindLikeCpp::Friend)
            .await
        {
            SocialAddCandidateLoadOutcomeLikeCpp::Found(candidate) => candidate,
            SocialAddCandidateLoadOutcomeLikeCpp::NotFound => {
                send_status!(
                    FriendsResult::NotFound,
                    ObjectGuid::EMPTY,
                    ObjectGuid::EMPTY
                );
                return;
            }
            SocialAddCandidateLoadOutcomeLikeCpp::Failed { reason } => {
                warn!("AddFriend DB error looking up '{}': {}", name, reason);
                return;
            }
        };
        let friend_guid = ObjectGuid::create_player(0, candidate.guid);
        let friend_account_guid = wow_account_guid_like_cpp(candidate.account_id);

        // C++ `SocialHandler.cpp:87-104`: non-GM cannot friend a GM account unless
        // `RBAC_PERM_ALLOW_GM_FRIEND` (`40`) is granted.
        if !self
            .hub
            .shared()
            .has_rbac_permission_like_cpp(RBAC_PERM_ALLOW_GM_FRIEND)
            && online_who_players_from_core_like_cpp(self.hub.shared().core)
                .into_iter()
                .any(|r| r.guid == friend_guid && r.security > 0)
        {
            send_status!(
                FriendsResult::NotFound,
                ObjectGuid::EMPTY,
                ObjectGuid::EMPTY
            );
            return;
        }

        // Can't add yourself
        if friend_guid == my_guid {
            send_status!(FriendsResult::Self_, friend_guid, friend_account_guid);
            return;
        }

        // C++ `SocialHandler.cpp:67`: reject enemy-faction contacts unless
        // `RBAC_PERM_TWO_SIDE_ADD_FRIEND` (`29`) is granted.
        let player_team = player_team_for_race_cpp(self.hub.shared().player_race_like_cpp());
        let friend_team = player_team_for_race_cpp(candidate.race);
        if player_team != friend_team
            && !self
                .hub
                .shared()
                .has_rbac_permission_like_cpp(RBAC_PERM_TWO_SIDE_ADD_FRIEND)
        {
            send_status!(FriendsResult::Enemy, friend_guid, friend_account_guid);
            return;
        }

        let relationship = port
            .load_relationship_state_like_cpp(
                my_guid.counter(),
                candidate.guid,
                SocialRelationshipKindLikeCpp::Friend,
            )
            .await;
        if relationship.already_present {
            send_status!(FriendsResult::Already, friend_guid, friend_account_guid);
            return;
        }
        if relationship.relationship_count >= 50 {
            send_status!(FriendsResult::ListFull, friend_guid, friend_account_guid);
            return;
        }

        // AddToSocialList ORs the flag into an existing social row; preserve
        // ignore/mute bits instead of dropping this request with INSERT IGNORE.
        match port
            .add_relationship_like_cpp(
                my_guid.counter(),
                candidate.guid,
                SocialRelationshipKindLikeCpp::Friend,
                notes.clone(),
            )
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                warn!("AddFriend insert error: {}", reason);
                return;
            }
        }

        // C++ `SocialHandler.cpp:73-77` & `SocialMgr::GetFriendInfo`: online status
        // respects `IsVisibleGloballyFor`, `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS`, and
        // `RBAC_PERM_TWO_SIDE_WHO_LIST`.
        let (friend_status, live_area, live_level, live_class) =
            self.resolve_friend_info_like_cpp(friend_guid);
        let is_online = friend_status != FRIEND_STATUS_OFFLINE_LIKE_CPP;

        let result = if is_online {
            FriendsResult::AddedOnline
        } else {
            FriendsResult::AddedOffline
        };

        let p = FriendStatusPkt {
            result,
            guid: friend_guid,
            account_guid: friend_account_guid,
            virtual_realm_address: vra,
            status: friend_status,
            area_id: if is_online { live_area as i32 } else { 0 },
            level: if is_online { live_level as i32 } else { 0 },
            class_id: if is_online { live_class } else { 0 },
            notes: notes.clone(),
        };
        self.publication_like_cpp().send_packet_realm(&p);
        info!(
            "Player {:?} added friend {:?} ({})",
            my_guid, friend_guid, name
        );
    }

    /// Handle CMSG_ADD_IGNORE.
    ///
    /// C++ ref: `WorldSession::HandleAddIgnoreOpcode` (`SocialHandler.cpp:129-162`):
    /// checks character and account-level ignore (`PlayerSocial::HasIgnore`), persists
    /// `SOCIAL_FLAG_IGNORED`, and updates canonical `PlayerSocial::_ignoredAccounts`.
    pub async fn handle_add_ignore(&mut self, ignore: AddIgnore) {
        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => return,
        };

        let vra = self.hub.shared().core.virtual_realm_address();
        macro_rules! send_status {
            ($result:expr, $guid:expr, $account_guid:expr) => {
                self.publication_like_cpp()
                    .send_packet_realm(&FriendStatusPkt {
                        result: $result,
                        guid: $guid,
                        account_guid: $account_guid,
                        virtual_realm_address: vra,
                        status: 0,
                        area_id: 0,
                        level: 0,
                        class_id: 0,
                        notes: String::new(),
                    });
            };
        }

        let Some(name) = normalize_player_name_like_cpp(&ignore.name) else {
            return;
        };

        let candidate = match port
            .load_add_candidate_like_cpp(name.clone(), SocialRelationshipKindLikeCpp::Ignored)
            .await
        {
            SocialAddCandidateLoadOutcomeLikeCpp::Found(candidate) => candidate,
            SocialAddCandidateLoadOutcomeLikeCpp::NotFound => {
                send_status!(
                    FriendsResult::IgnoreNotFound,
                    ObjectGuid::EMPTY,
                    ObjectGuid::EMPTY
                );
                return;
            }
            SocialAddCandidateLoadOutcomeLikeCpp::Failed { reason } => {
                warn!("AddIgnore DB error looking up '{}': {}", name, reason);
                return;
            }
        };
        let ignore_guid = ObjectGuid::create_player(0, candidate.guid);
        let ignore_account_guid = wow_account_guid_like_cpp(candidate.account_id);

        if ignore_guid == my_guid {
            send_status!(FriendsResult::IgnoreSelf, ignore_guid, ignore_account_guid);
            return;
        }

        if canonical_player_has_ignore_like_cpp(
            self.hub.shared().core,
            my_guid,
            ignore_guid,
            ignore_account_guid,
        ) {
            send_status!(
                FriendsResult::IgnoreAlready,
                ignore_guid,
                ignore_account_guid
            );
            return;
        }

        let relationship = port
            .load_relationship_state_like_cpp(
                my_guid.counter(),
                candidate.guid,
                SocialRelationshipKindLikeCpp::Ignored,
            )
            .await;
        if relationship.already_present {
            send_status!(
                FriendsResult::IgnoreAlready,
                ignore_guid,
                ignore_account_guid
            );
            return;
        }
        if relationship.relationship_count >= 50 {
            send_status!(FriendsResult::IgnoreFull, ignore_guid, ignore_account_guid);
            return;
        }
        match port
            .add_relationship_like_cpp(
                my_guid.counter(),
                candidate.guid,
                SocialRelationshipKindLikeCpp::Ignored,
                String::new(),
            )
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                warn!("AddIgnore insert error: {}", reason);
                return;
            }
        }

        sync_player_add_ignore_like_cpp(
            self.hub.shared().core,
            my_guid,
            ignore_guid,
            ignore_account_guid,
        );
        send_status!(FriendsResult::IgnoreAdded, ignore_guid, ignore_account_guid);
        info!("Player {:?} ignored {:?} ({})", my_guid, ignore_guid, name);
    }

    /// CMSG_DEL_FRIEND (0x36d9)
    ///
    /// Parse: QualifiedGUID = packed_guid + u32 realm
    pub async fn handle_del_friend(&mut self, mut pkt: wow_packet::WorldPacket) {
        let friend_guid = match pkt.read_packed_guid() {
            Ok(g) => g,
            Err(e) => {
                warn!("DelFriend: failed to read guid: {}", e);
                return;
            }
        };
        // VirtualRealmAddress — ignored
        let _ = pkt.read_uint32();

        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => return,
        };
        match port
            .remove_relationship_like_cpp(
                my_guid.counter(),
                friend_guid.counter(),
                SocialRelationshipKindLikeCpp::Friend,
            )
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                warn!("DelFriend persistence error: {}", reason);
                return;
            }
        }

        let p = FriendStatusPkt {
            result: FriendsResult::Removed,
            guid: friend_guid,
            account_guid: ObjectGuid::EMPTY,
            virtual_realm_address: self.hub.shared().core.virtual_realm_address(),
            status: 0,
            area_id: 0,
            level: 0,
            class_id: 0,
            notes: String::new(),
        };
        self.publication_like_cpp().send_packet_realm(&p);
    }

    /// Handle CMSG_DEL_IGNORE.
    ///
    /// C++ ref: `WorldSession::HandleDelIgnoreOpcode` delegates to
    /// `PlayerSocial::RemoveFromSocialList(..., SOCIAL_FLAG_IGNORED)`, which
    /// clears only the ignored bit and deletes the row only when no social flags
    /// remain.
    pub async fn handle_del_ignore(&mut self, ignore: DelIgnore) {
        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => return,
        };

        let target_guid = ignore.player_guid;
        let target_counter = target_guid.counter();

        match port
            .remove_relationship_like_cpp(
                my_guid.counter(),
                target_counter,
                SocialRelationshipKindLikeCpp::Ignored,
            )
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                warn!("DelIgnore persistence error: {}", reason);
                return;
            }
        }

        sync_player_remove_ignore_like_cpp(self.hub.shared().core, my_guid, target_guid);
        self.publication_like_cpp()
            .send_packet_realm(&FriendStatusPkt {
                result: FriendsResult::IgnoreRemoved,
                guid: target_guid,
                account_guid: ObjectGuid::EMPTY,
                virtual_realm_address: self.hub.shared().core.virtual_realm_address(),
                status: 0,
                area_id: 0,
                level: 0,
                class_id: 0,
                notes: String::new(),
            });
    }

    /// Handle CMSG_SET_CONTACT_NOTES.
    ///
    /// C++ ref: `WorldSession::HandleSetContactNotesOpcode` delegates to
    /// `PlayerSocial::SetFriendNote`, which silently returns if the contact is
    /// not present and truncates the stored note to 48 UTF-8 chars.
    pub async fn handle_set_contact_notes(&mut self, contact: SetContactNotes) {
        let my_guid = match self.hub.shared().core.player_guid() {
            Some(g) => g,
            None => return,
        };

        let port = match self.persistence.clone() {
            Some(port) => port,
            None => return,
        };

        let note: String = contact.notes.chars().take(48).collect();
        match port
            .set_contact_note_like_cpp(my_guid.counter(), contact.player_guid.counter(), note)
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                warn!("SetContactNotes update error: {}", reason);
            }
        }
    }

    /// Handle CMSG_SOCIAL_CONTRACT_REQUEST.
    ///
    /// C++ ref: `WorldSession::HandleSocialContractRequest` sends a
    /// `SocialContractRequestResponse` with `ShowSocialContract = false`.
    pub async fn handle_social_contract_request(&mut self) {
        self.publication_like_cpp()
            .send_packet(&SocialContractRequestResponse {
                show_social_contract: false,
            });
    }

    /// Handle CMSG_ACCEPT_SOCIAL_CONTRACT.
    ///
    /// C++ ref: `WorldSession::HandleAcceptSocialContract` currently logs the
    /// acceptance and leaves account-data persistence as a future hook.
    pub async fn handle_accept_social_contract(&mut self, _accept: AcceptSocialContract) {
        // Account-data persistence remains parked until Rust owns the account
        // data layer. Matching current C++ behavior here means no response.
    }

    /// Handle CMSG_ACCOUNT_NOTIFICATION_ACKNOWLEDGED.
    ///
    /// C++ ref: `WorldSession::HandleAccountNotificationAcknowledged` logs the
    /// notification id and leaves DB read-state persistence as a future hook.
    pub async fn handle_account_notification_acknowledged(
        &mut self,
        _packet: AccountNotificationAcknowledged,
    ) {
        // Matching current C++ behavior here means no response and no state
        // mutation; account-notification persistence is not implemented there.
    }

    /// CMSG_SEND_CONTACT_LIST (0x36d7)
    ///
    /// Parse: u32 flags (SocialFlag bitmask)
    pub async fn handle_send_contact_list(&mut self, mut pkt: wow_packet::WorldPacket) {
        let flags = match pkt.read_uint32() {
            Ok(f) => f,
            Err(e) => {
                warn!("SendContactList: failed to read flags: {}", e);
                return;
            }
        };

        self.send_contact_list_like_cpp(flags).await;
    }
}

/// Builds a social-contacts handler context from a host's hub and social persistence port.
pub trait SocialContactsHandlerHostLikeCpp<C> {
    fn social_contacts_handler_cx_like_cpp<'a>(
        &'a mut self,
        catalogs: &'a C,
    ) -> SocialContactsHandlerCxLikeCpp<'a>;
}

fn handle_add_friend_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .social_contacts_handler_cx_like_cpp(catalogs)
            .handle_add_friend(pkt)
            .await;
    })
}

fn handle_add_ignore_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AddIgnore::read(&mut pkt) {
            Ok(parsed) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_add_ignore(parsed)
                    .await;
            }
            Err(e) => warn!("Failed to read AddIgnore: {e}"),
        }
    })
}

fn handle_del_friend_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .social_contacts_handler_cx_like_cpp(catalogs)
            .handle_del_friend(pkt)
            .await;
    })
}

fn handle_del_ignore_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match DelIgnore::read(&mut pkt) {
            Ok(parsed) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_del_ignore(parsed)
                    .await;
            }
            Err(e) => warn!("Failed to read DelIgnore: {e}"),
        }
    })
}

fn handle_send_contact_list_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .social_contacts_handler_cx_like_cpp(catalogs)
            .handle_send_contact_list(pkt)
            .await;
    })
}

fn handle_set_contact_notes_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match SetContactNotes::read(&mut pkt) {
            Ok(parsed) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_set_contact_notes(parsed)
                    .await;
            }
            Err(e) => warn!("Failed to read SetContactNotes: {e}"),
        }
    })
}

fn handle_accept_social_contract_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AcceptSocialContract::read(&mut pkt) {
            Ok(parsed) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_accept_social_contract(parsed)
                    .await;
            }
            Err(e) => warn!("Failed to read AcceptSocialContract: {e}"),
        }
    })
}

fn handle_account_notification_acknowledged_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AccountNotificationAcknowledged::read(&mut pkt) {
            Ok(parsed) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_account_notification_acknowledged(parsed)
                    .await;
            }
            Err(e) => warn!("Failed to read AccountNotificationAcknowledged: {e}"),
        }
    })
}

fn handle_social_contract_request_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match SocialContractRequest::read(&mut pkt) {
            Ok(_) => {
                session
                    .social_contacts_handler_cx_like_cpp(catalogs)
                    .handle_social_contract_request()
                    .await;
            }
            Err(e) => warn!("Failed to read SocialContractRequest: {e}"),
        }
    })
}

/// Registers the social contact handlers on the packet registry.
pub fn register_social_contacts_handlers_like_cpp<S, C>(
    builder: &mut RegistryBuilder<S, C>,
) -> Result<(), DuplicateHandlerRegistrationLikeCpp>
where
    S: SocialContactsHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AddFriend,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_add_friend",
        handler: handle_add_friend_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AddIgnore,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_add_ignore",
        handler: handle_add_ignore_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DelFriend,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_del_friend",
        handler: handle_del_friend_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::DelIgnore,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_del_ignore",
        handler: handle_del_ignore_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SendContactList,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_send_contact_list",
        handler: handle_send_contact_list_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SetContactNotes,
        status: SessionStatus::LoggedIn,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_set_contact_notes",
        handler: handle_set_contact_notes_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::SocialContractRequest,
        status: SessionStatus::Authed,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_social_contract_request",
        handler: handle_social_contract_request_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AcceptSocialContract,
        status: SessionStatus::Authed,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_accept_social_contract",
        handler: handle_accept_social_contract_thunk::<S, C>,
    })?;
    builder.register(PacketHandlerEntry {
        opcode: ClientOpcodes::AccountNotificationAcknowledged,
        status: SessionStatus::Authed,
        processing: PacketProcessing::ThreadUnsafe,
        handler_name: "handle_account_notification_acknowledged",
        handler: handle_account_notification_acknowledged_thunk::<S, C>,
    })?;
    Ok(())
}
