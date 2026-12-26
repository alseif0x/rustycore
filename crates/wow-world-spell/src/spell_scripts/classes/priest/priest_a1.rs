// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part A1 of A1..A3):
//! `spell_pri_angelic_feather_trigger` through `spell_pri_circle_of_healing`
//! (`9` `ScriptName`s) plus shared Priest-A constants, math/cast helpers,
//! lock-ordered Atonement target state, `SCRIPT_NAMES_A` (`35` exact names),
//! and `register_a`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::{TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_GCD_LIKE_CPP};

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `enum PriestSpells` (`spell_priest.cpp:42-173`) shared across `priest_a{1,2,3}`.
pub(super) const SPELL_PRIEST_ATONEMENT: u32 = 81_749;
pub(super) const SPELL_PRIEST_ATONEMENT_EFFECT: u32 = 194_384;
pub(super) const SPELL_PRIEST_MINDGAMES: u32 = 375_901;
pub(super) const SPELL_PRIEST_MINDGAMES_VENTHYR: u32 = 323_673;
pub(super) const SPELL_PRIEST_POWER_WORD_SHIELD: u32 = 17;
pub(super) const SPELL_PRIEST_PRAYER_OF_MENDING_AURA: u32 = 41_635;
pub(super) const SPELL_PRIEST_RENEW: u32 = 139;
pub(super) const SPELL_PRIEST_SHADOW_WORD_DEATH: u32 = 32_379;
pub(super) const SPELL_PRIEST_SHADOW_WORD_PAIN: u32 = 589;
pub(super) const SPELL_PRIEST_SMITE: u32 = 585;
pub(super) const SPELL_PRIEST_TRINITY: u32 = 214_205;
pub(super) const SPELL_PRIEST_TRINITY_EFFECT: u32 = 214_206;

// `priest_a1`-local C++ `enum PriestSpells` constants.
const SPELL_PRIEST_ABYSSAL_REVERIE: u32 = 373_054;
const SPELL_PRIEST_ANGELIC_FEATHER_AREATRIGGER: u32 = 158_624;
const SPELL_PRIEST_ANGELIC_FEATHER_AURA: u32 = 121_557;
const SPELL_PRIEST_ATONEMENT_HEAL: u32 = 81_751;
const SPELL_PRIEST_BENEDICTION: u32 = 193_157;
const SPELL_PRIEST_DARK_REPRIMAND_DAMAGE: u32 = 373_130;
const SPELL_PRIEST_DIVINE_STAR_SHADOW_DAMAGE: u32 = 390_845;
const SPELL_PRIEST_HALO_SHADOW_DAMAGE: u32 = 390_964;
const SPELL_PRIEST_ORACULAR_HEAL: u32 = 26_170;
const SPELL_PRIEST_POWER_WORD_RADIANCE: u32 = 194_509;
const SPELL_PRIEST_SINS_OF_THE_MANY: u32 = 280_398;

// C++ `TriggerCastFlags` (`SpellDefines.h:242-260`).
pub(super) const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;
pub(super) const TRIGGERED_DONT_REPORT_CAST_ERROR: u32 = 0x0004_0000;

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

/// C++ `SPELL_SCHOOL_MASK_SHADOW = 1 << SPELL_SCHOOL_SHADOW (5)` (`SharedDefines.h:321,334`).
const SPELL_SCHOOL_MASK_SHADOW: u32 = 1 << 5;

/// Default base duration (`15s`) for `SPELL_PRIEST_ATONEMENT_EFFECT` (`194384`).
pub(super) const ATONEMENT_BASE_DURATION_MS: i32 = 15_000;

