// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Ergonomic 1-call pipeline dispatch helpers for all 38+ C++ `SpellScript` and
//! `AuraScript` hooks across `wow-world-spell`, `wow-world-application`, and
//! `wow-world-creature`.
//!
//! Every helper short-circuits in O(1) via the `u64` hook bitmask before
//! taking any unit snapshot or allocating any state when `store` is `None` or
//! no script registered that hook for `spell_id`.

use wow_core::ObjectGuid;
use wow_data::SpellScriptNamesStoreLikeCpp;
use wow_map::Map;
use wow_world_core::session::SessionCore;

use super::context::{
    AuraScriptCtxLikeCpp, SpellCastScriptStateLikeCpp, SpellScriptCtxLikeCpp,
    UnitScriptSnapshotLikeCpp,
};
use super::hooks::{AuraHookKindLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp};
use super::{
    dispatch_aura_hook_like_cpp, dispatch_spell_hook_like_cpp, has_aura_hook_like_cpp,
    has_spell_hook_like_cpp,
};

/// Outcome of an effect-level `SpellScript` hook (`EffectLaunchTarget`,
/// `EffectHit`, `EffectHitTarget`).
#[derive(Debug, Default)]
pub struct EffectHitHookOutcomeLikeCpp {
    pub prevent_default_effect: bool,
    pub prevent_hit_aura: bool,
    pub hit_damage: i32,
    pub hit_heal: i32,
    pub effect_value: i32,
    pub actions: Vec<ScriptActionLikeCpp>,
}

/// Outcome of an `AuraScript` lifecycle, periodic, proc, or dispel hook.
#[derive(Debug, Default)]
pub struct AuraHookOutcomeLikeCpp {
    pub prevent_default_action: bool,
    pub amount: i32,
    pub actions: Vec<ScriptActionLikeCpp>,
}

/// Outcome of an `AuraScript` absorb or split-damage hook.
#[derive(Debug, Default)]
pub struct AuraAbsorbHookOutcomeLikeCpp {
    pub absorbed_amount: u32,
    pub split_damage: u32,
    pub actions: Vec<ScriptActionLikeCpp>,
}

fn snapshot_opt_from_core(
    core: &SessionCore,
    guid: ObjectGuid,
) -> Option<UnitScriptSnapshotLikeCpp> {
    (!guid.is_empty()).then(|| UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, guid))
}

fn snapshot_from_map(map: &Map, map_id: u16, guid: ObjectGuid) -> UnitScriptSnapshotLikeCpp {
    UnitScriptSnapshotLikeCpp::from_unit_on_map_like_cpp(map, guid, map_id)
        .unwrap_or_else(|| UnitScriptSnapshotLikeCpp::minimal_like_cpp(guid, map_id))
}

/// Run `SpellHookKindLikeCpp::CheckCast` for a session-hosted cast.
/// Returns `Some((reason, custom_error))` if any script rejects the cast.
#[must_use]
pub fn run_session_check_cast_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> Option<(u8, u32)> {
    let spell_id_u32 = u32::try_from(spell_id).ok()?;
    if !has_spell_hook_like_cpp(store, spell_id_u32, SpellHookKindLikeCpp::CheckCast) {
        return None;
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let target = snapshot_opt_from_core(core, target_guid);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
    dispatch_spell_hook_like_cpp(store, SpellHookKindLikeCpp::CheckCast, &mut ctx);
    ctx.custom_cast_result
        .map(|res| (res, ctx.custom_cast_error.unwrap_or(0)))
}

/// Run a spell-level lifecycle hook (`BeforeCast`, `OnCast`, `EffectLaunch`,
/// `BeforeHit`, `OnHit`, `AfterHit`, `AfterCast`).
#[must_use]
pub fn run_session_spell_lifecycle_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    state: &mut SpellCastScriptStateLikeCpp,
) -> Vec<ScriptActionLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return Vec::new();
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return Vec::new();
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let target = snapshot_opt_from_core(core, target_guid);
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, state);
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    ctx.actions
}

