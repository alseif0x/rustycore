// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Rogue `SpellScript` + `AuraScript` implementations (part 2 of 2):
//! `spell_rog_restless_blades` through `spell_rog_venomous_wounds`
//! (15 `ScriptName` registrations across 16 C++ classes from `spell_rogue.cpp`).

use rand::Rng;
use rand::seq::SliceRandom;
use wow_data::spell::aura_types;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    AURA_REMOVE_BY_DEATH, AURA_REMOVE_BY_DEFAULT, POWER_ENERGY_U8, SPELL_ROGUE_ADRENALINE_RUSH,
    SPELL_ROGUE_BETWEEN_THE_EYES, SPELL_ROGUE_BROADSIDE, SPELL_ROGUE_BURIED_TREASURE,
    SPELL_ROGUE_DEATH_FROM_ABOVE, SPELL_ROGUE_GRAND_MELEE, SPELL_ROGUE_GRAPPLING_HOOK,
    SPELL_ROGUE_KILLING_SPREE, SPELL_ROGUE_MARKED_FOR_DEATH,
    SPELL_ROGUE_MASTER_OF_SUBTLETY_DAMAGE_PERCENT, SPELL_ROGUE_MASTER_OF_SUBTLETY_PASSIVE,
    SPELL_ROGUE_PREMEDITATION_AURA, SPELL_ROGUE_PREMEDITATION_PASSIVE,
    SPELL_ROGUE_RUTHLESS_PRECISION, SPELL_ROGUE_SANCTUARY, SPELL_ROGUE_SHADOW_FOCUS,
    SPELL_ROGUE_SHADOW_FOCUS_EFFECT, SPELL_ROGUE_SKULL_AND_CROSSBONES, SPELL_ROGUE_SLICE_AND_DICE,
    SPELL_ROGUE_SPRINT, SPELL_ROGUE_STEALTH, SPELL_ROGUE_STEALTH_SHAPESHIFT_AURA,
    SPELL_ROGUE_STEALTH_STEALTH_AURA, SPELL_ROGUE_SYMBOLS_OF_DEATH_CRIT_AURA,
    SPELL_ROGUE_SYMBOLS_OF_DEATH_RANK2, SPELL_ROGUE_T5_2P_SET_BONUS,
    SPELL_ROGUE_TRICKS_OF_THE_TRADE, SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC,
    SPELL_ROGUE_TRUE_BEARING, SPELL_ROGUE_TURN_THE_TABLES_BUFF, SPELL_ROGUE_VANISH,
    SPELL_ROGUE_VANISH_AURA, SPELL_ROGUE_VENOMOUS_WOUNDS, T5_2P_BONUS_PER_COMBO_POINT,
    TRICKS_REDIRECT_CLEARED_FLAG, aura_cast_triggered, caster_snapshot_has_aura,
    effective_self_caster, finishing_move_cp_cost,
};

/// Exact C++ `spell_rog_restless_blades::Spells[]` (`spell_rogue.cpp:566-567`).
const RESTLESS_BLADES_SPELLS: [u32; 8] = [
    SPELL_ROGUE_ADRENALINE_RUSH,
    SPELL_ROGUE_BETWEEN_THE_EYES,
    SPELL_ROGUE_SPRINT,
    SPELL_ROGUE_GRAPPLING_HOOK,
    SPELL_ROGUE_VANISH,
    SPELL_ROGUE_KILLING_SPREE,
    SPELL_ROGUE_MARKED_FOR_DEATH,
    SPELL_ROGUE_DEATH_FROM_ABOVE,
];

/// Exact C++ `spell_rog_roll_the_bones::Spells[]` (`spell_rogue.cpp:595-596`).
const ROLL_THE_BONES_SPELLS: [u32; 6] = [
    SPELL_ROGUE_SKULL_AND_CROSSBONES,
    SPELL_ROGUE_GRAND_MELEE,
    SPELL_ROGUE_RUTHLESS_PRECISION,
    SPELL_ROGUE_TRUE_BEARING,
    SPELL_ROGUE_BURIED_TREASURE,
    SPELL_ROGUE_BROADSIDE,
];

