// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide runtime bridge for `GameEventMgr` force-update wakeups, localized announcement
//! formatting/context, live delivery sink port (`SendWorldStateUpdate` & visibility refresh),
//! and GM `.event` command control (`GameEventMgr.cpp`, `cs_event.cpp`, `World.cpp`, Wave P2.225 / `#48`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock, Weak};

use wow_core::ObjectGuid;
use wow_data::TrinityStringStoreLikeCpp;

/// C++ `LANG_EVENTMESSAGE` (`Language.h:36`).
pub const LANG_EVENTMESSAGE_LIKE_CPP: u32 = 4;

const DEFAULT_EVENT_MESSAGE_TEMPLATE_LIKE_CPP: &str = "|cffff0000[Event Message]: %s|r";

static GAME_EVENT_FORCE_UPDATE_PENDING_LIKE_CPP: AtomicBool = AtomicBool::new(false);

/// C++ `World::ForceGameEventUpdate` (`World.cpp:2599`): signals the map update loop to
/// immediately run the `WUPDATE_EVENTS` cycle instead of waiting for the next scheduled timer.
pub fn request_force_game_event_update_like_cpp() {
    GAME_EVENT_FORCE_UPDATE_PENDING_LIKE_CPP.store(true, Ordering::Release);
}

/// Consume and clear a pending `ForceGameEventUpdate` wakeup.
#[must_use]
pub fn take_force_game_event_update_requested_like_cpp() -> bool {
    GAME_EVENT_FORCE_UPDATE_PENDING_LIKE_CPP.swap(false, Ordering::AcqRel)
}

/// Inspect whether a `ForceGameEventUpdate` wakeup is currently pending without clearing it.
#[must_use]
pub fn is_force_game_event_update_requested_like_cpp() -> bool {
    GAME_EVENT_FORCE_UPDATE_PENDING_LIKE_CPP.load(Ordering::Acquire)
}

/// Abstract live delivery sink implemented by `PlayerRegistry` so asynchronous game-event
/// workers (`HandleQuestComplete`, map-mutating spawns) can deliver updates without holding
/// direct `PlayerRegistry` handles across module boundaries.
pub trait GameEventLiveDeliverySinkLikeCpp: Send + Sync {
    fn fanout_world_state_updates_like_cpp(
        &self,
        updates: &[(i32, i32)],
        target_player: Option<ObjectGuid>,
    ) -> usize;

    fn notify_mutated_maps_visibility_like_cpp(&self, mutated_maps: &HashSet<(u16, u32)>) -> usize;
}

static GLOBAL_GAME_EVENT_DELIVERY_SINK_LIKE_CPP: OnceLock<
    RwLock<Option<Weak<dyn GameEventLiveDeliverySinkLikeCpp>>>,
> = OnceLock::new();

/// Install (or clear) the process-wide game-event live delivery sink.
pub fn install_global_game_event_delivery_sink_like_cpp(
    sink: Option<&Arc<dyn GameEventLiveDeliverySinkLikeCpp>>,
) {
    let cell = GLOBAL_GAME_EVENT_DELIVERY_SINK_LIKE_CPP.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = cell.write() {
        *guard = sink.map(Arc::downgrade);
    }
}

/// Deliver `GameEventMgr::SendWorldStateUpdate` (`SMSG_UPDATE_WORLD_STATE`) via the live sink.
pub fn fanout_global_game_event_world_state_updates_like_cpp(updates: &[(i32, i32)]) -> usize {
    if updates.is_empty() {
        return 0;
    }
    let sink = GLOBAL_GAME_EVENT_DELIVERY_SINK_LIKE_CPP
        .get()
        .and_then(|cell| cell.read().ok())
        .and_then(|guard| guard.as_ref().and_then(Weak::upgrade));
    sink.map_or(0, |s| s.fanout_world_state_updates_like_cpp(updates, None))
}

/// Notify mutated maps' in-world players to refresh visibility via the live sink.
pub fn notify_global_mutated_game_event_maps_visibility_like_cpp(
    mutated_maps: &HashSet<(u16, u32)>,
) -> usize {
    if mutated_maps.is_empty() {
        return 0;
    }
    let sink = GLOBAL_GAME_EVENT_DELIVERY_SINK_LIKE_CPP
        .get()
        .and_then(|cell| cell.read().ok())
        .and_then(|guard| guard.as_ref().and_then(Weak::upgrade));
    sink.map_or(0, |s| {
        s.notify_mutated_maps_visibility_like_cpp(mutated_maps)
    })
}

#[derive(Clone, Default)]
pub struct GameEventAnnouncementContextLikeCpp {
    pub trinity_string_store: Option<Arc<TrinityStringStoreLikeCpp>>,
    pub virtual_realm: u32,
}

static GLOBAL_GAME_EVENT_ANNOUNCE_CTX_LIKE_CPP: OnceLock<
    RwLock<GameEventAnnouncementContextLikeCpp>,
> = OnceLock::new();

/// Install the process-wide `trinity_string` store and `virtual_realm` used by
/// `GameEventMgr::AnnounceEvent` (`LANG_EVENTMESSAGE = 4`).
pub fn install_global_game_event_announcement_context_like_cpp(
    trinity_string_store: Option<Arc<TrinityStringStoreLikeCpp>>,
    virtual_realm: u32,
) {
    let cell = GLOBAL_GAME_EVENT_ANNOUNCE_CTX_LIKE_CPP
        .get_or_init(|| RwLock::new(GameEventAnnouncementContextLikeCpp::default()));
    if let Ok(mut guard) = cell.write() {
        *guard = GameEventAnnouncementContextLikeCpp {
            trinity_string_store,
            virtual_realm,
        };
    }
}