/// Run `ObjectTargetSelect` or `ObjectAreaTargetSelect` on a target GUID list.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_target_select_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    target_list: &mut Vec<ObjectGuid>,
    state: &mut SpellCastScriptStateLikeCpp,
) -> Vec<ScriptActionLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return Vec::new();
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return Vec::new();
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, None, state);
    ctx.effect_index = effect_index;
    ctx.target_list = std::mem::take(target_list);
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    *target_list = ctx.target_list;
    ctx.actions
}

/// Run `DestinationTargetSelect` to inspect or override a spell destination.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_dest_target_select_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    expl_dest: Option<(f32, f32, f32)>,
    hit_dest: &mut Option<(f32, f32, f32)>,
    state: &mut SpellCastScriptStateLikeCpp,
) -> Vec<ScriptActionLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return Vec::new();
    };
    if !has_spell_hook_like_cpp(
        store,
        spell_id_u32,
        SpellHookKindLikeCpp::DestinationTargetSelect,
    ) {
        return Vec::new();
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, None, state);
    ctx.effect_index = effect_index;
    ctx.expl_dest = expl_dest;
    ctx.hit_dest = *hit_dest;
    dispatch_spell_hook_like_cpp(
        store,
        SpellHookKindLikeCpp::DestinationTargetSelect,
        &mut ctx,
    );
    *hit_dest = ctx.hit_dest;
    ctx.actions
}

/// Run `EffectLaunchTarget`, `EffectHit`, or `EffectHitTarget` on a session host.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_effect_hit_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_value: i32,
    hit_damage: i32,
    hit_heal: i32,
    state: &mut SpellCastScriptStateLikeCpp,
) -> EffectHitHookOutcomeLikeCpp {
    let mut out = EffectHitHookOutcomeLikeCpp {
        hit_damage,
        hit_heal,
        effect_value,
        ..EffectHitHookOutcomeLikeCpp::default()
    };
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let target = snapshot_opt_from_core(core, target_guid);
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, state);
    ctx.effect_index = effect_index;
    ctx.effect_value = effect_value;
    ctx.hit_damage = hit_damage;
    ctx.hit_heal = hit_heal;
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    out.prevent_default_effect = ctx.prevent_default_effect;
    out.prevent_hit_aura = ctx.prevent_hit_aura;
    out.hit_damage = ctx.hit_damage;
    out.hit_heal = ctx.hit_heal;
    out.effect_value = ctx.effect_value;
    out.actions = ctx.actions;
    out
}

/// Run `SpellHookKindLikeCpp::EffectSuccessfulDispel`.
#[must_use]
pub fn run_session_effect_dispel_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    dispel_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> Vec<ScriptActionLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(dispel_spell_id) else {
        return Vec::new();
    };
    if !has_spell_hook_like_cpp(
        store,
        spell_id_u32,
        SpellHookKindLikeCpp::EffectSuccessfulDispel,
    ) {
        return Vec::new();
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let target = snapshot_opt_from_core(core, target_guid);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
    dispatch_spell_hook_like_cpp(
        store,
        SpellHookKindLikeCpp::EffectSuccessfulDispel,
        &mut ctx,
    );
    ctx.actions
}

/// Run `CalcDamage` or `CalcHealing` hook on a session-hosted calculation.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_calc_value_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    effect_index: u32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    value: u32,
) -> u32 {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return value;
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return value;
    }
    let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
    let target = snapshot_opt_from_core(core, target_guid);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
    ctx.effect_index = effect_index.min(u32::from(u8::MAX)) as u8;
    let val_i32 = value.min(i32::MAX as u32) as i32;
    if hook == SpellHookKindLikeCpp::CalcHealing {
        ctx.hit_heal = val_i32;
    } else {
        ctx.hit_damage = val_i32;
    }
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    let out = if hook == SpellHookKindLikeCpp::CalcHealing {
        ctx.hit_heal
    } else {
        ctx.hit_damage
    };
    out.max(0) as u32
}

