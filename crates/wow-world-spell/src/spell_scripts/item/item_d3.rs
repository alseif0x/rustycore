// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard D3:
//! `spell_item.cpp` lines 4411–4644, final 10 `ScriptName` registrations from
//! `spell_item_highfathers_machination` through
//! `spell_item_infurious_crafted_gear_mettle`).

use wow_data::spell::{PROC_HIT_DISPEL_LIKE_CPP, spell_effect_types};

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_d1::{aura_cast_simple, aura_cast_with_bp0};
use super::item_d2::{PROC_HIT_INTERRUPT_LIKE_CPP, is_crowd_control_proc};

// C++ `enum HighfathersMachination` (`spell_item.cpp:4411-4414`).
const SPELL_HIGHFATHERS_TIMEKEEPING_HEAL: u32 = 253_288;

// C++ `enum SeepingScourgewing` (`spell_item.cpp:4443-4447`).
const SPELL_SHADOW_STRIKE_AOE_CHECK: u32 = 255_861;
const SPELL_ISOLATED_STRIKE: u32 = 255_609;

// C++ `295175` Spiteful Binding (`EFFECT_1` default health threshold: `90%`).
const DEFAULT_SPITEFUL_BINDING_HEALTH_PCT: f32 = 90.0;

// C++ `enum ShiverVenomSpell` (`spell_item.cpp:4525-4530`).
const SPELL_SHIVER_VENOM: u32 = 301_624;
const SPELL_SHIVERING_BOLT: u32 = 303_559;
const SPELL_VENOMOUS_LANCE: u32 = 303_562;

// C++ `302769` Arcane Tempest periodic aura (`spell_item.cpp:4582-4594`).
const SPELL_ARCANE_TEMPEST_PERIODIC: u32 = 302_769;
const ARCANE_TEMPEST_STACK_PERIOD_STEP_MS: u32 = 300;

// C++ `spell_item_infurious_crafted_gear_mettle` (`spell_item.cpp:4598-4644`).
const SPELL_METTLE_COOLDOWN: u32 = 410_532;

/// Register all 10 Item Shard D3 `ScriptName` bindings into `reg`.
pub(super) fn register_d3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_item_highfathers_machination",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_highfathers_machination,
        ),
    );
    reg.register_aura_script(
        "spell_item_seeping_scourgewing",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectProc], handle_seeping_scourgewing),
    );
    reg.register_spell_script(
        "spell_item_seeping_scourgewing_aoe_check",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_seeping_scourgewing_aoe_check),
    );
    reg.register_aura_script(
        "spell_item_grips_of_forsaken_sanity",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_grips_of_forsaken_sanity),
    );
    reg.register_aura_script(
        "spell_item_zanjir_scaleguard_greatcloak",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_zanjir_scaleguard_cloak),
    );
    let shiver_venom_handler =
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_shiver_venom_weapon_proc);
    reg.register_aura_script_with_args(
        "spell_item_shiver_venom_crossbow",
        shiver_venom_handler,
        ScriptArgsLikeCpp::SpellId(SPELL_SHIVERING_BOLT),
    );
    reg.register_aura_script_with_args(
        "spell_item_shiver_venom_lance",
        shiver_venom_handler,
        ScriptArgsLikeCpp::SpellId(SPELL_VENOMOUS_LANCE),
    );
    reg.register_spell_script(
        "spell_item_phial_of_the_arcane_tempest_damage",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_phial_arcane_tempest_damage),
    );
    reg.register_aura_script(
        "spell_item_phial_of_the_arcane_tempest_periodic",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcPeriodic],
            handle_phial_arcane_tempest_periodic,
        ),
    );
    reg.register_aura_script(
        "spell_item_infurious_crafted_gear_mettle",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::AfterProc], handle_infurious_mettle),
    );
}