/// Default `121536` `EFFECT_0` radius (`2.0` yards) when not supplied in `ctx.state.f32_slots[0]`.
const ANGELIC_FEATHER_DEFAULT_RADIUS: f32 = 2.0;
/// Default `81749` `EFFECT_0` Atonement heal transfer percentage (`40%`).
const DEFAULT_ATONEMENT_HEAL_PCT: i32 = 40;
/// Default `81749` `EFFECT_1` Atonement distance limit (`100` yards).
const DEFAULT_ATONEMENT_DISTANCE_LIMIT: f32 = 100.0;
/// Default `373054` `EFFECT_0` Abyssal Reverie shadow Atonement healing bonus (`10%` per rank).
const DEFAULT_ABYSSAL_REVERIE_PCT: i32 = 10;
/// Default `194509` `EFFECT_3` Power Word: Radiance Atonement duration percentage (`60%`).
const POWER_WORD_RADIANCE_ATONEMENT_DURATION_PCT: i32 = 60;
/// Default `193157` `EFFECT_0` Benediction Renew proc chance (`25%`).
const DEFAULT_BENEDICTION_CHANCE_PCT: i32 = 25;
/// Default `204883` `EFFECT_1` Circle of Healing total targets (`5`, including explicit target).
const CIRCLE_OF_HEALING_DEFAULT_TARGETS: usize = 5;

/// C++ `spell_pri_atonement::UpdateSinsOfTheManyValue()` (`spell_priest.cpp:389`)
/// truncated to `int32` matching `AuraEffect::ChangeAmount(int32)`:
/// `{ 40.0, 40.0, 40.0, 40.0, 40.0, 35.0, 30.0, 25.0, 20.0, 15.0, 11.0, 8.0, 5.0, 4.0, 3.0, 2.5, 2.0, 1.5, 1.25, 1.0 }`.
const SINS_OF_THE_MANY_DAMAGE_BY_STACK: [i32; 20] = [
    40, 40, 40, 40, 40, 35, 30, 25, 20, 15, 11, 8, 5, 4, 3, 2, 2, 1, 1, 1,
];

/// All `35` exact `ScriptName` registrations from the first half of
/// `AddSC_priest_spell_scripts()` (`spell_priest.cpp:2742-2779`, skipping the
/// `3` `RegisterAreaTriggerAI` entries handled in the `AreaTrigger` wave).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_A: &[&str] = &[
    "spell_pri_angelic_feather_trigger",
    "spell_pri_abyssal_reverie",
    "spell_pri_aq_3p_bonus",
    "spell_pri_atonement",
    "spell_pri_atonement_effect",
    "spell_pri_atonement_effect_aura",
    "spell_pri_atonement_passive",
    "spell_pri_benediction",
    "spell_pri_circle_of_healing",
    "spell_pri_divine_image",
    "spell_pri_divine_image_spell_triggered",
    "spell_pri_divine_image_stack_timer",
    "spell_pri_divine_service",
    "spell_pri_divine_star_shadow",
    "spell_pri_empowered_renew",
    "spell_pri_epiphany",
    "spell_pri_essence_devourer_heal",
    "spell_pri_evangelism",
    "spell_pri_focused_mending",
    "spell_pri_guardian_spirit",
    "spell_pri_halo_shadow",
    "spell_pri_holy_mending",
    "spell_pri_holy_words",
    "spell_pri_holy_word_salvation",
    "spell_pri_holy_word_salvation_cooldown_reduction",
    "spell_pri_item_t6_trinket",
    "spell_pri_leap_of_faith_effect_trigger",
    "spell_pri_levitate",
    "spell_pri_lights_wrath",
    "spell_pri_mind_bomb",
    "spell_pri_painful_punishment",
    "spell_pri_penance",
    "spell_pri_dark_reprimand",
    "spell_pri_penance_or_dark_reprimand_channeled",
    "spell_pri_power_leech_passive",
];

/// Lock-ordered runtime state mirroring `spell_pri_atonement::_appliedAtonements`
/// plus last proc damage school mask (for `spell_pri_abyssal_reverie`) and
/// cached Atonement heal percentage (for `spell_pri_atonement_passive`).
#[derive(Debug, Default, Clone)]
struct AtonementRuntimeState {
    targets: Vec<ObjectGuid>,
    last_proc_school_mask: u32,
    last_atonement_pct: i32,
}

