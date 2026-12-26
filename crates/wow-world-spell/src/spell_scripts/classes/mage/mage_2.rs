// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mage `SpellScript` + `AuraScript` implementations (part 2 of 3):
//! `spell_mage_ethereal_blink_triggered` through `spell_mage_imp_mana_gems`
//! (16 C++ classes / 16 `ScriptName` registrations from `spell_mage.cpp`).

use rand::Rng;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::delayed_events::DelayedScriptEventLikeCpp;
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    ETHEREAL_BLINK_SRC_SET_FLAG, SPELL_MAGE_BLINK, SPELL_MAGE_CHAIN_REACTION,
    SPELL_MAGE_CHAIN_REACTION_DUMMY, SPELL_MAGE_CHILLED, SPELL_MAGE_ETHEREAL_BLINK,
    SPELL_MAGE_EVERWARM_SOCKS, SPELL_MAGE_FEEL_THE_BURN, SPELL_MAGE_FINGERS_OF_FROST,
    SPELL_MAGE_FIRESTARTER, SPELL_MAGE_FLURRY_DAMAGE, SPELL_MAGE_FROST_NOVA,
    SPELL_MAGE_ICE_LANCE_TRIGGER, SPELL_MAGE_ICY_VEINS, SPELL_MAGE_IGNITE, SPELL_MAGE_MANA_SURGE,
    SPELL_MAGE_RING_OF_FROST_FREEZE, SPELL_MAGE_SHIMMER, SPELL_MAGE_SLOW, SPELL_MAGE_SUPERNOVA,
    SPELL_MAGE_THERMAL_VOID, SPELL_MAGE_WINTERS_CHILL, TRIGGERED_IGNORE_CAST_IN_PROGRESS,
    calculate_pct_i32, calculate_pct_u32, cast_triggered, cast_triggered_bp, cast_with_dest_flags,
    effective_self_caster, non_empty_target_guid, roll_chance_i32,
};

/// `Ethereal Blink` (`410_939`) default cooldown reduction per enemy (`1` s),
/// cap (`5` s), slow effectiveness (`100%`), and base `Slow` (`31_589`) amount (`-50%`).
const ETHEREAL_BLINK_CD_REDUCTION_PER_TARGET_SEC: i32 = 1;
const ETHEREAL_BLINK_CD_REDUCTION_CAP_SEC: i32 = 5;
const ETHEREAL_BLINK_SLOW_EFFECTIVENESS_PCT: i32 = 100;
const SPELL_MAGE_SLOW_BASE_PCT: i32 = -50;

/// Default `Feel the Burn` (`383_391`) `EFFECT_0` mastery bonus per stack (`2%`).
const FEEL_THE_BURN_DEFAULT_MASTERY_PCT: i32 = 2;

/// Default `Fingers of Frost` (`112_965`) proc chances: `15%` Frostbolt, `10%` Frozen Orb.
const FINGERS_OF_FROST_FROSTBOLT_CHANCE_PCT: i32 = 15;
const FINGERS_OF_FROST_FROZEN_ORB_CHANCE_PCT: i32 = 10;

/// Default `Firestarter` (`205_026`) `EFFECT_0` target health percentage threshold (`90%`).
const FIRESTARTER_HEALTH_PCT_THRESHOLD: f32 = 90.0;

/// `Flame On` (`205_029`) `EFFECT_2` default recharge reduction (`2` s) against
/// `Fire Blast` (`108_853`) base `ChargeRecoveryTime` (`12_000` ms).
const FLAME_ON_DEFAULT_REDUCTION_SEC: i32 = 2;
const FIRE_BLAST_CHARGE_RECOVERY_MS: i32 = 12_000;

/// `Flurry` (`44_614`) default total bolt count (`3` -> `2` delayed bolts) and
/// interval window (`300..=400` ms).
const FLURRY_DEFAULT_TOTAL_BOLTS: i32 = 3;
const FLURRY_MIN_DELAY_MS: u32 = 300;
const FLURRY_MAX_DELAY_MS: u32 = 400;

