// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Static argument, hook bitmask, context, and handler types for all 7
//! non-spell C++ script categories (`CreatureScript`, `GameObjectScript`,
//! `AreaTriggerScript`, `ConditionScript`, `ConversationScript`,
//! `AchievementCriteriaScript`, and `PlayerScript`).

use std::fmt;

use wow_core::{ObjectGuid, Position};
use wow_world_core::session::ConversationScriptEventLikeCpp;

use super::actions::WorldScriptActionLikeCpp;
pub use super::snapshot::WorldScriptUnitSnapLikeCpp;

/// Copyable static arguments for parameterized `WithArgs` / loader scripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorldScriptArgsLikeCpp {
    #[default]
    None,
    U32(u32),
    U32Pair(u32, u32),
    U32Quad([u32; 4]),
    I32(i32),
    I32Pair(i32, i32),
    Str(&'static str),
}

impl WorldScriptArgsLikeCpp {
    #[must_use]
    pub const fn as_u32(self) -> Option<u32> {
        match self {
            Self::U32(v) => Some(v),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_u32_pair(self) -> Option<(u32, u32)> {
        match self {
            Self::U32Pair(a, b) => Some((a, b)),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_u32_quad(self) -> Option<[u32; 4]> {
        match self {
            Self::U32Quad(arr) => Some(arr),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_i32(self) -> Option<i32> {
        match self {
            Self::I32(v) => Some(v),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_i32_pair(self) -> Option<(i32, i32)> {
        match self {
            Self::I32Pair(a, b) => Some((a, b)),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Self::Str(s) => Some(s),
            _ => None,
        }
    }
}

macro_rules! impl_u32_hook_bitmask {
    ($ty:ty) => {
        impl $ty {
            #[must_use]
            pub const fn bit(self) -> u32 {
                1u32 << (self as u32)
            }

            #[must_use]
            pub const fn mask(hooks: &[Self]) -> u32 {
                let mut acc = 0u32;
                let mut idx = 0usize;
                while idx < hooks.len() {
                    acc |= hooks[idx].bit();
                    idx += 1;
                }
                acc
            }
        }
    };
}

macro_rules! define_bitmask_handler {
    ($handler:ident, $hook:ty, $fn_ty:ty) => {
        #[derive(Clone, Copy)]
        pub struct $handler {
            pub hook_mask: u32,
            pub dispatch: $fn_ty,
            pub args: WorldScriptArgsLikeCpp,
        }

        impl $handler {
            #[must_use]
            pub const fn new(hooks: &[$hook], dispatch: $fn_ty) -> Self {
                Self::with_args(hooks, dispatch, WorldScriptArgsLikeCpp::None)
            }

            #[must_use]
            pub const fn with_args(
                hooks: &[$hook],
                dispatch: $fn_ty,
                args: WorldScriptArgsLikeCpp,
            ) -> Self {
                Self {
                    hook_mask: <$hook>::mask(hooks),
                    dispatch,
                    args,
                }
            }

            #[must_use]
            pub const fn handles(self, hook: $hook) -> bool {
                (self.hook_mask & hook.bit()) != 0
            }
        }

        impl fmt::Debug for $handler {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($handler))
                    .field("hook_mask", &format_args!("{:#010x}", self.hook_mask))
                    .field("args", &self.args)
                    .finish()
            }
        }
    };
}

macro_rules! define_simple_handler {
    ($handler:ident, $fn_ty:ty) => {
        #[derive(Clone, Copy)]
        pub struct $handler {
            pub dispatch: $fn_ty,
            pub args: WorldScriptArgsLikeCpp,
        }

        impl $handler {
            #[must_use]
            pub const fn new(dispatch: $fn_ty) -> Self {
                Self::with_args(dispatch, WorldScriptArgsLikeCpp::None)
            }

            #[must_use]
            pub const fn with_args(dispatch: $fn_ty, args: WorldScriptArgsLikeCpp) -> Self {
                Self { dispatch, args }
            }
        }

        impl fmt::Debug for $handler {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($handler))
                    .field("args", &self.args)
                    .finish()
            }
        }
    };
}

/// All 29 C++ `CreatureAI` / `CreatureScript` hook points (`u32` bitmask).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum CreatureHookKindLikeCpp {
    Reset = 0,
    JustAppeared = 1,
    JustEngagedWith = 2,
    UpdateAi = 3,
    JustDied = 4,
    KilledUnit = 5,
    DamageTaken = 6,
    SpellHit = 7,
    SpellHitTarget = 8,
    MovementInform = 9,
    MoveInLineOfSight = 10,
    GossipHello = 11,
    GossipSelect = 12,
    QuestAccept = 13,
    QuestReward = 14,
    DoAction = 15,
    SetData = 16,
    SetGuidData = 17,
    JustSummoned = 18,
    SummonedCreatureDies = 19,
    SummonedCreatureDespawn = 20,
    ReceiveEmote = 21,
    PassengerBoarded = 22,
    IsSummonedBy = 23,
    CorpseRemoved = 24,
    JustReachedHome = 25,
    WaypointReached = 26,
    OnCharmed = 27,
    CanSeeAlways = 28,
}

impl_u32_hook_bitmask!(CreatureHookKindLikeCpp);

impl CreatureHookKindLikeCpp {
    pub const ALL: [Self; 29] = [
        Self::Reset,
        Self::JustAppeared,
        Self::JustEngagedWith,
        Self::UpdateAi,
        Self::JustDied,
        Self::KilledUnit,
        Self::DamageTaken,
        Self::SpellHit,
        Self::SpellHitTarget,
        Self::MovementInform,
        Self::MoveInLineOfSight,
        Self::GossipHello,
        Self::GossipSelect,
        Self::QuestAccept,
        Self::QuestReward,
        Self::DoAction,
        Self::SetData,
        Self::SetGuidData,
        Self::JustSummoned,
        Self::SummonedCreatureDies,
        Self::SummonedCreatureDespawn,
        Self::ReceiveEmote,
        Self::PassengerBoarded,
        Self::IsSummonedBy,
        Self::CorpseRemoved,
        Self::JustReachedHome,
        Self::WaypointReached,
        Self::OnCharmed,
        Self::CanSeeAlways,
    ];
}

/// Mutable execution context passed to `CreatureScript` handlers.
#[derive(Debug, Clone, Default)]
pub struct CreatureScriptCtxLikeCpp {
    pub creature: WorldScriptUnitSnapLikeCpp,
    pub actor: Option<WorldScriptUnitSnapLikeCpp>,
    pub args: WorldScriptArgsLikeCpp,
    pub diff_ms: u32,
    pub spell_id: u32,
    pub damage: u32,
    pub action_id: i32,
    pub data_id: u32,
    pub data_value: u32,
    pub data_guid: ObjectGuid,
    pub quest_id: u32,
    pub menu_id: u32,
    pub gossip_list_id: u32,
    pub gossip_action: u32,
    pub gossip_code: Option<String>,
    pub movement_type: u32,
    pub movement_point_id: u32,
    pub emote_id: u32,
    pub seat_id: i8,
    pub apply: bool,
    pub handled: bool,
    pub can_see_always: Option<bool>,
    pub actions: Vec<WorldScriptActionLikeCpp>,
}

impl CreatureScriptCtxLikeCpp {
    #[must_use]
    pub fn new(creature: WorldScriptUnitSnapLikeCpp) -> Self {
        Self {
            creature,
            ..Self::default()
        }
    }

    pub fn push_action(&mut self, action: WorldScriptActionLikeCpp) {
        self.actions.push(action);
    }
}

pub type CreatureScriptDispatchFnLikeCpp =
    fn(&mut CreatureScriptCtxLikeCpp, CreatureHookKindLikeCpp);
define_bitmask_handler!(
    CreatureScriptHandlerLikeCpp,
    CreatureHookKindLikeCpp,
    CreatureScriptDispatchFnLikeCpp
);

/// All 12 C++ `GameObjectAI` / `GameObjectScript` hook points (`u32` bitmask).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum GameObjectHookKindLikeCpp {
    OnGossipHello = 0,
    OnGossipSelect = 1,
    OnQuestAccept = 2,
    OnQuestReward = 3,
    OnLootStateChanged = 4,
    OnGameObjectStateChanged = 5,
    OnDamaged = 6,
    OnDestroyed = 7,
    UpdateAi = 8,
    DoAction = 9,
    SetData = 10,
    SpellHit = 11,
}

impl_u32_hook_bitmask!(GameObjectHookKindLikeCpp);

impl GameObjectHookKindLikeCpp {
    pub const ALL: [Self; 12] = [
        Self::OnGossipHello,
        Self::OnGossipSelect,
        Self::OnQuestAccept,
        Self::OnQuestReward,
        Self::OnLootStateChanged,
        Self::OnGameObjectStateChanged,
        Self::OnDamaged,
        Self::OnDestroyed,
        Self::UpdateAi,
        Self::DoAction,
        Self::SetData,
        Self::SpellHit,
    ];
}

/// Mutable execution context passed to `GameObjectScript` handlers.
#[derive(Debug, Clone, Default)]
pub struct GameObjectScriptCtxLikeCpp {
    pub go_guid: ObjectGuid,
    pub go_entry: u32,
    pub position: Position,
    pub map_id: u16,
    pub go_state: i8,
    pub loot_state: u8,
    pub actor: Option<WorldScriptUnitSnapLikeCpp>,
    pub args: WorldScriptArgsLikeCpp,
    pub diff_ms: u32,
    pub spell_id: u32,
    pub quest_id: u32,
    pub menu_id: u32,
    pub gossip_list_id: u32,
    pub gossip_action: u32,
    pub gossip_code: Option<String>,
    pub action_id: i32,
    pub data_id: u32,
    pub data_value: u32,
    pub damage: u32,
    pub handled: bool,
    pub actions: Vec<WorldScriptActionLikeCpp>,
}

impl GameObjectScriptCtxLikeCpp {
    #[must_use]
    pub fn new(go_guid: ObjectGuid, go_entry: u32, position: Position, map_id: u16) -> Self {
        Self {
            go_guid,
            go_entry,
            position,
            map_id,
            ..Self::default()
        }
    }

    pub fn push_action(&mut self, action: WorldScriptActionLikeCpp) {
        self.actions.push(action);
    }
}

pub type GameObjectScriptDispatchFnLikeCpp =
    fn(&mut GameObjectScriptCtxLikeCpp, GameObjectHookKindLikeCpp);
define_bitmask_handler!(
    GameObjectScriptHandlerLikeCpp,
    GameObjectHookKindLikeCpp,
    GameObjectScriptDispatchFnLikeCpp
);

/// All 8 C++ `AreaTriggerScript` / `AreaTriggerAI` hook points (`u32` bitmask).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AreaTriggerHookKindLikeCpp {
    OnTrigger = 0,
    OnCreate = 1,
    OnUpdate = 2,
    OnUnitEnter = 3,
    OnUnitExit = 4,
    OnRemove = 5,
    OnDestinationReached = 6,
    OnInitialize = 7,
}

impl_u32_hook_bitmask!(AreaTriggerHookKindLikeCpp);

impl AreaTriggerHookKindLikeCpp {
    pub const ALL: [Self; 8] = [
        Self::OnTrigger,
        Self::OnCreate,
        Self::OnUpdate,
        Self::OnUnitEnter,
        Self::OnUnitExit,
        Self::OnRemove,
        Self::OnDestinationReached,
        Self::OnInitialize,
    ];
}

/// Spline motion request emitted by `AreaTriggerAI` hooks.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaTriggerSplineRequestLikeCpp {
    pub points: Vec<Position>,
    pub duration_ms: u32,
}

