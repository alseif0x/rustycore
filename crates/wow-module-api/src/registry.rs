// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Module identity, descriptors and the explicit registrar.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use crate::chat::{ChatMessageSnapshot, ChatModule, ChatOutcome};
use crate::creature::{CreatureAddedToWorldSnapshot, CreatureDiedSnapshot, CreatureModule};
use crate::decision::ChatDecision;
use crate::effect::{
    EffectBatch, HookOutcome, ModuleEffectError, NotificationEffect, PlayerLoginEffects,
    ScopedEffects, validated,
};
use crate::encounter::{EncounterHost, EncounterId};
use crate::hook::{PlayerLoginModule, PlayerLoginSnapshot};
use crate::player::{
    CreatureKillSnapshot, ItemEquippedSnapshot, LootItemSnapshot, LootMoneySnapshot, PlayerHook,
    PlayerLevelChangedSnapshot, PlayerLogoutSnapshot, PlayerModule, PlayerMoneyChangedSnapshot,
    QuestAcceptedSnapshot, QuestRewardedSnapshot, SpellCastSnapshot,
};
use crate::policy::{
    XpGainSnapshot, XpPolicyConflict, XpPolicyContribution, XpPolicyModule, XpPolicyResolution,
    XpPolicyTraceEntry, apply_xp_contribution,
};
use crate::runtime::ModuleRuntimeHost;
use crate::state::{ExecutorKind, StateLifecycleEvent};
use crate::world::{
    ConfigLoadedSnapshot, WorldEffect, WorldEffects, WorldModule, WorldShutdownSnapshot,
    WorldStartupSnapshot, WorldUpdateSnapshot,
};

/// A validated module identifier.
///
/// Deliberately narrow so an id can be logged, ordered and compared without
/// escaping: lowercase ASCII letters, digits, `_` and `.`, starting with a
/// letter. Rejecting at construction means the registry never holds one that
/// cannot be rendered.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ModuleId(String);

impl ModuleId {
    pub fn new(raw: &str) -> Result<Self, ModuleRegistrationError> {
        if raw.is_empty() || raw.len() > 64 {
            return Err(ModuleRegistrationError::InvalidId {
                id: raw.to_owned(),
                reason: "length must be 1..=64",
            });
        }
        let mut chars = raw.chars();
        let first = chars.next().expect("non-empty");
        if !first.is_ascii_lowercase() {
            return Err(ModuleRegistrationError::InvalidId {
                id: raw.to_owned(),
                reason: "must start with a lowercase ASCII letter",
            });
        }
        if !raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '.')
        {
            return Err(ModuleRegistrationError::InvalidId {
                id: raw.to_owned(),
                reason: "only lowercase ASCII letters, digits, '_' and '.' are allowed",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModuleId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Semantic-looking module version. No compatibility rule is implied yet.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ModuleVersion {
    pub major: u16,
    pub minor: u16,
    pub patch: u16,
}

impl fmt::Display for ModuleVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What a module declares about itself at registration time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ModuleDescriptor {
    pub id: ModuleId,
    pub version: ModuleVersion,
    pub display_name: String,
}

impl ModuleDescriptor {
    pub fn new(
        id: &str,
        version: ModuleVersion,
        display_name: &str,
    ) -> Result<Self, ModuleRegistrationError> {
        let id = ModuleId::new(id)?;
        if display_name.trim().is_empty() || display_name.len() > 128 {
            return Err(ModuleRegistrationError::InvalidDescriptor {
                id: id.to_string(),
                reason: "display name must be non-blank and at most 128 bytes",
            });
        }
        Ok(Self {
            id,
            version,
            display_name: display_name.to_owned(),
        })
    }
}

/// Why a registration was refused.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ModuleRegistrationError {
    InvalidId {
        id: String,
        reason: &'static str,
    },
    InvalidDescriptor {
        id: String,
        reason: &'static str,
    },
    DuplicateId {
        id: String,
    },
    /// A module offered no hook family, so it could never be called.
    NoHooks {
        id: String,
    },
    /// A module refused its configuration, so it never registered.
    Configuration(crate::ModuleConfigError),
    /// Two modules claimed exclusive ownership of the same policy hook family.
    ExclusivePolicyConflict {
        family: HookFamily,
        existing: String,
        incoming: String,
    },
    /// Replacement targeted a module id that is not currently registered.
    NotFound {
        id: String,
    },
}

impl From<crate::ModuleConfigError> for ModuleRegistrationError {
    fn from(error: crate::ModuleConfigError) -> Self {
        Self::Configuration(error)
    }
}

impl fmt::Display for ModuleRegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId { id, reason } => write!(f, "invalid module id {id:?}: {reason}"),
            Self::InvalidDescriptor { id, reason } => {
                write!(f, "invalid descriptor for module {id}: {reason}")
            }
            Self::DuplicateId { id } => write!(f, "module {id} is already registered"),
            Self::NoHooks { id } => write!(f, "module {id} registered no hook family"),
            Self::Configuration(error) => write!(f, "{error}"),
            Self::ExclusivePolicyConflict {
                family,
                existing,
                incoming,
            } => write!(
                f,
                "module {incoming} conflicts with exclusive {family:?} policy owner {existing}"
            ),
            Self::NotFound { id } => write!(f, "module {id} is not registered"),
        }
    }
}

