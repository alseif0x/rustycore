// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard A4 of A1..A4):
//! `spell_gen_feast` through `spell_gen_hate_to_75` (`16` `ScriptName`s,
//! `spell_generic.cpp:1523-2030`).

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_a1::{
    AURA_REMOVE_BY_EXPIRE, aura_cast_action, roll_chance_i32, spell_cast_action,
};

// `spell_gen_feast` (`spell_generic.cpp:1523-1541`).
const SPELL_GREAT_FEAST: u32 = 57_337;
const SPELL_FISH_FEAST: u32 = 57_397;
const SPELL_GIGANTIC_FEAST: u32 = 58_466;
const SPELL_SMALL_FEAST: u32 = 58_475;
const SPELL_BOUNTIFUL_FEAST: u32 = 66_477;

const SPELL_FEAST_FOOD: u32 = 45_548;
const SPELL_FEAST_DRINK: u32 = 57_073;
const SPELL_BOUNTIFUL_FEAST_DRINK: u32 = 66_041;
const SPELL_BOUNTIFUL_FEAST_FOOD: u32 = 66_478;

const SPELL_GREAT_FEAST_REFRESHMENT: u32 = 57_338;
const SPELL_FISH_FEAST_REFRESHMENT: u32 = 57_398;
const SPELL_GIGANTIC_FEAST_REFRESHMENT: u32 = 58_467;
const SPELL_SMALL_FEAST_REFRESHMENT: u32 = 58_477;
const SPELL_BOUNTIFUL_FEAST_REFRESHMENT: u32 = 66_622;

// Feign Death flag masks mirroring `spell_generic.cpp:1610-1748`.
const FD_FLAG3_FAKE_DEAD: u32 = 1 << 0;
const FD_FLAG2_FEIGN_DEATH: u32 = 1 << 1;
const FD_FLAG_PREVENT_EMOTES: u32 = 1 << 2;
const FD_FLAG_IMMUNE_ALL: u32 = 1 << 3;
const FD_FLAG_UNINTERACTIBLE: u32 = 1 << 4;
const FD_REACT_PASSIVE: u32 = 1 << 5;

const FD_MASK_ALL_FLAGS: u32 = FD_FLAG3_FAKE_DEAD | FD_FLAG2_FEIGN_DEATH | FD_FLAG_PREVENT_EMOTES;
const FD_MASK_ALL_FLAGS_UNINTERACTIBLE: u32 =
    FD_MASK_ALL_FLAGS | FD_FLAG_IMMUNE_ALL | FD_FLAG_UNINTERACTIBLE;
const FD_MASK_NO_DYN_FLAG: u32 = FD_FLAG2_FEIGN_DEATH | FD_FLAG_PREVENT_EMOTES;
const FD_MASK_NO_PREVENT_EMOTES: u32 = FD_FLAG3_FAKE_DEAD | FD_FLAG2_FEIGN_DEATH;

// `spell_gen_furious_rage` (`spell_generic.cpp:1750-1755`).
const EMOTE_FURIOUS_RAGE: i32 = 19_415;
const SPELL_EXHAUSTION: u32 = 35_492;

// `spell_gen_5000_gold` (`spell_generic.cpp:1790-1803`): `5000 * GOLD (10000 copper)`.
const FIVE_THOUSAND_GOLD_COPPER: i32 = 50_000_000;

// `spell_gen_fishing` (`spell_generic.cpp:1805-1809`).
const SPELL_FISHING_NO_FISHING_POLE: u32 = 131_476;
const SPELL_FISHING_WITH_POLE: u32 = 131_490;

// `spell_gen_gadgetzan_transporter_backfire` (`spell_generic.cpp:1843-1848`).
const SPELL_TRANSPORTER_MALFUNCTION_POLYMORPH: u32 = 23_444;
const SPELL_TRANSPORTER_EVIL_TWIN: u32 = 23_445;
const SPELL_TRANSPORTER_MALFUNCTION_MISS: u32 = 36_902;

// `spell_gen_gift_of_naaru` (`spell_generic.cpp:1880-1910`).
const GIFT_OF_NAARU_DEFAULT_HEAL_PCT: u128 = 20;
const GIFT_OF_NAARU_DEFAULT_TICKS: u32 = 5;

