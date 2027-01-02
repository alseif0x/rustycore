// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Public source API for trusted Rust modules compiled into the server.
//!
//! Source API 1 (#228) carried one vertical, `player.login ->
//! SendSystemMessageSelf`. It mirrors C++ `ScriptMgr::OnPlayerLogin`
//! (`ScriptMgr.cpp:2052-2055`), invoked after a completed login
//! (`CharacterHandler.cpp:1452`), against the `PlayerScript` hook shape
//! (`ScriptMgr.h:764`).
//!
//! Source API 2 (#1445) keeps that contract unchanged and adds the registry by
//! capability: a module registers a [`ModuleHooks`] set with one entry per
//! hook family it implements, modelled on AzerothCore's script classes
//! (`src/server/game/Scripting/ScriptDefines/*.h`). Dispatch stays in
//! `ModuleId` order, validates each batch as a whole, and isolates a panicking
//! callback by disabling its module for the rest of the process.
//!
//! What a module receives is an immutable snapshot; what it returns is a
//! validated batch of typed effects. It never sees a `WorldSession`, a
//! `Player`, a `Map`, a database pool, a packet writer or a raw pointer, and
//! this crate depends on no runtime, transport, storage or protocol crate.
//!
//! Nothing here promises a stable native ABI or hot reload. Modules are
//! compiled in, the types are expected to evolve, and official internal
//! scripts keep their own separate dispatch.

mod chat;
mod config;
mod creature;
mod decision;
mod effect;
mod encounter;
mod hook;
mod player;
mod policy;
mod registry;
mod runtime;
mod state;
mod world;

pub use chat::{ChatKind, ChatMessageSnapshot, ChatModule, ChatOutcome};
pub use config::{ModuleConfig, ModuleConfigError, ModuleConfigValue};
pub use creature::{
    CreatureAddedToWorldSnapshot, CreatureDiedSnapshot, CreatureLocation, CreatureModule,
};
pub use decision::ChatDecision;
pub use effect::{
    EffectBatch, HookOutcome, MAX_SYSTEM_MESSAGE_BYTES, ModuleEffectError, NotificationEffect,
    PlayerLoginEffect, PlayerLoginEffects, ScopedEffects, is_valid_system_message_text,
};
pub use encounter::{
    EncounterActionError, EncounterCommittedEffect, EncounterHost, EncounterId,
    EncounterStepContext, EncounterTimerId, MAX_ENCOUNTER_ACTIONS_PER_STEP,
    MAX_ENCOUNTER_REENTRY_DEPTH, ScheduledEncounterTimer,
};
pub use hook::{PlayerLoginModule, PlayerLoginSnapshot};
pub use player::{
    CreatureKillSnapshot, ItemEquippedSnapshot, LogoutReason, LootItemSnapshot, LootMoneySnapshot,
    PlayerHook, PlayerLevelChangedSnapshot, PlayerLogoutSnapshot, PlayerModule,
    PlayerMoneyChangedSnapshot, QuestAcceptedSnapshot, QuestRewardedSnapshot, SpellCastSnapshot,
};
pub use policy::{
    MAX_XP_FLAT_BONUS, MAX_XP_MULTIPLIER_PERCENT, MIN_XP_FLAT_BONUS, XpGainSnapshot, XpGainSource,
    XpPolicyConflict, XpPolicyContribution, XpPolicyModule, XpPolicyResolution, XpPolicyTraceEntry,
};
pub use registry::{
    HookFamily, ModuleDescriptor, ModuleHooks, ModuleId, ModuleRegistrationError, ModuleRegistry,
    ModuleVersion, module_callback_in_progress,
};
pub use runtime::ModuleRuntimeHost;
pub use state::{
    ExecutorKind, IncarnationStamp, MAX_MODULE_STATE_KEYS, MAX_STATE_VALUE_BYTES, ModuleStateError,
    ModuleStateStore, RewardAdmission, RewardReceiptKey, RewardReceiptLedger, RewardReceiptStatus,
    StateFormatVersion, StateKey, StateLifecycleEvent, StatePortabilityError, StateRevision,
    StateScope, StateValue, validate_state_portability,
};
pub use world::{
    ConfigLoadedSnapshot, WorldEffect, WorldEffects, WorldModule, WorldShutdownSnapshot,
    WorldStartupSnapshot, WorldUpdateSnapshot,
};

/// The player identity every snapshot carries. Re-exported so a module names
/// it through this crate alone: `tools/modules/compose.py` refuses a module
/// with a normal dependency on any other server crate, `wow-core` included.
pub use wow_core::ObjectGuid;

/// The source API this server provides. `tools/modules/compose.py` records it
/// in `modules.lock.toml` and its tests assert it matches this constant.
pub const SOURCE_API: &str = "2";

/// Every source API a module may declare. API 2 is additive over API 1, so a
/// module written against API 1 composes and runs unchanged.
pub const COMPATIBLE_SOURCE_APIS: &[&str] = &["1", "2"];

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stateful_tests.rs"]
mod stateful_tests;

#[cfg(test)]
#[path = "encounter_tests.rs"]
mod encounter_tests;