/// Additional frozen aura IDs that satisfy `AURA_STATE_FROZEN` for `Ice Lance` (`30_455`).
const SPELL_MAGE_WATER_ELEMENTAL_FREEZE: u32 = 33_395;
const SPELL_MAGE_ICE_NOVA: u32 = 157_997;
const SPELL_MAGE_FROSTBITE: u32 = 12_494;
const SPELL_MAGE_SHATTERED_BARRIER: u32 = 55_080;
/// `Thermal Void` (`155_149`) `EFFECT_0` extension (`1_000` ms) and default `Icy Veins` duration.
const THERMAL_VOID_DEFAULT_EXTEND_MS: i32 = 1_000;
const ICY_VEINS_DEFAULT_DURATION_MS: i32 = 20_000;
/// Scratch flag allowing callers/tests to mark an `Ice Lance` target as frozen directly.
const ICE_LANCE_TARGET_FROZEN_FLAG: u32 = 1 << 0;

/// `Ice Lance` (`228_598`) default Splitting Ice chain damage multiplier (`0.65`).
const ICE_LANCE_DEFAULT_CHAIN_MULTIPLIER: f64 = 0.65;

/// WotLK 3.4.3 `Ignite` (`12_654`) default tick count (`4000 ms / 2000 ms = 2` ticks).
const IGNITE_DEFAULT_MAX_TICKS: u32 = 2;

/// Matches `SPELLFAMILY_MAGE`, `flag128(0, 0x2000000, 0, 0)` (Frostbolt ranks + damage).
const fn is_frostbolt_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        116 | 205
            | 837
            | 7322
            | 8406
            | 8407
            | 8408
            | 10_179
            | 10_180
            | 10_181
            | 25_304
            | 27_071
            | 27_072
            | 38_697
            | 42_841
            | 42_842
            | 228_597
    )
}

/// Matches `SPELLFAMILY_MAGE`, `flag128(0, 0, 0x80, 0)` (Frozen Orb cast + damage).
const fn is_frozen_orb_spell(spell_id: u32) -> bool {
    matches!(spell_id, 84_714 | 84_721)
}

