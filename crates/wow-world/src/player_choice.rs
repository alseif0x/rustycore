// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.145 free-function `WorldSession` entry points for live
//! `PlayerChoice` catalog installation, `Player::SendPlayerChoice`
//! (`SMSG_DISPLAY_PLAYER_CHOICE = 0x2FFC`, `CONNECTION_TYPE_REALM`), and
//! `WorldSession::HandlePlayerChoiceResponse` (`QuestHandler.cpp:790-849`).
//!
//! Kept as free functions outside `impl WorldSession` to preserve the
//! `session_method_index` bound and keep `WorldSession` thin.

use std::sync::Arc;

use wow_core::{ObjectGuid, ObjectGuidGenerator};
use wow_data::PlayerChoiceStoreLikeCpp;
use wow_packet::packets::player_choice::ChoiceResponse;
use wow_world_core::session::{
    SessionHubHostLikeCpp, global_player_choice_registry_like_cpp,
    send_player_choice_for_hub_like_cpp,
};
use wow_world_quest::{
    PlayerChoiceResponseOutcomeLikeCpp, apply_player_choice_response_post_xp_like_cpp,
    apply_player_choice_response_pre_xp_like_cpp,
};

use crate::session::WorldSession;

/// Install the startup-loaded `PlayerChoiceStoreLikeCpp` into the process-wide
/// `PlayerChoiceRegistryLikeCpp` (`world-server` bootstrap).
pub fn install_global_player_choice_store_like_cpp(store: Arc<PlayerChoiceStoreLikeCpp>) {
    global_player_choice_registry_like_cpp().set_player_choice_store_like_cpp(Some(store));
}

/// Install an immutable per-session `PlayerChoiceStoreLikeCpp` override (used by tests
/// or scoped fixtures; production falls back to the process-wide startup store).
pub fn install_player_choice_store_like_cpp(
    session: &mut WorldSession,
    store: Arc<PlayerChoiceStoreLikeCpp>,
) {
    session.catalogs.player_choice_store = Some(store);
}

/// C++ `Player::SendPlayerChoice(sender, choiceId)` (`Player.cpp:28124-28248`) for `session`.
pub fn send_player_choice_for_session_like_cpp(
    session: &WorldSession,
    sender_guid: ObjectGuid,
    choice_id: i32,
) -> bool {
    let target_guid = session.core.player_guid().unwrap_or(ObjectGuid::EMPTY);
    send_player_choice_for_hub_like_cpp(session.hub_ref(), sender_guid, target_guid, choice_id)
}

/// C++ `WorldSession::HandlePlayerChoiceResponse` (`QuestHandler.cpp:790-849`) executed
/// in exact C++ order: pre-XP validation, script callback, Title/Package/Skill/Honor/Money,
/// canonical `GiveXP`, then Reward Items/Currency/Faction.
///
/// Note: `CMSG_CHOICE_RESPONSE` is `0xBADD` in C++ 3.4.3 `Opcodes.h:751`; this entry point
/// executes the complete verified runtime so a future target-build opcode capture only needs
/// a one-line handler registration entry.
pub async fn handle_player_choice_response_for_session_like_cpp(
    session: &mut WorldSession,
    item_guid_generator: &ObjectGuidGenerator,
    response: &ChoiceResponse,
) -> PlayerChoiceResponseOutcomeLikeCpp {
    let stage = {
        let mut hub = session.hub_mut();
        match apply_player_choice_response_pre_xp_like_cpp(&mut hub, item_guid_generator, response)
        {
            Ok(stage) => stage,
            Err(outcome) => return outcome,
        }
    };

    let xp_granted = if stage.xp_to_grant > 0 {
        session
            .give_xp(stage.xp_to_grant, ObjectGuid::EMPTY, 0.0)
            .await;
        true
    } else {
        false
    };

    let mut hub = session.hub_mut();
    apply_player_choice_response_post_xp_like_cpp(&mut hub, item_guid_generator, stage, xp_granted)
}
