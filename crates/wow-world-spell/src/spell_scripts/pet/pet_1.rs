// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pet `AuraScript` implementations (part 1 of 2):
//! `spell_gen_pet_calculate`, `spell_warl_pet_scaling_01..05`,
//! `spell_warl_pet_passive`, `spell_warl_pet_passive_damage_done`,
//! `spell_warl_pet_passive_voidwalker`, and `spell_sha_pet_scaling_04`
//! (`10` C++ `SpellScriptLoader` classes from `spell_pet.cpp:89-848`).

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, get_aura_script_state_like_cpp, with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    ENTRY_FELGUARD, ENTRY_FELHUNTER, ENTRY_IMP, ENTRY_SUCCUBUS, ENTRY_VOIDWALKER,
    PET_CREATE_STAT_APPLIED_FLAG, PET_CREATE_STAT_RESET_FLAG, SPELL_DEATH_KNIGHT_PET_SCALING_03,
    SPELL_HUNTER_PET_SCALING_04, SPELL_PET_PASSIVE_CRIT, SPELL_TAMED_PET_PASSIVE_06,
    SPELL_WARLOCK_GLYPH_OF_FELGUARD, SPELL_WARLOCK_GLYPH_OF_VOIDWALKER,
    SPELL_WARLOCK_PET_SCALING_05, calculate_pct_f32, calculate_pct_i32, effective_aura_caster,
    is_pet, load_player_owner_guid, owner_crit_melee, owner_crit_spell, owner_expertise,
    owner_has_aura, owner_hit_melee, owner_hit_spell, pet_entry, resolve_owner_stats,
};

// Ranked `Improved Demonic Tactics` (`54347` R1=10%, `54348` R2=20%, `54349` R3=30%).
const SPELL_IMPROVED_DEMONIC_TACTICS_R1: u32 = 54_347;
const SPELL_IMPROVED_DEMONIC_TACTICS_R2: u32 = 54_348;
const SPELL_IMPROVED_DEMONIC_TACTICS_R3: u32 = 54_349;

/// `56246` Glyph of Felguard `EFFECT_0` total attack power percentage (`20%`).
const GLYPH_OF_FELGUARD_AP_PCT: i32 = 20;
/// `56247` Glyph of Voidwalker `EFFECT_0` total stamina percentage (`20%`).
const GLYPH_OF_VOIDWALKER_STAT_PCT: i32 = 20;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;

    reg.register_aura_script(
        "spell_gen_pet_calculate",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_gen_pet_calculate),
    );
    reg.register_aura_script(
        "spell_warl_pet_scaling_01",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::AfterEffectApply,
                Ah::OnEffectRemove,
            ],
            handle_warl_pet_scaling_01,
        ),
    );
    reg.register_aura_script(
        "spell_warl_pet_scaling_02",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::AfterEffectApply,
                Ah::OnEffectRemove,
            ],
            handle_warl_pet_scaling_02,
        ),
    );
    reg.register_aura_script(
        "spell_warl_pet_scaling_03",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_warl_pet_scaling_03),
    );
    reg.register_aura_script(
        "spell_warl_pet_scaling_04",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_warl_pet_scaling_04),
    );
    reg.register_aura_script(
        "spell_warl_pet_scaling_05",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_warl_pet_scaling_05),
    );
    reg.register_aura_script(
        "spell_warl_pet_passive",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_warl_pet_passive),
    );
    reg.register_aura_script(
        "spell_warl_pet_passive_damage_done",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcAmount],
            handle_warl_pet_passive_damage_done,
        ),
    );
    reg.register_aura_script(
        "spell_warl_pet_passive_voidwalker",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcAmount],
            handle_warl_pet_passive_voidwalker,
        ),
    );
    reg.register_aura_script(
        "spell_sha_pet_scaling_04",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_sha_pet_scaling_04),
    );
}