/// Restless Blades (`79096`) `EFFECT_0` default tenths-of-second per combo point (`10` = `1.0s`).
const RESTLESS_BLADES_DEFAULT_AMOUNT: i32 = 10;
/// Roll the Bones (`315508`) base duration (`30_000` ms).
const ROLL_THE_BONES_BASE_DURATION_MS: i32 = 30_000;
/// Rupture (`1943`) canonical Energy cost (`25` Energy).
const RUPTURE_ENERGY_COST: i32 = 25;
/// Ruthlessness (`14161`) default `PointsPerResource` (`20%` per combo point).
const RUTHLESSNESS_DEFAULT_PCT_PER_CP: i32 = 20;
/// Premeditation passive (`343160`) `EFFECT_0` Slice and Dice duration (`10_000` ms)
/// and `EFFECT_1` bonus combo points (`2`) when Slice and Dice is already active.
const PREMEDITATION_SND_DURATION_MS: i32 = 10_000;
const PREMEDITATION_EXTRA_COMBO_POINTS: i32 = 2;
/// Master of Subtlety (`31223`) `EFFECT_0` post-stealth buff duration (`6_000` ms).
const MASTER_OF_SUBTLETY_DEFAULT_DURATION_MS: i32 = 6_000;

/// Per-cast scratch bit capturing `SPELL_ROGUE_PREMEDITATION_AURA` in `CheckCast`.
const SHADOWSTRIKE_HAS_PREMEDITATION_BIT: u32 = 1 << 0;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    register_r_through_s(reg);
    register_t_through_v(reg);
}

fn register_r_through_s(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_rog_restless_blades",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_restless_blades),
    );
    reg.register_spell_script(
        "spell_rog_roll_the_bones",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_roll_the_bones),
    );
    reg.register_aura_script(
        "spell_rog_rupture",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_rupture),
    );
    reg.register_aura_script(
        "spell_rog_ruthlessness",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_ruthlessness),
    );
    reg.register_spell_script(
        "spell_rog_shadowstrike",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_shadowstrike),
    );
    reg.register_spell_script(
        "spell_rog_sinister_strike",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_sinister_strike),
    );
    reg.register_aura_script(
        "spell_rog_stealth",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_stealth,
        ),
    );
    reg.register_spell_script(
        "spell_rog_symbols_of_death",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_symbols_of_death),
    );
}

fn register_t_through_v(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_and_aura_script(
        "spell_rog_tricks_of_the_trade",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_tricks_of_the_trade),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectRemove, Ah::OnEffectProc],
            handle_tricks_of_the_trade_aura,
        ),
    );
    reg.register_aura_script(
        "spell_rog_tricks_of_the_trade_proc",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_tricks_of_the_trade_proc),
    );
    reg.register_aura_script(
        "spell_rog_turn_the_tables",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_turn_the_tables),
    );
    reg.register_aura_script(
        "spell_rog_turn_the_tables_periodic_check",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_turn_the_tables_periodic_check,
        ),
    );
    reg.register_spell_script(
        "spell_rog_vanish",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectLaunchTarget], handle_vanish),
    );
    reg.register_aura_script(
        "spell_rog_vanish_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_vanish_aura),
    );
    reg.register_aura_script(
        "spell_rog_venomous_wounds",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_venomous_wounds),
    );
}

/// C++ `roll_chance_i(int chance)`: `chance > irand(0, 99)`.
fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0..100)
}

/// 79096 - Restless Blades (`spell_rogue.cpp:564-590`).
fn handle_restless_blades(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let Some(spent_cp) = finishing_move_cp_cost(ctx) else {
        return;
    };
    let amount = if ctx.amount > 0 {
        ctx.amount
    } else {
        RESTLESS_BLADES_DEFAULT_AMOUNT
    };
    let cd_extra_secs = -(f64::from(amount.saturating_mul(spent_cp)) * 0.1) as i32;
    let delta_ms = cd_extra_secs.saturating_mul(1_000);
    let target = ctx.owner.guid;
    for spell_id in RESTLESS_BLADES_SPELLS {
        ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
            target,
            spell_id,
            delta_ms,
        });
    }
}

/// Exact C++ `spell_rog_roll_the_bones` buff-count roll table (`spell_rogue.cpp:622-627`):
/// - `1` (`1%`): `5` buffs
/// - `2..=20` (`19%`): `2` buffs
/// - `21..=100` (`80%`): `1` buff
pub(crate) const fn roll_the_bones_buff_count(roll_1_to_100: i32) -> usize {
    if roll_1_to_100 <= 1 {
        5
    } else if roll_1_to_100 <= 20 {
        2
    } else {
        1
    }
}