static ATONEMENT_STATES: LazyLock<Mutex<HashMap<ObjectGuid, AtonementRuntimeState>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub(super) fn atonement_targets(priest_guid: ObjectGuid) -> Vec<ObjectGuid> {
    let Ok(guard) = ATONEMENT_STATES.lock() else {
        return Vec::new();
    };
    guard
        .get(&priest_guid)
        .map_or_else(Vec::new, |st| st.targets.clone())
}

pub(super) fn atonement_target_count(priest_guid: ObjectGuid) -> usize {
    let Ok(guard) = ATONEMENT_STATES.lock() else {
        return 0;
    };
    guard.get(&priest_guid).map_or(0, |st| st.targets.len())
}

fn atonement_add_target(priest_guid: ObjectGuid, target_guid: ObjectGuid) -> usize {
    if priest_guid.is_empty() || target_guid.is_empty() {
        return 0;
    }
    let Ok(mut guard) = ATONEMENT_STATES.lock() else {
        return 0;
    };
    let st = guard.entry(priest_guid).or_default();
    if !st.targets.contains(&target_guid) {
        st.targets.push(target_guid);
    }
    st.targets.len()
}

fn atonement_remove_target(priest_guid: ObjectGuid, target_guid: ObjectGuid) -> usize {
    if priest_guid.is_empty() {
        return 0;
    }
    let Ok(mut guard) = ATONEMENT_STATES.lock() else {
        return 0;
    };
    let Some(st) = guard.get_mut(&priest_guid) else {
        return 0;
    };
    st.targets.retain(|&guid| guid != target_guid);
    st.targets.len()
}

fn atonement_set_pct(priest_guid: ObjectGuid, pct: i32) {
    if priest_guid.is_empty() || pct <= 0 {
        return;
    }
    if let Ok(mut guard) = ATONEMENT_STATES.lock() {
        guard.entry(priest_guid).or_default().last_atonement_pct = pct;
    }
}

fn atonement_record_proc_and_snapshot(
    priest_guid: ObjectGuid,
    school_mask: u32,
    pct_override: i32,
) -> (Vec<ObjectGuid>, i32) {
    if priest_guid.is_empty() {
        return (Vec::new(), DEFAULT_ATONEMENT_HEAL_PCT);
    }
    let Ok(mut guard) = ATONEMENT_STATES.lock() else {
        return (Vec::new(), DEFAULT_ATONEMENT_HEAL_PCT);
    };
    let st = guard.entry(priest_guid).or_default();
    st.last_proc_school_mask = school_mask;
    if pct_override > 0 {
        st.last_atonement_pct = pct_override;
    }
    let eff_pct = if pct_override > 0 {
        pct_override
    } else if st.last_atonement_pct > 0 {
        st.last_atonement_pct
    } else {
        DEFAULT_ATONEMENT_HEAL_PCT
    };
    (st.targets.clone(), eff_pct)
}

fn atonement_last_school_mask(priest_guid: ObjectGuid) -> u32 {
    let Ok(guard) = ATONEMENT_STATES.lock() else {
        return 0;
    };
    guard
        .get(&priest_guid)
        .map_or(0, |st| st.last_proc_school_mask)
}

fn atonement_cleanup(priest_guid: ObjectGuid) {
    if let Ok(mut guard) = ATONEMENT_STATES.lock() {
        guard.remove(&priest_guid);
    }
}

/// Integer-safe C++ `CalculatePct(base, pct)` (`base * pct / 100`).
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Integer-safe C++ `AddPct(value, pct)` (`base + base * pct / 100`).
pub(super) fn add_pct_i32(base: i32, pct: i32) -> i32 {
    base.saturating_add(calculate_pct_i32(base, pct))
}

