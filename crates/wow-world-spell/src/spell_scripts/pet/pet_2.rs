// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pet `AuraScript` implementations (part 2 of 2):
//! `spell_hun_pet_scaling_01..04`, `spell_hun_pet_passive_crit`,
//! `spell_hun_pet_passive_damage_done`, `spell_hun_animal_handler`,
//! `spell_dk_avoidance_passive`, `spell_dk_pet_scaling_01..03`, and
//! `spell_dk_rune_weapon_scaling_02`
//! (`12` C++ `SpellScriptLoader` classes from `spell_pet.cpp:850-1626`).

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    ENTRY_ARMY_OF_THE_DEAD_GHOUL, RUNE_WEAPON_BONUS_DAMAGE_FLAG, SPELL_HUNTER_ANIMAL_HANDLER,
    SPELL_HUNTER_ANIMAL_HANDLER_R2, SPELL_NIGHT_OF_THE_DEAD, SPELL_NIGHT_OF_THE_DEAD_R2,
    calculate_pct_f32, calculate_pct_i32, effective_aura_caster, is_guardian, is_pet,
    load_player_owner_guid, owner_expertise, owner_has_aura, owner_hit_melee, owner_hit_spell,
    owner_melee_haste, pet_entry, resolve_any_owner_guid, resolve_owner_stats,
};

// Pet talent `Wild Hunt` (`62758` R1: +20% stam / +15% AP; `62762` R2: +40% stam / +30% AP).
const SPELL_HUNTER_WILD_HUNT_R1: u32 = 62_758;
const SPELL_HUNTER_WILD_HUNT_R2: u32 = 62_762;
const WILD_HUNT_R1_STAMINA_PCT: i32 = 20;
const WILD_HUNT_R1_AP_PCT: i32 = 15;
const WILD_HUNT_R2_STAMINA_PCT: i32 = 40;
const WILD_HUNT_R2_AP_PCT: i32 = 30;

// Pet talent `Cobra Reflexes` (`61682` R1: 15, `61683` R2: 30).
const SPELL_HUNTER_COBRA_REFLEXES_R1: u32 = 61_682;
const SPELL_HUNTER_COBRA_REFLEXES_R2: u32 = 61_683;

// `Animal Handler` `EFFECT_1` AP% values (`34453` R1: 5%, `34454` R2: 10%).
const ANIMAL_HANDLER_R1_AP_PCT: i32 = 5;
const ANIMAL_HANDLER_R2_AP_PCT: i32 = 10;

// `Night of the Dead` `EFFECT_2` AoE avoidance values (`55620` R1: -45%, `55623` R2: -90%).
const NIGHT_OF_THE_DEAD_R1_AVOIDANCE: i32 = -45;
const NIGHT_OF_THE_DEAD_R2_AVOIDANCE: i32 = -90;
const ARMY_OF_THE_DEAD_GHOUL_AVOIDANCE: i32 = -90;

pub(super) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;

    reg.register_aura_script(
        "spell_hun_pet_scaling_01",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::AfterEffectApply,
                Ah::OnEffectRemove,
            ],
            handle_hun_pet_scaling_01,
        ),
    );
    reg.register_aura_script(
        "spell_hun_pet_scaling_02",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_hun_pet_scaling_02),
    );
    reg.register_aura_script(
        "spell_hun_pet_scaling_03",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_hun_pet_scaling_03),
    );
    reg.register_aura_script(
        "spell_hun_pet_scaling_04",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_hun_pet_scaling_04),
    );
    reg.register_aura_script(
        "spell_hun_pet_passive_crit",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_hun_pet_passive_crit),
    );
    reg.register_aura_script(
        "spell_hun_pet_passive_damage_done",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcAmount],
            handle_hun_pet_passive_damage_done,
        ),
    );
    reg.register_aura_script(
        "spell_hun_animal_handler",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_hun_animal_handler),
    );
    reg.register_aura_script(
        "spell_dk_avoidance_passive",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_dk_avoidance_passive),
    );
    reg.register_aura_script(
        "spell_dk_pet_scaling_01",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::DoEffectCalcAmount,
                Ah::AfterEffectApply,
                Ah::OnEffectRemove,
            ],
            handle_dk_pet_scaling_01,
        ),
    );
    reg.register_aura_script(
        "spell_dk_pet_scaling_02",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_dk_pet_scaling_02),
    );
    reg.register_aura_script(
        "spell_dk_pet_scaling_03",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_dk_pet_scaling_03),
    );
    reg.register_aura_script(
        "spell_dk_rune_weapon_scaling_02",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_dk_rune_weapon_scaling_02),
    );
}