fn is_target_frozen_for_ice_lance(
    caster: &UnitScriptSnapshotLikeCpp,
    target: &UnitScriptSnapshotLikeCpp,
    flag_bits: u32,
) -> bool {
    (flag_bits & ICE_LANCE_TARGET_FROZEN_FLAG) != 0
        || caster.has_aura(SPELL_MAGE_FINGERS_OF_FROST)
        || target.has_aura(SPELL_MAGE_WINTERS_CHILL)
        || target.has_aura(SPELL_MAGE_FROST_NOVA)
        || target.has_aura(SPELL_MAGE_RING_OF_FROST_FREEZE)
        || target.has_aura(SPELL_MAGE_WATER_ELEMENTAL_FREEZE)
        || target.has_aura(SPELL_MAGE_ICE_NOVA)
        || target.has_aura(SPELL_MAGE_FROSTBITE)
        || target.has_aura(SPELL_MAGE_SHATTERED_BARRIER)
}

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use AuraScriptHandlerLikeCpp as AuraH;
    use SpellHookKindLikeCpp as Sh;
    use SpellScriptHandlerLikeCpp as SpellH;

    reg.register_spell_script(
        "spell_mage_ethereal_blink_triggered",
        SpellH::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_ethereal_blink_triggered,
        ),
    );
    reg.register_aura_script(
        "spell_mage_feel_the_burn",
        AuraH::new(&[Ah::DoEffectCalcAmount], handle_feel_the_burn),
    );
    reg.register_aura_script(
        "spell_mage_fingers_of_frost",
        AuraH::new(
            &[Ah::DoCheckEffectProc, Ah::AfterEffectProc],
            handle_fingers_of_frost,
        ),
    );
    reg.register_spell_script(
        "spell_mage_firestarter",
        SpellH::new(&[Sh::CalcCritChance], handle_firestarter),
    );
    reg.register_aura_script(
        "spell_mage_firestarter_dots",
        AuraH::new(&[Ah::DoEffectCalcCritChance], handle_firestarter_dots),
    );
    reg.register_aura_script(
        "spell_mage_flame_on",
        AuraH::new(&[Ah::DoEffectCalcAmount], handle_flame_on),
    );
    reg.register_spell_script(
        "spell_mage_flurry",
        SpellH::new(&[Sh::EffectHitTarget], handle_flurry),
    );
    reg.register_spell_script(
        "spell_mage_flurry_damage",
        SpellH::new(&[Sh::EffectHitTarget], handle_flurry_damage),
    );
    reg.register_spell_script(
        "spell_mage_frostbolt",
        SpellH::new(&[Sh::OnHit], handle_frostbolt),
    );
    reg.register_aura_script(
        "spell_mage_hyper_impact",
        AuraH::new(&[Ah::OnEffectProc], handle_hyper_impact),
    );
    reg.register_aura_script(
        "spell_mage_ice_barrier",
        AuraH::new(
            &[Ah::DoEffectCalcAmount, Ah::OnEffectProc],
            handle_ice_barrier,
        ),
    );
    reg.register_spell_script(
        "spell_mage_ice_block",
        SpellH::new(&[Sh::ObjectTargetSelect], handle_ice_block),
    );
    reg.register_spell_script(
        "spell_mage_ice_lance",
        SpellH::new(
            &[Sh::EffectLaunchTarget, Sh::EffectHitTarget],
            handle_ice_lance,
        ),
    );
    reg.register_spell_script(
        "spell_mage_ice_lance_damage",
        SpellH::new(&[Sh::EffectHitTarget], handle_ice_lance_damage),
    );
    reg.register_aura_script(
        "spell_mage_ignite",
        AuraH::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_ignite),
    );
    reg.register_aura_script(
        "spell_mage_imp_mana_gems",
        AuraH::new(&[Ah::OnEffectProc], handle_imp_mana_gems),
    );
}

/// `410_941` - Ethereal Blink (triggered) (`spell_mage.cpp:583-642`).
fn handle_ethereal_blink_triggered(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            let caster_guid = ctx.caster.guid;
            let has_src =
                get_aura_script_state_like_cpp(caster_guid, SPELL_MAGE_ETHEREAL_BLINK, caster_guid)
                    .is_some_and(|st| (st.flag_bits & ETHEREAL_BLINK_SRC_SET_FLAG) != 0);
            let dst = ctx.expl_dest.or(ctx.hit_dest);
            if !has_src || dst.is_none() {
                ctx.target_list.clear();
                return;
            }
            if !ctx.caster.has_aura(SPELL_MAGE_ETHEREAL_BLINK) {
                return;
            }
            let per_target_sec = if ctx.state.i32_slots[0] > 0 {
                ctx.state.i32_slots[0]
            } else {
                ETHEREAL_BLINK_CD_REDUCTION_PER_TARGET_SEC
            };
            let cap_sec = if ctx.state.i32_slots[1] > 0 {
                ctx.state.i32_slots[1]
            } else {
                ETHEREAL_BLINK_CD_REDUCTION_CAP_SEC
            };
            let target_count = i32::try_from(ctx.target_list.len()).unwrap_or(i32::MAX);
            let reduction_sec = target_count.saturating_mul(per_target_sec).min(cap_sec);
            if reduction_sec > 0 {
                let delta_ms = -reduction_sec.saturating_mul(1_000);
                for spell_id in [SPELL_MAGE_BLINK, SPELL_MAGE_SHIMMER] {
                    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
                        target: caster_guid,
                        spell_id,
                        delta_ms,
                    });
                }
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
                return;
            };
            let effectiveness_pct = if ctx.effect_value > 0 {
                ctx.effect_value
            } else if ctx.caster.has_aura(SPELL_MAGE_ETHEREAL_BLINK) {
                ETHEREAL_BLINK_SLOW_EFFECTIVENESS_PCT
            } else {
                100
            };
            let slow_pct = calculate_pct_i32(SPELL_MAGE_SLOW_BASE_PCT, effectiveness_pct);
            ctx.push_action(cast_triggered_bp(
                ctx.caster.guid,
                target_guid,
                SPELL_MAGE_SLOW,
                [Some(slow_pct), None, None],
                None,
            ));
        }
        _ => {}
    }
}