/// Integer-safe C++ `Unit::CountPctFromMaxHealth(pct)`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let val = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// Exact C++ `roll_chance_i(chance)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0..100) < chance
}

/// Canonical runtime-state caster key for self-owned auras when snapshot
/// dispatch omits `caster_guid`.
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Construct a triggered [`ScriptActionLikeCpp::CastSpell`] action.
pub(super) fn cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Classify Priest Shadow-school damaging spells for `spell_pri_abyssal_reverie`.
const fn is_priest_shadow_damage_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        SPELL_PRIEST_SHADOW_WORD_PAIN
            | SPELL_PRIEST_SHADOW_WORD_DEATH
            | SPELL_PRIEST_DARK_REPRIMAND_DAMAGE
            | SPELL_PRIEST_DIVINE_STAR_SHADOW_DAMAGE
            | SPELL_PRIEST_HALO_SHADOW_DAMAGE
            | SPELL_PRIEST_MINDGAMES
            | SPELL_PRIEST_MINDGAMES_VENTHYR
            // Mind Blast, Mind Flay, Mind Sear, Devouring Plague, Vampiric Touch, Schism, Void Torrent
            | 8_092
            | 15_407
            | 48_045
            | 2_944
            | 34_914
            | 214_621
            | 263_165
    )
}

/// Register all `35` first-half Priest `ScriptName` bindings (`priest_a1`,
/// `priest_a2`, and `priest_a3`) into `reg`.
pub(crate) fn register_a(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a1(reg);
    super::priest_a2::register_a2(reg);
    super::priest_a3::register_a3(reg);
}

fn register_a1(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_pri_angelic_feather_trigger",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_angelic_feather_trigger),
    );
    reg.register_spell_script(
        "spell_pri_abyssal_reverie",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcHealing], handle_abyssal_reverie),
    );
    reg.register_aura_script(
        "spell_pri_aq_3p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_aq_3p_bonus),
    );
    reg.register_aura_script(
        "spell_pri_atonement",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::OnEffectApply,
                Ah::DoCheckProc,
                Ah::OnEffectProc,
                Ah::AfterEffectRemove,
            ],
            handle_atonement,
        ),
    );
    reg.register_spell_script(
        "spell_pri_atonement_effect",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_atonement_effect),
    );
    reg.register_aura_script(
        "spell_pri_atonement_effect_aura",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_atonement_effect_aura,
        ),
    );
    reg.register_aura_script(
        "spell_pri_atonement_passive",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_atonement_passive,
        ),
    );
    reg.register_spell_script(
        "spell_pri_benediction",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_benediction),
    );
    reg.register_spell_script(
        "spell_pri_circle_of_healing",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_circle_of_healing),
    );
}

/// `121536` - Angelic Feather (`spell_priest.cpp:210-241`).
fn handle_angelic_feather_trigger(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some((dx, dy, dz)) = ctx.hit_dest.or(ctx.expl_dest) else {
        return;
    };
    let radius = if ctx.state.f32_slots[0] > 0.0 {
        ctx.state.f32_slots[0]
    } else {
        ANGELIC_FEATHER_DEFAULT_RADIUS
    };
    let caster_guid = ctx.caster.guid;
    if ctx.caster.distance_2d(dx, dy) <= radius {
        ctx.cast_triggered(caster_guid, caster_guid, SPELL_PRIEST_ANGELIC_FEATHER_AURA);
    } else {
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: caster_guid,
            target: ObjectGuid::EMPTY,
            spell_id: SPELL_PRIEST_ANGELIC_FEATHER_AREATRIGGER,
            dest: Some((dx, dy, dz)),
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: ctx.original_caster_guid,
            triggering_aura_spell_id: None,
            cast_item_guid: ctx.cast_item_guid,
        });
    }
}

