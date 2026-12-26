// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Explicit C++ `SpellScript` + `AuraScript` hook taxonomy, handler descriptors,
//! typed registration arguments (`RegisterSpellScriptWithArgs` / `SpellScriptLoader`),
//! and deferred lock-free side-effect actions ([`ScriptActionLikeCpp`]).

use std::fmt;

use wow_core::ObjectGuid;

use super::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use super::delayed_events::DelayedScriptEventLikeCpp;

/// All 18 C++ `SpellScript` hook points (`SpellScript.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum SpellHookKindLikeCpp {
    CheckCast = 0,
    BeforeCast = 1,
    OnCast = 2,
    AfterCast = 3,
    EffectLaunch = 4,
    EffectLaunchTarget = 5,
    BeforeHit = 6,
    OnHit = 7,
    AfterHit = 8,
    EffectHit = 9,
    EffectHitTarget = 10,
    EffectSuccessfulDispel = 11,
    ObjectAreaTargetSelect = 12,
    ObjectTargetSelect = 13,
    DestinationTargetSelect = 14,
    CalcDamage = 15,
    CalcHealing = 16,
    CalcCritChance = 17,
}

impl SpellHookKindLikeCpp {
    /// Single-bit representation in [`SpellScriptHandlerLikeCpp::hook_mask`].
    #[must_use]
    pub const fn bit(self) -> u64 {
        1u64 << (self as u32)
    }

    /// Combine a slice of hook kinds into one `u64` bitmask at compile time.
    #[must_use]
    pub const fn mask(hooks: &[Self]) -> u64 {
        let mut acc = 0u64;
        let mut idx = 0usize;
        while idx < hooks.len() {
            acc |= hooks[idx].bit();
            idx += 1;
        }
        acc
    }

    /// All 18 `SpellHookKindLikeCpp` variants for diagnostics and coverage tests.
    pub const ALL: [Self; 18] = [
        Self::CheckCast,
        Self::BeforeCast,
        Self::OnCast,
        Self::AfterCast,
        Self::EffectLaunch,
        Self::EffectLaunchTarget,
        Self::BeforeHit,
        Self::OnHit,
        Self::AfterHit,
        Self::EffectHit,
        Self::EffectHitTarget,
        Self::EffectSuccessfulDispel,
        Self::ObjectAreaTargetSelect,
        Self::ObjectTargetSelect,
        Self::DestinationTargetSelect,
        Self::CalcDamage,
        Self::CalcHealing,
        Self::CalcCritChance,
    ];
}

/// All 23 C++ `AuraScript` hook points (`SpellScript.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AuraHookKindLikeCpp {
    DoEffectCalcAmount = 0,
    DoEffectCalcPeriodic = 1,
    DoEffectCalcCritChance = 2,
    DoEffectCalcDamageAndHealing = 3,
    OnEffectApply = 4,
    AfterEffectApply = 5,
    OnEffectRemove = 6,
    AfterEffectRemove = 7,
    OnEffectPeriodic = 8,
    OnEffectUpdatePeriodic = 9,
    DoCheckAreaTarget = 10,
    OnEnterLeaveCombat = 11,
    DoCheckProc = 12,
    DoCheckEffectProc = 13,
    OnProc = 14,
    OnEffectProc = 15,
    AfterEffectProc = 16,
    AfterProc = 17,
    OnEffectAbsorb = 18,
    OnEffectAbsorbOverkill = 19,
    AfterEffectAbsorb = 20,
    OnEffectSplit = 21,
    AfterDispel = 22,
}

impl AuraHookKindLikeCpp {
    /// Single-bit representation in [`AuraScriptHandlerLikeCpp::hook_mask`].
    #[must_use]
    pub const fn bit(self) -> u64 {
        1u64 << (self as u32)
    }

    /// Combine a slice of hook kinds into one `u64` bitmask at compile time.
    #[must_use]
    pub const fn mask(hooks: &[Self]) -> u64 {
        let mut acc = 0u64;
        let mut idx = 0usize;
        while idx < hooks.len() {
            acc |= hooks[idx].bit();
            idx += 1;
        }
        acc
    }

    /// All 23 `AuraHookKindLikeCpp` variants for diagnostics and coverage tests.
    pub const ALL: [Self; 23] = [
        Self::DoEffectCalcAmount,
        Self::DoEffectCalcPeriodic,
        Self::DoEffectCalcCritChance,
        Self::DoEffectCalcDamageAndHealing,
        Self::OnEffectApply,
        Self::AfterEffectApply,
        Self::OnEffectRemove,
        Self::AfterEffectRemove,
        Self::OnEffectPeriodic,
        Self::OnEffectUpdatePeriodic,
        Self::DoCheckAreaTarget,
        Self::OnEnterLeaveCombat,
        Self::DoCheckProc,
        Self::DoCheckEffectProc,
        Self::OnProc,
        Self::OnEffectProc,
        Self::AfterEffectProc,
        Self::AfterProc,
        Self::OnEffectAbsorb,
        Self::OnEffectAbsorbOverkill,
        Self::AfterEffectAbsorb,
        Self::OnEffectSplit,
        Self::AfterDispel,
    ];
}