/// Run `CalcCritChance` (`SpellScript`) and `DoEffectCalcCritChance` (`AuraScript`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_crit_chance_hooks_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    base_crit_pct: f32,
) -> f32 {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return base_crit_pct;
    };
    let mut crit = base_crit_pct;
    if has_spell_hook_like_cpp(store, spell_id_u32, SpellHookKindLikeCpp::CalcCritChance) {
        let caster = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, caster_guid);
        let target = snapshot_opt_from_core(core, target_guid);
        let mut state = SpellCastScriptStateLikeCpp::default();
        let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
        ctx.effect_index = effect_index;
        dispatch_spell_hook_like_cpp(store, SpellHookKindLikeCpp::CalcCritChance, &mut ctx);
        crit += ctx.crit_chance_mod;
    }
    if has_aura_hook_like_cpp(
        store,
        spell_id_u32,
        AuraHookKindLikeCpp::DoEffectCalcCritChance,
    ) {
        let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, target_guid);
        let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
        dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoEffectCalcCritChance, &mut ctx);
        crit += ctx.crit_chance_mod;
    }
    crit.max(0.0)
}

/// Run `AuraHookKindLikeCpp::DoEffectCalcAmount` -> `(amount, can_be_recalculated)`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_aura_calc_amount_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    amount: i32,
) -> (i32, bool) {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return (amount, true);
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, AuraHookKindLikeCpp::DoEffectCalcAmount) {
        return (amount, true);
    }
    let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.amount = amount;
    dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoEffectCalcAmount, &mut ctx);
    (ctx.amount, ctx.can_be_recalculated)
}

/// Run `AuraHookKindLikeCpp::DoEffectCalcPeriodic` -> `(is_periodic, amplitude_ms)`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_aura_calc_periodic_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    is_periodic: bool,
    amplitude_ms: u32,
) -> (bool, u32) {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return (is_periodic, amplitude_ms);
    };
    if !has_aura_hook_like_cpp(
        store,
        spell_id_u32,
        AuraHookKindLikeCpp::DoEffectCalcPeriodic,
    ) {
        return (is_periodic, amplitude_ms);
    }
    let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.is_periodic = is_periodic;
    ctx.amplitude_ms = amplitude_ms;
    dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoEffectCalcPeriodic, &mut ctx);
    (ctx.is_periodic, ctx.amplitude_ms)
}

/// Run `AuraHookKindLikeCpp::DoEffectCalcDamageAndHealing` -> adjusted tick amount.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_aura_calc_damage_and_healing_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    amount: i32,
) -> i32 {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return amount;
    };
    if !has_aura_hook_like_cpp(
        store,
        spell_id_u32,
        AuraHookKindLikeCpp::DoEffectCalcDamageAndHealing,
    ) {
        return amount;
    }
    let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.amount = amount;
    dispatch_aura_hook_like_cpp(
        store,
        AuraHookKindLikeCpp::DoEffectCalcDamageAndHealing,
        &mut ctx,
    );
    ctx.amount.saturating_add(ctx.damage_bonus)
}

/// Run an `AuraScript` lifecycle / periodic / dispel / combat / area-target hook.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_aura_lifecycle_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    amount: i32,
    stack_amount: u8,
    remove_mode: u8,
    dispeller_guid: Option<ObjectGuid>,
) -> AuraHookOutcomeLikeCpp {
    let mut out = AuraHookOutcomeLikeCpp {
        amount,
        ..AuraHookOutcomeLikeCpp::default()
    };
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.amount = amount;
    ctx.stack_amount = stack_amount;
    ctx.remove_mode = remove_mode;
    ctx.dispeller_guid = dispeller_guid;
    dispatch_aura_hook_like_cpp(store, hook, &mut ctx);
    out.prevent_default_action = ctx.prevent_default_action;
    out.amount = ctx.amount;
    out.actions = ctx.actions;
    out
}