/// Read the currently installed game-event announcement context.
#[must_use]
pub fn global_game_event_announcement_context_like_cpp() -> GameEventAnnouncementContextLikeCpp {
    GLOBAL_GAME_EVENT_ANNOUNCE_CTX_LIKE_CPP
        .get()
        .and_then(|cell| cell.read().ok())
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

/// Delivery metrics returned by `PlayerRegistry::fanout_localized_game_event_announcement_like_cpp`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GameEventAnnouncementDeliverySummaryLikeCpp {
    pub lines: usize,
    pub registry_missing: usize,
    pub not_in_world_skipped: usize,
    pub send_attempted: usize,
    pub send_queued: usize,
    pub send_failed: usize,
}

/// Format localized C++ `LANG_EVENTMESSAGE` (`4`) announcement lines for a recipient locale,
/// falling back to the canonical `enUS` template when no `trinity_string` store or row exists.
#[must_use]
pub fn format_localized_event_message_lines_like_cpp(
    trinity_strings: Option<&TrinityStringStoreLikeCpp>,
    locale: &str,
    description: &str,
) -> Vec<String> {
    let raw_template = trinity_strings
        .map(|store| store.get_like_cpp(LANG_EVENTMESSAGE_LIKE_CPP, locale))
        .filter(|t| !t.is_empty() && *t != "<error>")
        .unwrap_or(DEFAULT_EVENT_MESSAGE_TEMPLATE_LIKE_CPP);
    let formatted = if raw_template.contains("%s") {
        raw_template.replacen("%s", description, 1)
    } else if raw_template.contains("{}") {
        raw_template.replacen("{}", description, 1)
    } else {
        format!("{raw_template} {description}")
    };
    formatted
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Read-only snapshot of one game event for `.event info` (`cs_event.cpp:HandleEventInfoCommand`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameEventInfoSnapshotLikeCpp {
    pub event_id: u16,
    pub description: String,
    pub is_active: bool,
    pub start_unix: u64,
    pub end_unix: u64,
    pub occurence_minutes: u64,
    pub length_minutes: u64,
    pub next_check_secs: Option<u64>,
    pub holiday_id: u32,
    pub announce: u8,
}

/// Result of manual GM `.event start` / `.event stop` control (`cs_event.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameEventControlResultLikeCpp {
    NotFound { event_id: u16 },
    AlreadyActive { event_id: u16 },
    NotActive { event_id: u16 },
    Started { event_id: u16, description: String },
    Stopped { event_id: u16, description: String },
    Unavailable,
}

/// Live `game_event_npc_vendor` item overlay record exposed through
/// [`GameEventRuntimeControlPortLikeCpp`] (`GameEventMgr::UpdateEventNPCVendor`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameEventActiveVendorItemLikeCpp {
    pub item: u32,
    pub maxcount: u32,
    pub incrtime: u32,
    pub extended_cost: u32,
    pub vendor_type: u8,
    pub player_condition_id: u32,
    pub ignore_filtering: bool,
}

/// Runtime control & world-state inspection port installed by `world-server` (or tests).
pub trait GameEventRuntimeControlPortLikeCpp: Send + Sync {
    fn active_events_like_cpp(&self) -> Vec<(u16, String)>;
    fn event_info_like_cpp(
        &self,
        event_id: u16,
        now_unix_secs: u64,
    ) -> Option<GameEventInfoSnapshotLikeCpp>;
    fn start_event_like_cpp(
        &self,
        event_id: u16,
        now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp;
    fn stop_event_like_cpp(
        &self,
        event_id: u16,
        now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp;
    fn active_world_state_updates_like_cpp(&self) -> Vec<(i32, i32)>;
    fn world_state_updates_for_event_like_cpp(&self, event_id: u16) -> Vec<(i32, i32)>;

    /// Active game event IDs for `ConditionType::ActiveEvent` (`ConditionMgr.cpp:240`).
    fn active_event_ids_like_cpp(&self) -> Vec<u32> {
        self.active_events_like_cpp()
            .into_iter()
            .map(|(event_id, _)| u32::from(event_id))
            .collect()
    }

    /// Active `game_event_npc_vendor` overlay items for a creature `entry`.
    fn active_npc_vendor_items_like_cpp(
        &self,
        _creature_entry: u32,
    ) -> Vec<GameEventActiveVendorItemLikeCpp> {
        Vec::new()
    }

    /// Active `game_event_{creature,gameobject}_quest` starter quest IDs for a giver entry.
    fn active_quest_ids_for_giver_like_cpp(
        &self,
        _is_gameobject: bool,
        _giver_entry: u32,
    ) -> Vec<u32> {
        Vec::new()
    }
}

static GLOBAL_GAME_EVENT_CONTROL_PORT_LIKE_CPP: OnceLock<
    RwLock<Option<Arc<dyn GameEventRuntimeControlPortLikeCpp>>>,
> = OnceLock::new();

/// Install or clear the process-wide `GameEventRuntimeControlPortLikeCpp`.
pub fn install_global_game_event_control_port_like_cpp(
    port: Option<Arc<dyn GameEventRuntimeControlPortLikeCpp>>,
) {
    let cell = GLOBAL_GAME_EVENT_CONTROL_PORT_LIKE_CPP.get_or_init(|| RwLock::new(None));
    if let Ok(mut guard) = cell.write() {
        *guard = port;
    }
}

/// Read the currently installed `GameEventRuntimeControlPortLikeCpp`, if any.
#[must_use]
pub fn global_game_event_control_port_like_cpp()
-> Option<Arc<dyn GameEventRuntimeControlPortLikeCpp>> {
    GLOBAL_GAME_EVENT_CONTROL_PORT_LIKE_CPP
        .get()
        .and_then(|cell| cell.read().ok())
        .and_then(|guard| guard.as_ref().map(Arc::clone))
}
