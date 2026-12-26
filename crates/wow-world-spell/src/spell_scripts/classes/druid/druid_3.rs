// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Druid `SpellScript` + `AuraScript` implementations (part 3 of 4):
//! `spell_dru_luxuriant_soil` through `spell_dru_swift_flight_passive`
//! (16 `ScriptName` registrations from `spell_druid.cpp:1166-1562`, including the
//! `spell_dru_savage_roar` `RegisterSpellAndAuraScriptPair`).

use wow_constants::{ShapeShiftForm, SpellCastResult};
use wow_core::ObjectGuid;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_GCD_LIKE_CPP,
    TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, SPELL_DRUID_MOONFIRE_DAMAGE, SPELL_DRUID_REJUVENATION,
    TRIGGERED_DONT_REPORT_CAST_ERROR, TRIGGERED_IGNORE_CAST_IN_PROGRESS, aura_cast_triggered,
    calculate_pct_i32, cast_action, caster_snapshot, effective_self_caster,
    handle_base_transformer, inferred_riding_skill, roll_chance_i, select_random_targets,
};

// C++ `enum DruidSpells` constants for part 3 (`spell_druid.cpp:39-125`).
const SPELL_DRUID_BALANCE_T10_BONUS: u32 = 70_718;
const SPELL_DRUID_BALANCE_T10_BONUS_PROC: u32 = 70_721;
const SPELL_DRUID_IDOL_OF_FERAL_SHADOWS: u32 = 34_241;
const SPELL_DRUID_IDOL_OF_WORSHIP: u32 = 60_774;
const SPELL_DRUID_POWER_OF_THE_ARCHDRUID: u32 = 392_302;
const SPELL_DRUID_SAVAGE_ROAR: u32 = 62_071;
const SPELL_DRUID_SHOOTING_STARS: u32 = 202_342;
const SPELL_DRUID_SHOOTING_STARS_DAMAGE: u32 = 202_497;
const SPELL_DRUID_SKULL_BASH_CHARGE: u32 = 221_514;
const SPELL_DRUID_SKULL_BASH_INTERRUPT: u32 = 93_985;
const SPELL_DRUID_SPRING_BLOSSOMS: u32 = 207_385;
const SPELL_DRUID_SPRING_BLOSSOMS_HEAL: u32 = 207_386;
const SPELL_DRUID_SUNFIRE_DAMAGE: u32 = 164_815;
const SPELL_DRUID_SURVIVAL_INSTINCTS: u32 = 50_322;