/// `81751` - Atonement (Heal) Abyssal Reverie bonus (`spell_priest.cpp:397-419`).
fn handle_abyssal_reverie(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcHealing || ctx.hit_heal <= 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_PRIEST_ABYSSAL_REVERIE) {
        return;
    }
    let school_mask = ctx.state.flag_bits | atonement_last_school_mask(ctx.caster.guid);
    if (school_mask & SPELL_SCHOOL_MASK_SHADOW) == 0 {
        return;
    }
    let bonus_pct = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        let stacks = i32::from(ctx.caster.aura_stacks(SPELL_PRIEST_ABYSSAL_REVERIE).max(1));
        DEFAULT_ABYSSAL_REVERIE_PCT.saturating_mul(stacks)
    };
    ctx.hit_heal = add_pct_i32(ctx.hit_heal, bonus_pct);
}

/// `26169` - Oracle Healing Bonus (AQ 3P) (`spell_priest.cpp:274-302`).
fn handle_aq_3p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx
        .target
        .as_ref()
        .is_some_and(|target| target.guid == ctx.owner.guid)
    {
        return;
    }
    if ctx.proc_heal == 0 {
        return;
    }
    let heal_i32 = i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX);
    let bonus_heal = calculate_pct_i32(heal_i32, 10);
    let owner_guid = ctx.owner.guid;
    ctx.push_action(cast_action(
        owner_guid,
        owner_guid,
        SPELL_PRIEST_ORACULAR_HEAL,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(bonus_heal),
        Some(ctx.spell_id),
    ));
}

fn emit_sins_of_the_many_updates(
    ctx: &mut AuraScriptCtxLikeCpp,
    priest_guid: ObjectGuid,
    target_count: usize,
) {
    let idx = target_count.min(SINS_OF_THE_MANY_DAMAGE_BY_STACK.len() - 1);
    let new_amount = SINS_OF_THE_MANY_DAMAGE_BY_STACK[idx];
    for effect_index in 0..3u8 {
        ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
            target: priest_guid,
            spell_id: SPELL_PRIEST_SINS_OF_THE_MANY,
            effect_index,
            new_amount,
        });
    }
}

fn trigger_atonement_heal_on_targets(ctx: &mut AuraScriptCtxLikeCpp, priest_guid: ObjectGuid) {
    if ctx.proc_damage == 0 || priest_guid.is_empty() {
        return;
    }
    let school_mask = if is_priest_shadow_damage_spell(ctx.proc_spell_id) {
        SPELL_SCHOOL_MASK_SHADOW
    } else {
        0
    };
    let (targets, atonement_pct) =
        atonement_record_proc_and_snapshot(priest_guid, school_mask, ctx.amount);
    if targets.is_empty() {
        return;
    }
    let damage_i32 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
    let heal_bp0 = calculate_pct_i32(damage_i32, atonement_pct);
    let trigger_flags = TRIGGERED_IGNORE_CAST_IN_PROGRESS | TRIGGERED_DONT_REPORT_CAST_ERROR;
    let target_dist_info = ctx
        .target
        .as_ref()
        .map(|t| (t.guid, ctx.owner.distance_2d(t.x, t.y)));

    for target_guid in targets {
        if target_guid.is_empty() {
            continue;
        }
        if let Some((snap_guid, dist)) = target_dist_info
            && snap_guid == target_guid
            && dist > DEFAULT_ATONEMENT_DISTANCE_LIMIT
        {
            continue;
        }
        ctx.push_action(cast_action(
            priest_guid,
            target_guid,
            SPELL_PRIEST_ATONEMENT_HEAL,
            trigger_flags,
            Some(heal_bp0),
            None,
        ));
    }
}

/// `81749` - Atonement (`spell_priest.cpp:304-395`).
fn handle_atonement(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectApply if ctx.effect_index == 0 => {
            atonement_set_pct(ctx.owner.guid, ctx.amount);
        }
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let priest_guid = ctx.owner.guid;
            trigger_atonement_heal_on_targets(ctx, priest_guid);
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index == 0 => {
            atonement_cleanup(ctx.owner.guid);
        }
        _ => {}
    }
}

