// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Druid `SpellScript` + `AuraScript` implementations (part 2 of 4):
//! `spell_dru_embrace_of_the_dream_effect` through `spell_dru_lunar_inspiration`
//! (16 `ScriptName` registrations from `spell_druid.cpp:626-1164`, including the
//! `spell_dru_entangling_roots` `RegisterSpellAndAuraScriptPair`).

use wow_constants::{Class, ShapeShiftForm, SpellCastResult};
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_ENEMY_SPELL, AURA_REMOVE_BY_EXPIRE, SPELL_DRUID_MANGLE,
    SPELL_DRUID_MOONFIRE_DAMAGE, SPELL_DRUID_REGROWTH, SPELL_DRUID_REJUVENATION,
    SPELL_DRUID_REJUVENATION_GERMINATION, TRIGGERED_DONT_REPORT_CAST_ERROR,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS, aura_cast_triggered, cast_action, handle_base_transformer,
    is_mangle_spell, is_rejuvenation_spell, is_starfire_spell, roll_chance_i,
};

// C++ `enum DruidSpells` constants for part 2 (`spell_druid.cpp:39-125`).
const SPELL_DRUID_BLESSING_OF_CENARIUS: u32 = 40_452;
const SPELL_DRUID_BLESSING_OF_ELUNE: u32 = 40_446;
const SPELL_DRUID_BLESSING_OF_REMULOS: u32 = 40_445;
const SPELL_DRUID_CURIOUS_BRAMBLEPATCH: u32 = 330_670;
const SPELL_DRUID_EMBRACE_OF_THE_DREAM_HEAL: u32 = 392_147;
const SPELL_DRUID_ENTANGLING_ROOTS: u32 = 339;
const SPELL_DRUID_FORMS_TRINKET_BEAR: u32 = 37_340;
const SPELL_DRUID_FORMS_TRINKET_CAT: u32 = 37_341;
const SPELL_DRUID_FORMS_TRINKET_MOONKIN: u32 = 37_343;
const SPELL_DRUID_FORMS_TRINKET_NONE: u32 = 37_344;
const SPELL_DRUID_FORMS_TRINKET_TREE: u32 = 37_342;
const SPELL_DRUID_GALACTIC_GUARDIAN_AURA: u32 = 213_708;
const SPELL_DRUID_GERMINATION: u32 = 155_675;
const SPELL_DRUID_GLYPH_OF_STARS: u32 = 114_301;
const SPELL_DRUID_GLYPH_OF_STARS_VISUAL: u32 = 114_302;
const SPELL_DRUID_GORE_PROC: u32 = 93_622;
const SPELL_DRUID_INCARNATION: u32 = 117_679;
const SPELL_DRUID_INCARNATION_KING_OF_THE_JUNGLE: u32 = 102_543;
const SPELL_DRUID_INCARNATION_TREE_OF_LIFE: u32 = 33_891;
const SPELL_DRUID_INNER_PEACE: u32 = 197_073;
const SPELL_DRUID_INNERVATE: u32 = 29_166;
const SPELL_DRUID_INNERVATE_RANK_2: u32 = 326_228;
const SPELL_DRUID_LIFEBLOOM_FINAL_HEAL: u32 = 33_778;
const SPELL_DRUID_LUNAR_INSPIRATION_OVERRIDE: u32 = 155_627;
const SPELL_DRUID_MASS_ENTANGLEMENT: u32 = 102_359;

/// Default `102543` Incarnation: King of the Jungle `EFFECT_1` energy-cost mod (`-50%`).
const DEFAULT_INCARNATION_KOTJ_ENERGY_MOD_PCT: i32 = -50;
/// Default `210706` Gore `EFFECT_0` proc chance (`15%`).
const DEFAULT_GORE_PROC_CHANCE_PCT: i32 = 15;
/// Default `326228` Innervate Rank 2 `EFFECT_0` self-cast duration reduction (`50%`).
const DEFAULT_INNERVATE_RANK_2_PCT: i32 = 50;
/// Scratch flag bit marking that the Innervate target is explicitly a non-healer spec.
const INNERVATE_TARGET_NOT_HEALER_BIT: u32 = 1 << 0;
/// Scratch flag bit marking that the Innervate target is explicitly a healer spec.
const INNERVATE_TARGET_IS_HEALER_BIT: u32 = 1 << 1;