// `spell_gen_gnomish_transporter` (`spell_generic.cpp:1912-1916`).
const SPELL_TRANSPORTER_SUCCESS: u32 = 23_441;
const SPELL_TRANSPORTER_FAILURE: u32 = 23_446;

/// Register all `16` Shard-A4 generic `ScriptName` bindings into `reg`.
pub(super) fn register_a4(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_gen_feast",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_feast),
    );
    reg.register_aura_script(
        "spell_gen_feign_death_all_flags",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_feign_death_all_flags,
        ),
    );
    reg.register_aura_script(
        "spell_gen_feign_death_all_flags_uninteractible",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_feign_death_all_flags_uninteractible,
        ),
    );
    reg.register_aura_script(
        "spell_gen_feign_death_no_dyn_flag",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_feign_death_no_dyn_flag,
        ),
    );
    reg.register_aura_script(
        "spell_gen_feign_death_no_prevent_emotes",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_feign_death_no_prevent_emotes,
        ),
    );
    reg.register_aura_script(
        "spell_gen_furious_rage",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_furious_rage,
        ),
    );
    reg.register_spell_script(
        "spell_gen_5000_gold",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_5000_gold),
    );
    reg.register_spell_script(
        "spell_gen_fishing",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_fishing),
    );
    register_a4_tail(reg);
}

fn register_a4_tail(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_gen_gadgetzan_transporter_backfire",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_gadgetzan_transporter_backfire,
        ),
    );
    reg.register_aura_script(
        "spell_gen_gift_of_naaru",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_gift_of_naaru),
    );
    reg.register_spell_script(
        "spell_gen_gnomish_transporter",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_gnomish_transporter),
    );
    reg.register_aura_script(
        "spell_gen_gryphon_wyvern_mount_check",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic, Ah::AfterEffectRemove],
            handle_gryphon_wyvern_mount_check,
        ),
    );
    reg.register_spell_script(
        "spell_gen_hate_to_zero",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hate_to_zero),
    );
    reg.register_spell_script(
        "spell_gen_hate_to_zero_caster_target",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hate_to_zero_caster_target),
    );
    reg.register_spell_script(
        "spell_gen_hate_to_50",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hate_to_50),
    );
    reg.register_spell_script(
        "spell_gen_hate_to_75",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hate_to_75),
    );
}

/// `57337` / `57397` / `58466` / `58475` / `66477` - Feasts (`spell_generic.cpp:1548-1607`).
fn handle_feast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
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
    let spells = match ctx.spell_id {
        SPELL_GREAT_FEAST => [
            SPELL_FEAST_FOOD,
            SPELL_FEAST_DRINK,
            SPELL_GREAT_FEAST_REFRESHMENT,
        ],
        SPELL_FISH_FEAST => [
            SPELL_FEAST_FOOD,
            SPELL_FEAST_DRINK,
            SPELL_FISH_FEAST_REFRESHMENT,
        ],
        SPELL_GIGANTIC_FEAST => [
            SPELL_FEAST_FOOD,
            SPELL_FEAST_DRINK,
            SPELL_GIGANTIC_FEAST_REFRESHMENT,
        ],
        SPELL_SMALL_FEAST => [
            SPELL_FEAST_FOOD,
            SPELL_FEAST_DRINK,
            SPELL_SMALL_FEAST_REFRESHMENT,
        ],
        SPELL_BOUNTIFUL_FEAST => [
            SPELL_BOUNTIFUL_FEAST_REFRESHMENT,
            SPELL_BOUNTIFUL_FEAST_DRINK,
            SPELL_BOUNTIFUL_FEAST_FOOD,
        ],
        _ => return,
    };
    for spell_id in spells {
        ctx.push_action(spell_cast_action(
            target_guid,
            target_guid,
            spell_id,
            0,
            None,
            ctx.original_caster_guid,
            ctx.cast_item_guid,
        ));
    }
}