/// Run `DoCheckProc` and `DoCheckEffectProc` over already-captured unit snapshots.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_snapshot_aura_proc_check_hooks_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner: UnitScriptSnapshotLikeCpp,
    target: Option<UnitScriptSnapshotLikeCpp>,
    proc_spell_id: u32,
    proc_damage: u32,
    proc_heal: u32,
    proc_hit_mask: u32,
    proc_type_mask: u32,
) -> bool {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return true;
    };
    let check_proc = has_aura_hook_like_cpp(store, spell_id_u32, AuraHookKindLikeCpp::DoCheckProc);
    let check_eff =
        has_aura_hook_like_cpp(store, spell_id_u32, AuraHookKindLikeCpp::DoCheckEffectProc);
    if !check_proc && !check_eff {
        return true;
    }
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.target = target;
    ctx.proc_spell_id = proc_spell_id;
    ctx.proc_damage = proc_damage;
    ctx.proc_heal = proc_heal;
    ctx.proc_hit_mask = proc_hit_mask;
    ctx.proc_type_mask = proc_type_mask;
    if check_proc {
        dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoCheckProc, &mut ctx);
        if !ctx.allow_proc {
            return false;
        }
    }
    if check_eff {
        dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoCheckEffectProc, &mut ctx);
    }
    ctx.allow_proc
}

/// Run `OnProc`, `OnEffectProc`, `AfterEffectProc`, or `AfterProc`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_session_aura_proc_hook_like_cpp(
    core: &SessionCore,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    target_guid: ObjectGuid,
    proc_spell_id: u32,
    proc_damage: u32,
    proc_heal: u32,
    proc_hit_mask: u32,
    proc_type_mask: u32,
    charges: u8,
    stack_amount: u8,
) -> AuraHookOutcomeLikeCpp {
    let mut out = AuraHookOutcomeLikeCpp::default();
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let owner = UnitScriptSnapshotLikeCpp::from_session_core_like_cpp(core, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.target = snapshot_opt_from_core(core, target_guid);
    ctx.proc_spell_id = proc_spell_id;
    ctx.proc_damage = proc_damage;
    ctx.proc_heal = proc_heal;
    ctx.proc_hit_mask = proc_hit_mask;
    ctx.proc_type_mask = proc_type_mask;
    ctx.charges = charges;
    ctx.stack_amount = stack_amount;
    dispatch_aura_hook_like_cpp(store, hook, &mut ctx);
    out.prevent_default_action = ctx.prevent_default_action;
    out.amount = ctx.amount;
    out.actions = ctx.actions;
    out
}

/// Run `OnEffectAbsorb`, `OnEffectAbsorbOverkill`, `AfterEffectAbsorb`, or
/// `OnEffectSplit` over unit snapshots.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_snapshot_aura_absorb_hook_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner: UnitScriptSnapshotLikeCpp,
    attacker: Option<UnitScriptSnapshotLikeCpp>,
    damage: u32,
    aura_amount: i32,
) -> AuraAbsorbHookOutcomeLikeCpp {
    let mut out = AuraAbsorbHookOutcomeLikeCpp::default();
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.target = attacker;
    ctx.amount = aura_amount;
    ctx.absorb_damage = damage;
    dispatch_aura_hook_like_cpp(store, hook, &mut ctx);
    out.absorbed_amount = ctx.absorbed_amount.min(damage);
    out.split_damage = ctx.split_damage.min(damage);
    out.actions = ctx.actions;
    out
}

/// Run `SpellHookKindLikeCpp::CheckCast` against a canonical `&wow_map::Map`
/// (session-free path for `wow-world-creature`).
#[must_use]
pub fn run_map_check_cast_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> Option<(u8, u32)> {
    let spell_id_u32 = u32::try_from(spell_id).ok()?;
    if !has_spell_hook_like_cpp(store, spell_id_u32, SpellHookKindLikeCpp::CheckCast) {
        return None;
    }
    let caster = snapshot_from_map(map, map_id, caster_guid);
    let target = (!target_guid.is_empty()).then(|| snapshot_from_map(map, map_id, target_guid));
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
    dispatch_spell_hook_like_cpp(store, SpellHookKindLikeCpp::CheckCast, &mut ctx);
    ctx.custom_cast_result
        .map(|res| (res, ctx.custom_cast_error.unwrap_or(0)))
}

/// Run `ObjectTargetSelect` or `ObjectAreaTargetSelect` against `&wow_map::Map`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_map_target_select_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    target_list: &mut Vec<ObjectGuid>,
) -> Vec<ScriptActionLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return Vec::new();
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return Vec::new();
    }
    let caster = snapshot_from_map(map, map_id, caster_guid);
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, None, &mut state);
    ctx.effect_index = effect_index;
    ctx.target_list = std::mem::take(target_list);
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    *target_list = ctx.target_list;
    ctx.actions
}