/// 315508 - Roll the Bones (`spell_rogue.cpp:593-643`).
fn handle_roll_the_bones(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let mut had_existing = false;
    for spell_id in ROLL_THE_BONES_SPELLS {
        if ctx.caster.has_aura(spell_id) {
            had_existing = true;
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: caster_guid,
                spell_id,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
    }

    let current_duration = if had_existing && ctx.state.i32_slots[0] > 0 {
        ctx.state.i32_slots[0]
    } else {
        0
    };
    let base_duration = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        ROLL_THE_BONES_BASE_DURATION_MS
    };
    let total_duration = base_duration.saturating_add(current_duration);

    let mut possible_buffs = ROLL_THE_BONES_SPELLS;
    let mut rng = rand::thread_rng();
    possible_buffs.shuffle(&mut rng);
    let num_buffs = roll_the_bones_buff_count(rng.gen_range(1..=100));

    for &spell_id in &possible_buffs[..num_buffs] {
        ctx.push_action(ScriptActionLikeCpp::AddAura {
            caster: caster_guid,
            target: caster_guid,
            spell_id,
            duration_ms: Some(total_duration),
            stacks: None,
        });
    }
}

/// 1943 - Rupture (`spell_rogue.cpp:646-681`).
fn handle_rupture(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if ctx.remove_mode != AURA_REMOVE_BY_DEATH {
        return;
    }
    if !caster_snapshot_has_aura(ctx, SPELL_ROGUE_VENOMOUS_WOUNDS) {
        return;
    }
    if ctx.duration_ms <= 0 || ctx.max_duration_ms <= 0 {
        return;
    }
    let pct = f64::from(ctx.duration_ms) / f64::from(ctx.max_duration_ms);
    let extra_energy = (f64::from(RUPTURE_ENERGY_COST) * pct) as i32;
    if extra_energy > 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyPower {
            target: ctx.caster_guid,
            power_type: POWER_ENERGY_U8,
            delta: extra_energy,
        });
    }
}

/// 14161 - Ruthlessness (`spell_rogue.cpp:684-699`).
fn handle_ruthlessness(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let Some(cost) = finishing_move_cp_cost(ctx) else {
        return;
    };
    let pct_per_cp = if ctx.amount > 0 {
        ctx.amount
    } else {
        RUTHLESSNESS_DEFAULT_PCT_PER_CP
    };
    if roll_chance_i(pct_per_cp.saturating_mul(cost)) {
        ctx.push_action(ScriptActionLikeCpp::ModifyComboPoints {
            player: ctx.owner.guid,
            delta: 1,
        });
    }
}

/// 185438 - Shadowstrike (`spell_rogue.cpp:702-746`).
fn handle_shadowstrike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if ctx.caster.has_aura(SPELL_ROGUE_PREMEDITATION_AURA) {
                ctx.state.flag_bits |= SHADOWSTRIKE_HAS_PREMEDITATION_BIT;
            } else {
                ctx.state.flag_bits &= !SHADOWSTRIKE_HAS_PREMEDITATION_BIT;
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 1 => {
            let has_premed = (ctx.state.flag_bits & SHADOWSTRIKE_HAS_PREMEDITATION_BIT) != 0
                || ctx.caster.has_aura(SPELL_ROGUE_PREMEDITATION_AURA);
            if !has_premed {
                return;
            }
            if ctx.caster.has_aura(SPELL_ROGUE_SLICE_AND_DICE)
                && ctx.caster.has_aura(SPELL_ROGUE_PREMEDITATION_PASSIVE)
            {
                let bonus_cp = if ctx.effect_value > 0 {
                    ctx.effect_value
                } else {
                    PREMEDITATION_EXTRA_COMBO_POINTS
                };
                ctx.hit_damage = ctx.hit_damage.saturating_add(bonus_cp);
            }
            let caster_guid = ctx.caster.guid;
            ctx.push_action(ScriptActionLikeCpp::AddAura {
                caster: caster_guid,
                target: caster_guid,
                spell_id: SPELL_ROGUE_SLICE_AND_DICE,
                duration_ms: Some(PREMEDITATION_SND_DURATION_MS),
                stacks: None,
            });
        }
        _ => {}
    }
}

/// 193315 - Sinister Strike (`spell_rogue.cpp:749-775`).
fn handle_sinister_strike(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 2 {
        return;
    }
    let mut damage_per_combo = ctx.hit_damage;
    if ctx.caster.has_aura(SPELL_ROGUE_T5_2P_SET_BONUS) {
        let t5_bonus = if ctx.effect_value > 0 {
            ctx.effect_value
        } else {
            T5_2P_BONUS_PER_COMBO_POINT
        };
        damage_per_combo = damage_per_combo.saturating_add(t5_bonus);
    }
    let final_damage = if ctx.caster.combo_points > 0 {
        damage_per_combo.saturating_mul(i32::from(ctx.caster.combo_points))
    } else {
        damage_per_combo
    };
    ctx.hit_damage = final_damage;
}