const HEALER_SPEC_PASSIVES: [u32; 7] = [
    137_012, // Restoration Druid
    137_024, // Mistweaver Monk
    137_030, // Discipline Priest
    137_031, // Holy Priest
    137_033, // Holy Paladin
    137_041, // Restoration Shaman
    356_810, // Preservation Evoker
];

const NON_HEALER_SPEC_PASSIVES: [u32; 10] = [
    137_009, // Balance Druid
    137_010, // Feral Druid
    137_011, // Guardian Druid
    137_023, // Brewmaster Monk
    137_025, // Windwalker Monk
    137_032, // Shadow Priest
    137_034, // Protection Paladin
    137_035, // Retribution Paladin
    137_039, // Elemental Shaman
    137_040, // Enhancement Shaman
];

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_dru_embrace_of_the_dream_effect",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_embrace_of_the_dream_effect,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_dru_entangling_roots",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectTargetSelect, Sh::ObjectAreaTargetSelect],
            handle_entangling_roots,
        ),
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc], handle_entangling_roots_aura),
    );
    reg.register_spell_script(
        "spell_dru_ferocious_bite",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectLaunchTarget, Sh::EffectHitTarget],
            handle_ferocious_bite,
        ),
    );
    reg.register_aura_script(
        "spell_dru_forms_trinket",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_forms_trinket),
    );
    reg.register_aura_script(
        "spell_dru_galactic_guardian",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_galactic_guardian),
    );
    reg.register_spell_script(
        "spell_dru_germination",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectTargetSelect], handle_germination),
    );
    reg.register_aura_script(
        "spell_dru_glyph_of_stars",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_glyph_of_stars,
        ),
    );
    reg.register_aura_script(
        "spell_dru_gore",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc, Ah::OnEffectProc], handle_gore),
    );
    reg.register_spell_script(
        "spell_dru_incapacitating_roar",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast], handle_incapacitating_roar),
    );
    reg.register_aura_script(
        "spell_dru_incarnation",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_incarnation),
    );
    reg.register_aura_script(
        "spell_dru_incarnation_tree_of_life",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectApply], handle_incarnation_tree_of_life),
    );
    reg.register_spell_script(
        "spell_dru_inner_peace",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectTargetSelect], handle_inner_peace),
    );
    reg.register_spell_script(
        "spell_dru_innervate",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::OnHit], handle_innervate),
    );
    reg.register_aura_script(
        "spell_dru_item_t6_trinket",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_item_t6_trinket),
    );
    reg.register_aura_script(
        "spell_dru_lifebloom",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_lifebloom),
    );
    reg.register_aura_script(
        "spell_dru_lunar_inspiration",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_lunar_inspiration,
        ),
    );
}

fn has_druid_periodic_heal_hot(unit: &UnitScriptSnapshotLikeCpp) -> bool {
    unit.has_aura(SPELL_DRUID_REGROWTH)
        || unit.has_aura(SPELL_DRUID_REJUVENATION)
        || unit.has_aura(SPELL_DRUID_REJUVENATION_GERMINATION)
}