/// Mutable execution context passed to `AreaTriggerScript` / `AreaTriggerAI`.
#[derive(Debug, Clone, Default)]
pub struct AreaTriggerScriptCtxLikeCpp {
    pub trigger_guid: ObjectGuid,
    pub trigger_id: u32,
    pub spell_id: u32,
    pub position: Position,
    pub map_id: u16,
    pub caster: Option<WorldScriptUnitSnapLikeCpp>,
    pub unit: Option<WorldScriptUnitSnapLikeCpp>,
    pub inside_units: Vec<WorldScriptUnitSnapLikeCpp>,
    pub existing_same_spell_at_guids: Vec<ObjectGuid>,
    pub args: WorldScriptArgsLikeCpp,
    pub diff_ms: u32,
    pub entered: bool,
    pub period_ms: Option<u32>,
    pub effect1_value: f32,
    pub damage_multiplier: f32,
    pub handled: bool,
    pub remove_trigger: bool,
    pub set_duration_ms: Option<i32>,
    pub spline_request: Option<AreaTriggerSplineRequestLikeCpp>,
    pub actions: Vec<WorldScriptActionLikeCpp>,
}

impl AreaTriggerScriptCtxLikeCpp {
    #[must_use]
    pub fn new(trigger_guid: ObjectGuid, spell_id: u32, position: Position, map_id: u16) -> Self {
        Self {
            trigger_guid,
            spell_id,
            position,
            map_id,
            damage_multiplier: 1.0,
            ..Self::default()
        }
    }