/// Run `EffectLaunchTarget`, `EffectHit`, or `EffectHitTarget` against `&wow_map::Map`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_map_effect_hit_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_value: i32,
    hit_damage: i32,
    hit_heal: i32,
) -> EffectHitHookOutcomeLikeCpp {
    let mut out = EffectHitHookOutcomeLikeCpp {
        hit_damage,
        hit_heal,
        effect_value,
        ..EffectHitHookOutcomeLikeCpp::default()
    };
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_spell_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let caster = snapshot_from_map(map, map_id, caster_guid);
    let target = (!target_guid.is_empty()).then(|| snapshot_from_map(map, map_id, target_guid));
    let mut state = SpellCastScriptStateLikeCpp::default();
    let mut ctx = SpellScriptCtxLikeCpp::new(spell_id_u32, caster, target, &mut state);
    ctx.effect_index = effect_index;
    ctx.effect_value = effect_value;
    ctx.hit_damage = hit_damage;
    ctx.hit_heal = hit_heal;
    dispatch_spell_hook_like_cpp(store, hook, &mut ctx);
    out.prevent_default_effect = ctx.prevent_default_effect;
    out.prevent_hit_aura = ctx.prevent_hit_aura;
    out.hit_damage = ctx.hit_damage;
    out.hit_heal = ctx.hit_heal;
    out.effect_value = ctx.effect_value;
    out.actions = ctx.actions;
    out
}

/// Run `AuraHookKindLikeCpp::DoEffectCalcAmount` against `&wow_map::Map`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_map_aura_calc_amount_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    amount: i32,
) -> i32 {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return amount;
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, AuraHookKindLikeCpp::DoEffectCalcAmount) {
        return amount;
    }
    let owner = snapshot_from_map(map, map_id, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.amount = amount;
    dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoEffectCalcAmount, &mut ctx);
    ctx.amount
}

/// Run `AuraHookKindLikeCpp::DoEffectCalcPeriodic` against `&wow_map::Map`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_map_aura_calc_periodic_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    is_periodic: bool,
    amplitude_ms: u32,
) -> (bool, u32) {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return (is_periodic, amplitude_ms);
    };
    if !has_aura_hook_like_cpp(
        store,
        spell_id_u32,
        AuraHookKindLikeCpp::DoEffectCalcPeriodic,
    ) {
        return (is_periodic, amplitude_ms);
    }
    let owner = snapshot_from_map(map, map_id, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.is_periodic = is_periodic;
    ctx.amplitude_ms = amplitude_ms;
    dispatch_aura_hook_like_cpp(store, AuraHookKindLikeCpp::DoEffectCalcPeriodic, &mut ctx);
    (ctx.is_periodic, ctx.amplitude_ms)
}

/// Run an `AuraScript` lifecycle or periodic hook against `&wow_map::Map`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn run_map_aura_lifecycle_hook_like_cpp(
    map: &Map,
    map_id: u16,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    spell_id: i32,
    effect_index: u8,
    caster_guid: ObjectGuid,
    owner_guid: ObjectGuid,
    amount: i32,
    stack_amount: u8,
    remove_mode: u8,
) -> AuraHookOutcomeLikeCpp {
    let mut out = AuraHookOutcomeLikeCpp {
        amount,
        ..AuraHookOutcomeLikeCpp::default()
    };
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return out;
    };
    if !has_aura_hook_like_cpp(store, spell_id_u32, hook) {
        return out;
    }
    let owner = snapshot_from_map(map, map_id, owner_guid);
    let mut ctx = AuraScriptCtxLikeCpp::new(spell_id_u32, effect_index, caster_guid, owner);
    ctx.amount = amount;
    ctx.stack_amount = stack_amount;
    ctx.remove_mode = remove_mode;
    dispatch_aura_hook_like_cpp(store, hook, &mut ctx);
    out.prevent_default_action = ctx.prevent_default_action;
    out.amount = ctx.amount;
    out.actions = ctx.actions;
    out
}