/// `17`, `139`, `2061`, `194509` - Atonement application (`spell_priest.cpp:421-480`).
fn handle_atonement_effect(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    if !ctx.caster.has_aura(SPELL_PRIEST_ATONEMENT) {
        return;
    }
    let effect_spell_id = if ctx.caster.has_aura(SPELL_PRIEST_TRINITY) {
        if ctx.spell_id != SPELL_PRIEST_POWER_WORD_SHIELD {
            return;
        }
        SPELL_PRIEST_TRINITY_EFFECT
    } else {
        SPELL_PRIEST_ATONEMENT_EFFECT
    };
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, target_guid, effect_spell_id);
    if ctx.spell_id == SPELL_PRIEST_POWER_WORD_RADIANCE {
        let dur_pct = if (1..=100).contains(&ctx.effect_value) {
            ctx.effect_value
        } else {
            POWER_WORD_RADIANCE_ATONEMENT_DURATION_PCT
        };
        let duration_ms = calculate_pct_i32(ATONEMENT_BASE_DURATION_MS, dur_pct);
        ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
            target: target_guid,
            spell_id: effect_spell_id,
            caster_filter: Some(caster_guid),
            duration_ms,
            refresh_max: true,
        });
    }
}

/// `194384` / `214206` - Atonement buff tracking (`spell_priest.cpp:482-514`).
fn handle_atonement_effect_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.caster_guid.is_empty() {
        return;
    }
    let priest_guid = ctx.caster_guid;
    let target_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let count = atonement_add_target(priest_guid, target_guid);
            emit_sins_of_the_many_updates(ctx, priest_guid, count);
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            let count = atonement_remove_target(priest_guid, target_guid);
            emit_sins_of_the_many_updates(ctx, priest_guid, count);
        }
        _ => {}
    }
}

/// `195178` - Atonement (Passive for Shadowfiend/Mindbender) (`spell_priest.cpp:516-545`).
fn handle_atonement_passive(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let summoner_guid = ctx.caster_guid;
            if !summoner_guid.is_empty() {
                trigger_atonement_heal_on_targets(ctx, summoner_guid);
            }
        }
        _ => {}
    }
}

/// `33110` - Benediction (`spell_priest.cpp:547-567`).
fn handle_benediction(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_PRIEST_BENEDICTION) {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let chance = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_BENEDICTION_CHANCE_PCT
    };
    if roll_chance_i32(chance) {
        ctx.push_action(cast_action(
            ctx.caster.guid,
            target_guid,
            SPELL_PRIEST_RENEW,
            TRIGGERED_IGNORE_GCD_LIKE_CPP | TRIGGERED_IGNORE_CAST_IN_PROGRESS,
            None,
            None,
        ));
    }
}

/// `204883` - Circle of Healing (`spell_priest.cpp:569-592`).
fn handle_circle_of_healing(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let total_targets = if ctx.effect_value > 0 {
        ctx.effect_value as usize
    } else {
        CIRCLE_OF_HEALING_DEFAULT_TARGETS
    };
    let explicit_target = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .or(ctx.state.guid_slot)
        .filter(|guid| !guid.is_empty());

    if let Some(expl) = explicit_target {
        ctx.target_list.retain(|&guid| guid != expl);
    }
    let max_additional = total_targets.saturating_sub(1);
    if ctx.target_list.len() > max_additional {
        let mut rng = rand::thread_rng();
        let len = ctx.target_list.len();
        for idx in 0..max_additional {
            let pick = rng.gen_range(idx..len);
            ctx.target_list.swap(idx, pick);
        }
        ctx.target_list.truncate(max_additional);
    }
    if let Some(expl) = explicit_target {
        ctx.target_list.insert(0, expl);
    }
}
