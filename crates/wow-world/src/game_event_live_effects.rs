// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Re-exported live `GameEventMgr` formatting and delivery sink helpers owned by
//! `wow-world-core::game_event_runtime_bridge` (Wave P2.225 / `#48`).

pub use wow_world_core::game_event_runtime_bridge::{
    GameEventAnnouncementDeliverySummaryLikeCpp, GameEventLiveDeliverySinkLikeCpp,
    fanout_global_game_event_world_state_updates_like_cpp,
    format_localized_event_message_lines_like_cpp,
    install_global_game_event_delivery_sink_like_cpp,
    notify_global_mutated_game_event_maps_visibility_like_cpp,
};
