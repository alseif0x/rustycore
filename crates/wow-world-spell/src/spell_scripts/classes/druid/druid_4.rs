// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Druid `SpellScript` + `AuraScript` implementations (part 4 of 4):
//! `spell_dru_t3_6p_bonus` through `spell_dru_yseras_gift_group_heal`
//! (14 `ScriptName` registrations from `spell_druid.cpp:1564-2071`, including
//! the 3 `RegisterSpellAndAuraScriptPair` pairs `travel_form_dummy`,
//! `tiger_dash`, and `wild_growth`).

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_INTERRUPT, aura_cast_triggered, calculate_pct_i32,
    caster_snapshot, count_pct_from_max_health_i32, effective_self_caster, handle_base_transformer,
    inferred_riding_skill, select_random_targets,
};

// C++ `enum DruidSpells` constants for part 4 (`spell_druid.cpp:39-125`).
const SPELL_DRUID_BLESSING_OF_THE_CLAW: u32 = 28_750;
const SPELL_DRUID_BLOOD_FRENZY_AURA: u32 = 203_962;
const SPELL_DRUID_BLOOD_FRENZY_RAGE_GAIN: u32 = 203_961;
const SPELL_DRUID_EXHILARATE: u32 = 28_742;
const SPELL_DRUID_FORM_AQUATIC: u32 = 1_066;
const SPELL_DRUID_FORM_AQUATIC_PASSIVE: u32 = 276_012;
const SPELL_DRUID_FORM_FLIGHT: u32 = 33_943;
const SPELL_DRUID_FORM_STAG: u32 = 165_961;
const SPELL_DRUID_FORM_SWIFT_FLIGHT: u32 = 40_120;
const SPELL_DRUID_INFUSION: u32 = 37_238;
const SPELL_DRUID_LANGUISH: u32 = 71_023;
const SPELL_DRUID_REJUVENATION_T10_PROC: u32 = 70_691;
const SPELL_DRUID_RESTORATION_T10_2P_BONUS: u32 = 70_658;
const SPELL_DRUID_THRASH_BEAR_AURA: u32 = 192_090;
const SPELL_DRUID_TRAVEL_FORM: u32 = 783;
const SPELL_DRUID_TREE_OF_LIFE: u32 = 33_891;
const SPELL_DRUID_YSERAS_GIFT_HEAL_PARTY: u32 = 145_110;
const SPELL_DRUID_YSERAS_GIFT_HEAL_SELF: u32 = 145_109;

/// Default `28719` T3 8P Bonus mana refund percentage (`30%`).
const DEFAULT_T3_8P_REFUND_PCT: i32 = 30;
/// Default `70723` T10 Balance 4P Bonus total damage percentage (`7%`).
const DEFAULT_T10_BALANCE_4P_PCT: i32 = 7;
/// `71023` Languish tick count (`4000ms / 2000ms = 2`).
const LANGUISH_MAX_TICKS: i32 = 2;
/// Scratch flag bit marking that the player is in a party/raid group for T10 Resto 4P.
const T10_RESTO_4P_IN_GROUP_BIT: u32 = 1 << 0;
/// Travel Form environment bitflags (`flag_bits`).
const TRAVEL_FORM_FLAG_IN_WATER: u32 = 1 << 0;
const TRAVEL_FORM_FLAG_INDOORS: u32 = 1 << 1;
const TRAVEL_FORM_FLAG_NO_FLIGHT_ZONE: u32 = 1 << 2;
const TRAVEL_FORM_FLAG_DISALLOWED_AREA: u32 = 1 << 3;
/// `252216` Tiger Dash `EFFECT_0` initial speed (`200%`) and `EFFECT_1` step (`25%`).
const DEFAULT_TIGER_DASH_INITIAL_SPEED_PCT: i32 = 200;
const DEFAULT_TIGER_DASH_STEP_REDUCTION_PCT: i32 = 25;
const TIGER_DASH_INIT_BIT: u32 = 1 << 0;
/// `48438` Wild Growth base max targets (`5`) and `33891` Tree of Life bonus (`+2`).
const DEFAULT_WILD_GROWTH_MAX_TARGETS: i32 = 5;
const TREE_OF_LIFE_EXTRA_WILD_GROWTH_TARGETS: i32 = 2;
/// `70658` Druid T10 Restoration 2P Bonus reduction percentage (`30%`).
const DEFAULT_RESTORATION_T10_2P_PCT: i32 = 30;
const WILD_GROWTH_INIT_BIT: u32 = 1 << 0;
/// Default `145108` Ysera's Gift periodic heal percentage (`3%`).
const DEFAULT_YSERAS_GIFT_HEAL_PCT: i32 = 3;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_dru_t3_6p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t3_6p_bonus),
    );
    reg.register_aura_script(
        "spell_dru_t3_8p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t3_8p_bonus),
    );
    reg.register_aura_script(
        "spell_dru_t4_2p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t4_2p_bonus),
    );
    reg.register_aura_script(
        "spell_dru_t10_balance_4p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t10_balance_4p_bonus),
    );
    reg.register_spell_script(
        "spell_dru_t10_restoration_4p_bonus",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect],
            handle_t10_restoration_4p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_dru_t10_restoration_4p_bonus_dummy",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_t10_restoration_4p_bonus_dummy,
        ),
    );
    reg.register_spell_script(
        "spell_dru_thrash",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_thrash),
    );
    reg.register_aura_script(
        "spell_dru_thrash_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_thrash_aura),
    );
    reg.register_aura_script(
        "spell_dru_travel_form",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectRemove, Ah::AfterEffectRemove],
            handle_travel_form,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_dru_travel_form_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_travel_form_dummy),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::AfterEffectRemove],
            handle_travel_form_dummy_aura,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_dru_tiger_dash",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast], handle_tiger_dash),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic, Ah::AfterEffectRemove],
            handle_tiger_dash_aura,
        ),
    );
    reg.register_spell_and_aura_script(
        "spell_dru_wild_growth",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_wild_growth),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectUpdatePeriodic, Ah::AfterEffectRemove],
            handle_wild_growth_aura,
        ),
    );
    reg.register_aura_script(
        "spell_dru_yseras_gift",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_yseras_gift),
    );
    reg.register_spell_script(
        "spell_dru_yseras_gift_group_heal",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_yseras_gift_group),
    );
}