/// Core WoW `SPELL_EFFECT_RESURRECT` (`18`) spell IDs for
/// `spell_item_zanjir_scaleguard_greatcloak`.
const fn is_resurrect_spell_id(spell_id: u32) -> bool {
    matches!(
        spell_id,
        // Priest Resurrection + Mass Resurrection
        2_006 | 2_010 | 10_880 | 10_881 | 20_770 | 25_435 | 48_171 | 212_036
            // Paladin Redemption + Absolution
            | 7_328 | 10_322 | 10_324 | 20_772 | 20_773 | 48_949 | 48_950 | 212_056
            // Shaman Ancestral Spirit + Ancestral Vision + Reincarnation
            | 2_008 | 20_609 | 20_610 | 20_776 | 20_777 | 21_169 | 49_277 | 212_048
            // Druid Revive + Rebirth + Revitalize
            | 20_484 | 20_739 | 20_742 | 20_747 | 20_748 | 26_994 | 48_477 | 50_769 | 212_040
            // Monk Resuscitate + Reawaken, Warlock Soulstone, DK Raise Ally, Evoker Return
            | 20_707 | 61_999 | 83_968 | 95_750 | 115_178 | 212_051 | 361_178 | 361_227
            // Engineering defibrillators & Spirit Healer resurrect
            | 8_342 | 22_012 | 22_999 | 54_732 | 156_763
    )
}

/// Exact C++ `Unit::HealthBelowPctDamaged(int32 pct, uint32 damage)` (`Unit.h:762`).
fn health_below_pct_damaged(health: u64, max_health: u64, pct: i32, damage: u32) -> bool {
    if max_health == 0 {
        return false;
    }
    let threshold = (i128::from(max_health) * i128::from(pct)) / 100;
    i128::from(health) - i128::from(damage) < threshold
}