impl std::error::Error for ModuleRegistrationError {}

thread_local! {
    /// Set while this thread runs a module callback under its `catch_unwind`.
    static IN_MODULE_CALLBACK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the current thread is inside a linked-module callback.
///
/// A panic there is caught at the module boundary and only disables that
/// module, so the process panic hook can report it as contained instead of
/// fatal (`world-server` wires this into `wow-logging`'s hook). Host plumbing,
/// not part of the module-facing contract.
#[doc(hidden)]
#[must_use]
pub fn module_callback_in_progress() -> bool {
    IN_MODULE_CALLBACK.with(std::cell::Cell::get)
}

/// Marks the callback scope; cleared on return and on unwind alike.
struct CallbackScope;

impl CallbackScope {
    fn enter() -> Self {
        IN_MODULE_CALLBACK.with(|flag| flag.set(true));
        Self
    }
}

impl Drop for CallbackScope {
    fn drop(&mut self) {
        IN_MODULE_CALLBACK.with(|flag| flag.set(false));
    }
}

/// A hook family: one capability a module may offer.
///
/// The registry is indexed by capability, not by a single trait: a module
/// declares exactly the families it implements through [`ModuleHooks`], and a
/// dispatch only visits the modules that offered that family. Families mirror
/// AzerothCore's script classes (`ScriptDefines/*.h`) one group at a time.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum HookFamily {
    /// `player.login`, source API 1. AzerothCore `PlayerScript::OnPlayerLogin`
    /// (`PlayerScript.h:332`); TrinityCore `PlayerScript::OnLogin`.
    PlayerLogin,
    /// The `player.*` notifications of [`PlayerModule`] (#1444): logout,
    /// level, money and quest progress. AzerothCore `PlayerScript`.
    Player,
    /// The `world.*` notifications of [`WorldModule`] (#1444): configuration,
    /// startup, shutdown and the world tick. AzerothCore `WorldScript`.
    World,
    /// The `chat.*` pre-decision of [`ChatModule`] (#1444 H4). AzerothCore
    /// `PlayerScript::OnPlayerCanUseChat`. A family of its own so a server
    /// whose modules ignore chat builds no snapshot per message.
    Chat,
    /// The `creature.*` notifications of [`CreatureModule`] (#1444 H3b):
    /// added to the world and died. AzerothCore `AllCreatureScript` and
    /// `UnitScript`.
    Creature,
    /// Pre-decision XP policy hook of [`XpPolicyModule`] (#583 M0,
    /// `Player.cpp:2189-2226`).
    XpPolicy,
}

/// The hook families one module offers (source API 2).
///
/// Each entry is an `Arc`, so one module value can serve several families and
/// keep a single state between them. A family left empty is never called.
#[derive(Clone, Default)]
pub struct ModuleHooks {
    player_login: Option<Arc<dyn PlayerLoginModule>>,
    player: Option<Arc<dyn PlayerModule>>,
    /// The `player.*` hooks `player` enabled ([`PlayerModule::enabled_hooks`]).
    player_hooks: u32,
    world: Option<Arc<dyn WorldModule>>,
    chat: Option<Arc<dyn ChatModule>>,
    creature: Option<Arc<dyn CreatureModule>>,
    xp_policy: Option<Arc<dyn XpPolicyModule>>,
    executor: ExecutorKind,
}

impl ModuleHooks {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Offer the `player.login` family.
    #[must_use]
    pub fn player_login(mut self, module: Arc<dyn PlayerLoginModule>) -> Self {
        self.player_login = Some(module);
        self
    }

    /// Offer the `player.*` family.
    #[must_use]
    pub fn player(mut self, module: Arc<dyn PlayerModule>) -> Self {
        self.player_hooks = PlayerHook::mask(module.enabled_hooks());
        self.player = Some(module);
        self
    }

    /// Offer the `world.*` family.
    #[must_use]
    pub fn world(mut self, module: Arc<dyn WorldModule>) -> Self {
        self.world = Some(module);
        self
    }

