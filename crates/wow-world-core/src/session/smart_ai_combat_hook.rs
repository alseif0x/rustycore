// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Process-wide function-pointer bridge allowing `wow-world-application`,
//! `wow-world-spell`, and `wow-world-entities` to invoke live C++ SmartAI
//! combat callbacks owned by `wow-world-creature` without adding crate edges
//! or enlarging the `WorldSession` trait impl surface:
//! - `SmartAI::SpellHit` / `SmartGameObjectAI::SpellHit` (`SMART_EVENT_SPELLHIT = 8`)
//! - `SmartAI::SpellHitTarget` (`SMART_EVENT_SPELLHIT_TARGET = 31`)
//! - `SmartAI::HealReceived` (`SMART_EVENT_RECEIVE_HEAL = 53`)
//! - `SmartAI::KilledUnit` (`SMART_EVENT_KILL = 5`)

use std::sync::OnceLock;

use wow_core::ObjectGuid;

use super::SessionCore;

/// One live SmartAI combat callback event dispatched from a session handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmartCombatHookEventLikeCpp {
    /// C++ `SmartAI::SpellHit` / `SmartGameObjectAI::SpellHit` (`SMART_EVENT_SPELLHIT = 8`).
    SpellHit {
        target_guid: ObjectGuid,
        caster_guid: Option<ObjectGuid>,
        spell_id: u32,
        school_mask: u32,
    },
    /// C++ `SmartAI::SpellHitTarget` (`SMART_EVENT_SPELLHIT_TARGET = 31`).
    SpellHitTarget {
        caster_guid: ObjectGuid,
        target_guid: ObjectGuid,
        spell_id: u32,
        school_mask: u32,
    },
    /// C++ `SmartAI::HealReceived` (`SMART_EVENT_RECEIVE_HEAL = 53`).
    ReceiveHeal {
        target_guid: ObjectGuid,
        healer_guid: Option<ObjectGuid>,
        heal_amount: u32,
    },
    /// C++ `SmartAI::KilledUnit` (`SMART_EVENT_KILL = 5`).
    Kill {
        killer_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        victim_is_player: bool,
        victim_entry: u32,
    },
    /// C++ `SmartAI::DamageDealt` (`SMART_EVENT_DAMAGED_TARGET = 33`).
    DamagedTarget {
        attacker_guid: ObjectGuid,
        victim_guid: ObjectGuid,
        damage: u32,
    },
    /// C++ `SmartAI::OnSpellStart` (`85`), `OnSpellCast` (`83`), `OnSpellFailed` (`84`).
    SpellLifecycle {
        caster_guid: ObjectGuid,
        spell_id: u32,
        /// `0` = Start (`85`), `1` = Cast (`83`), `2` = Failed (`84`).
        kind: u8,
    },
    /// C++ `SmartTrigger::OnTrigger` (`SMART_SCRIPT_TYPE_AREATRIGGER = 2`,
    /// `SMART_EVENT_AREATRIGGER_ONTRIGGER = 46`).
    AreaTrigger {
        trigger_id: u32,
        player_guid: ObjectGuid,
    },
    /// C++ `SmartGameObjectAI::OnLootStateChanged` (`SMART_EVENT_GO_LOOT_STATE_CHANGED = 70`).
    GoLootStateChanged {
        go_guid: ObjectGuid,
        loot_state: u32,
        unit_guid: Option<ObjectGuid>,
    },
    /// C++ `SmartGameObjectAI::EventInform` (`SMART_EVENT_GO_EVENT_INFORM = 71`).
    GoEventInform {
        go_guid: ObjectGuid,
        event_id: u32,
    },
}

/// Process-installed SmartAI combat callback dispatcher.
pub type CombatSmartAiDispatchHookLikeCpp = fn(&SessionCore, SmartCombatHookEventLikeCpp);

static COMBAT_SMART_AI_HOOK: OnceLock<CombatSmartAiDispatchHookLikeCpp> = OnceLock::new();

/// Install the process-wide SmartAI combat callback dispatcher once at startup.
pub fn register_combat_smart_ai_dispatch_hook_like_cpp(hook: CombatSmartAiDispatchHookLikeCpp) {
    let _ = COMBAT_SMART_AI_HOOK.set(hook);
}

/// Returns `true` when the live world-loop SmartAI / canonical entity tick runtime
/// has registered its process-wide dispatch hook.
pub fn has_combat_smart_ai_dispatch_hook_like_cpp() -> bool {
    COMBAT_SMART_AI_HOOK.get().is_some()
}

/// Dispatch one live SmartAI combat callback if the creature SmartAI dispatcher
/// is registered. Caller MUST NOT hold `MapManager`.
pub fn dispatch_combat_smart_ai_hook_like_cpp(
    core: &SessionCore,
    event: SmartCombatHookEventLikeCpp,
) {
    if let Some(hook) = COMBAT_SMART_AI_HOOK.get() {
        hook(core, event);
    }
}