/// Exact C++ Warlock pet health-per-stamina modifier (`spell_pet.cpp:258-276`).
pub(crate) fn warlock_pet_health_mod(entry: u32, temp_bonus: u32) -> u32 {
    let bonus_f = f64::from(temp_bonus) as f32;
    match entry {
        ENTRY_IMP => (bonus_f * 8.4_f32) as u32,
        ENTRY_FELGUARD | ENTRY_VOIDWALKER => temp_bonus.saturating_mul(11),
        ENTRY_SUCCUBUS => (bonus_f * 9.1_f32) as u32,
        ENTRY_FELHUNTER => (bonus_f * 9.5_f32) as u32,
        _ => 0,
    }
}

/// Exact C++ Warlock pet mana-per-intellect modifier (`spell_pet.cpp:400-414`).
pub(crate) fn warlock_pet_mana_mod(entry: u32, temp_bonus: u32) -> u32 {
    let bonus_f = f64::from(temp_bonus) as f32;
    match entry {
        ENTRY_IMP => (bonus_f * 4.9_f32) as u32,
        ENTRY_VOIDWALKER | ENTRY_SUCCUBUS | ENTRY_FELHUNTER | ENTRY_FELGUARD => {
            (bonus_f * 11.5_f32) as u32
        }
        _ => 0,
    }
}

fn improved_demonic_tactics_pct(ctx: &AuraScriptCtxLikeCpp) -> Option<i32> {
    if owner_has_aura(ctx, SPELL_IMPROVED_DEMONIC_TACTICS_R3) {
        Some(30)
    } else if owner_has_aura(ctx, SPELL_IMPROVED_DEMONIC_TACTICS_R2) {
        Some(20)
    } else if owner_has_aura(ctx, SPELL_IMPROVED_DEMONIC_TACTICS_R1) {
        Some(10)
    } else {
        None
    }
}

/// `spell_gen_pet_calculate` (`spell_pet.cpp:89-215`).
fn handle_gen_pet_calculate(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let delta = match (ctx.spell_id, ctx.effect_index) {
        (SPELL_TAMED_PET_PASSIVE_06, 0) | (SPELL_PET_PASSIVE_CRIT, 1) => {
            owner_crit_melee(&stats) as i32
        }
        (SPELL_TAMED_PET_PASSIVE_06, 1) | (SPELL_PET_PASSIVE_CRIT, 0) => {
            owner_crit_spell(&stats) as i32
        }
        (
            SPELL_WARLOCK_PET_SCALING_05
            | SPELL_HUNTER_PET_SCALING_04
            | SPELL_DEATH_KNIGHT_PET_SCALING_03,
            0,
        ) => owner_hit_melee(&stats) as i32,
        (
            SPELL_WARLOCK_PET_SCALING_05
            | SPELL_HUNTER_PET_SCALING_04
            | SPELL_DEATH_KNIGHT_PET_SCALING_03,
            1,
        ) => owner_hit_spell(&stats) as i32,
        (SPELL_WARLOCK_PET_SCALING_05 | SPELL_HUNTER_PET_SCALING_04, 2) => {
            owner_expertise(&stats) as i32
        }
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(delta);
}

/// `34947` — `spell_warl_pet_scaling_01` (`spell_pet.cpp:217-356`).
///
/// Mirrors C++ `_tempBonus` (`i32_slots[0]`), resulting `CreateHealth`
/// (`i32_slots[1]`), and base `PetLevelInfo::health` (`i32_slots[2]`).
/// Exact C++ parity: `CalculateStaminaAmount` does not assign `_tempBonus`
/// (`spell_pet.cpp:227-248`), while `ApplyEffect` applies `warlock_pet_health_mod`
/// whenever `_tempBonus > 0` and `RemoveEffect` restores `base_health`.
fn handle_warl_pet_scaling_01(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let caster_key = effective_aura_caster(ctx);

    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if !is_pet(&ctx.owner) {
                return;
            }
            match ctx.effect_index {
                0 => {
                    let owner_bonus = calculate_pct_i32(stats.stamina, 75);
                    ctx.amount = ctx.amount.saturating_add(owner_bonus);
                }
                1 => {
                    let maximum = stats.fire_damage_done.max(stats.shadow_damage_done).max(0);
                    let bonus_ap = (f64::from(maximum) as f32) * 0.57_f32;
                    ctx.amount = ctx.amount.saturating_add(bonus_ap as i32);

                    if pet_entry(&ctx.owner) == ENTRY_FELGUARD
                        && owner_has_aura(ctx, SPELL_WARLOCK_GLYPH_OF_FELGUARD)
                    {
                        let total_ap = (f64::from(ctx.amount) as f32) + stats.pet_base_attack_power;
                        let glyph_bonus =
                            calculate_pct_f32(total_ap, GLYPH_OF_FELGUARD_AP_PCT) as i32;
                        ctx.amount = ctx.amount.saturating_add(glyph_bonus);
                    }
                }
                2 => {
                    let maximum = stats.fire_damage_done.max(stats.shadow_damage_done);
                    if maximum > 0 {
                        let bonus_damage = (f64::from(maximum) as f32) * 0.15_f32;
                        ctx.amount = ctx.amount.saturating_add(bonus_damage as i32);
                    }
                }
                _ => {}
            }
        }
        AuraHookKindLikeCpp::AfterEffectApply if ctx.effect_index == 0 => {
            let temp_bonus =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .map_or(0, |st| st.i32_slots[0]);
            if temp_bonus <= 0 {
                return;
            }
            let health_mod = warlock_pet_health_mod(pet_entry(&ctx.owner), temp_bonus as u32);
            if health_mod > 0 {
                let base_health = stats.pet_base_health;
                let create_health = base_health.saturating_add(health_mod);
                with_aura_script_state_mut_like_cpp(
                    ctx.owner.guid,
                    ctx.spell_id,
                    caster_key,
                    |st| {
                        st.i32_slots[1] = i32::try_from(create_health).unwrap_or(i32::MAX);
                        st.i32_slots[2] = i32::try_from(base_health).unwrap_or(i32::MAX);
                        st.flag_bits = (st.flag_bits | PET_CREATE_STAT_APPLIED_FLAG)
                            & !PET_CREATE_STAT_RESET_FLAG;
                    },
                );
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove if ctx.effect_index == 0 => {
            if !is_pet(&ctx.owner) {
                return;
            }
            let base_health = stats.pet_base_health;
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[1] = i32::try_from(base_health).unwrap_or(i32::MAX);
                st.i32_slots[2] = i32::try_from(base_health).unwrap_or(i32::MAX);
                st.flag_bits =
                    (st.flag_bits | PET_CREATE_STAT_RESET_FLAG) & !PET_CREATE_STAT_APPLIED_FLAG;
            });
        }
        _ => {}
    }
}