fn apply_feign_death_variant(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
    flag_mask: u32,
) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let eff_mask = flag_mask
                | if ctx.owner.is_creature {
                    FD_REACT_PASSIVE
                } else {
                    0
                };
            ctx.with_runtime_state_mut(|st| {
                st.flag_bits |= eff_mask;
                st.i32_slots[0] = i32::try_from(eff_mask).unwrap_or(0);
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_feign_death_all_flags` (`spell_generic.cpp:1623-1652`).
fn handle_feign_death_all_flags(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    apply_feign_death_variant(ctx, hook, FD_MASK_ALL_FLAGS);
}

/// `spell_gen_feign_death_all_flags_uninteractible` (`spell_generic.cpp:1654-1687`).
fn handle_feign_death_all_flags_uninteractible(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    apply_feign_death_variant(ctx, hook, FD_MASK_ALL_FLAGS_UNINTERACTIBLE);
}

/// `35357` / `51329` - Feign Death without `UNIT_FLAG3_FAKE_DEAD` (`spell_generic.cpp:1691-1718`).
fn handle_feign_death_no_dyn_flag(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    apply_feign_death_variant(ctx, hook, FD_MASK_NO_DYN_FLAG);
}

/// `58951` - Permanent Feign Death without prevent emotes (`spell_generic.cpp:1721-1748`).
fn handle_feign_death_no_prevent_emotes(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    apply_feign_death_variant(ctx, hook, FD_MASK_NO_PREVENT_EMOTES);
}

/// `35491` - Furious Rage (`spell_generic.cpp:1758-1788`).
fn handle_furious_rage(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = EMOTE_FURIOUS_RAGE;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
            if ctx.remove_mode != AURA_REMOVE_BY_EXPIRE {
                return;
            }
            let owner_guid = ctx.owner.guid;
            ctx.push_action(aura_cast_action(
                owner_guid,
                owner_guid,
                SPELL_EXHAUSTION,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// `46642` - 5,000 Gold (`spell_generic.cpp:1791-1803`).
fn handle_5000_gold(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .and_then(|target| (target.is_player && !target.guid.is_empty()).then_some(target.guid))
    else {
        return;
    };
    ctx.state.i32_slots[0] = FIVE_THOUSAND_GOLD_COPPER;
    ctx.state.u64_slots[0] = u64::from(FIVE_THOUSAND_GOLD_COPPER.unsigned_abs());
    ctx.state.guid_slot = Some(target_guid);
}

/// `131474` - Fishing (`spell_generic.cpp:1812-1841`).
fn handle_fishing(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    ctx.prevent_hit_default_effect();
    let has_fishing_pole = (ctx.state.flag_bits & 1) != 0 || ctx.effect_value > 0;
    let spell_id = if has_fishing_pole {
        SPELL_FISHING_WITH_POLE
    } else {
        SPELL_FISHING_NO_FISHING_POLE
    };
    let caster_guid = ctx.caster.guid;
    ctx.push_action(spell_cast_action(
        caster_guid,
        caster_guid,
        spell_id,
        0,
        None,
        ctx.original_caster_guid,
        ctx.cast_item_guid,
    ));
}

/// `spell_gen_gadgetzan_transporter_backfire` (`spell_generic.cpp:1850-1878`).
fn handle_gadgetzan_transporter_backfire(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let roll = rand::thread_rng().gen_range(0_i32..120_i32);
    let spell_id = if roll < 20 {
        SPELL_TRANSPORTER_MALFUNCTION_POLYMORPH
    } else if roll < 100 {
        SPELL_TRANSPORTER_EVIL_TWIN
    } else {
        SPELL_TRANSPORTER_MALFUNCTION_MISS
    };
    ctx.cast_triggered(ctx.caster.guid, ctx.caster.guid, spell_id);
}

/// `28880` / `59542`–`59548` / `121093` - Gift of the Naaru (`spell_generic.cpp:1888-1910`).
fn handle_gift_of_naaru(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount
        || ctx.effect_index != 0
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let total_ticks = if ctx.amplitude_ms > 0 {
        let dur_ms = if ctx.max_duration_ms > 0 {
            ctx.max_duration_ms.unsigned_abs()
        } else if ctx.duration_ms > 0 {
            ctx.duration_ms.unsigned_abs()
        } else {
            0
        };
        dur_ms / ctx.amplitude_ms
    } else if ctx.max_duration_ms == 0 && ctx.duration_ms == 0 {
        GIFT_OF_NAARU_DEFAULT_TICKS
    } else {
        0
    };
    if total_ticks == 0 {
        return;
    }
    let caster_max_health = ctx
        .target
        .as_ref()
        .filter(|unit| unit.guid == ctx.caster_guid)
        .map_or_else(
            || {
                if ctx.owner.guid == ctx.caster_guid {
                    ctx.owner.max_health
                } else {
                    ctx.target
                        .as_ref()
                        .map_or(ctx.owner.max_health, |unit| unit.max_health)
                }
            },
            |unit| unit.max_health,
        );
    let heal_pct = ctx
        .args
        .as_i32()
        .filter(|&pct| pct > 0)
        .map_or(GIFT_OF_NAARU_DEFAULT_HEAL_PCT, |pct| {
            u128::from(pct.unsigned_abs())
        });
    let denom = 100_u128.saturating_mul(u128::from(total_ticks));
    let heal_tick = u128::from(caster_max_health).saturating_mul(heal_pct) / denom;
    let tick_i32 = i32::try_from(heal_tick).unwrap_or(i32::MAX);
    ctx.amount = ctx.amount.saturating_add(tick_i32);
}

/// `spell_gen_gnomish_transporter` (`spell_generic.cpp:1918-1938`).
fn handle_gnomish_transporter(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let spell_id = if roll_chance_i32(50) {
        SPELL_TRANSPORTER_SUCCESS
    } else {
        SPELL_TRANSPORTER_FAILURE
    };
    ctx.cast_triggered(ctx.caster.guid, ctx.caster.guid, spell_id);
}

/// `69641` - Gryphon/Wyvern Pet - Mounting Check Aura (`spell_generic.cpp:1941-1961`).
fn handle_gryphon_wyvern_mount_check(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic if ctx.effect_index == 0 => {
            let Some((has_vehicle, form)) = ctx
                .target
                .as_ref()
                .map(|owner| (owner.vehicle_guid.is_some(), owner.shapeshift_form))
            else {
                return;
            };
            let mounted = ctx.amount != 0 || has_vehicle || matches!(form, 27 | 29);
            ctx.with_runtime_state_mut(|st| {
                st.flag_bits = u32::from(mounted);
                st.i32_slots[0] = i32::from(mounted);
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

fn emit_threat_reduction_pct(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    creature_guid: ObjectGuid,
    target_guid: ObjectGuid,
    pct: i16,
) {
    let pct_f32 = f32::from(pct);
    let delta = if ctx.state.f32_slots[0] > 0.0 {
        ctx.state.f32_slots[0] * (pct_f32 / 100.0_f32)
    } else {
        pct_f32
    };
    ctx.state.i32_slots[0] = i32::from(pct);
    ctx.push_action(ScriptActionLikeCpp::AddThreat {
        creature: creature_guid,
        target: target_guid,
        amount: delta,
    });
}

fn handle_caster_hate_pct(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
    pct: i16,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
        || !ctx.caster.is_alive
    {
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
    emit_threat_reduction_pct(ctx, ctx.caster.guid, target_guid, pct);
}

/// `9204` / `20538` / `26569` / `26637` / `37326` / `40410` / `40467` / `41582` -
/// Hate to Zero (`spell_generic.cpp:1971-1983`).
fn handle_hate_to_zero(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_caster_hate_pct(ctx, hook, -100);
}

/// `63984` - Hate to Zero (caster's threat on target creature) (`spell_generic.cpp:1987-2000`).
fn handle_hate_to_zero_caster_target(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().and_then(|target| {
        (target.is_creature && target.is_alive && !target.guid.is_empty()).then_some(target.guid)
    }) else {
        return;
    };
    emit_threat_reduction_pct(ctx, target_guid, ctx.caster.guid, -100);
}

/// `19707` - Hate to 50% (`spell_generic.cpp:2003-2015`).
fn handle_hate_to_50(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_caster_hate_pct(ctx, hook, -50);
}

/// `26886` - Hate to 75% (`spell_generic.cpp:2018-2030`).
fn handle_hate_to_75(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    handle_caster_hate_pct(ctx, hook, -25);
}