/// 28744 - Regrowth (T3 6P Bonus) (`spell_dru_t3_6p_bonus`,
/// `spell_druid.cpp:1565-1582`).
fn handle_t3_6p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    let proc_target = ctx.target.as_ref().map_or(owner_guid, |target| target.guid);
    aura_cast_triggered(
        ctx,
        owner_guid,
        proc_target,
        SPELL_DRUID_BLESSING_OF_THE_CLAW,
        None,
        Some(ctx.spell_id),
    );
}

const fn default_healing_touch_mana_cost(spell_id: u32) -> Option<i32> {
    match spell_id {
        5_185 => Some(25),
        5_186 => Some(55),
        5_187 => Some(110),
        5_188 => Some(185),
        5_189 => Some(270),
        6_778 => Some(335),
        8_903 => Some(405),
        9_758 => Some(495),
        9_888 => Some(600),
        9_889 => Some(720),
        25_297 => Some(800),
        26_978 => Some(820),
        26_979 => Some(935),
        48_377 => Some(1_150),
        48_378 => Some(1_280),
        _ => None,
    }
}

/// 28719 - Healing Touch (T3 8P Bonus) (`spell_dru_t3_8p_bonus`,
/// `spell_druid.cpp:1585-1615`).
fn handle_t3_8p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_spell_id == 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    let state_mana_cost = get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_key)
        .map(|st| st.i32_slots[0])
        .filter(|&v| v > 0);
    let Some(mana_cost) =
        state_mana_cost.or_else(|| default_healing_touch_mana_cost(ctx.proc_spell_id))
    else {
        return;
    };
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_T3_8P_REFUND_PCT
    };
    let refund = calculate_pct_i32(mana_cost, pct);
    aura_cast_triggered(
        ctx,
        owner_guid,
        ObjectGuid::EMPTY,
        SPELL_DRUID_EXHILARATE,
        Some(refund),
        Some(ctx.spell_id),
    );
}

/// 37288 / 37295 - Mana Restore (T4 2P Bonus) (`spell_dru_t4_2p_bonus`,
/// `spell_druid.cpp:1619-1636`).
fn handle_t4_2p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner_guid,
        ObjectGuid::EMPTY,
        SPELL_DRUID_INFUSION,
        None,
        Some(ctx.spell_id),
    );
}

/// 70723 - Item - Druid T10 Balance 4P Bonus
/// (`spell_dru_t10_balance_4p_bonus`, `spell_druid.cpp:1639-1672`).
fn handle_t10_balance_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_damage == 0 {
        return;
    }
    let Some(proc_target) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_T10_BALANCE_4P_PCT
    };
    let dmg_i32 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
    let per_tick = calculate_pct_i32(dmg_i32, pct) / LANGUISH_MAX_TICKS;
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner_guid,
        proc_target,
        SPELL_DRUID_LANGUISH,
        Some(per_tick),
        Some(ctx.spell_id),
    );
}