/// `34956` — `spell_warl_pet_scaling_02` (`spell_pet.cpp:358-469`).
fn handle_warl_pet_scaling_02(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let caster_key = effective_aura_caster(ctx);

    match hook {
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if !is_pet(&ctx.owner) {
                return;
            }
            match ctx.effect_index {
                0 => {
                    let owner_bonus = calculate_pct_i32(stats.intellect, 30);
                    ctx.amount = ctx.amount.saturating_add(owner_bonus);
                    with_aura_script_state_mut_like_cpp(
                        ctx.owner.guid,
                        ctx.spell_id,
                        caster_key,
                        |st| {
                            st.i32_slots[0] = owner_bonus.max(0);
                        },
                    );
                }
                1 => {
                    let owner_bonus = calculate_pct_i32(stats.armor, 35);
                    ctx.amount = ctx.amount.saturating_add(owner_bonus);
                }
                2 => {
                    let owner_bonus = calculate_pct_i32(stats.res_fire, 40);
                    ctx.amount = ctx.amount.saturating_add(owner_bonus);
                }
                _ => {}
            }
        }
        AuraHookKindLikeCpp::AfterEffectApply if ctx.effect_index == 0 => {
            let temp_bonus =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .map_or(0, |st| st.i32_slots[0]);
            if temp_bonus <= 0 {
                return;
            }
            let mana_mod = warlock_pet_mana_mod(pet_entry(&ctx.owner), temp_bonus as u32);
            if mana_mod > 0 {
                let base_mana = stats.pet_base_mana;
                let create_mana = base_mana.saturating_add(mana_mod);
                with_aura_script_state_mut_like_cpp(
                    ctx.owner.guid,
                    ctx.spell_id,
                    caster_key,
                    |st| {
                        st.i32_slots[1] = i32::try_from(create_mana).unwrap_or(i32::MAX);
                        st.i32_slots[2] = i32::try_from(base_mana).unwrap_or(i32::MAX);
                        st.flag_bits = (st.flag_bits | PET_CREATE_STAT_APPLIED_FLAG)
                            & !PET_CREATE_STAT_RESET_FLAG;
                    },
                );
            }
        }
        AuraHookKindLikeCpp::OnEffectRemove if ctx.effect_index == 0 => {
            if !is_pet(&ctx.owner) {
                return;
            }
            let base_mana = stats.pet_base_mana;
            with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
                st.i32_slots[1] = i32::try_from(base_mana).unwrap_or(i32::MAX);
                st.i32_slots[2] = i32::try_from(base_mana).unwrap_or(i32::MAX);
                st.flag_bits =
                    (st.flag_bits | PET_CREATE_STAT_RESET_FLAG) & !PET_CREATE_STAT_APPLIED_FLAG;
            });
        }
        _ => {}
    }
}

