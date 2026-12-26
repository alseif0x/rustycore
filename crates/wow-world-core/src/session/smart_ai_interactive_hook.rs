// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide function-pointer bridges allowing `wow-world-character`,
//! `wow-world-quest`, `wow-world-entities`, and `wow-world-social` to invoke
//! live C++ `SmartAI`/`SmartGameObjectAI` `OnGossipHello`, `OnReportUse`,
//! `OnGossipSelect`, and `ReceiveEmote` (`SmartAI.cpp:635-638, 747-759,
//! 1017-1030, 1050-1055`, `SMART_EVENT_GOSSIP_HELLO = 64`,
//! `SMART_EVENT_GOSSIP_SELECT = 62`, `SMART_EVENT_RECEIVE_EMOTE = 22`)
//! owned by `wow-world-creature` without adding crate edges or enlarging the
//! `WorldSession` trait impl surface.

use std::sync::OnceLock;

use wow_core::ObjectGuid;

use super::SessionCore;

/// Structured gossip-control outcome returned from a live SmartAI
/// `OnGossipHello` / `OnReportUse` / `OnGossipSelect` dispatch.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SmartGossipHookOutcomeLikeCpp {
    /// C++ `SmartAI::_gossipReturn` / `SmartGameObjectAI::_gossipReturn`:
    /// `true` iff `SMART_ACTION_SEND_GOSSIP_MENU` (`98`) executed
    /// (`SmartScript.cpp:1935-1938`).
    pub gossip_return: bool,
    /// Last `SMART_ACTION_SEND_GOSSIP_MENU (gossip_menu_id, gossip_npc_text_id)`
    /// emitted targeting the invoking player (`SmartScript.cpp:1940-1955`).
    pub send_gossip_menu: Option<(u32, u32)>,
    /// `true` iff `SMART_ACTION_CLOSE_GOSSIP` (`72`) executed targeting the
    /// invoking player (`SmartScript.cpp:1516-1522`). Does NOT set
    /// `gossip_return`.
    pub close_gossip: bool,
}

/// Process-installed `OnGossipHello` / `OnReportUse` SmartAI dispatcher
/// (`(core, source_guid, report_use) -> SmartGossipHookOutcomeLikeCpp`).
pub type GossipHelloSmartAiDispatchHookLikeCpp =
    fn(&SessionCore, ObjectGuid, bool) -> SmartGossipHookOutcomeLikeCpp;

/// Process-installed `OnGossipSelect` SmartAI dispatcher
/// (`(core, source_guid, menu_id, order_index) -> SmartGossipHookOutcomeLikeCpp`).
pub type GossipSelectSmartAiDispatchHookLikeCpp =
    fn(&SessionCore, ObjectGuid, u32, u32) -> SmartGossipHookOutcomeLikeCpp;

/// Process-installed `ReceiveEmote` SmartAI dispatcher
/// (`(core, target_creature_guid, text_emote_id)`).
pub type ReceiveEmoteSmartAiDispatchHookLikeCpp = fn(&SessionCore, ObjectGuid, u32);

/// Process-installed `PassengerBoarded` SmartAI dispatcher
/// (`(core, vehicle_creature_guid, passenger_guid, seat_id, apply)`, `SmartAI.cpp:665-668`).
pub type PassengerBoardedSmartAiDispatchHookLikeCpp =
    fn(&SessionCore, ObjectGuid, ObjectGuid, i8, bool);

/// Process-installed battleground flag-drop dispatcher (`(core, player_guid) -> dropped`,
/// `Vehicle.cpp:850-851`).
pub type BgFlagDropHookLikeCpp = fn(&SessionCore, ObjectGuid) -> bool;

static GOSSIP_HELLO_SMART_AI_HOOK: OnceLock<GossipHelloSmartAiDispatchHookLikeCpp> =
    OnceLock::new();
static GOSSIP_SELECT_SMART_AI_HOOK: OnceLock<GossipSelectSmartAiDispatchHookLikeCpp> =
    OnceLock::new();
static RECEIVE_EMOTE_SMART_AI_HOOK: OnceLock<ReceiveEmoteSmartAiDispatchHookLikeCpp> =
    OnceLock::new();
static PASSENGER_BOARDED_SMART_AI_HOOK: OnceLock<PassengerBoardedSmartAiDispatchHookLikeCpp> =
    OnceLock::new();