/// `383_395` - Feel the Burn (`spell_mage.cpp:644-665`).
fn handle_feel_the_burn(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster_guid.is_empty() && ctx.owner.has_aura(SPELL_MAGE_FEEL_THE_BURN) {
        let caster_key = effective_self_caster(ctx);
        let stored =
            get_aura_script_state_like_cpp(ctx.owner.guid, SPELL_MAGE_FEEL_THE_BURN, caster_key)
                .map_or(0, |st| st.i32_slots[0]);
        if stored != 0 {
            ctx.amount = stored;
        } else if ctx.amount == 0 {
            ctx.amount = FEEL_THE_BURN_DEFAULT_MASTERY_PCT;
        }
    }
    ctx.can_be_recalculated = false;
}

/// `112_965` - Fingers of Frost (`spell_mage.cpp:667-699`).
fn handle_fingers_of_frost(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => match ctx.effect_index {
            0 => {
                let chance = if ctx.amount > 0 {
                    ctx.amount
                } else {
                    FINGERS_OF_FROST_FROSTBOLT_CHANCE_PCT
                };
                if !is_frostbolt_spell(ctx.proc_spell_id) || !roll_chance_i32(chance) {
                    ctx.allow_proc = false;
                }
            }
            1 => {
                let chance = if ctx.amount > 0 {
                    ctx.amount
                } else {
                    FINGERS_OF_FROST_FROZEN_ORB_CHANCE_PCT
                };
                if !is_frozen_orb_spell(ctx.proc_spell_id) || !roll_chance_i32(chance) {
                    ctx.allow_proc = false;
                }
            }
            _ => {}
        },
        AuraHookKindLikeCpp::AfterEffectProc if ctx.effect_index == 0 || ctx.effect_index == 1 => {
            let owner_guid = ctx.owner.guid;
            ctx.push_action(cast_triggered_bp(
                owner_guid,
                owner_guid,
                SPELL_MAGE_FINGERS_OF_FROST,
                [None; 3],
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `133` (Fireball), `11_366` (Pyroblast) - Firestarter (`spell_mage.cpp:701-721`).
fn handle_firestarter(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcCritChance || !ctx.caster.has_aura(SPELL_MAGE_FIRESTARTER)
    {
        return;
    }
    let Some(victim_hp_pct) = ctx
        .target
        .as_ref()
        .map(UnitScriptSnapshotLikeCpp::health_pct)
    else {
        return;
    };
    let threshold = if (1..=100).contains(&ctx.effect_value) {
        f32::from(ctx.effect_value as u8)
    } else {
        FIRESTARTER_HEALTH_PCT_THRESHOLD
    };
    if victim_hp_pct >= threshold {
        ctx.crit_chance_mod = 100.0;
    }
}

/// `321_712` - Pyroblast DoT - Firestarter (`spell_mage.cpp:723-742`).
fn handle_firestarter_dots(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcCritChance {
        return;
    }
    let victim_hp_pct = match ctx.target.as_ref() {
        Some(other) if other.has_aura(SPELL_MAGE_FIRESTARTER) => ctx.owner.health_pct(),
        Some(other) if ctx.owner.has_aura(SPELL_MAGE_FIRESTARTER) => other.health_pct(),
        None if ctx.owner.has_aura(SPELL_MAGE_FIRESTARTER) => ctx.owner.health_pct(),
        _ => return,
    };
    let threshold = if (1..=100).contains(&ctx.amount) {
        f32::from(ctx.amount as u8)
    } else {
        FIRESTARTER_HEALTH_PCT_THRESHOLD
    };
    if victim_hp_pct >= threshold {
        ctx.crit_chance_mod = 100.0;
    }
}

/// `205_029` - Flame On (`spell_mage.cpp:744-764`).
fn handle_flame_on(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 1 {
        return;
    }
    ctx.can_be_recalculated = false;
    let reduction_sec = if ctx.amount > 0 {
        ctx.amount
    } else {
        FLAME_ON_DEFAULT_REDUCTION_SEC
    };
    let reduction_ms = f64::from(reduction_sec.saturating_mul(1_000));
    let pct = (reduction_ms / f64::from(FIRE_BLAST_CHARGE_RECOVERY_MS)) * 100.0;
    ctx.amount = -(pct as i32);
}

/// `44_614` - Flurry (`spell_mage.cpp:766-812`).
fn handle_flurry(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    let total_bolts = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        FLURRY_DEFAULT_TOTAL_BOLTS
    };
    let remaining = total_bolts.saturating_sub(1);
    if remaining <= 0 {
        return;
    }
    let remaining_bolts = u8::try_from(remaining).unwrap_or(u8::MAX);
    let caster_guid = ctx.caster.guid;
    let delay_ms = rand::thread_rng().gen_range(FLURRY_MIN_DELAY_MS..=FLURRY_MAX_DELAY_MS);
    ctx.schedule_delayed(
        caster_guid,
        delay_ms,
        DelayedScriptEventLikeCpp::Flurry {
            caster_guid,
            target_guid,
            remaining_bolts,
            interval_ms: delay_ms,
            spell_id: SPELL_MAGE_FLURRY_DAMAGE,
        },
    );
}

/// `228_354` - Flurry (damage) (`spell_mage.cpp:814-831`).
fn handle_flurry_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_MAGE_WINTERS_CHILL);
}

/// `116` - Frostbolt (`spell_mage.cpp:833-851`).
fn handle_frostbolt(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    ctx.push_action(cast_with_dest_flags(
        ctx.caster.guid,
        target_guid,
        SPELL_MAGE_CHILLED,
        None,
        TRIGGERED_IGNORE_CAST_IN_PROGRESS,
        None,
    ));
}

/// `386_737` - Hyper Impact (`spell_mage.cpp:853-870`).
fn handle_hyper_impact(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let Some(target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
        return;
    };
    if !owner_guid.is_empty() {
        ctx.push_action(cast_triggered(
            owner_guid,
            target_guid,
            SPELL_MAGE_SUPERNOVA,
        ));
    }
}

/// `11_426` - Ice Barrier (`spell_mage.cpp:872-904`).
fn handle_ice_barrier(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            ctx.can_be_recalculated = false;
            if !ctx.caster_guid.is_empty() {
                let sp_bonus = (f64::from(ctx.owner.spell_power.max(0)) * 10.0) as i32;
                ctx.amount = ctx.amount.saturating_add(sp_bonus);
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let owner_guid = ctx.owner.guid;
            let Some(attacker_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
                return;
            };
            if !owner_guid.is_empty() {
                ctx.push_action(cast_triggered(
                    owner_guid,
                    attacker_guid,
                    SPELL_MAGE_CHILLED,
                ));
            }
        }
        _ => {}
    }
}