    /// Offer the `chat.*` family.
    #[must_use]
    pub fn chat(mut self, module: Arc<dyn ChatModule>) -> Self {
        self.chat = Some(module);
        self
    }

    /// Offer the `creature.*` family.
    #[must_use]
    pub fn creature(mut self, module: Arc<dyn CreatureModule>) -> Self {
        self.creature = Some(module);
        self
    }

    /// Offer the `xp.policy` pre-decision family (#583 M0).
    #[must_use]
    pub fn xp_policy(mut self, module: Arc<dyn XpPolicyModule>) -> Self {
        self.xp_policy = Some(module);
        self
    }

    /// Declare which execution adapter backs this module (`Native` by default).
    #[must_use]
    pub fn executor(mut self, executor: ExecutorKind) -> Self {
        self.executor = executor;
        self
    }

    /// Execution adapter declared for this module.
    #[must_use]
    pub fn executor_kind(&self) -> ExecutorKind {
        self.executor
    }

    /// Whether this set offers `family`.
    #[must_use]
    pub fn offers(&self, family: HookFamily) -> bool {
        match family {
            HookFamily::PlayerLogin => self.player_login.is_some(),
            HookFamily::Player => self.player.is_some(),
            HookFamily::World => self.world.is_some(),
            HookFamily::Chat => self.chat.is_some(),
            HookFamily::Creature => self.creature.is_some(),
            HookFamily::XpPolicy => self.xp_policy.is_some(),
        }
    }

    /// Whether this set offers the `player.*` family with `hook` enabled.
    #[must_use]
    pub fn offers_player_hook(&self, hook: PlayerHook) -> bool {
        self.player_for(hook).is_some()
    }

    /// The `player.*` module, when it enabled `hook`.
    fn player_for(&self, hook: PlayerHook) -> Option<&Arc<dyn PlayerModule>> {
        self.player
            .as_ref()
            .filter(|_| self.player_hooks & hook.bit() != 0)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.player_login.is_none()
            && self.player.is_none()
            && self.world.is_none()
            && self.chat.is_none()
            && self.creature.is_none()
            && self.xp_policy.is_none()
    }
}

/// One registered module and its process-lifetime health.
struct RegisteredModule {
    descriptor: ModuleDescriptor,
    hooks: ModuleHooks,
    generation: u64,
    /// Set once, when a callback panics. A disabled module is skipped by every
    /// later dispatch of every family until replaced by a healthy hot-reload.
    disabled: AtomicBool,
}

type ModuleTable = BTreeMap<ModuleId, Arc<RegisteredModule>>;

/// The registered trusted and operator-optional modules.
///
/// Ordering is deterministic: modules run in `ModuleId` order, never in
/// registration order, so a build that links the same set always dispatches
/// the same sequence. This is distinct from the compositor's registration
/// order (`order`, then id, recorded in `modules.lock.toml`), which only
/// decides the order registrars run in.
///
/// Internally the module table is stored as an immutable `Arc<BTreeMap<...>>`
/// behind a short-lived `RwLock`. Dispatches clone the `Arc` and immediately
/// release the lock before invoking any callback (zero locks held during
/// callbacks or across `.await`). Restart-free hot-reload (`replace_module` /
/// `upsert_module` / `unload_module`) prepares and validates the new table
/// before swapping the `Arc` atomically so in-flight dispatches finish cleanly
/// on the previous generation.
pub struct ModuleRegistry {
    modules: RwLock<Arc<ModuleTable>>,
    has_modules: AtomicBool,
    runtime: Arc<ModuleRuntimeHost>,
    encounter_host: Arc<EncounterHost>,
}

impl Default for ModuleRegistry {
    fn default() -> Self {
        let runtime = Arc::new(ModuleRuntimeHost::new());
        let encounter_host = Arc::new(EncounterHost::new(Arc::clone(&runtime)));
        Self {
            modules: RwLock::new(Arc::new(BTreeMap::new())),
            has_modules: AtomicBool::new(false),
            runtime,
            encounter_host,
        }
    }
}