static BG_FLAG_DROP_HOOK: OnceLock<BgFlagDropHookLikeCpp> = OnceLock::new();

/// Install the process-wide `OnGossipHello` / `OnReportUse` SmartAI dispatcher once at startup.
pub fn register_gossip_hello_smart_ai_dispatch_hook_like_cpp(
    hook: GossipHelloSmartAiDispatchHookLikeCpp,
) {
    let _ = GOSSIP_HELLO_SMART_AI_HOOK.set(hook);
}

/// Install the process-wide `OnGossipSelect` SmartAI dispatcher once at startup.
pub fn register_gossip_select_smart_ai_dispatch_hook_like_cpp(
    hook: GossipSelectSmartAiDispatchHookLikeCpp,
) {
    let _ = GOSSIP_SELECT_SMART_AI_HOOK.set(hook);
}

/// Install the process-wide `ReceiveEmote` SmartAI dispatcher once at startup.
pub fn register_receive_emote_smart_ai_dispatch_hook_like_cpp(
    hook: ReceiveEmoteSmartAiDispatchHookLikeCpp,
) {
    let _ = RECEIVE_EMOTE_SMART_AI_HOOK.set(hook);
}

/// Install the process-wide `PassengerBoarded` SmartAI dispatcher once at startup.
pub fn register_passenger_boarded_smart_ai_dispatch_hook_like_cpp(
    hook: PassengerBoardedSmartAiDispatchHookLikeCpp,
) {
    let _ = PASSENGER_BOARDED_SMART_AI_HOOK.set(hook);
}

/// Install the process-wide battleground flag-drop dispatcher once at startup.
pub fn register_bg_flag_drop_hook_like_cpp(hook: BgFlagDropHookLikeCpp) {
    let _ = BG_FLAG_DROP_HOOK.set(hook);
}

/// Dispatch live `SmartAI::OnGossipHello` / `SmartGameObjectAI::OnGossipHello`
/// (`report_use == false`) or `SmartGameObjectAI::OnReportUse` (`report_use == true`).
pub fn dispatch_gossip_hello_smart_ai_hook_like_cpp(
    core: &SessionCore,
    source_guid: ObjectGuid,
    report_use: bool,
) -> SmartGossipHookOutcomeLikeCpp {
    GOSSIP_HELLO_SMART_AI_HOOK
        .get()
        .map(|hook| hook(core, source_guid, report_use))
        .unwrap_or_default()
}

/// Dispatch live `SmartAI::OnGossipSelect` / `SmartGameObjectAI::OnGossipSelect`
/// with `(menu_id, gossip_list_id / OrderIndex)`.
pub fn dispatch_gossip_select_smart_ai_hook_like_cpp(
    core: &SessionCore,
    source_guid: ObjectGuid,
    menu_id: u32,
    order_index: u32,
) -> SmartGossipHookOutcomeLikeCpp {
    GOSSIP_SELECT_SMART_AI_HOOK
        .get()
        .map(|hook| hook(core, source_guid, menu_id, order_index))
        .unwrap_or_default()
}

/// Dispatch live `SmartAI::ReceiveEmote(player, text_emote_id)` when `target_guid`
/// is a canonical creature on the player's current map.
pub fn dispatch_receive_emote_smart_ai_hook_like_cpp(
    core: &SessionCore,
    target_guid: ObjectGuid,
    text_emote_id: u32,
) {
    if let Some(hook) = RECEIVE_EMOTE_SMART_AI_HOOK.get() {
        hook(core, target_guid, text_emote_id);
    }
}

/// Dispatch live `SmartAI::PassengerBoarded(passenger, seat_id, apply)` (`27` / `28`)
/// when `vehicle_guid` is a canonical creature on the current map.
pub fn dispatch_passenger_boarded_smart_ai_hook_like_cpp(
    core: &SessionCore,
    vehicle_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
    seat_id: i8,
    apply: bool,
) {
    if let Some(hook) = PASSENGER_BOARDED_SMART_AI_HOOK.get() {
        hook(core, vehicle_guid, passenger_guid, seat_id, apply);
    }
}

/// Drop any carried battleground flag for `player_guid` (`Vehicle.cpp:850-851`).
#[must_use]
pub fn dispatch_bg_flag_drop_hook_like_cpp(core: &SessionCore, player_guid: ObjectGuid) -> bool {
    BG_FLAG_DROP_HOOK
        .get()
        .is_some_and(|hook| hook(core, player_guid))
}