/// `253287` — Highfather's Timekeeping (`spell_item_highfathers_machination`,
/// `spell_item.cpp:4411-4441`).
fn handle_highfathers_machination(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            ctx.allow_proc = ctx.proc_damage > 0
                && health_below_pct_damaged(
                    ctx.owner.health,
                    ctx.owner.max_health,
                    ctx.amount,
                    ctx.proc_damage,
                );
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            if ctx.caster_guid.is_empty() || ctx.owner.guid.is_empty() {
                return;
            }
            ctx.push_action(aura_cast_simple(
                ctx.caster_guid,
                ctx.owner.guid,
                SPELL_HIGHFATHERS_TIMEKEEPING_HEAL,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `253323` — Shadow Strike (`spell_item_seeping_scourgewing`,
/// `spell_item.cpp:4443-4467`).
fn handle_seeping_scourgewing(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectProc
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let owner_guid = ctx.owner.guid;
    let spell_id = ctx.spell_id;
    ctx.push_action(aura_cast_simple(
        owner_guid,
        target_guid,
        SPELL_SHADOW_STRIKE_AOE_CHECK,
        Some(spell_id),
    ));
}

/// `255861` — Shadow Strike area check (`spell_item_seeping_scourgewing_aoe_check`,
/// `spell_item.cpp:4469-4490`).
fn handle_seeping_scourgewing_aoe_check(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit || ctx.caster.guid.is_empty() {
        return;
    }
    let unit_target_count = if ctx.target_list.is_empty() {
        usize::try_from(ctx.effect_value)
            .ok()
            .filter(|&n| n > 0)
            .unwrap_or_else(|| usize::from(ctx.target.as_ref().is_some_and(|t| t.guid.is_unit())))
    } else {
        ctx.target_list.iter().filter(|g| g.is_unit()).count()
    };
    if unit_target_count > 1 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, target_guid, SPELL_ISOLATED_STRIKE);
}

/// `295175` — Spiteful Binding (`spell_item_grips_of_forsaken_sanity`,
/// `spell_item.cpp:4492-4509`).
fn handle_grips_of_forsaken_sanity(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let threshold_pct = if ctx.amount > 0 {
        f64::from(ctx.amount) as f32
    } else {
        DEFAULT_SPITEFUL_BINDING_HEALTH_PCT
    };
    ctx.allow_proc = ctx.owner.max_health > 0 && ctx.owner.health_pct() >= threshold_pct;
}

/// `302385` — Resurrect Health (`spell_item_zanjir_scaleguard_greatcloak`,
/// `spell_item.cpp:4511-4523`).
fn handle_zanjir_scaleguard_cloak(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    if ctx.proc_spell_id == 0 {
        ctx.allow_proc = false;
        return;
    }
    if ctx.amount > 0 {
        ctx.allow_proc =
            u32::try_from(ctx.amount).ok() == Some(spell_effect_types::SPELL_EFFECT_RESURRECT);
    } else {
        ctx.allow_proc = is_resurrect_spell_id(ctx.proc_spell_id);
    }
}

/// `303358` / `303361` — Shiver Venom Crossbow & Lance
/// (`spell_item_shiver_venom_weapon_proc`, `spell_item.cpp:4525-4559`).
fn handle_shiver_venom_weapon_proc(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc
        || ctx.effect_index != 1
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let Some(additional_spell_id) = ctx.args.spell_id() else {
        return;
    };
    let Some((target_guid, has_shiver_venom)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(SPELL_SHIVER_VENOM)))
    else {
        return;
    };
    if !has_shiver_venom {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let amount = ctx.amount;
    let spell_id = ctx.spell_id;
    ctx.push_action(aura_cast_with_bp0(
        owner_guid,
        target_guid,
        additional_spell_id,
        amount,
        Some(spell_id),
    ));
}

/// `302774` — Arcane Tempest damage (`spell_item_phial_of_the_arcane_tempest_damage`,
/// `spell_item.cpp:4561-4580`).
fn handle_phial_arcane_tempest_damage(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterCast || ctx.caster.guid.is_empty() {
        return;
    }
    let unit_target_count = if ctx.target_list.is_empty() {
        usize::from(ctx.target.as_ref().is_some_and(|t| t.guid.is_unit()))
    } else {
        ctx.target_list.iter().filter(|g| g.is_unit()).count()
    };
    if unit_target_count != 1 {
        return;
    }
    let triggering_spell = u32::try_from(ctx.effect_value)
        .ok()
        .filter(|&id| id > 0)
        .unwrap_or(SPELL_ARCANE_TEMPEST_PERIODIC);
    if !ctx.caster.has_aura(triggering_spell) {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.state.i32_slots[0] = i32::try_from(triggering_spell).unwrap_or(i32::MAX);
    ctx.state.flag_bits |= 1;
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: caster_guid,
        spell_id: triggering_spell,
        caster_filter: None,
        delta: 1,
    });
}

/// `302769` — Arcane Tempest periodic (`spell_item_phial_of_the_arcane_tempest_periodic`,
/// `spell_item.cpp:4582-4594`).
fn handle_phial_arcane_tempest_periodic(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcPeriodic || ctx.effect_index != 0 {
        return;
    }
    let stacks = u32::from(ctx.stack_amount.max(1));
    let reduction_ms = (stacks - 1).saturating_mul(ARCANE_TEMPEST_STACK_PERIOD_STEP_MS);
    ctx.amplitude_ms = ctx.amplitude_ms.saturating_sub(reduction_ms);
}

/// `410530`, `410964`, `408461` — Mettle (`spell_item_infurious_crafted_gear_mettle`,
/// `spell_item.cpp:4596-4644`).
fn handle_infurious_mettle(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.owner.has_aura(SPELL_METTLE_COOLDOWN) {
                ctx.allow_proc = false;
                return;
            }
            if (ctx.proc_hit_mask & (PROC_HIT_INTERRUPT_LIKE_CPP | PROC_HIT_DISPEL_LIKE_CPP)) != 0 {
                ctx.allow_proc = true;
                return;
            }
            if !is_crowd_control_proc(ctx.proc_spell_id, ctx.amount) {
                ctx.allow_proc = false;
                return;
            }
            let proc_spell = ctx.proc_spell_id;
            let landed = ctx.target.as_ref().is_some_and(|t| t.has_aura(proc_spell));
            ctx.allow_proc = landed;
        }
        AuraHookKindLikeCpp::AfterProc => {
            if ctx.owner.guid.is_empty() {
                return;
            }
            let owner_guid = ctx.owner.guid;
            ctx.push_action(aura_cast_simple(
                owner_guid,
                owner_guid,
                SPELL_METTLE_COOLDOWN,
                None,
            ));
        }
        _ => {}
    }
}