/// Exact C++ Wild Hunt lookup order (`spell_pet.cpp:872-875`):
/// checks rank 1 (`62758`) first, falling back to rank 2 (`62762`).
fn wild_hunt_bonuses(pet: &UnitScriptSnapshotLikeCpp) -> Option<(i32, i32)> {
    if pet.has_known_spell(SPELL_HUNTER_WILD_HUNT_R1) || pet.has_aura(SPELL_HUNTER_WILD_HUNT_R1) {
        Some((WILD_HUNT_R1_STAMINA_PCT, WILD_HUNT_R1_AP_PCT))
    } else if pet.has_known_spell(SPELL_HUNTER_WILD_HUNT_R2)
        || pet.has_aura(SPELL_HUNTER_WILD_HUNT_R2)
    {
        Some((WILD_HUNT_R2_STAMINA_PCT, WILD_HUNT_R2_AP_PCT))
    } else {
        None
    }
}

fn save_temp_health(ctx: &AuraScriptCtxLikeCpp) {
    if ctx.owner.guid.is_empty() {
        return;
    }
    let caster_key = effective_aura_caster(ctx);
    let saved = i32::try_from(ctx.owner.health).unwrap_or(i32::MAX);
    with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
        st.i32_slots[0] = saved;
    });
}

fn restore_temp_health(ctx: &mut AuraScriptCtxLikeCpp) {
    if ctx.owner.guid.is_empty() {
        return;
    }
    let caster_key = effective_aura_caster(ctx);
    let temp_health = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
        .map_or(0, |st| st.i32_slots[0]);
    if temp_health <= 0 {
        return;
    }
    with_aura_script_state_mut_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key, |st| {
        st.i32_slots[1] = temp_health;
    });
    let current_health = i64::try_from(ctx.owner.health).unwrap_or(i64::MAX);
    let delta = i64::from(temp_health) - current_health;
    if delta != 0 {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: ctx.owner.guid,
            delta,
        });
    }
}