/// `34957` — `spell_warl_pet_scaling_03` (`spell_pet.cpp:471-530`).
fn handle_warl_pet_scaling_03(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || !is_pet(&ctx.owner) {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let raw_res = match ctx.effect_index {
        0 => stats.res_frost,
        1 => stats.res_arcane,
        2 => stats.res_nature,
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(calculate_pct_i32(raw_res, 40));
}

/// `34958` — `spell_warl_pet_scaling_04` (`spell_pet.cpp:532-567`).
fn handle_warl_pet_scaling_04(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount
        || ctx.effect_index != 0
        || !is_pet(&ctx.owner)
    {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    ctx.amount = ctx
        .amount
        .saturating_add(calculate_pct_i32(stats.res_shadow, 40));
}

/// `61013` — `spell_warl_pet_scaling_05` (`spell_pet.cpp:569-640`).
///
/// Exact C++ behavior: all three effects (`EFFECT_0` melee hit, `EFFECT_1`
/// spell hit, `EFFECT_2` expertise) scale from owner spell hit
/// (`SPELL_AURA_MOD_SPELL_HIT_CHANCE + CR_HIT_SPELL`).
fn handle_warl_pet_scaling_05(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index > 2 {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    ctx.amount = ctx.amount.saturating_add(owner_hit_spell(&stats) as i32);
}

/// `35695` — `spell_warl_pet_passive` (`spell_pet.cpp:642-707`).
fn handle_warl_pet_passive(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index > 1 {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let Some(tactics_pct) = improved_demonic_tactics_pct(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let crit = if ctx.effect_index == 0 {
        owner_crit_spell(&stats)
    } else {
        owner_crit_melee(&stats)
    };
    ctx.amount = ctx
        .amount
        .saturating_add(calculate_pct_f32(crit, tactics_pct) as i32);
}

/// `spell_warl_pet_passive_damage_done` (`spell_pet.cpp:709-756`).
fn handle_warl_pet_passive_damage_done(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index > 1 {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    let delta = match pet_entry(&ctx.owner) {
        ENTRY_VOIDWALKER => -16,
        ENTRY_FELHUNTER => -20,
        ENTRY_SUCCUBUS | ENTRY_FELGUARD => 5,
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(delta);
}

/// `spell_warl_pet_passive_voidwalker` (`spell_pet.cpp:758-791`).
fn handle_warl_pet_passive_voidwalker(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount
        || ctx.effect_index != 0
        || !is_pet(&ctx.owner)
    {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    if owner_has_aura(ctx, SPELL_WARLOCK_GLYPH_OF_VOIDWALKER) {
        ctx.amount = ctx.amount.saturating_add(GLYPH_OF_VOIDWALKER_STAT_PCT);
    }
}

/// `61783` — `spell_sha_pet_scaling_04` (`spell_pet.cpp:793-848`).
fn handle_sha_pet_scaling_04(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index > 1 {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let delta = if ctx.effect_index == 0 {
        owner_hit_melee(&stats) as i32
    } else {
        owner_hit_spell(&stats) as i32
    };
    ctx.amount = ctx.amount.saturating_add(delta);
}