/// Default `392315` Luxuriant Soil `EFFECT_0` proc chance (`1%`).
const DEFAULT_LUXURIANT_SOIL_CHANCE_PCT: i32 = 1;
/// Default `392302` Power of the Archdruid `EFFECT_0` bonus target count (`2`).
const DEFAULT_POWER_OF_THE_ARCHDRUID_MAX_TARGETS: usize = 2;
/// `34241` Idol of Feral Shadows `EFFECT_0` bonus Rip damage per combo point (`7`).
const IDOL_OF_FERAL_SHADOWS_PER_CP: i32 = 7;
/// `60774` Idol of Worship `EFFECT_0` bonus Rip damage per combo point (`21`).
const IDOL_OF_WORSHIP_PER_CP: i32 = 21;
/// Default `202342` Shooting Stars `EFFECT_0` tick proc chance (`15%`).
const DEFAULT_SHOOTING_STARS_CHANCE_PCT: i32 = 15;
/// `spell_dru_starfall_dummy` target cap (`2`).
const STARFALL_MAX_TARGETS: usize = 2;
/// Default Starfall triggering aura spell (`48505`) when `ctx.state.i32_slots[0]` is unset.
const DEFAULT_STARFALL_AURA_SPELL: u32 = 48_505;
/// Scratch flag bit signaling mounted caster for `spell_dru_starfall_dummy`.
const STARFALL_CASTER_MOUNTED_BIT: u32 = 1 << 0;
/// Scratch flag bit signaling `UNIT_STATE_CONTROLLED` caster for `spell_dru_starfall_dummy`.
const STARFALL_CASTER_CONTROLLED_BIT: u32 = 1 << 1;
/// Default `340694` / `384667` Sudden Ambush per-combo-point proc chance (`6%`).
const DEFAULT_SUDDEN_AMBUSH_PER_CP_PCT: i32 = 6;
/// `40121` Swift Flight Form (Passive) Master Riding speed (`310%`).
const SWIFT_FLIGHT_MASTER_SPEED_PCT: i32 = 310;
/// Required `SKILL_RIDING` rank (`375`) for 310% flight speed.
const SKILL_RIDING_MASTER_THRESHOLD: i32 = 375;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_dru_luxuriant_soil",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_luxuriant_soil,
        ),
    );
    reg.register_spell_script(
        "spell_dru_moonfire",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_moonfire),
    );
    reg.register_aura_script(
        "spell_dru_omen_of_clarity",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_omen_of_clarity),
    );
    reg.register_aura_script(
        "spell_dru_power_of_the_archdruid",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_power_of_the_archdruid,
        ),
    );
    reg.register_spell_script(
        "spell_dru_prowl",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast], handle_prowl),
    );
    reg.register_aura_script(
        "spell_dru_rip",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_rip),
    );
    reg.register_spell_and_aura_script(
        "spell_dru_savage_roar",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_savage_roar),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_savage_roar_aura,
        ),
    );
    reg.register_aura_script(
        "spell_dru_shooting_stars",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_shooting_stars),
    );
    reg.register_spell_script(
        "spell_dru_skull_bash",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_skull_bash),
    );
    reg.register_spell_script(
        "spell_dru_spring_blossoms",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_spring_blossoms),
    );
    reg.register_spell_script(
        "spell_dru_stampeding_roar",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast], handle_stampeding_roar),
    );
    reg.register_spell_script(
        "spell_dru_starfall_dummy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_starfall_dummy,
        ),
    );
    reg.register_aura_script(
        "spell_dru_sudden_ambush",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_sudden_ambush),
    );
    reg.register_spell_script(
        "spell_dru_sunfire",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_sunfire),
    );
    reg.register_aura_script(
        "spell_dru_survival_instincts",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_survival_instincts,
        ),
    );
    reg.register_aura_script(
        "spell_dru_swift_flight_passive",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_swift_flight_passive),
    );
}

/// 392315 - Luxuriant Soil (`spell_dru_luxuriant_soil`,
/// `spell_druid.cpp:1167-1202`).
fn handle_luxuriant_soil(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            let chance = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_LUXURIANT_SOIL_CHANCE_PCT
            };
            if !roll_chance_i(chance) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let owner_guid = ctx.owner.guid;
            let chosen_target = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
                .unwrap_or(owner_guid);
            ctx.push_action(cast_action(
                owner_guid,
                chosen_target,
                SPELL_DRUID_REJUVENATION,
                TRIGGERED_IGNORE_GCD_LIKE_CPP
                    | TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP
                    | TRIGGERED_IGNORE_CAST_IN_PROGRESS,
                None,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// 8921 - Moonfire (`spell_dru_moonfire`, `spell_druid.cpp:1205-1221`).
fn handle_moonfire(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    ctx.cast_triggered(caster_guid, target_guid, SPELL_DRUID_MOONFIRE_DAMAGE);
}

/// 16864 - Omen of Clarity (`spell_dru_omen_of_clarity`,
/// `spell_druid.cpp:1224-1242`).
fn handle_omen_of_clarity(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    if ctx.owner.has_aura(SPELL_DRUID_BALANCE_T10_BONUS) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            owner_guid,
            ObjectGuid::EMPTY,
            SPELL_DRUID_BALANCE_T10_BONUS_PROC,
            None,
            None,
        );
    }
}