/// 70691 - Item T10 Restoration 4P Bonus
/// (`spell_dru_t10_restoration_4p_bonus`, `spell_druid.cpp:1675-1714`).
fn handle_t10_restoration_4p_bonus(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let has_other_players = ctx
        .target_list
        .iter()
        .any(|&g| g.is_player() && g != caster_guid);
    let in_group = (ctx.state.flag_bits & T10_RESTO_4P_IN_GROUP_BIT) != 0 || has_other_players;
    if !in_group {
        ctx.target_list.clear();
        ctx.target_list.push(caster_guid);
        return;
    }
    let expl_target = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .or(ctx.state.guid_slot)
        .filter(|g| !g.is_empty());
    ctx.target_list
        .retain(|&g| g.is_player() && Some(g) != expl_target);
    if ctx.target_list.is_empty() {
        ctx.reject_cast(SpellCastResult::DontReport as u8);
        return;
    }
    select_random_targets(&mut ctx.target_list, 1);
}

/// 70664 - Druid T10 Restoration 4P Bonus (Rejuvenation)
/// (`spell_dru_t10_restoration_4p_bonus_dummy`, `spell_druid.cpp:1717-1755`).
fn handle_t10_restoration_4p_bonus_dummy(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id == 0
                || ctx.proc_spell_id == SPELL_DRUID_REJUVENATION_T10_PROC
                || ctx.proc_heal == 0
                || !ctx.owner.is_player
            {
                ctx.allow_proc = false;
                return;
            }
            let caster_key = effective_self_caster(ctx);
            let in_group = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                .is_some_and(|st| (st.flag_bits & T10_RESTO_4P_IN_GROUP_BIT) != 0);
            let proc_target_differs = ctx
                .target
                .as_ref()
                .is_some_and(|t| !t.guid.is_empty() && t.guid != ctx.owner.guid);
            if !in_group && !proc_target_differs {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let heal_bp0 = i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX);
            let owner_guid = ctx.owner.guid;
            aura_cast_triggered(
                ctx,
                owner_guid,
                ObjectGuid::EMPTY,
                SPELL_DRUID_REJUVENATION_T10_PROC,
                Some(heal_bp0),
                Some(ctx.spell_id),
            );
        }
        _ => {}
    }
}

/// 77758 - Thrash (`spell_dru_thrash`, `spell_druid.cpp:1758-1779`).
fn handle_thrash(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.cast_triggered(caster_guid, target_guid, SPELL_DRUID_THRASH_BEAR_AURA);
}

/// 192090 - Thrash (Aura) (`spell_dru_thrash_aura`, `spell_druid.cpp:1782-1800`).
fn handle_thrash_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster_guid;
    let has_blood_frenzy =
        caster_snapshot(ctx).is_some_and(|c| c.has_aura(SPELL_DRUID_BLOOD_FRENZY_AURA));
    if has_blood_frenzy {
        aura_cast_triggered(
            ctx,
            caster_guid,
            caster_guid,
            SPELL_DRUID_BLOOD_FRENZY_RAGE_GAIN,
            None,
            None,
        );
    }
}

/// Exact C++ `spell_dru_travel_form::GetFormSpellId` (`spell_druid.cpp:1855-1868`).
pub(crate) fn travel_form_get_form_spell_id(
    player: &UnitScriptSnapshotLikeCpp,
    env_flags: u32,
    riding_skill_override: i32,
    requires_outdoor: bool,
) -> u32 {
    let in_water = (env_flags & TRAVEL_FORM_FLAG_IN_WATER) != 0;
    let indoors = (env_flags & TRAVEL_FORM_FLAG_INDOORS) != 0;
    let no_flight = (env_flags & TRAVEL_FORM_FLAG_NO_FLIGHT_ZONE) != 0;
    let disallowed_area = (env_flags & TRAVEL_FORM_FLAG_DISALLOWED_AREA) != 0;

    let has_aquatic = player.has_known_spell(SPELL_DRUID_FORM_AQUATIC_PASSIVE)
        || player.has_aura(SPELL_DRUID_FORM_AQUATIC_PASSIVE);
    if has_aquatic && in_water {
        return SPELL_DRUID_FORM_AQUATIC;
    }

    let riding = riding_skill_override.max(inferred_riding_skill(player));
    let outdoor_ok = !requires_outdoor || !indoors;
    if !player.is_in_combat && riding >= 225 && outdoor_ok && !no_flight && !disallowed_area {
        return if riding >= 300 {
            SPELL_DRUID_FORM_SWIFT_FLIGHT
        } else {
            SPELL_DRUID_FORM_FLIGHT
        };
    }

    if !in_water && outdoor_ok && !disallowed_area {
        return SPELL_DRUID_FORM_STAG;
    }

    0
}