    pub fn push_action(&mut self, action: WorldScriptActionLikeCpp) {
        self.actions.push(action);
    }
}

pub type AreaTriggerScriptDispatchFnLikeCpp =
    fn(&mut AreaTriggerScriptCtxLikeCpp, AreaTriggerHookKindLikeCpp);
define_bitmask_handler!(
    AreaTriggerScriptHandlerLikeCpp,
    AreaTriggerHookKindLikeCpp,
    AreaTriggerScriptDispatchFnLikeCpp
);

/// Mutable execution context passed to `ConditionScript::OnConditionCheck`.
#[derive(Debug, Clone, Default)]
pub struct ConditionScriptCtxLikeCpp {
    pub source: WorldScriptUnitSnapLikeCpp,
    pub target: Option<WorldScriptUnitSnapLikeCpp>,
    pub map_id: u16,
    pub instance_id: u32,
    pub param0: u32,
    pub param1: u32,
    pub param2: u32,
    pub args: WorldScriptArgsLikeCpp,
    pub result: bool,
}

pub type ConditionScriptDispatchFnLikeCpp = fn(&mut ConditionScriptCtxLikeCpp) -> bool;
define_simple_handler!(
    ConditionScriptHandlerLikeCpp,
    ConditionScriptDispatchFnLikeCpp
);