/// 392146 - Embrace of the Dream (Selector)
/// (`spell_dru_embrace_of_the_dream_effect`, `spell_druid.cpp:627-661`).
fn handle_embrace_of_the_dream_effect(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            let caster_guid = ctx.caster.guid;
            let caster_has_hot = has_druid_periodic_heal_hot(&ctx.caster);
            let target_filter = ctx
                .target
                .as_ref()
                .map(|t| (t.guid, has_druid_periodic_heal_hot(t)));
            ctx.target_list.retain(|&guid| {
                if guid.is_empty() || (!guid.is_player() && !guid.is_creature_or_pet()) {
                    return false;
                }
                if guid == caster_guid && !caster_has_hot {
                    return false;
                }
                if let Some((t_guid, has_hot)) = target_filter
                    && guid == t_guid
                    && !has_hot
                {
                    return false;
                }
                true
            });
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            let caster_guid = ctx.caster.guid;
            ctx.push_action(cast_action(
                caster_guid,
                target_guid,
                SPELL_DRUID_EMBRACE_OF_THE_DREAM_HEAL,
                TRIGGERED_IGNORE_CAST_IN_PROGRESS | TRIGGERED_DONT_REPORT_CAST_ERROR,
                None,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// 339 / 102359 - Entangling Roots / Mass Entanglement `SpellScript` half
/// (`spell_dru_entangling_roots`, `spell_druid.cpp:665-690`).
fn handle_entangling_roots(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 1 || ctx.caster.has_aura(SPELL_DRUID_CURIOUS_BRAMBLEPATCH) {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectTargetSelect => {
            ctx.target = None;
            ctx.target_list.clear();
        }
        SpellHookKindLikeCpp::ObjectAreaTargetSelect
            if ctx.spell_id == SPELL_DRUID_MASS_ENTANGLEMENT =>
        {
            ctx.target_list.clear();
        }
        _ => {}
    }
}

/// 339 / 102359 - Entangling Roots `AuraScript` half
/// (`spell_dru_entangling_roots_aura`, `spell_druid.cpp:692-714`).
fn handle_entangling_roots_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if matches!(
        ctx.proc_spell_id,
        SPELL_DRUID_ENTANGLING_ROOTS | SPELL_DRUID_MASS_ENTANGLEMENT
    ) {
        ctx.allow_proc = false;
    }
}

/// 22568 - Ferocious Bite (`spell_dru_ferocious_bite`, `spell_druid.cpp:717-761`).
fn handle_ferocious_bite(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectLaunchTarget if ctx.effect_index == 1 => {
            let mut max_extra_consumed_power = ctx.effect_value;
            if ctx
                .caster
                .has_aura(SPELL_DRUID_INCARNATION_KING_OF_THE_JUNGLE)
            {
                let mod_pct = if ctx.state.i32_slots[0] == 0 {
                    DEFAULT_INCARNATION_KOTJ_ENERGY_MOD_PCT
                } else {
                    ctx.state.i32_slots[0]
                };
                let multiplier = 1.0_f64 + f64::from(mod_pct) / 100.0_f64;
                max_extra_consumed_power =
                    (f64::from(max_extra_consumed_power) * multiplier) as i32;
                ctx.effect_value = max_extra_consumed_power;
            }
            if max_extra_consumed_power > 0 {
                let energy = f64::from(ctx.caster.power.max(0));
                let max_extra = f64::from(max_extra_consumed_power);
                ctx.state.f32_slots[0] = (energy.min(max_extra) / max_extra) as f32;
            } else {
                ctx.state.f32_slots[0] = 0.0;
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 1 => {
            let mult = f64::from(ctx.state.f32_slots[0]);
            ctx.effect_value = (f64::from(ctx.effect_value) * mult) as i32;
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            let mult = f64::from(ctx.state.f32_slots[0]);
            ctx.hit_damage = (f64::from(ctx.hit_damage) * (1.0_f64 + mult)) as i32;
        }
        _ => {}
    }
}

const fn forms_trinket_spell_for_form(form: u8) -> Option<u32> {
    if form == ShapeShiftForm::BearForm as u8 || form == ShapeShiftForm::DireBearForm as u8 {
        Some(SPELL_DRUID_FORMS_TRINKET_BEAR)
    } else if form == ShapeShiftForm::CatForm as u8 {
        Some(SPELL_DRUID_FORMS_TRINKET_CAT)
    } else if form == ShapeShiftForm::MoonkinForm as u8 {
        Some(SPELL_DRUID_FORMS_TRINKET_MOONKIN)
    } else if form == ShapeShiftForm::None as u8 {
        Some(SPELL_DRUID_FORMS_TRINKET_NONE)
    } else if form == ShapeShiftForm::TreeForm as u8 {
        Some(SPELL_DRUID_FORMS_TRINKET_TREE)
    } else {
        None
    }
}

/// 37336 - Druid Forms Trinket (`spell_dru_forms_trinket`,
/// `spell_druid.cpp:764-834`).
fn handle_forms_trinket(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if forms_trinket_spell_for_form(ctx.owner.shapeshift_form).is_none() {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            if let Some(trigger_spell) = forms_trinket_spell_for_form(ctx.owner.shapeshift_form) {
                let owner_guid = ctx.owner.guid;
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    trigger_spell,
                    None,
                    Some(ctx.spell_id),
                );
            }
        }
        _ => {}
    }
}

/// 203964 - Galactic Guardian (`spell_dru_galactic_guardian`,
/// `spell_druid.cpp:837-862`).
fn handle_galactic_guardian(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 || ctx.proc_damage == 0 {
        return;
    }
    let Some(victim_guid) = ctx
        .target
        .as_ref()
        .map(|v| v.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner_guid,
        victim_guid,
        SPELL_DRUID_MOONFIRE_DAMAGE,
        None,
        None,
    );
    aura_cast_triggered(
        ctx,
        owner_guid,
        victim_guid,
        SPELL_DRUID_GALACTIC_GUARDIAN_AURA,
        None,
        None,
    );
}

/// 774 - Rejuvenation (`spell_dru_germination`, `spell_druid.cpp:865-904`).
///
/// Optional duration comparison slots on `ctx.state`:
/// - `i32_slots[0]`: remaining duration (ms) of active `Rejuvenation` (`774`)
/// - `i32_slots[1]`: remaining duration (ms) of active `Germination` (`155777`)
fn handle_germination(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectTargetSelect || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_DRUID_GERMINATION) {
        return;
    }
    let Some(target) = ctx.target.as_ref().filter(|t| !t.guid.is_empty()) else {
        return;
    };
    let target_guid = target.guid;
    let has_rejuv = target.has_aura(SPELL_DRUID_REJUVENATION);
    let has_germ = target.has_aura(SPELL_DRUID_REJUVENATION_GERMINATION);
    if !has_rejuv {
        return;
    }
    if has_germ {
        let rejuv_dur = ctx.state.i32_slots[0];
        let germ_dur = ctx.state.i32_slots[1];
        if rejuv_dur <= 0 || germ_dur >= rejuv_dur {
            return;
        }
    }
    let caster_guid = ctx.caster.guid;
    ctx.push_action(cast_action(
        caster_guid,
        target_guid,
        SPELL_DRUID_REJUVENATION_GERMINATION,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS | TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
        None,
    ));
    ctx.target = None;
    ctx.target_list.clear();
}