fn travel_form_env_from_state(owner_guid: ObjectGuid) -> (u32, i32) {
    get_aura_script_state_like_cpp(owner_guid, SPELL_DRUID_TRAVEL_FORM, owner_guid)
        .map_or((0, 0), |st| (st.flag_bits, st.i32_slots[0]))
}

/// 1066 / 33943 / 40120 / 165961 - Aquatic / Flight / Swift Flight / Stag Form
/// (`spell_dru_travel_form`, `spell_druid.cpp:1806-1882`).
fn handle_travel_form(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || !ctx.owner.is_player {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectRemove => {
            let mut triggered_spell_id = 0u32;
            if ctx.remove_mode == AURA_REMOVE_BY_INTERRUPT {
                let (env_flags, riding) = travel_form_env_from_state(owner_guid);
                triggered_spell_id =
                    travel_form_get_form_spell_id(&ctx.owner, env_flags, riding, true);
                if triggered_spell_id == ctx.spell_id {
                    ctx.prevent_default_action();
                }
            }
            let stored = i32::try_from(triggered_spell_id).unwrap_or(0);
            with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[0] = stored;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            let triggered_spell_id =
                get_aura_script_state_like_cpp(owner_guid, ctx.spell_id, caster_key)
                    .and_then(|st| u32::try_from(st.i32_slots[0]).ok())
                    .unwrap_or(0);
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
            if triggered_spell_id == ctx.spell_id {
                return;
            }
            if triggered_spell_id == 0 {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: SPELL_DRUID_TRAVEL_FORM,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            } else {
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    triggered_spell_id,
                    None,
                    Some(ctx.spell_id),
                );
            }
        }
        _ => {}
    }
}

/// 783 - Travel Form (dummy) `SpellScript` half (`spell_dru_travel_form_dummy`,
/// `spell_druid.cpp:1885-1908`).
fn handle_travel_form_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    if !ctx.caster.is_player {
        ctx.reject_cast(SpellCastResult::CustomError as u8);
        return;
    }
    let (state_flags, _) = travel_form_env_from_state(ctx.caster.guid);
    let flags = ctx.state.flag_bits | state_flags;
    let in_water = (flags & TRAVEL_FORM_FLAG_IN_WATER) != 0;
    let has_aquatic = ctx.caster.has_known_spell(SPELL_DRUID_FORM_AQUATIC_PASSIVE)
        || ctx.caster.has_aura(SPELL_DRUID_FORM_AQUATIC_PASSIVE);
    let form_spell = if has_aquatic && in_water {
        SPELL_DRUID_FORM_AQUATIC
    } else {
        SPELL_DRUID_FORM_STAG
    };
    if (flags & TRAVEL_FORM_FLAG_DISALLOWED_AREA) != 0 {
        ctx.reject_cast(SpellCastResult::NotHere as u8);
    } else if form_spell == SPELL_DRUID_FORM_STAG && (flags & TRAVEL_FORM_FLAG_INDOORS) != 0 {
        ctx.reject_cast(SpellCastResult::OnlyOutdoors as u8);
    }
}

/// 783 - Travel Form (dummy) `AuraScript` half (`spell_dru_travel_form_dummy_aura`,
/// `spell_druid.cpp:1910-1946`).
fn handle_travel_form_dummy_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || !ctx.owner.is_player {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let (env_flags, riding) = travel_form_env_from_state(owner_guid);
            let triggered_spell_id =
                travel_form_get_form_spell_id(&ctx.owner, env_flags, riding, false);
            if triggered_spell_id != 0 {
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    triggered_spell_id,
                    None,
                    Some(ctx.spell_id),
                );
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            for form_spell in [
                SPELL_DRUID_FORM_STAG,
                SPELL_DRUID_FORM_AQUATIC,
                SPELL_DRUID_FORM_FLIGHT,
                SPELL_DRUID_FORM_SWIFT_FLIGHT,
            ] {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: owner_guid,
                    spell_id: form_spell,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
            cleanup_aura_state_like_cpp(owner_guid, SPELL_DRUID_TRAVEL_FORM, owner_guid);
        }
        _ => {}
    }
}