/// Zero-allocation static arguments covering all 46 `RegisterSpellScriptWithArgs`
/// and 35 `SpellScriptLoader` parameterized C++ registrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScriptArgsLikeCpp {
    #[default]
    None,
    SpellId(u32),
    SpellPair(u32, u32),
    SpellTriple(u32, u32, u32),
    SpellQuad(u32, u32, u32, u32),
    I32(i32),
    I32Pair(i32, i32),
    U32(u32),
    U32Pair(u32, u32),
    Bool(bool),
    Custom(&'static [i32]),
}

impl ScriptArgsLikeCpp {
    #[must_use]
    pub const fn spell_id(self) -> Option<u32> {
        match self {
            Self::SpellId(id) | Self::U32(id) => Some(id),
            _ => None,
        }
    }

    #[must_use]
    pub const fn spell_pair(self) -> Option<(u32, u32)> {
        match self {
            Self::SpellPair(a, b) | Self::U32Pair(a, b) => Some((a, b)),
            _ => None,
        }
    }

    #[must_use]
    pub const fn spell_triple(self) -> Option<(u32, u32, u32)> {
        match self {
            Self::SpellTriple(a, b, c) => Some((a, b, c)),
            _ => None,
        }
    }

    #[must_use]
    pub const fn spell_quad(self) -> Option<(u32, u32, u32, u32)> {
        match self {
            Self::SpellQuad(a, b, c, d) => Some((a, b, c, d)),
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
    pub const fn as_u32(self) -> Option<u32> {
        match self {
            Self::U32(v) | Self::SpellId(v) => Some(v),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_bool(self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(v),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_custom(self) -> &'static [i32] {
        match self {
            Self::Custom(slice) => slice,
            _ => &[],
        }
    }
}

/// Dispatch function signature for a `SpellScript` handler.
pub type SpellScriptDispatchFnLikeCpp = fn(&mut SpellScriptCtxLikeCpp<'_>, SpellHookKindLikeCpp);

/// Dispatch function signature for an `AuraScript` handler.
pub type AuraScriptDispatchFnLikeCpp = fn(&mut AuraScriptCtxLikeCpp, AuraHookKindLikeCpp);

/// Compact, zero-overhead `SpellScript` handler descriptor: checks a single `u64`
/// bitmask before invoking `dispatch`.
#[derive(Clone, Copy)]
pub struct SpellScriptHandlerLikeCpp {
    pub hook_mask: u64,
    pub dispatch: SpellScriptDispatchFnLikeCpp,
}

impl SpellScriptHandlerLikeCpp {
    #[must_use]
    pub const fn new(
        hooks: &[SpellHookKindLikeCpp],
        dispatch: SpellScriptDispatchFnLikeCpp,
    ) -> Self {
        Self {
            hook_mask: SpellHookKindLikeCpp::mask(hooks),
            dispatch,
        }
    }

    #[must_use]
    pub const fn with_mask(hook_mask: u64, dispatch: SpellScriptDispatchFnLikeCpp) -> Self {
        Self {
            hook_mask,
            dispatch,
        }
    }

    #[must_use]
    pub const fn handles(self, hook: SpellHookKindLikeCpp) -> bool {
        (self.hook_mask & hook.bit()) != 0
    }
}

impl fmt::Debug for SpellScriptHandlerLikeCpp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SpellScriptHandlerLikeCpp")
            .field("hook_mask", &format_args!("{:#018x}", self.hook_mask))
            .finish()
    }
}

/// Compact, zero-overhead `AuraScript` handler descriptor: checks a single `u64`
/// bitmask before invoking `dispatch`.
#[derive(Clone, Copy)]
pub struct AuraScriptHandlerLikeCpp {
    pub hook_mask: u64,
    pub dispatch: AuraScriptDispatchFnLikeCpp,
}

impl AuraScriptHandlerLikeCpp {
    #[must_use]
    pub const fn new(hooks: &[AuraHookKindLikeCpp], dispatch: AuraScriptDispatchFnLikeCpp) -> Self {
        Self {
            hook_mask: AuraHookKindLikeCpp::mask(hooks),
            dispatch,
        }
    }

    #[must_use]
    pub const fn with_mask(hook_mask: u64, dispatch: AuraScriptDispatchFnLikeCpp) -> Self {
        Self {
            hook_mask,
            dispatch,
        }
    }

    #[must_use]
    pub const fn handles(self, hook: AuraHookKindLikeCpp) -> bool {
        (self.hook_mask & hook.bit()) != 0
    }
}

impl fmt::Debug for AuraScriptHandlerLikeCpp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuraScriptHandlerLikeCpp")
            .field("hook_mask", &format_args!("{:#018x}", self.hook_mask))
            .finish()
    }
}

/// Registered binding under one `ScriptName`, supporting spell-only, aura-only,
/// or combined `SpellAndAuraPair` handlers plus static [`ScriptArgsLikeCpp`].
#[derive(Debug, Clone, Copy)]
pub struct ScriptBindingLikeCpp {
    pub spell: Option<SpellScriptHandlerLikeCpp>,
    pub aura: Option<AuraScriptHandlerLikeCpp>,
    pub args: ScriptArgsLikeCpp,
}

impl ScriptBindingLikeCpp {
    #[must_use]
    pub const fn spell_only(handler: SpellScriptHandlerLikeCpp, args: ScriptArgsLikeCpp) -> Self {
        Self {
            spell: Some(handler),
            aura: None,
            args,
        }
    }