/// 24858 - Moonkin Form (`spell_dru_glyph_of_stars`, `spell_druid.cpp:907-931`).
fn handle_glyph_of_stars(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.owner.has_aura(SPELL_DRUID_GLYPH_OF_STARS) {
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    SPELL_DRUID_GLYPH_OF_STARS_VISUAL,
                    None,
                    None,
                );
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_DRUID_GLYPH_OF_STARS_VISUAL,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// 210706 - Gore (`spell_dru_gore`, `spell_druid.cpp:934-958`).
fn handle_gore(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            let chance = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_GORE_PROC_CHANCE_PCT
            };
            if !roll_chance_i(chance) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let owner_guid = ctx.owner.guid;
            aura_cast_triggered(
                ctx,
                owner_guid,
                owner_guid,
                SPELL_DRUID_GORE_PROC,
                None,
                None,
            );
            ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                target: owner_guid,
                spell_id: SPELL_DRUID_MANGLE,
            });
        }
        _ => {}
    }
}

/// 99 - Incapacitating Roar (`spell_dru_incapacitating_roar`,
/// `spell_druid.cpp:961-965`).
fn handle_incapacitating_roar(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_base_transformer(ctx, hook, false);
}

/// 117679 - Incarnation (Passive) (`spell_dru_incarnation`,
/// `spell_druid.cpp:1003-1019`).
fn handle_incarnation(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: SPELL_DRUID_INCARNATION_TREE_OF_LIFE,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// 33891 - Incarnation: Tree of Life (`spell_dru_incarnation_tree_of_life`,
/// `spell_druid.cpp:1022-1039`).
fn handle_incarnation_tree_of_life(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectApply || ctx.effect_index != 2 {
        return;
    }
    if !ctx.owner.has_aura(SPELL_DRUID_INCARNATION) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            owner_guid,
            owner_guid,
            SPELL_DRUID_INCARNATION,
            None,
            None,
        );
    }
}

/// 740 - Tranquility (`spell_dru_inner_peace`, `spell_druid.cpp:1042-1064`).
fn handle_inner_peace(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectTargetSelect {
        return;
    }
    if (ctx.effect_index == 3 || ctx.effect_index == 4)
        && !ctx.caster.has_aura(SPELL_DRUID_INNER_PEACE)
    {
        ctx.target = None;
        ctx.target_list.clear();
    }
}