/// 1784 - Stealth (`spell_rogue.cpp:778-842`).
fn handle_stealth(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let target = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.owner.has_aura(SPELL_ROGUE_MASTER_OF_SUBTLETY_PASSIVE) {
                aura_cast_triggered(
                    ctx,
                    target,
                    target,
                    SPELL_ROGUE_MASTER_OF_SUBTLETY_DAMAGE_PERCENT,
                    None,
                );
            }
            if ctx.owner.has_aura(SPELL_ROGUE_SHADOW_FOCUS) {
                aura_cast_triggered(ctx, target, target, SPELL_ROGUE_SHADOW_FOCUS_EFFECT, None);
            }
            if ctx.owner.has_aura(SPELL_ROGUE_PREMEDITATION_PASSIVE) {
                aura_cast_triggered(ctx, target, target, SPELL_ROGUE_PREMEDITATION_AURA, None);
            }
            aura_cast_triggered(ctx, target, target, SPELL_ROGUE_SANCTUARY, None);
            aura_cast_triggered(ctx, target, target, SPELL_ROGUE_STEALTH_STEALTH_AURA, None);
            aura_cast_triggered(
                ctx,
                target,
                target,
                SPELL_ROGUE_STEALTH_SHAPESHIFT_AURA,
                None,
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.owner.has_aura(SPELL_ROGUE_MASTER_OF_SUBTLETY_PASSIVE)
                && ctx
                    .owner
                    .has_aura(SPELL_ROGUE_MASTER_OF_SUBTLETY_DAMAGE_PERCENT)
            {
                let duration_ms = if ctx.amount > 0 {
                    ctx.amount
                } else {
                    MASTER_OF_SUBTLETY_DEFAULT_DURATION_MS
                };
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target,
                    spell_id: SPELL_ROGUE_MASTER_OF_SUBTLETY_DAMAGE_PERCENT,
                    caster_filter: None,
                    duration_ms,
                    refresh_max: true,
                });
            }
            for spell_id in [
                SPELL_ROGUE_PREMEDITATION_AURA,
                SPELL_ROGUE_SHADOW_FOCUS_EFFECT,
                SPELL_ROGUE_STEALTH_STEALTH_AURA,
                SPELL_ROGUE_STEALTH_SHAPESHIFT_AURA,
            ] {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target,
                    spell_id,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            }
        }
        _ => {}
    }
}

/// 212283 - Symbols of Death (`spell_rogue.cpp:845-862`).
fn handle_symbols_of_death(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if ctx.caster.has_aura(SPELL_ROGUE_SYMBOLS_OF_DEATH_RANK2) {
        let caster_guid = ctx.caster.guid;
        ctx.cast_triggered(
            caster_guid,
            caster_guid,
            SPELL_ROGUE_SYMBOLS_OF_DEATH_CRIT_AURA,
        );
    }
}

fn mark_tricks_redirect_cleared(ctx: &AuraScriptCtxLikeCpp) {
    let tricks_i32 = i32::try_from(SPELL_ROGUE_TRICKS_OF_THE_TRADE).unwrap_or(0);
    let caster_key = effective_self_caster(ctx);
    with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
        st.flag_bits |= TRICKS_REDIRECT_CLEARED_FLAG;
        st.i32_slots[0] = tricks_i32;
        st.guid_slots[0] = None;
    });
}

/// 57934 - Tricks of the Trade `SpellScript` half (`spell_rogue.cpp:900-918`).
fn handle_tricks_of_the_trade(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let redirect_target = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty());
    let caster_guid = ctx.caster.guid;
    with_aura_script_state_mut_like_cpp(
        caster_guid,
        SPELL_ROGUE_TRICKS_OF_THE_TRADE,
        caster_guid,
        |st| {
            st.guid_slots[0] = redirect_target;
        },
    );
}