impl ModuleRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn snapshot(&self) -> Arc<ModuleTable> {
        let guard = self
            .modules
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Arc::clone(&guard)
    }

    fn validate_hooks_against_table(
        table: &ModuleTable,
        descriptor: &ModuleDescriptor,
        hooks: &ModuleHooks,
    ) -> Result<(), ModuleRegistrationError> {
        if hooks.is_empty() {
            return Err(ModuleRegistrationError::NoHooks {
                id: descriptor.id.to_string(),
            });
        }
        if hooks
            .xp_policy
            .as_ref()
            .is_some_and(|policy| policy.is_exclusive_xp_policy())
            && let Some((existing_id, _)) = table.iter().find(|(id, entry)| {
                *id != &descriptor.id
                    && entry
                        .hooks
                        .xp_policy
                        .as_ref()
                        .is_some_and(|policy| policy.is_exclusive_xp_policy())
            })
        {
            return Err(ModuleRegistrationError::ExclusivePolicyConflict {
                family: HookFamily::XpPolicy,
                existing: existing_id.to_string(),
                incoming: descriptor.id.to_string(),
            });
        }
        Ok(())
    }

    /// Register a module with the hook families it offers (source API 2).
    pub fn register_module(
        &mut self,
        descriptor: ModuleDescriptor,
        hooks: ModuleHooks,
    ) -> Result<(), ModuleRegistrationError> {
        let mut guard = self
            .modules
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if guard.contains_key(&descriptor.id) {
            return Err(ModuleRegistrationError::DuplicateId {
                id: descriptor.id.to_string(),
            });
        }
        Self::validate_hooks_against_table(&guard, &descriptor, &hooks)?;
        let mut next = (**guard).clone();
        next.insert(
            descriptor.id.clone(),
            Arc::new(RegisteredModule {
                descriptor,
                hooks,
                generation: 1,
                disabled: AtomicBool::new(false),
            }),
        );
        *guard = Arc::new(next);
        self.has_modules.store(true, Ordering::Release);
        Ok(())
    }

    /// Atomically replace an already-registered module at runtime (restart-free
    /// hot-reload, `#99`).
    ///
    /// Validates `hooks` and exclusive-policy invariants before swapping the
    /// immutable table snapshot. In-flight callbacks holding the previous
    /// snapshot finish deterministically on the old `Arc<RegisteredModule>`,
    /// while subsequent dispatches observe the new generation with `disabled`
    /// reset to `false`. Returns the incremented generation number.
    pub fn replace_module(
        &self,
        descriptor: ModuleDescriptor,
        hooks: ModuleHooks,
    ) -> Result<u64, ModuleRegistrationError> {
        let mut guard = self
            .modules
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(existing) = guard.get(&descriptor.id) else {
            return Err(ModuleRegistrationError::NotFound {
                id: descriptor.id.to_string(),
            });
        };
        Self::validate_hooks_against_table(&guard, &descriptor, &hooks)?;
        let next_gen = existing.generation.saturating_add(1);
        let mut next = (**guard).clone();
        next.insert(
            descriptor.id.clone(),
            Arc::new(RegisteredModule {
                descriptor,
                hooks,
                generation: next_gen,
                disabled: AtomicBool::new(false),
            }),
        );
        *guard = Arc::new(next);
        self.has_modules.store(true, Ordering::Release);
        Ok(next_gen)
    }

    /// Atomically register a new module or replace an existing one at runtime (`#99`).
    ///
    /// Returns the active generation (`1` for a new registration, `prev + 1`
    /// for a hot replacement).
    pub fn upsert_module(
        &self,
        descriptor: ModuleDescriptor,
        hooks: ModuleHooks,
    ) -> Result<u64, ModuleRegistrationError> {
        let mut guard = self
            .modules
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self::validate_hooks_against_table(&guard, &descriptor, &hooks)?;
        let next_gen = guard
            .get(&descriptor.id)
            .map_or(1, |existing| existing.generation.saturating_add(1));
        let mut next = (**guard).clone();
        next.insert(
            descriptor.id.clone(),
            Arc::new(RegisteredModule {
                descriptor,
                hooks,
                generation: next_gen,
                disabled: AtomicBool::new(false),
            }),
        );
        *guard = Arc::new(next);
        self.has_modules.store(true, Ordering::Release);
        Ok(next_gen)
    }

    /// Unload a dynamically registered module's callbacks at runtime without
    /// deleting its durable state or SQL schema history ("disable is not purge").
    pub fn unload_module(&self, id: &ModuleId) -> bool {
        let mut guard = self
            .modules
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !guard.contains_key(id) {
            return false;
        }
        let mut next = (**guard).clone();
        next.remove(id);
        let non_empty = !next.is_empty();
        *guard = Arc::new(next);
        self.has_modules.store(non_empty, Ordering::Release);
        true
    }

    /// Register a login-only module. Source API 1's registrar, kept unchanged:
    /// it is [`Self::register_module`] with only the `player.login` family.
    pub fn register_player_login_module(
        &mut self,
        descriptor: ModuleDescriptor,
        module: Box<dyn PlayerLoginModule>,
    ) -> Result<(), ModuleRegistrationError> {
        self.register_module(
            descriptor,
            ModuleHooks::new().player_login(Arc::from(module)),
        )
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.has_modules.load(Ordering::Acquire)
    }

    /// Whether any enabled module offers `family`. Owners check this before
    /// building a snapshot, so a family nobody uses costs nothing.
    #[must_use]
    pub fn handles(&self, family: HookFamily) -> bool {
        if !self.has_modules.load(Ordering::Acquire) {
            return false;
        }
        let table = self.snapshot();
        table
            .values()
            .any(|m| !m.disabled.load(Ordering::Acquire) && m.hooks.offers(family))
    }

    /// Whether any enabled module enabled the `player.*` hook `hook`: the
    /// per-hook interest query (AzerothCore `CALL_ENABLED_HOOKS`). Owners ask
    /// it before building that hook's snapshot.
    #[must_use]
    pub fn handles_player_hook(&self, hook: PlayerHook) -> bool {
        if !self.has_modules.load(Ordering::Acquire) {
            return false;
        }
        let table = self.snapshot();
        table
            .values()
            .any(|m| !m.disabled.load(Ordering::Acquire) && m.hooks.offers_player_hook(hook))
    }

    /// Whether a panic disabled `id`. Unknown ids are not disabled.
    #[must_use]
    pub fn is_disabled(&self, id: &ModuleId) -> bool {
        if !self.has_modules.load(Ordering::Acquire) {
            return false;
        }
        let table = self.snapshot();
        table
            .get(id)
            .is_some_and(|m| m.disabled.load(Ordering::Acquire))
    }

    #[must_use]
    pub fn descriptors(&self) -> Vec<ModuleDescriptor> {
        if !self.has_modules.load(Ordering::Acquire) {
            return Vec::new();
        }
        let table = self.snapshot();
        table.values().map(|m| m.descriptor.clone()).collect()
    }

    /// Return the execution adapter registered for `id`, if registered.
    #[must_use]
    pub fn executor_of(&self, id: &ModuleId) -> Option<ExecutorKind> {
        if !self.has_modules.load(Ordering::Acquire) {
            return None;
        }
        let table = self.snapshot();
        table.get(id).map(|m| m.hooks.executor_kind())
    }

    /// Return the active hot-reload generation for `id` (`1` initially, incremented on replace).
    #[must_use]
    pub fn generation_of(&self, id: &ModuleId) -> Option<u64> {
        if !self.has_modules.load(Ordering::Acquire) {
            return None;
        }
        let table = self.snapshot();
        table.get(id).map(|m| m.generation)
    }

    /// Borrow the process-owned stateful module runtime host (#583 M2).
    #[must_use]
    pub fn runtime(&self) -> &Arc<ModuleRuntimeHost> {
        &self.runtime
    }

    /// Borrow the process-owned encounter coordinator sharing [`Self::runtime`] (#583 M2).
    #[must_use]
    pub fn encounter_host(&self) -> &Arc<EncounterHost> {
        &self.encounter_host
    }

    /// Forward an explicit host lifecycle event (such as `PlayerTransfer`,
    /// `EncounterReset`, `EntityDespawn`, or `MapInstanceDestroyed`) to
    /// dispose matching ephemeral module state and encounter timers while
    /// retaining durable state.
    pub fn notify_lifecycle_event(&self, event: StateLifecycleEvent) -> usize {
        match event {
            StateLifecycleEvent::EncounterReset {
                map_id,
                instance_id,
                encounter_id,
            } => {
                self.encounter_host
                    .reset_encounter(EncounterId {
                        map_id,
                        instance_id,
                        encounter_id,
                    })
                    .0
            }
            StateLifecycleEvent::MapInstanceDestroyed {
                map_id,
                instance_id,
            } => {
                self.encounter_host
                    .destroy_map_instance(map_id, instance_id)
                    .0
            }
            other => self.runtime.on_lifecycle_event(other),
        }
    }

    /// Run every registered login module and return the validated batch.
    ///
    /// The batch is validated as a whole before the caller applies anything,
    /// so an invalid effect from one module discards the entire login batch
    /// rather than leaving a partial result. With no modules registered this
    /// allocates nothing observable and returns an empty batch, which is the
    /// zero-module no-op path. Source API 1's form of
    /// [`Self::dispatch_player_login_outcome`].
    pub fn dispatch_player_login(
        &self,
        snapshot: &PlayerLoginSnapshot,
    ) -> Result<PlayerLoginEffects, ModuleEffectError> {
        self.dispatch_player_login_outcome(snapshot).effects
    }

    /// `player.login`, reporting which modules a panic disabled.
    pub fn dispatch_player_login_outcome(
        &self,
        snapshot: &PlayerLoginSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        if !self.is_empty() {
            self.runtime.activate_incarnation(snapshot.guid);
        }
        self.dispatch_notifications(
            |hooks| hooks.player_login.as_ref(),
            |module, effects| module.on_player_login(snapshot, effects),
        )
    }

    /// `player.logout`. Observation only: the outcome never carries effects.
    pub fn dispatch_player_logout(
        &self,
        snapshot: &PlayerLogoutSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        let outcome = self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::Logout),
            |module, _effects| module.on_logout(snapshot),
        );
        if !self.is_empty() || self.runtime.state_entry_count() > 0 {
            self.runtime
                .on_lifecycle_event(StateLifecycleEvent::PlayerLogout(snapshot.guid));
        }
        outcome
    }

    /// `player.level_changed`.
    pub fn dispatch_player_level_changed(
        &self,
        snapshot: &PlayerLevelChangedSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::LevelChanged),
            |module, effects| module.on_level_changed(snapshot, effects),
        )
    }

    /// `player.money_changed`.
    pub fn dispatch_player_money_changed(
        &self,
        snapshot: &PlayerMoneyChangedSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::MoneyChanged),
            |module, effects| module.on_money_changed(snapshot, effects),
        )
    }

    /// `player.quest_accepted`.
    pub fn dispatch_quest_accepted(
        &self,
        snapshot: &QuestAcceptedSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::QuestAccepted),
            |module, effects| module.on_quest_accepted(snapshot, effects),
        )
    }

    /// `player.quest_rewarded`.
    pub fn dispatch_quest_rewarded(
        &self,
        snapshot: &QuestRewardedSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::QuestRewarded),
            |module, effects| module.on_quest_rewarded(snapshot, effects),
        )
    }

    /// `world.config_loaded`.
    pub fn dispatch_config_loaded(
        &self,
        snapshot: &ConfigLoadedSnapshot,
    ) -> HookOutcome<WorldEffect> {
        self.dispatch_world(|module, effects| module.on_config_loaded(snapshot, effects))
    }

    /// `world.startup`.
    pub fn dispatch_world_startup(
        &self,
        snapshot: &WorldStartupSnapshot,
    ) -> HookOutcome<WorldEffect> {
        self.dispatch_world(|module, effects| module.on_startup(snapshot, effects))
    }

    /// `world.shutdown`.
    pub fn dispatch_world_shutdown(
        &self,
        snapshot: &WorldShutdownSnapshot,
    ) -> HookOutcome<WorldEffect> {
        let outcome = self.dispatch_world(|module, effects| module.on_shutdown(snapshot, effects));
        if !self.is_empty() || self.runtime.state_entry_count() > 0 {
            self.runtime
                .on_lifecycle_event(StateLifecycleEvent::ServerShutdown);
        }
        outcome
    }

    /// `world.update`.
    pub fn dispatch_world_update(
        &self,
        snapshot: &WorldUpdateSnapshot,
    ) -> HookOutcome<WorldEffect> {
        if self.encounter_host.pending_timer_count() > 0 {
            let _ = self
                .encounter_host
                .advance_time_ms(u64::from(snapshot.diff_ms));
        }
        self.dispatch_world(|module, effects| module.on_update(snapshot, effects))
    }

    /// `world.update`, also reporting how long each module's callback ran,
    /// in dispatch order. The host uses it for the per-module tick budget and
    /// metric; effect application is not included.
    pub fn dispatch_world_update_timed(
        &self,
        snapshot: &WorldUpdateSnapshot,
    ) -> (HookOutcome<WorldEffect>, Vec<(ModuleId, Duration)>) {
        if self.encounter_host.pending_timer_count() > 0 {
            let _ = self
                .encounter_host
                .advance_time_ms(u64::from(snapshot.diff_ms));
        }
        let mut timings = Vec::new();
        let outcome = self.dispatch_family(
            |hooks| hooks.world.as_ref(),
            |module, batch, id| module.on_update(snapshot, &mut WorldEffects::new(batch, id)),
            Some(&mut timings),
        );
        (outcome, timings)
    }

    /// `player.creature_kill`.
    pub fn dispatch_creature_kill(
        &self,
        snapshot: &CreatureKillSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::CreatureKill),
            |module, effects| module.on_creature_kill(snapshot, effects),
        )
    }

    /// `player.spell_cast`.
    pub fn dispatch_spell_cast(
        &self,
        snapshot: &SpellCastSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::SpellCast),
            |module, effects| module.on_spell_cast(snapshot, effects),
        )
    }

    /// `item.equipped`.
    pub fn dispatch_item_equipped(
        &self,
        snapshot: &ItemEquippedSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::ItemEquipped),
            |module, effects| module.on_equip(snapshot, effects),
        )
    }

    /// `player.loot_item`.
    pub fn dispatch_loot_item(
        &self,
        snapshot: &LootItemSnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::LootItem),
            |module, effects| module.on_loot_item(snapshot, effects),
        )
    }

    /// `player.loot_money`.
    pub fn dispatch_loot_money(
        &self,
        snapshot: &LootMoneySnapshot,
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_notifications(
            |hooks| hooks.player_for(PlayerHook::LootMoney),
            |module, effects| module.on_loot_money(snapshot, effects),
        )
    }

    /// `chat.message`, a pre-decision composed in `ModuleId` order.
    ///
    /// Each module sees the text the previous ones left: a `ReplaceText`
    /// feeds the next module, and the first `Deny` stops the dispatch and
    /// drops the message. The outcome is `Allow` when no module changed
    /// anything, otherwise `ReplaceText` with the final text. A callback that
    /// panics is disabled and its decision discarded. The owner re-validates
    /// a replaced text; this registry does not know the client-text rules.
    pub fn dispatch_chat_message(&self, snapshot: &ChatMessageSnapshot) -> ChatOutcome {
        if !self.has_modules.load(Ordering::Acquire) {
            return ChatOutcome {
                decision: ChatDecision::Allow,
                denied_by: None,
                disabled: Vec::new(),
            };
        }
        let table = self.snapshot();
        let mut current = snapshot.clone();
        let mut replaced = false;
        let mut disabled = Vec::new();
        for (id, entry) in table.iter() {
            if entry.disabled.load(Ordering::Acquire) {
                continue;
            }
            let Some(module) = entry.hooks.chat.as_ref() else {
                continue;
            };
            let decided = catch_unwind(AssertUnwindSafe(|| {
                let _scope = CallbackScope::enter();
                module.on_chat_message(&current)
            }));
            match decided {
                Err(_) => {
                    entry.disabled.store(true, Ordering::Release);
                    disabled.push(id.clone());
                }
                Ok(ChatDecision::Allow) => {}
                Ok(ChatDecision::Deny) => {
                    return ChatOutcome {
                        decision: ChatDecision::Deny,
                        denied_by: Some(id.clone()),
                        disabled,
                    };
                }
                Ok(ChatDecision::ReplaceText(text)) => {
                    current.text = text;
                    replaced = true;
                }
            }
        }
        ChatOutcome {
            decision: if replaced {
                ChatDecision::ReplaceText(current.text)
            } else {
                ChatDecision::Allow
            },
            denied_by: None,
            disabled,
        }
    }

    /// `xp.policy`, a pre-decision composed in deterministic `ModuleId` order (#583 M0).
    ///
    /// Each enabled module offering [`HookFamily::XpPolicy`] receives the
    /// immutable [`XpGainSnapshot`] and returns a bounded [`XpPolicyContribution`].
    /// Contributions are applied in order and recorded in `trace` for
    /// explainable provenance. A panicking module is caught and disabled; two
    /// modules issuing [`XpPolicyContribution::ExclusiveOverride`] on the same
    /// decision fail closed with [`XpPolicyConflict`].
    pub fn dispatch_xp_gain_policy(
        &self,
        snapshot: &XpGainSnapshot,
    ) -> Result<XpPolicyResolution, XpPolicyConflict> {
        if !self.has_modules.load(Ordering::Acquire) {
            return Ok(XpPolicyResolution {
                base_xp: snapshot.base_xp,
                final_xp: snapshot.base_xp,
                trace: Vec::new(),
                disabled: Vec::new(),
            });
        }
        let table = self.snapshot();
        let mut running_xp = snapshot.base_xp;
        let mut trace = Vec::new();
        let mut disabled = Vec::new();
        let mut exclusive_owner: Option<ModuleId> = None;

        for (id, entry) in table.iter() {
            if entry.disabled.load(Ordering::Acquire) {
                continue;
            }
            let Some(module) = entry.hooks.xp_policy.as_ref() else {
                continue;
            };
            let decided = catch_unwind(AssertUnwindSafe(|| {
                let _scope = CallbackScope::enter();
                module.on_xp_gain(snapshot)
            }));
            match decided {
                Err(_) => {
                    entry.disabled.store(true, Ordering::Release);
                    disabled.push(id.clone());
                }
                Ok(contribution) => {
                    if matches!(contribution, XpPolicyContribution::ExclusiveOverride(_)) {
                        if let Some(first_module) = exclusive_owner {
                            return Err(XpPolicyConflict {
                                first_module,
                                second_module: id.clone(),
                            });
                        }
                        exclusive_owner = Some(id.clone());
                    }
                    let (applied, next_xp) = apply_xp_contribution(running_xp, contribution);
                    running_xp = next_xp;
                    trace.push(XpPolicyTraceEntry {
                        module_id: id.clone(),
                        contribution: applied,
                        resulting_xp: running_xp,
                    });
                }
            }
        }

        Ok(XpPolicyResolution {
            base_xp: snapshot.base_xp,
            final_xp: running_xp,
            trace,
            disabled,
        })
    }

    /// Visit, in `ModuleId` order, every enabled module offering one
    /// notification family, then validate the batch as a whole.
    ///
    /// Each callback runs under its own `catch_unwind`. `AssertUnwindSafe` is
    /// sound here because nothing a panicking callback could leave half-done
    /// is observed again: the effects it queued are truncated away, and the
    /// module is disabled so its own state is never read again. The other
    /// modules and the owner only see the batch.
    fn dispatch_notifications<M: ?Sized>(
        &self,
        family: impl Fn(&ModuleHooks) -> Option<&Arc<M>>,
        call: impl Fn(&M, &mut ScopedEffects<'_>),
    ) -> HookOutcome<NotificationEffect> {
        self.dispatch_family(
            family,
            |module, batch, id| {
                call(module, &mut ScopedEffects::new(batch, id));
            },
            None,
        )
    }

    /// `creature.added_to_world`.
    pub fn dispatch_creature_added_to_world(
        &self,
        snapshot: &CreatureAddedToWorldSnapshot,
    ) -> HookOutcome<WorldEffect> {
        self.dispatch_family(
            |hooks| hooks.creature.as_ref(),
            |module, batch, id| {
                module.on_added_to_world(snapshot, &mut WorldEffects::new(batch, id));
            },
            None,
        )
    }

    /// `creature.died`.
    pub fn dispatch_creature_died(
        &self,
        snapshot: &CreatureDiedSnapshot,
    ) -> HookOutcome<WorldEffect> {
        let outcome = self.dispatch_family(
            |hooks| hooks.creature.as_ref(),
            |module, batch, id| module.on_died(snapshot, &mut WorldEffects::new(batch, id)),
            None,
        );
        if !self.is_empty() || self.runtime.state_entry_count() > 0 {
            self.runtime
                .on_lifecycle_event(StateLifecycleEvent::EntityDespawn(snapshot.guid));
        }
        outcome
    }

    /// [`Self::dispatch_notifications`] for the `world.*` effects.
    fn dispatch_world(
        &self,
        call: impl Fn(&dyn WorldModule, &mut WorldEffects<'_>),
    ) -> HookOutcome<WorldEffect> {
        self.dispatch_family(
            |hooks| hooks.world.as_ref(),
            |module, batch, id| call(module, &mut WorldEffects::new(batch, id)),
            None,
        )
    }

    /// The one dispatch loop every family shares: `ModuleId` order, one
    /// `catch_unwind` per callback, then whole-batch validation. With
    /// `timings`, each callback's duration is recorded under its module.
    fn dispatch_family<M: ?Sized, E: crate::effect::ValidatedEffect>(
        &self,
        family: impl Fn(&ModuleHooks) -> Option<&Arc<M>>,
        call: impl Fn(&M, &mut EffectBatch<E>, ModuleId),
        mut timings: Option<&mut Vec<(ModuleId, Duration)>>,
    ) -> HookOutcome<E> {
        let mut batch = EffectBatch::default();
        let mut disabled = Vec::new();
        if !self.has_modules.load(Ordering::Acquire) {
            return HookOutcome {
                effects: validated(batch),
                disabled,
            };
        }
        let table = self.snapshot();
        for (id, entry) in table.iter() {
            if entry.disabled.load(Ordering::Acquire) {
                continue;
            }
            let Some(module) = family(&entry.hooks) else {
                continue;
            };
            let mark = batch.len();
            let started = timings.is_some().then(Instant::now);
            let completed = catch_unwind(AssertUnwindSafe(|| {
                let _scope = CallbackScope::enter();
                call(module, &mut batch, id.clone());
            }));
            if let (Some(timings), Some(started)) = (timings.as_deref_mut(), started) {
                timings.push((id.clone(), started.elapsed()));
            }
            if completed.is_err() {
                batch.truncate(mark);
                entry.disabled.store(true, Ordering::Release);
                disabled.push(id.clone());
            }
        }
        HookOutcome {
            effects: validated(batch),
            disabled,
        }
    }
}
