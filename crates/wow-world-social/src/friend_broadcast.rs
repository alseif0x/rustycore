// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live `SocialMgr::SendFriendStatus` / `SocialMgr::BroadcastToFriendListers`
//! online/offline/deleted friend status fan-out and `Player::IsVisibleGloballyFor`
//! (`SocialMgr.cpp:200-288`, `Player.cpp:3952-3966, 23081-23100`, Wave P2.219 / `#48`).

use std::collections::HashSet;

use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::social::{FriendStatusPkt, FriendsResult};
use wow_persistence::SocialPersistencePortLikeCpp;
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;

/// C++ `FriendStatus` bitmask (`SocialMgr.h:27-35`).
pub const FRIEND_STATUS_OFFLINE_LIKE_CPP: u8 = 0x00;
pub const FRIEND_STATUS_ONLINE_LIKE_CPP: u8 = 0x01;
pub const FRIEND_STATUS_AFK_LIKE_CPP: u8 = 0x02;
pub const FRIEND_STATUS_DND_LIKE_CPP: u8 = 0x04;
pub const FRIEND_STATUS_RAF_LIKE_CPP: u8 = 0x08;

/// Default C++ `CONFIG_GM_LEVEL_IN_WHO_LIST` (`SEC_PLAYER = 0`).
pub const DEFAULT_GM_LEVEL_IN_WHO_LIST_LIKE_CPP: u8 = 0;

/// Build a `HighGuid::WowAccount` GUID (`ObjectGuid::Create<HighGuid::WowAccount>(accountId)`),
/// or `ObjectGuid::EMPTY` when `account_id == 0`.
#[must_use]
pub fn wow_account_guid_like_cpp(account_id: u32) -> ObjectGuid {
    if account_id == 0 {
        ObjectGuid::EMPTY
    } else {
        ObjectGuid::new((HighGuid::WowAccount as i64) << 58, i64::from(account_id))
    }
}

/// Exact port of `Player::IsVisibleGloballyFor(Player const* viewer)` (`Player.cpp:23081-23100`).
#[must_use]
pub fn is_visible_globally_for_like_cpp(
    subject_guid: ObjectGuid,
    subject_is_gm_visible: bool,
    subject_security: u8,
    viewer_guid: ObjectGuid,
    viewer_security: u8,
) -> bool {
    if viewer_guid == subject_guid {
        return true;
    }
    if subject_is_gm_visible {
        return true;
    }
    if viewer_security > 0 {
        return subject_security <= viewer_security;
    }
    false
}

/// Exact port of `SocialMgr::GetFriendInfo` visibility & status computation (`SocialMgr.cpp:200-247`).
/// Returns `FRIEND_STATUS_OFFLINE_LIKE_CPP` when the viewer cannot see `subject`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn compute_friend_online_status_like_cpp(
    subject_guid: ObjectGuid,
    subject_account_id: u32,
    subject_recruiter_id: u32,
    subject_race: u8,
    subject_security: u8,
    subject_is_gm_visible: bool,
    subject_is_afk: bool,
    subject_is_dnd: bool,
    viewer_guid: ObjectGuid,
    viewer_account_id: u32,
    viewer_recruiter_id: u32,
    viewer_race: u8,
    viewer_security: u8,
    viewer_can_see_all_sec_levels: bool,
    viewer_can_two_side_who_list: bool,
) -> u8 {
    if !viewer_can_see_all_sec_levels && subject_security > DEFAULT_GM_LEVEL_IN_WHO_LIST_LIKE_CPP {
        return FRIEND_STATUS_OFFLINE_LIKE_CPP;
    }
    if player_team_for_race_cpp(subject_race) != player_team_for_race_cpp(viewer_race)
        && !viewer_can_two_side_who_list
    {
        return FRIEND_STATUS_OFFLINE_LIKE_CPP;
    }
    if !is_visible_globally_for_like_cpp(
        subject_guid,
        subject_is_gm_visible,
        subject_security,
        viewer_guid,
        viewer_security,
    ) {
        return FRIEND_STATUS_OFFLINE_LIKE_CPP;
    }
    if subject_is_dnd {
        FRIEND_STATUS_DND_LIKE_CPP
    } else if subject_is_afk {
        FRIEND_STATUS_AFK_LIKE_CPP
    } else {
        let is_raf = (subject_recruiter_id != 0 && subject_recruiter_id == viewer_account_id)
            || (viewer_recruiter_id != 0 && viewer_recruiter_id == subject_account_id);
        if is_raf {
            FRIEND_STATUS_ONLINE_LIKE_CPP | FRIEND_STATUS_RAF_LIKE_CPP
        } else {
            FRIEND_STATUS_ONLINE_LIKE_CPP
        }
    }
}

/// Snapshot of the player whose friend status is being broadcast (`FRIEND_ONLINE` / `FRIEND_OFFLINE` / `FRIEND_REMOVED`).
#[derive(Clone, Debug)]
pub struct FriendBroadcastSubjectLikeCpp {
    pub guid: ObjectGuid,
    pub account_id: u32,
    pub recruiter_id: u32,
    pub race: u8,
    pub class_id: u32,
    pub level: i32,
    pub zone_id: i32,
    pub security: u8,
    pub is_gm_visible: bool,
    pub is_afk: bool,
    pub is_dnd: bool,
    pub virtual_realm_address: u32,
}