/// 57934 - Tricks of the Trade `AuraScript` half (`spell_rogue.cpp:865-897`).
fn handle_tricks_of_the_trade_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.remove_mode != AURA_REMOVE_BY_DEFAULT
                || !ctx.owner.has_aura(SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC)
            {
                mark_tricks_redirect_cleared(ctx);
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            let has_redirect_target = get_aura_script_state_like_cpp(
                owner_guid,
                SPELL_ROGUE_TRICKS_OF_THE_TRADE,
                caster_key,
            )
            .and_then(|st| st.guid_slots[0])
            .is_some_and(|g| !g.is_empty());
            if has_redirect_target {
                let trig_aura = Some(ctx.spell_id);
                aura_cast_triggered(
                    ctx,
                    owner_guid,
                    owner_guid,
                    SPELL_ROGUE_TRICKS_OF_THE_TRADE_PROC,
                    trig_aura,
                );
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_ROGUE_TRICKS_OF_THE_TRADE,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// 59628 - Tricks of the Trade (Proc) (`spell_rogue.cpp:921-932`).
fn handle_tricks_of_the_trade_proc(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    mark_tricks_redirect_cleared(ctx);
}

/// Known `SPELL_AURA_MOD_STUN` spell IDs for `Turn the Tables` (`198020` / `198023`).
const fn is_stun_spell_id(spell_id: u32) -> bool {
    matches!(
        spell_id,
        // Rogue: Kidney Shot, Cheap Shot, Between the Eyes
        408
            | 8_643
            | 1_833
            | SPELL_ROGUE_BETWEEN_THE_EYES
            // Paladin: Hammer of Justice, Holy Wrath
            | 853
            | 5_588
            | 5_589
            | 10_308
            | 2_812
            | 10_318
            | 27_139
            | 48_816
            | 48_817
            // Warrior: Charge Stun, Concussion Blow, Intercept Stun, Shockwave, Storm Bolt
            | 7_922
            | 12_809
            | 20_253
            | 46_968
            | 107_570
            | 132_168
            | 132_169
            // Druid: Bash, Pounce, Maim, Rake stun
            | 5_211
            | 6_798
            | 8_983
            | 9_005
            | 9_823
            | 9_827
            | 22_570
            | 27_006
            | 49_802
            | 49_803
            | 163_505
            // Hunter, Warlock, Mage, DK, Shaman, Priest, Monk, Tauren War Stomp
            | 24_394
            | 30_283
            | 30_413
            | 30_414
            | 47_846
            | 47_847
            | 89_766
            | 44_572
            | 47_481
            | 91_800
            | 108_194
            | 221_562
            | 118_905
            | 64_044
            | 88_625
            | 119_381
            | 20_549
    )
}

/// 198020 - Turn the Tables (PvP Talent) (`spell_rogue.cpp:935-946`).
fn handle_turn_the_tables(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.allow_proc = ctx.proc_spell_id != 0
        && (ctx.amount == aura_types::SPELL_AURA_MOD_STUN || is_stun_spell_id(ctx.proc_spell_id));
}

/// 198023 - Turn the Tables (periodic) (`spell_rogue.cpp:949-971`).
fn handle_turn_the_tables_periodic_check(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    let still_stunned = ctx.amount == aura_types::SPELL_AURA_MOD_STUN
        || ctx
            .owner
            .active_aura_spell_ids
            .iter()
            .any(|&id| is_stun_spell_id(id));
    if still_stunned {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let spell_id = ctx.spell_id;
    aura_cast_triggered(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_ROGUE_TURN_THE_TABLES_BUFF,
        Some(spell_id),
    );
    ctx.prevent_default_action();
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: owner_guid,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// 1856 - Vanish (`spell_rogue.cpp:974-1002`).
fn handle_vanish(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectLaunchTarget || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some((target_guid, is_player, has_vanish)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_player, t.has_aura(SPELL_ROGUE_VANISH_AURA)))
    else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByType {
        target: target_guid,
        aura_type: aura_types::SPELL_AURA_MOD_STALKED as u16,
    });
    if !is_player || has_vanish {
        return;
    }
    ctx.cast_triggered(target_guid, target_guid, SPELL_ROGUE_VANISH_AURA);
    ctx.cast_triggered(
        target_guid,
        target_guid,
        SPELL_ROGUE_STEALTH_SHAPESHIFT_AURA,
    );
}

/// 11327 - Vanish Aura (`spell_rogue.cpp:1005-1021`).
fn handle_vanish_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    aura_cast_triggered(ctx, owner_guid, owner_guid, SPELL_ROGUE_STEALTH, None);
}

/// 79134 - Venomous Wounds (`spell_rogue.cpp:1024-1036`).
fn handle_venomous_wounds(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 1 {
        return;
    }
    let extra_energy = ctx.amount;
    if extra_energy != 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyPower {
            target: ctx.owner.guid,
            power_type: POWER_ENERGY_U8,
            delta: extra_energy,
        });
    }
}