/// `34902` — `spell_hun_pet_scaling_01` (`spell_pet.cpp:850-977`).
fn handle_hun_pet_scaling_01(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectRemove if ctx.effect_index == 0 => {
            save_temp_health(ctx);
        }
        AuraHookKindLikeCpp::AfterEffectApply if ctx.effect_index == 0 => {
            restore_temp_health(ctx);
        }
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if !is_pet(&ctx.owner) {
                return;
            }
            let Some(owner_guid) = resolve_any_owner_guid(ctx) else {
                return;
            };
            let stats = resolve_owner_stats(ctx, owner_guid);
            let wild_hunt = wild_hunt_bonuses(&ctx.owner);
            match ctx.effect_index {
                0 => {
                    let mut mod_val = 0.45_f32;
                    if let Some((stam_pct, _)) = wild_hunt {
                        mod_val += calculate_pct_f32(mod_val, stam_pct);
                    }
                    let owner_bonus = ((f64::from(stats.stamina) as f32) * mod_val) as i32;
                    ctx.amount = ctx.amount.saturating_add(owner_bonus);
                }
                1 => {
                    let mut mod_val = 1.0_f32;
                    if let Some((_, ap_pct)) = wild_hunt {
                        mod_val += calculate_pct_f32(1.0_f32, ap_pct);
                    }
                    let bonus_ap =
                        (f64::from(stats.ranged_attack_power) as f32) * 0.22_f32 * mod_val;
                    ctx.amount = ctx.amount.saturating_add(bonus_ap as i32);
                }
                2 => {
                    let mut mod_val = 1.0_f32;
                    if let Some((_, ap_pct)) = wild_hunt {
                        mod_val += calculate_pct_f32(1.0_f32, ap_pct);
                    }
                    let bonus_damage =
                        (f64::from(stats.ranged_attack_power) as f32) * 0.1287_f32 * mod_val;
                    ctx.amount = ctx.amount.saturating_add(bonus_damage as i32);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// `34903` — `spell_hun_pet_scaling_02` (`spell_pet.cpp:979-1053`).
///
/// Exact C++ effect mapping: `EFFECT_0` = Fire, `EFFECT_1` = Frost,
/// `EFFECT_2` = Nature (`40%` of owner resistance).
fn handle_hun_pet_scaling_02(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || !is_pet(&ctx.owner) {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let raw_res = match ctx.effect_index {
        0 => stats.res_fire,
        1 => stats.res_frost,
        2 => stats.res_nature,
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(calculate_pct_i32(raw_res, 40));
}

/// `34904` — `spell_hun_pet_scaling_03` (`spell_pet.cpp:1055-1129`).
fn handle_hun_pet_scaling_03(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || !is_pet(&ctx.owner) {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let owner_bonus = match ctx.effect_index {
        0 => calculate_pct_i32(stats.res_shadow, 40),
        1 => calculate_pct_i32(stats.res_arcane, 40),
        2 => calculate_pct_i32(stats.armor, 35),
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(owner_bonus);
}

/// `61017` — `spell_hun_pet_scaling_04` (`spell_pet.cpp:1131-1208`).
fn handle_hun_pet_scaling_04(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    let delta = match ctx.effect_index {
        0 => owner_hit_melee(&stats) as i32,
        1 => owner_hit_spell(&stats) as i32,
        2 => owner_expertise(&stats) as i32,
        _ => return,
    };
    ctx.amount = ctx.amount.saturating_add(delta);
}

/// `spell_hun_pet_passive_crit` (`spell_pet.cpp:1210-1273`).
///
/// Exact C++ behavior: owner crit modifiers are commented out, so both
/// `EFFECT_0` (melee crit) and `EFFECT_1` (spell crit) add `5.0f * 0.8f = 4`.
fn handle_hun_pet_passive_crit(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index > 1 {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    let base_crit = (5.0_f32 * 0.8_f32) as i32;
    ctx.amount = ctx.amount.saturating_add(base_crit);
}

/// `spell_hun_pet_passive_damage_done` (`spell_pet.cpp:1275-1311`).
fn handle_hun_pet_passive_damage_done(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    let cobra_penalty = if ctx.owner.has_aura(SPELL_HUNTER_COBRA_REFLEXES_R2) {
        30
    } else if ctx.owner.has_aura(SPELL_HUNTER_COBRA_REFLEXES_R1) {
        15
    } else {
        0
    };
    if cobra_penalty != 0 {
        ctx.amount = ctx.amount.saturating_sub(cobra_penalty);
    }
}

/// `68361` — `spell_hun_animal_handler` (`spell_pet.cpp:1313-1350`).
fn handle_hun_animal_handler(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    ctx.amount = if owner_has_aura(ctx, SPELL_HUNTER_ANIMAL_HANDLER_R2) {
        ANIMAL_HANDLER_R2_AP_PCT
    } else if owner_has_aura(ctx, SPELL_HUNTER_ANIMAL_HANDLER) {
        ANIMAL_HANDLER_R1_AP_PCT
    } else {
        0
    };
}

/// `spell_dk_avoidance_passive` (`spell_pet.cpp:1352-1392`).
fn handle_dk_avoidance_passive(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    if load_player_owner_guid(ctx).is_none() {
        return;
    }
    if pet_entry(&ctx.owner) == ENTRY_ARMY_OF_THE_DEAD_GHOUL {
        ctx.amount = ARMY_OF_THE_DEAD_GHOUL_AVOIDANCE;
    } else if owner_has_aura(ctx, SPELL_NIGHT_OF_THE_DEAD_R2) {
        ctx.amount = NIGHT_OF_THE_DEAD_R2_AVOIDANCE;
    } else if owner_has_aura(ctx, SPELL_NIGHT_OF_THE_DEAD) {
        ctx.amount = NIGHT_OF_THE_DEAD_R1_AVOIDANCE;
    }
}

/// `54566` — `spell_dk_pet_scaling_01` (`spell_pet.cpp:1394-1467`).
fn handle_dk_pet_scaling_01(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    match hook {
        AuraHookKindLikeCpp::OnEffectRemove if ctx.effect_index == 0 => {
            save_temp_health(ctx);
        }
        AuraHookKindLikeCpp::AfterEffectApply if ctx.effect_index == 0 => {
            restore_temp_health(ctx);
        }
        AuraHookKindLikeCpp::DoEffectCalcAmount => {
            if !is_guardian(&ctx.owner) {
                return;
            }
            let stats = resolve_owner_stats(ctx, owner_guid);
            let owner_bonus = match ctx.effect_index {
                0 => ((f64::from(stats.stamina) as f32) * 0.3_f32) as i32,
                1 => ((f64::from(stats.strength) as f32) * 0.7_f32) as i32,
                _ => return,
            };
            ctx.amount = ctx.amount.saturating_add(owner_bonus);
        }
        _ => {}
    }
}

/// `51996` — `spell_dk_pet_scaling_02` (`spell_pet.cpp:1469-1508`).
fn handle_dk_pet_scaling_02(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 1 {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    ctx.amount = ctx.amount.saturating_add(owner_melee_haste(&stats));
}

/// `61697` — `spell_dk_pet_scaling_03` (`spell_pet.cpp:1510-1569`).
fn handle_dk_pet_scaling_03(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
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

/// `51906` — `spell_dk_rune_weapon_scaling_02` (`spell_pet.cpp:1571-1626`).
fn handle_dk_rune_weapon_scaling_02(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount {
        return;
    }
    let Some(owner_guid) = load_player_owner_guid(ctx) else {
        return;
    };
    let stats = resolve_owner_stats(ctx, owner_guid);
    match ctx.effect_index {
        0 => {
            if is_guardian(&ctx.owner) {
                let caster_key = effective_aura_caster(ctx);
                with_aura_script_state_mut_like_cpp(
                    ctx.owner.guid,
                    ctx.spell_id,
                    caster_key,
                    |st| {
                        st.i32_slots[0] = stats.melee_attack_power;
                        st.flag_bits |= RUNE_WEAPON_BONUS_DAMAGE_FLAG;
                    },
                );
            }
            ctx.amount = ctx.amount.saturating_add(stats.base_attack_damage);
        }
        1 => {
            ctx.amount = ctx.amount.saturating_add(owner_melee_haste(&stats));
        }
        _ => {}
    }
}