/// `45_438` - Ice Block (`spell_mage.cpp:906-932`).
fn handle_ice_block(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectTargetSelect {
        return;
    }
    let has_everwarm = ctx.caster.has_aura(SPELL_MAGE_EVERWARM_SOCKS);
    let suppress = match ctx.effect_index {
        0 => has_everwarm,
        5 | 6 => !has_everwarm,
        _ => false,
    };
    if suppress {
        ctx.target_list.clear();
        ctx.target = None;
    }
}

/// `30_455` - Ice Lance (`spell_mage.cpp:934-990`).
fn handle_ice_lance(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let (target_guid, is_frozen) = match ctx.target.as_ref() {
        Some(target) if !target.guid.is_empty() => (
            target.guid,
            is_target_frozen_for_ice_lance(&ctx.caster, target, ctx.state.flag_bits),
        ),
        _ => return,
    };
    match hook {
        SpellHookKindLikeCpp::EffectLaunchTarget => {
            if ctx.state.guid_slot.is_none() {
                ctx.state.guid_slot = Some(target_guid);
            }
            ctx.state.i32_slots[0] = ctx.state.i32_slots[0].saturating_add(1);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let target_index =
                if ctx.state.guid_slot.is_none() || ctx.state.guid_slot == Some(target_guid) {
                    0
                } else {
                    ctx.state.i32_slots[1] = ctx.state.i32_slots[1].saturating_add(1);
                    ctx.state.i32_slots[1]
                };
            let caster_guid = ctx.caster.guid;
            if target_index == 0 && is_frozen {
                if ctx.caster.has_aura(SPELL_MAGE_THERMAL_VOID)
                    && ctx.caster.has_aura(SPELL_MAGE_ICY_VEINS)
                {
                    let extend_ms = if ctx.effect_value > 0 {
                        ctx.effect_value.saturating_mul(1_000)
                    } else {
                        THERMAL_VOID_DEFAULT_EXTEND_MS
                    };
                    let base_dur = if ctx.state.i32_slots[2] > 0 {
                        ctx.state.i32_slots[2]
                    } else {
                        ICY_VEINS_DEFAULT_DURATION_MS
                    };
                    ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                        target: caster_guid,
                        spell_id: SPELL_MAGE_ICY_VEINS,
                        caster_filter: Some(caster_guid),
                        duration_ms: base_dur.saturating_add(extend_ms),
                        refresh_max: false,
                    });
                }
                if ctx.caster.has_aura(SPELL_MAGE_CHAIN_REACTION_DUMMY) {
                    ctx.cast_triggered(caster_guid, caster_guid, SPELL_MAGE_CHAIN_REACTION);
                }
            }
            ctx.push_action(cast_triggered_bp(
                caster_guid,
                target_guid,
                SPELL_MAGE_ICE_LANCE_TRIGGER,
                [None, Some(target_index), None],
                None,
            ));
        }
        _ => {}
    }
}