/// Mutable execution context passed to `AchievementCriteriaScript::OnCheck`.
#[derive(Debug, Clone, Default)]
pub struct AchievementCriteriaCtxLikeCpp {
    pub player: WorldScriptUnitSnapLikeCpp,
    pub target: Option<WorldScriptUnitSnapLikeCpp>,
    pub criteria_id: u32,
    pub map_id: u16,
    pub instance_id: u32,
    pub args: WorldScriptArgsLikeCpp,
    pub result: bool,
}

pub type AchievementCriteriaDispatchFnLikeCpp = fn(&mut AchievementCriteriaCtxLikeCpp) -> bool;
define_simple_handler!(
    AchievementCriteriaHandlerLikeCpp,
    AchievementCriteriaDispatchFnLikeCpp
);

/// Mutable execution context passed to `ConversationScript` world handlers.
#[derive(Debug, Clone)]
pub struct ConversationWorldScriptCtxLikeCpp {
    pub event: ConversationScriptEventLikeCpp,
    pub args: WorldScriptArgsLikeCpp,
    pub actions: Vec<WorldScriptActionLikeCpp>,
}

impl ConversationWorldScriptCtxLikeCpp {
    #[must_use]
    pub fn new(event: ConversationScriptEventLikeCpp) -> Self {
        Self {
            event,
            args: WorldScriptArgsLikeCpp::None,
            actions: Vec::new(),
        }
    }

