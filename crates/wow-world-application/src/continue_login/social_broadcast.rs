// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Post-login online persistence mark, live `SocialMgr::SendFriendStatus(FRIEND_ONLINE)`
//! fan-out (`CharacterHandler.cpp:1224`), and `OnPlayerLogin` hook dispatch
//! (`CharacterHandler.cpp:1390`, Wave P2.219 / `#48`).

use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_packet::packets::social::FriendsResult;
use wow_persistence::PlayerLifecyclePortLikeCpp;
use wow_world_social::{
    FriendBroadcastSubjectLikeCpp, broadcast_friend_status_like_cpp,
    hydrate_player_social_ignores_on_login_like_cpp,
};

use super::{ContinueLoginHostLikeCpp, PlayerLoginHookEventLikeCpp};

/// Mark the character online in DB, broadcast `SMSG_FRIEND_STATUS(FRIEND_ONLINE)`
/// over `CONNECTION_TYPE_REALM` to eligible online friend listers outside locks,
/// and fire the `OnPlayerLogin` module hook.
pub(super) async fn complete_login_online_broadcast_and_hook_like_cpp<
    H: ContinueLoginHostLikeCpp,
>(
    host: &mut H,
    player_lifecycle_port: &Arc<dyn PlayerLifecyclePortLikeCpp>,
    guid: ObjectGuid,
    first_login: bool,
) {
    let _ = player_lifecycle_port
        .mark_player_online_like_cpp(wow_persistence::PlayerOnlineMarkRequestLikeCpp {
            player_guid: guid.counter() as u32,
        })
        .await;

    // C++ `SocialMgr::LoadFromDB` (`CharacterHandler.cpp:1049`) &
    // `sSocialMgr->SendFriendStatus(pCurrChar, FRIEND_ONLINE, pCurrChar->GetGUID(), true)` (`:1224`).
    let social_port = {
        let (state, _) = host.split_lifecycle_ref();
        state.social_persistence_port_like_cpp()
    };
    if let Some(port) = social_port {
        let _ =
            hydrate_player_social_ignores_on_login_like_cpp(host.core(), port.as_ref(), guid).await;
        if let Some(subject) =
            FriendBroadcastSubjectLikeCpp::from_session_core_like_cpp(host.core())
        {
            let _ = broadcast_friend_status_like_cpp(
                host.core(),
                port.as_ref(),
                subject,
                FriendsResult::Online,
            )
            .await;
        }
    }

    // C++ `sScriptMgr->OnPlayerLogin(pCurrChar, firstLogin)` (`CharacterHandler.cpp:1390`).
    if host.player_login_hook_wanted_like_cpp() {
        let login_hook_event = {
            let (_, hub) = host.split_lifecycle_ref();
            PlayerLoginHookEventLikeCpp::from_hub_like_cpp(hub, first_login)
        };
        if let Some(event) = login_hook_event {
            host.player_login_hook_like_cpp(&event);
        }
    }
}