/// `228_598` - Ice Lance (damage) (`spell_mage.cpp:992-1011`).
fn handle_ice_lance_damage(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let target_index = if ctx.state.i32_slots[1] > 0 {
        ctx.state.i32_slots[1]
    } else if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        0
    };
    if target_index > 0 {
        let chain_mult = if ctx.state.f32_slots[0] > 0.0 {
            f64::from(ctx.state.f32_slots[0])
        } else {
            ICE_LANCE_DEFAULT_CHAIN_MULTIPLIER
        };
        let multiplier = chain_mult.powi(target_index);
        ctx.hit_damage = (f64::from(ctx.hit_damage) * multiplier) as i32;
    }
}

/// `12_846` - Ignite (`spell_mage.cpp:1013-1046`).
fn handle_ignite(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.target.as_ref().is_none_or(|t| t.guid.is_empty()) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let Some(proc_target_guid) = non_empty_target_guid(ctx.target.as_ref()) else {
                return;
            };
            let max_ticks = if ctx.max_duration_ms > 0 && ctx.amplitude_ms > 0 {
                (ctx.max_duration_ms.unsigned_abs() / ctx.amplitude_ms).max(1)
            } else {
                IGNITE_DEFAULT_MAX_TICKS
            };
            let total_damage = calculate_pct_u32(ctx.proc_damage, ctx.amount);
            let tick_amount = i32::try_from(total_damage / max_ticks).unwrap_or(i32::MAX);
            ctx.push_action(cast_triggered_bp(
                ctx.owner.guid,
                proc_target_guid,
                SPELL_MAGE_IGNITE,
                [Some(tick_amount), None, None],
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `37_447`, `61_062` - Improved Mana Gems (`spell_mage.cpp:1048-1067`).
fn handle_imp_mana_gems(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_default_action();
    ctx.push_action(cast_triggered(
        ctx.owner.guid,
        ObjectGuid::EMPTY,
        SPELL_MAGE_MANA_SURGE,
    ));
}