/// 392303 - Power of the Archdruid (`spell_dru_power_of_the_archdruid`,
/// `spell_druid.cpp:1245-1290`).
fn handle_power_of_the_archdruid(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            if !ctx.owner.has_aura(SPELL_DRUID_POWER_OF_THE_ARCHDRUID) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.proc_spell_id == 0 || !ctx.owner.has_aura(SPELL_DRUID_POWER_OF_THE_ARCHDRUID) {
                return;
            }
            let owner_guid = ctx.owner.guid;
            let caster_key = effective_self_caster(ctx);
            let proc_target_guid = ctx.target.as_ref().map(|t| t.guid);
            let runtime_state =
                get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
            let max_targets = runtime_state
                .as_ref()
                .map(|st| st.i32_slots[0])
                .filter(|&v| v > 0)
                .map_or(DEFAULT_POWER_OF_THE_ARCHDRUID_MAX_TARGETS, |v| {
                    usize::try_from(v).unwrap_or(DEFAULT_POWER_OF_THE_ARCHDRUID_MAX_TARGETS)
                });

            let mut candidates = Vec::new();
            if let Some(st) = runtime_state {
                for guid in st.guid_slots.into_iter().flatten() {
                    if !guid.is_empty() && Some(guid) != proc_target_guid {
                        candidates.push(guid);
                    }
                }
            }
            if candidates.is_empty()
                && let Some(pt) = proc_target_guid
                && !pt.is_empty()
                && pt != owner_guid
            {
                candidates.push(owner_guid);
            }
            select_random_targets(&mut candidates, max_targets);
            let proc_spell = ctx.proc_spell_id;
            let aura_spell = ctx.spell_id;
            for chosen in candidates {
                aura_cast_triggered(ctx, owner_guid, chosen, proc_spell, None, Some(aura_spell));
            }
        }
        _ => {}
    }
}

/// 5215 - Prowl (`spell_dru_prowl`, `spell_druid.cpp:1293-1297`).
fn handle_prowl(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_base_transformer(ctx, hook, true);
}

/// 1079 - Rip (`spell_dru_rip`, `spell_druid.cpp:1300-1332`).
fn handle_rip(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    let Some(caster) = caster_snapshot(ctx) else {
        return;
    };
    if !caster.is_player {
        return;
    }
    let cp = i32::from(caster.combo_points);
    let has_feral_shadows = caster.has_aura(SPELL_DRUID_IDOL_OF_FERAL_SHADOWS);
    let has_worship = caster.has_aura(SPELL_DRUID_IDOL_OF_WORSHIP);
    let attack_power = caster.attack_power;

    ctx.can_be_recalculated = false;
    if has_feral_shadows {
        ctx.amount = ctx
            .amount
            .saturating_add(cp.saturating_mul(IDOL_OF_FERAL_SHADOWS_PER_CP));
    } else if has_worship {
        ctx.amount = ctx
            .amount
            .saturating_add(cp.saturating_mul(IDOL_OF_WORSHIP_PER_CP));
    }
    ctx.amount = ctx
        .amount
        .saturating_add(calculate_pct_i32(attack_power, cp));
}

/// 52610 - Savage Roar `SpellScript` half (`spell_dru_savage_roar`,
/// `spell_druid.cpp:1335-1350`).
fn handle_savage_roar(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if ctx.caster.shapeshift_form != ShapeShiftForm::CatForm as u8 {
        ctx.reject_cast(SpellCastResult::OnlyShapeshift as u8);
    }
}