    #[must_use]
    pub const fn aura_only(handler: AuraScriptHandlerLikeCpp, args: ScriptArgsLikeCpp) -> Self {
        Self {
            spell: None,
            aura: Some(handler),
            args,
        }
    }

    #[must_use]
    pub const fn spell_and_aura(
        spell: SpellScriptHandlerLikeCpp,
        aura: AuraScriptHandlerLikeCpp,
        args: ScriptArgsLikeCpp,
    ) -> Self {
        Self {
            spell: Some(spell),
            aura: Some(aura),
            args,
        }
    }

    #[must_use]
    pub const fn has_spell(&self) -> bool {
        self.spell.is_some()
    }

    #[must_use]
    pub const fn has_aura(&self) -> bool {
        self.aura.is_some()
    }

    #[must_use]
    pub const fn handles_spell_hook(&self, hook: SpellHookKindLikeCpp) -> bool {
        match self.spell {
            Some(handler) => handler.handles(hook),
            None => false,
        }
    }

    #[must_use]
    pub const fn handles_aura_hook(&self, hook: AuraHookKindLikeCpp) -> bool {
        match self.aura {
            Some(handler) => handler.handles(hook),
            None => false,
        }
    }
}

/// Deferred lock-free side effects emitted by `SpellScript` and `AuraScript`
/// hooks and flushed strictly OUTSIDE all `MapManager` locks.
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptActionLikeCpp {
    CastSpell {
        caster: ObjectGuid,
        target: ObjectGuid,
        spell_id: u32,
        dest: Option<(f32, f32, f32)>,
        triggered_flags: u32,
        bp: [Option<i32>; 3],
        original_caster: Option<ObjectGuid>,
        triggering_aura_spell_id: Option<u32>,
        cast_item_guid: Option<ObjectGuid>,
    },
    AddAura {
        caster: ObjectGuid,
        target: ObjectGuid,
        spell_id: u32,
        duration_ms: Option<i32>,
        stacks: Option<u8>,
    },
    RemoveAura {
        target: ObjectGuid,
        spell_id: u32,
        caster_filter: Option<ObjectGuid>,
        remove_mode: u8,
    },
    RemoveAurasByType {
        target: ObjectGuid,
        aura_type: u16,
    },
    RemoveAurasByDispelMask {
        target: ObjectGuid,
        dispel_mask: u32,
        max_count: u32,
    },
    ModAuraStack {
        target: ObjectGuid,
        spell_id: u32,
        caster_filter: Option<ObjectGuid>,
        delta: i32,
    },
    SetAuraDuration {
        target: ObjectGuid,
        spell_id: u32,
        caster_filter: Option<ObjectGuid>,
        duration_ms: i32,
        refresh_max: bool,
    },
    ChangeAuraEffectAmount {
        target: ObjectGuid,
        spell_id: u32,
        effect_index: u8,
        new_amount: i32,
    },
    ResetCooldown {
        target: ObjectGuid,
        spell_id: u32,
    },
    ModifyCooldown {
        target: ObjectGuid,
        spell_id: u32,
        delta_ms: i32,
    },
    ModifyCooldownsByCategory {
        target: ObjectGuid,
        category_id: u32,
        delta_ms: i32,
    },
    ModifyPower {
        target: ObjectGuid,
        power_type: u8,
        delta: i32,
    },
    ModifyHealth {
        target: ObjectGuid,
        delta: i64,
    },
    ModifyComboPoints {
        player: ObjectGuid,
        delta: i8,
    },
    AddThreat {
        creature: ObjectGuid,
        target: ObjectGuid,
        amount: f32,
    },
    SummonCreature {
        summoner: ObjectGuid,
        entry: u32,
        map_id: u16,
        x: f32,
        y: f32,
        z: f32,
        o: f32,
        despawn_ms: u32,
    },
    KillCredit {
        player: ObjectGuid,
        creature_entry: u32,
    },
    AreaExploredOrEventHappens {
        player: ObjectGuid,
        quest_id: u32,
    },
    Teleport {
        target: ObjectGuid,
        map_id: u16,
        x: f32,
        y: f32,
        z: f32,
        o: f32,
    },
    KnockbackOrJump {
        target: ObjectGuid,
        horizontal_speed: f32,
        vertical_speed: f32,
        dest: Option<(f32, f32, f32)>,
    },
    EjectVehiclePassenger {
        vehicle_guid: ObjectGuid,
        seat_id: Option<i8>,
    },
    ScheduleDelayedEvent {
        owner_guid: ObjectGuid,
        delay_ms: u32,
        event: DelayedScriptEventLikeCpp,
    },
}