impl FriendBroadcastSubjectLikeCpp {
    /// Snapshot a connected player from `SessionCore` outside any map lock (`FRIEND_ONLINE` / `FRIEND_OFFLINE`).
    #[must_use]
    pub fn from_session_core_like_cpp(core: &SessionCore) -> Option<Self> {
        let guid = core.player_guid()?;
        let (race, class_id, level, zone_id, is_gm_visible, is_afk, is_dnd) = core
            .with_owned_player_like_cpp(|player| {
                (
                    player.race_like_cpp(),
                    u32::from(player.class_like_cpp()),
                    i32::from(player.level_like_cpp()),
                    player.gameplay_state().world_local.zone_id_like_cpp() as i32,
                    player.gameplay_state().gm_cheats.gm_visible,
                    player.has_player_flag(wow_world_core::session::PLAYER_FLAGS_AFK_LIKE_CPP),
                    player.has_player_flag(wow_world_core::session::PLAYER_FLAGS_DND_LIKE_CPP),
                )
            })
            .unwrap_or((0, 0, 0, 0, true, false, false));
        Some(Self {
            guid,
            account_id: core.account_id,
            recruiter_id: core.account_state.recruiter_id_like_cpp,
            race,
            class_id,
            level,
            zone_id,
            security: core.security,
            is_gm_visible,
            is_afk,
            is_dnd,
            virtual_realm_address: core.virtual_realm_address(),
        })
    }
}

/// C++ `SocialMgr::SendFriendStatus(player, result, friendGuid, /*broadcast=*/true)` +
/// `SocialMgr::BroadcastToFriendListers` (`SocialMgr.cpp:249-288`).
///
/// Queries listers via `SocialPersistencePortLikeCpp`, snapshots online recipients strictly
/// outside any lock via `online_who_players_from_core_like_cpp`, enforces `SOCIAL_FLAG_FRIEND`,
/// `RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS`, `RBAC_PERM_TWO_SIDE_WHO_LIST`, and `IsVisibleGloballyFor`,
/// and delivers `SMSG_FRIEND_STATUS` over `CONNECTION_TYPE_REALM`.
pub async fn broadcast_friend_status_like_cpp(
    core: &SessionCore,
    port: &dyn SocialPersistencePortLikeCpp,
    subject: FriendBroadcastSubjectLikeCpp,
    result: FriendsResult,
) -> usize {
    let friends_only = result != FriendsResult::Removed;
    let lister_counters: HashSet<i64> = port
        .load_friend_lister_guids_like_cpp(subject.guid.counter(), friends_only)
        .await
        .into_iter()
        .collect();
    if lister_counters.is_empty() {
        return 0;
    }

    let online = online_who_players_from_core_like_cpp(core);
    let account_guid = wow_account_guid_like_cpp(subject.account_id);
    let mut delivered = 0usize;

    for viewer in online {
        if viewer.guid == subject.guid || !lister_counters.contains(&viewer.guid.counter()) {
            continue;
        }
        if result == FriendsResult::Removed {
            let pkt = FriendStatusPkt {
                result: FriendsResult::Removed,
                guid: subject.guid,
                account_guid,
                virtual_realm_address: subject.virtual_realm_address,
                status: FRIEND_STATUS_OFFLINE_LIKE_CPP,
                area_id: 0,
                level: 0,
                class_id: 0,
                notes: String::new(),
            };
            if send_realm_packet_to_guids_from_core_like_cpp(core, &[viewer.guid], &pkt.to_bytes())
            {
                delivered += 1;
            }
            continue;
        }

        // C++ `SocialMgr::BroadcastToFriendListers` (`SocialMgr.cpp:278-285`).
        let status = compute_friend_online_status_like_cpp(
            subject.guid,
            subject.account_id,
            subject.recruiter_id,
            subject.race,
            subject.security,
            subject.is_gm_visible,
            subject.is_afk,
            subject.is_dnd,
            viewer.guid,
            viewer.account_id,
            viewer.recruiter_id,
            viewer.race,
            viewer.security,
            viewer.can_see_all_sec_levels_in_who,
            viewer.can_two_side_who_list,
        );
        if status == FRIEND_STATUS_OFFLINE_LIKE_CPP {
            continue;
        }

        let (pkt_status, area_id, level, class_id) = if result == FriendsResult::Offline {
            (FRIEND_STATUS_OFFLINE_LIKE_CPP, 0, 0, 0)
        } else {
            (status, subject.zone_id, subject.level, subject.class_id)
        };
        let pkt = FriendStatusPkt {
            result,
            guid: subject.guid,
            account_guid,
            virtual_realm_address: subject.virtual_realm_address,
            status: pkt_status,
            area_id,
            level,
            class_id,
            notes: String::new(),
        };
        if send_realm_packet_to_guids_from_core_like_cpp(core, &[viewer.guid], &pkt.to_bytes()) {
            delivered += 1;
        }
    }

    delivered
}