/// 52610 - Savage Roar `AuraScript` half (`spell_dru_savage_roar_aura`,
/// `spell_druid.cpp:1352-1376`).
fn handle_savage_roar_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            ctx.push_action(cast_action(
                owner_guid,
                owner_guid,
                SPELL_DRUID_SAVAGE_ROAR,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                Some(ctx.spell_id),
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_DRUID_SAVAGE_ROAR,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// 164815 / 164812 - Sunfire / Moonfire (`spell_dru_shooting_stars`,
/// `spell_druid.cpp:1380-1399`).
fn handle_shooting_stars(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 1 {
        return;
    }
    let caster_guid = ctx.caster_guid;
    let has_talent = caster_snapshot(ctx).is_some_and(|c| c.has_aura(SPELL_DRUID_SHOOTING_STARS));
    if !has_talent {
        return;
    }
    let chance =
        get_aura_script_state_like_cpp(caster_guid, SPELL_DRUID_SHOOTING_STARS, caster_guid)
            .map(|st| st.i32_slots[0])
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_SHOOTING_STARS_CHANCE_PCT);
    if roll_chance_i(chance) {
        let owner_guid = ctx.owner.guid;
        aura_cast_triggered(
            ctx,
            caster_guid,
            owner_guid,
            SPELL_DRUID_SHOOTING_STARS_DAMAGE,
            None,
            None,
        );
    }
}

/// 106839 - Skull Bash (`spell_dru_skull_bash`, `spell_druid.cpp:1402-1419`).
fn handle_skull_bash(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    ctx.cast_triggered(caster_guid, target_guid, SPELL_DRUID_SKULL_BASH_CHARGE);
    ctx.cast_triggered(caster_guid, target_guid, SPELL_DRUID_SKULL_BASH_INTERRUPT);
}

/// 81269 - Efflorescence (Heal) (`spell_dru_spring_blossoms`,
/// `spell_druid.cpp:1422-1439`).
fn handle_spring_blossoms(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster.has_aura(SPELL_DRUID_SPRING_BLOSSOMS) {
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
    ctx.push_action(cast_action(
        caster_guid,
        target_guid,
        SPELL_DRUID_SPRING_BLOSSOMS_HEAL,
        TRIGGERED_DONT_REPORT_CAST_ERROR,
        None,
        None,
        None,
    ));
}

/// 106898 - Stampeding Roar (`spell_dru_stampeding_roar`,
/// `spell_druid.cpp:1442-1446`).
fn handle_stampeding_roar(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_base_transformer(ctx, hook, false);
}

const fn is_beast_shapeshift_form(form: u8) -> bool {
    form == ShapeShiftForm::CatForm as u8
        || form == ShapeShiftForm::TravelForm as u8
        || form == ShapeShiftForm::AquaticForm as u8
        || form == ShapeShiftForm::BearForm as u8
        || form == ShapeShiftForm::DireBearForm as u8
        || form == ShapeShiftForm::FlightEpicForm as u8
        || form == ShapeShiftForm::FlightForm as u8
}

/// 50286 - Starfall (Dummy) (`spell_dru_starfall_dummy`,
/// `spell_druid.cpp:1449-1479`).
fn handle_starfall_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            select_random_targets(&mut ctx.target_list, STARFALL_MAX_TARGETS);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let is_mounted = (ctx.state.flag_bits & STARFALL_CASTER_MOUNTED_BIT) != 0;
            if is_beast_shapeshift_form(ctx.caster.shapeshift_form) || is_mounted {
                let starfall_aura = u32::try_from(ctx.state.i32_slots[0])
                    .ok()
                    .filter(|&id| id != 0)
                    .unwrap_or(DEFAULT_STARFALL_AURA_SPELL);
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: ctx.caster.guid,
                    spell_id: starfall_aura,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
                return;
            }
            if (ctx.state.flag_bits & STARFALL_CASTER_CONTROLLED_BIT) != 0 {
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
            if let Ok(dmg_spell) = u32::try_from(ctx.effect_value)
                && dmg_spell != 0
            {
                let caster_guid = ctx.caster.guid;
                ctx.cast_triggered(caster_guid, target_guid, dmg_spell);
            }
        }
        _ => {}
    }
}

/// 340694 / 384667 - Sudden Ambush (`spell_dru_sudden_ambush`,
/// `spell_druid.cpp:1483-1502`).
fn handle_sudden_ambush(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let cp = i32::from(ctx.owner.combo_points);
    if ctx.proc_spell_id == 0 || cp <= 0 {
        ctx.allow_proc = false;
        return;
    }
    let per_cp = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_SUDDEN_AMBUSH_PER_CP_PCT
    };
    if !roll_chance_i(cp.saturating_mul(per_cp)) {
        ctx.allow_proc = false;
    }
}

/// 93402 - Sunfire (`spell_dru_sunfire`, `spell_druid.cpp:1505-1516`).
fn handle_sunfire(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    ctx.cast_triggered(caster_guid, target_guid, SPELL_DRUID_SUNFIRE_DAMAGE);
}

/// 61336 - Survival Instincts (`spell_dru_survival_instincts`,
/// `spell_druid.cpp:1519-1541`).
fn handle_survival_instincts(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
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
                SPELL_DRUID_SURVIVAL_INSTINCTS,
                None,
                None,
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_DRUID_SURVIVAL_INSTINCTS,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// 40121 - Swift Flight Form (Passive) (`spell_dru_swift_flight_passive`,
/// `spell_druid.cpp:1544-1562`).
fn handle_swift_flight_passive(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 1 {
        return;
    }
    if !ctx.owner.is_player {
        return;
    }
    let caster_key = effective_self_caster(ctx);
    let state_riding = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
        .map_or(0, |st| st.i32_slots[0]);
    let riding_skill = state_riding.max(inferred_riding_skill(&ctx.owner));
    if riding_skill >= SKILL_RIDING_MASTER_THRESHOLD {
        ctx.amount = SWIFT_FLIGHT_MASTER_SPEED_PCT;
    }
}