/// 252216 - Tiger Dash `SpellScript` half (`spell_dru_tiger_dash`,
/// `spell_druid.cpp:1949-1953`).
fn handle_tiger_dash(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_base_transformer(ctx, hook, true);
}

/// 252216 - Tiger Dash `AuraScript` half (`spell_dru_tiger_dash_aura`,
/// `spell_druid.cpp:1956-1971`).
fn handle_tiger_dash_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic if ctx.effect_index == 1 => {
            let reduction = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_TIGER_DASH_STEP_REDUCTION_PCT
            };
            let new_speed =
                with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_key, |st| {
                    if (st.flag_bits & TIGER_DASH_INIT_BIT) == 0 {
                        st.i32_slots[0] = DEFAULT_TIGER_DASH_INITIAL_SPEED_PCT;
                        st.flag_bits |= TIGER_DASH_INIT_BIT;
                    }
                    st.i32_slots[0] = st.i32_slots[0].saturating_sub(reduction);
                    st.i32_slots[0]
                });
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: owner_guid,
                spell_id: ctx.spell_id,
                effect_index: 0,
                new_amount: new_speed,
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove if ctx.effect_index <= 1 => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// 48438 - Wild Growth `SpellScript` half (`spell_dru_wild_growth`,
/// `spell_druid.cpp:1974-1997`).
fn handle_wild_growth(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let mut max_targets = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_WILD_GROWTH_MAX_TARGETS
    };
    if ctx.caster.has_aura(SPELL_DRUID_TREE_OF_LIFE) {
        max_targets = max_targets.saturating_add(TREE_OF_LIFE_EXTRA_WILD_GROWTH_TARGETS);
    }
    select_random_targets(
        &mut ctx.target_list,
        usize::try_from(max_targets.max(0)).unwrap_or(0),
    );
}

/// 48438 - Wild Growth `AuraScript` half (`spell_dru_wild_growth_aura`,
/// `spell_druid.cpp:1999-2029`).
fn handle_wild_growth_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::OnEffectUpdatePeriodic => {
            if ctx.caster_guid.is_empty() {
                return;
            }
            let has_t10_2p = caster_snapshot(ctx)
                .is_some_and(|c| c.has_aura(SPELL_DRUID_RESTORATION_T10_2P_BONUS));
            let initial_amount = ctx.amount;
            let (base_damage, tick_number) =
                with_aura_script_state_mut_like_cpp(owner_guid, ctx.spell_id, caster_key, |st| {
                    if (st.flag_bits & WILD_GROWTH_INIT_BIT) == 0 {
                        st.i32_slots[0] = initial_amount;
                        st.i32_slots[1] = 0;
                        st.flag_bits |= WILD_GROWTH_INIT_BIT;
                    }
                    st.i32_slots[1] = st.i32_slots[1].saturating_add(1);
                    (st.i32_slots[0], st.i32_slots[1])
                });
            let mut reduction = 2.0_f64;
            if has_t10_2p {
                reduction -= reduction * f64::from(DEFAULT_RESTORATION_T10_2P_PCT) / 100.0_f64;
            }
            reduction *= f64::from(tick_number.saturating_sub(1));
            let base_f = f64::from(base_damage);
            let pct = 6.0_f64 - reduction;
            let adjusted = base_f + base_f * pct / 100.0_f64;
            ctx.amount = adjusted as i32;
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// 145108 - Ysera's Gift (`spell_dru_yseras_gift`, `spell_druid.cpp:2032-2057`).
fn handle_yseras_gift(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_YSERAS_GIFT_HEAL_PCT
    };
    let heal_amount = count_pct_from_max_health_i32(ctx.owner.max_health, pct);
    let is_full_health = ctx.owner.max_health > 0 && ctx.owner.health >= ctx.owner.max_health;
    let heal_spell = if is_full_health {
        SPELL_DRUID_YSERAS_GIFT_HEAL_PARTY
    } else {
        SPELL_DRUID_YSERAS_GIFT_HEAL_SELF
    };
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner_guid,
        owner_guid,
        heal_spell,
        Some(heal_amount),
        Some(ctx.spell_id),
    );
}

/// 145110 - Ysera's Gift (heal) (`spell_dru_yseras_gift_group_heal`,
/// `spell_druid.cpp:2060-2071`).
fn handle_yseras_gift_group(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    select_random_targets(&mut ctx.target_list, 1);
}