fn target_has_healer_role(target: &UnitScriptSnapshotLikeCpp, state_flags: u32) -> bool {
    if (state_flags & INNERVATE_TARGET_NOT_HEALER_BIT) != 0 {
        return false;
    }
    if (state_flags & INNERVATE_TARGET_IS_HEALER_BIT) != 0 {
        return true;
    }
    if HEALER_SPEC_PASSIVES
        .iter()
        .any(|&id| target.has_aura(id) || target.has_known_spell(id))
    {
        return true;
    }
    if NON_HEALER_SPEC_PASSIVES
        .iter()
        .any(|&id| target.has_aura(id) || target.has_known_spell(id))
    {
        return false;
    }
    let class = target.class_id;
    class == Class::Paladin as u8
        || class == Class::Priest as u8
        || class == Class::Shaman as u8
        || class == Class::Monk as u8
        || class == Class::Druid as u8
        || class == Class::Evoker as u8
}

/// 29166 - Innervate (`spell_dru_innervate`, `spell_druid.cpp:968-1000`).
fn handle_innervate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let valid = ctx
                .target
                .as_ref()
                .is_some_and(|t| t.is_player && target_has_healer_role(t, ctx.state.flag_bits));
            if !valid {
                ctx.reject_cast(SpellCastResult::BadTargets as u8);
            }
        }
        SpellHookKindLikeCpp::OnHit => {
            let caster_guid = ctx.caster.guid;
            let hit_is_other = ctx
                .target
                .as_ref()
                .is_some_and(|t| !t.guid.is_empty() && t.guid != caster_guid);
            if hit_is_other && ctx.caster.has_aura(SPELL_DRUID_INNERVATE_RANK_2) {
                let r2_amt = if ctx.effect_value > 0 {
                    ctx.effect_value
                } else {
                    DEFAULT_INNERVATE_RANK_2_PCT
                };
                ctx.push_action(cast_action(
                    caster_guid,
                    caster_guid,
                    SPELL_DRUID_INNERVATE,
                    TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP
                        | TRIGGERED_IGNORE_CAST_IN_PROGRESS,
                    Some(-r2_amt),
                    None,
                    None,
                ));
            }
        }
        _ => {}
    }
}

/// Resolve `(triggered_spell_id, proc_chance_pct)` for Druid Tier 6 Trinket (`40442`).
pub(crate) const fn item_t6_trinket_proc_entry(proc_spell_id: u32) -> Option<(u32, i32)> {
    if is_starfire_spell(proc_spell_id) {
        Some((SPELL_DRUID_BLESSING_OF_REMULOS, 25))
    } else if is_rejuvenation_spell(proc_spell_id) {
        Some((SPELL_DRUID_BLESSING_OF_ELUNE, 25))
    } else if is_mangle_spell(proc_spell_id) {
        Some((SPELL_DRUID_BLESSING_OF_CENARIUS, 40))
    } else {
        None
    }
}

/// 40442 - Druid Tier 6 Trinket (`spell_dru_item_t6_trinket`,
/// `spell_druid.cpp:1067-1118`).
fn handle_item_t6_trinket(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let Some((spell_id, chance)) = item_t6_trinket_proc_entry(ctx.proc_spell_id) else {
        return;
    };
    if roll_chance_i(chance) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            owner_guid,
            ObjectGuid::EMPTY,
            spell_id,
            None,
            Some(ctx.spell_id),
        );
    }
}

/// 33763 - Lifebloom (`spell_dru_lifebloom`, `spell_druid.cpp:1121-1139`).
fn handle_lifebloom(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if matches!(
        ctx.remove_mode,
        AURA_REMOVE_BY_EXPIRE | AURA_REMOVE_BY_ENEMY_SPELL
    ) && !ctx.caster_guid.is_empty()
    {
        let caster_guid = ctx.caster_guid;
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            caster_guid,
            owner_guid,
            SPELL_DRUID_LIFEBLOOM_FINAL_HEAL,
            None,
            None,
        );
    }
}

/// 155580 - Lunar Inspiration (`spell_dru_lunar_inspiration`,
/// `spell_druid.cpp:1142-1164`).
fn handle_lunar_inspiration(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            aura_cast_triggered(
                ctx,
                owner_guid,
                owner_guid,
                SPELL_DRUID_LUNAR_INSPIRATION_OVERRIDE,
                None,
                None,
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_DRUID_LUNAR_INSPIRATION_OVERRIDE,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}
