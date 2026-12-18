// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Scene, conversation, and WoW Token market-price handlers (Part-2 Wave P2.6c / #48):
//! - `CMSG_SCENE_PLAYBACK_COMPLETE` (`SceneHandler.cpp:31-36`)
//! - `CMSG_SCENE_PLAYBACK_CANCELED` (`SceneHandler.cpp:38-43`)
//! - `CMSG_SCENE_TRIGGER_EVENT` (`SceneHandler.cpp:24-29`)
//! - `CMSG_CONVERSATION_LINE_STARTED` (`MiscHandler.cpp:1162-1170`)
//! - `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE` (`TokenHandler.cpp:32-43`)

use tracing::{debug, warn};
use wow_packet::packets::world_services::{
    CancelScene, CommerceTokenGetMarketPrice, CommerceTokenGetMarketPriceResponse,
    ConversationLineStarted, ScenePlaybackCanceled, ScenePlaybackComplete, SceneTriggerEvent,
};
use wow_packet::{ClientPacket, WorldPacket};

use crate::data_service_handlers::DataServiceHandlerCxLikeCpp;

/// C++ `TokenHandler.cpp:37` default market price (30,000g in copper) and `TOKEN_RESULT_SUCCESS = 0`.
const DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP: u64 = 300_000_000;
const TOKEN_RESULT_SUCCESS_LIKE_CPP: u32 = 0;

impl<'a> DataServiceHandlerCxLikeCpp<'a> {
    /// `CMSG_SCENE_PLAYBACK_COMPLETE` (`0x321F`, `SceneHandler.cpp:31-36`, `SceneMgr.cpp:142-161`).
    /// Note: `RemoveAurasDueToSceneId` and `SceneScript`/`SMART_EVENT_SCENE_COMPLETE` remain deferred.
    pub async fn handle_scene_playback_complete(&mut self, mut pkt: WorldPacket) {
        match ScenePlaybackComplete::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    "HandleScenePlaybackComplete"
                );
                let outcome = self
                    .hub
                    .shared()
                    .core
                    .with_owned_player_mut_like_cpp(|player| {
                        player
                            .gameplay_state_mut()
                            .scenes
                            .complete_like_cpp(req.scene_instance_id)
                    })
                    .flatten();
                if outcome.is_some_and(|o| o.send_cancel_scene) {
                    self.publication_like_cpp().send_packet(&CancelScene {
                        scene_instance_id: req.scene_instance_id as i32,
                    });
                }
            }
            Err(error) => warn!("ScenePlaybackComplete parse failed: {error}"),
        }
    }

    /// `CMSG_SCENE_PLAYBACK_CANCELED` (`0x3220`, `SceneHandler.cpp:38-43`, `SceneMgr.cpp:117-140`).
    /// Note: `RemoveAurasDueToSceneId` and `SceneScript`/`SMART_EVENT_SCENE_CANCEL` remain deferred.
    pub async fn handle_scene_playback_canceled(&mut self, mut pkt: WorldPacket) {
        match ScenePlaybackCanceled::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    "HandleScenePlaybackCanceled"
                );
                let outcome = self
                    .hub
                    .shared()
                    .core
                    .with_owned_player_mut_like_cpp(|player| {
                        player
                            .gameplay_state_mut()
                            .scenes
                            .cancel_like_cpp(req.scene_instance_id)
                    })
                    .flatten();
                if outcome.is_some_and(|o| o.send_cancel_scene) {
                    self.publication_like_cpp().send_packet(&CancelScene {
                        scene_instance_id: req.scene_instance_id as i32,
                    });
                }
            }
            Err(error) => warn!("ScenePlaybackCanceled parse failed: {error}"),
        }
    }

    /// `CMSG_SCENE_TRIGGER_EVENT` (`0x3221`, `SceneHandler.cpp:24-29`).
    pub async fn handle_scene_trigger_event(&mut self, mut pkt: WorldPacket) {
        match SceneTriggerEvent::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    scene_instance_id = req.scene_instance_id,
                    event = %req.event,
                    "HandleSceneTriggerEvent"
                );
            }
            Err(error) => warn!("SceneTriggerEvent parse failed: {error}"),
        }
    }

    /// `CMSG_CONVERSATION_LINE_STARTED` (`0x3546`, `MiscHandler.cpp:1162-1170`).
    pub async fn handle_conversation_line_started(&mut self, mut pkt: WorldPacket) {
        match ConversationLineStarted::read(&mut pkt) {
            Ok(req) => {
                debug!(
                    account = self.hub.shared().core.account_id,
                    conversation = %req.conversation_guid,
                    line_id = req.line_id,
                    "HandleConversationLineStarted"
                );
            }
            Err(error) => warn!("ConversationLineStarted parse failed: {error}"),
        }
    }

    /// `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE` (`0x36ED`, `TokenHandler.cpp:32-43`).
    pub async fn handle_commerce_token_get_market_price(&mut self, mut pkt: WorldPacket) {
        let req = match CommerceTokenGetMarketPrice::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!("CommerceTokenGetMarketPrice parse failed: {error}");
                return;
            }
        };
        self.publication_like_cpp()
            .send_packet(&CommerceTokenGetMarketPriceResponse {
                current_market_price: DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP,
                unk_int: req.unk_int,
                result: TOKEN_RESULT_SUCCESS_LIKE_CPP,
                auction_duration: 0,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_market_price_constants_match_cpp() {
        assert_eq!(DEFAULT_TOKEN_MARKET_PRICE_LIKE_CPP, 300_000_000);
        assert_eq!(TOKEN_RESULT_SUCCESS_LIKE_CPP, 0);
    }
}