    pub fn push_action(&mut self, action: WorldScriptActionLikeCpp) {
        self.actions.push(action);
    }
}

pub type ConversationWorldScriptDispatchFnLikeCpp = fn(&mut ConversationWorldScriptCtxLikeCpp);
define_simple_handler!(
    ConversationWorldScriptHandlerLikeCpp,
    ConversationWorldScriptDispatchFnLikeCpp
);

/// All 10 C++ `PlayerScript` hook points (`u32` bitmask).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum PlayerHookKindLikeCpp {
    OnLogin = 0,
    OnLogout = 1,
    OnUpdateZone = 2,
    OnUpdateArea = 3,
    OnPlayerKilledByCreature = 4,
    OnPvPKill = 5,
    OnQuestStatusChange = 6,
    OnSpellCast = 7,
    OnMovieComplete = 8,
    OnMapChanged = 9,
}

impl_u32_hook_bitmask!(PlayerHookKindLikeCpp);

impl PlayerHookKindLikeCpp {
    #[must_use]
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::OnLogin),
            1 => Some(Self::OnLogout),
            2 => Some(Self::OnUpdateZone),
            3 => Some(Self::OnUpdateArea),
            4 => Some(Self::OnPlayerKilledByCreature),
            5 => Some(Self::OnPvPKill),
            6 => Some(Self::OnQuestStatusChange),
            7 => Some(Self::OnSpellCast),
            8 => Some(Self::OnMovieComplete),
            9 => Some(Self::OnMapChanged),
            _ => None,
        }
    }

    pub const ALL: [Self; 10] = [
        Self::OnLogin,
        Self::OnLogout,
        Self::OnUpdateZone,
        Self::OnUpdateArea,
        Self::OnPlayerKilledByCreature,
        Self::OnPvPKill,
        Self::OnQuestStatusChange,
        Self::OnSpellCast,
        Self::OnMovieComplete,
        Self::OnMapChanged,
    ];
}

/// Mutable execution context passed to `PlayerScript` handlers.
#[derive(Debug, Clone, Default)]
pub struct PlayerScriptCtxLikeCpp {
    pub player: WorldScriptUnitSnapLikeCpp,
    pub other: Option<WorldScriptUnitSnapLikeCpp>,
    pub args: WorldScriptArgsLikeCpp,
    pub zone_id: u32,
    pub area_id: u32,
    pub quest_id: u32,
    pub quest_status: u8,
    pub spell_id: u32,
    pub movie_id: u32,
    pub old_map_id: u16,
    pub new_map_id: u16,
    pub actions: Vec<WorldScriptActionLikeCpp>,
}

impl PlayerScriptCtxLikeCpp {
    #[must_use]
    pub fn new(player: WorldScriptUnitSnapLikeCpp) -> Self {
        Self {
            player,
            ..Self::default()
        }
    }

    pub fn push_action(&mut self, action: WorldScriptActionLikeCpp) {
        self.actions.push(action);
    }
}

pub type PlayerScriptDispatchFnLikeCpp = fn(&mut PlayerScriptCtxLikeCpp, PlayerHookKindLikeCpp);
define_bitmask_handler!(
    PlayerScriptHandlerLikeCpp,
    PlayerHookKindLikeCpp,
    PlayerScriptDispatchFnLikeCpp
);
