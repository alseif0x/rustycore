// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard A2 of A1..A4):
//! `spell_gen_battleground_mercenary_shapeshift` through `spell_gen_consumption`
//! (`14` `ScriptName`s, `spell_generic.cpp:408-1068`).

use wow_constants::SpellCastResult;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::generic_a1::{
    AURA_REMOVE_BY_DEATH, AURA_REMOVE_BY_DEFAULT, aura_cast_action, spell_cast_action,
};

// `spell_gen_blood_reserve` (`spell_generic.cpp:571-575`).
const SPELL_GEN_BLOOD_RESERVE_AURA: u32 = 64_568;
const SPELL_GEN_BLOOD_RESERVE_HEAL: u32 = 64_569;

// `spell_gen_bonked` (`spell_generic.cpp:611-616`).
const SPELL_BONKED: u32 = 62_991;
const SPELL_FOAM_SWORD_DEFEAT: u32 = 62_994;
const SPELL_ON_GUARD: u32 = 62_972;

// `spell_gen_break_shield` (`spell_generic.cpp:666-681`).
const SPELL_BREAK_SHIELD_DAMAGE_2K: u32 = 62_626;
const SPELL_BREAK_SHIELD_DAMAGE_10K: u32 = 64_590;
const SPELL_BREAK_SHIELD_TRIGGER_FACTION_MOUNTS: u32 = 62_575;
const SPELL_BREAK_SHIELD_TRIGGER_CAMPAIGN_WARHORSE: u32 = 64_595;
const SPELL_BREAK_SHIELD_TRIGGER_UNK: u32 = 66_480;
const DEFEND_AURA_IDS: [u32; 4] = [62_552, 62_719, 64_100, 66_482];

// `spell_gen_burning_depths_necrolyte_image` (`spell_generic.cpp:743-768`).
const SPELL_BURNING_DEPTHS_NECROLYTE_DEFAULT_EFF2: u32 = 48_748;

// `spell_gen_cannibalize` (`spell_generic.cpp:770-773`).
const SPELL_CANNIBALIZE_TRIGGERED: u32 = 20_578;

// `spell_gen_chains_of_ice` (`spell_generic.cpp:810-828`).
const CHAINS_OF_ICE_INITIAL_SLOW_AMOUNT: i32 = -95;
const CHAINS_OF_ICE_DEFAULT_STEP: i32 = 10;

// `spell_gen_chaos_blast` (`spell_generic.cpp:830-833`).
const SPELL_CHAOS_BLAST: u32 = 37_675;
const CHAOS_BLAST_BASEPOINTS: i32 = 100;

// `spell_gen_clone_weapon_aura` (`spell_generic.cpp:903-913`).
const SPELL_COPY_WEAPON_AURA: u32 = 41_054;
const SPELL_COPY_WEAPON_2_AURA: u32 = 63_418;
const SPELL_COPY_WEAPON_3_AURA: u32 = 69_893;
const SPELL_COPY_OFFHAND_AURA: u32 = 45_205;
const SPELL_COPY_OFFHAND_2_AURA: u32 = 69_896;
const SPELL_COPY_RANGED_AURA: u32 = 57_594;

/// Exact C++ `RaceInfo` table for `spell_gen_battleground_mercenary_shapeshift`
/// (`spell_generic.cpp:413-440`): `(native_race, [priority_1, priority_2, priority_3])`.
const MERCENARY_RACE_PRIORITIES: [(u8, [u8; 3]); 25] = [
    (1, [5, 10, 0]),
    (2, [3, 0, 0]),
    (3, [2, 5, 6]),
    (4, [8, 10, 0]),
    (5, [1, 0, 0]),
    (6, [11, 4, 0]),
    (7, [9, 10, 0]),
    (8, [4, 1, 11]),
    (9, [7, 3, 0]),
    (10, [1, 4, 0]),
    (11, [6, 2, 0]),
    (22, [8, 0, 0]),
    (24, [24, 0, 0]),
    (25, [26, 24, 0]),
    (26, [25, 24, 0]),
    (27, [4, 1, 0]),
    (28, [11, 4, 0]),
    (29, [8, 10, 0]),
    (30, [6, 2, 0]),
    (31, [32, 1, 0]),
    (32, [31, 0, 0]),
    (34, [36, 2, 0]),
    (35, [37, 34, 0]),
    (36, [34, 0, 0]),
    (37, [35, 0, 0]),
];

/// Exact C++ `RaceDisplayIds` table for `spell_gen_battleground_mercenary_shapeshift`
/// (`spell_generic.cpp:442-469`): `(race_id, [male_display_id, female_display_id])`.
const MERCENARY_RACE_DISPLAY_IDS: [(u8, [u32; 2]); 25] = [
    (1, [55_239, 55_238]),
    (2, [55_257, 55_256]),
    (3, [55_241, 55_240]),
    (4, [55_243, 55_242]),
    (5, [55_259, 55_258]),
    (6, [55_261, 55_260]),
    (7, [55_245, 55_244]),
    (8, [55_263, 55_262]),
    (9, [55_267, 57_244]),
    (10, [55_265, 55_264]),
    (11, [55_247, 55_246]),
    (22, [55_255, 55_254]),
    (24, [55_253, 55_252]),
    (25, [55_249, 55_248]),
    (26, [55_251, 55_250]),
    (27, [82_375, 82_376]),
    (28, [82_377, 82_378]),
    (29, [82_371, 82_372]),
    (30, [82_373, 82_374]),
    (31, [88_417, 88_416]),
    (32, [88_414, 88_413]),
    (34, [88_409, 88_408]),
    (35, [94_999, 95_001]),
    (36, [88_420, 88_410]),
    (37, [94_998, 95_000]),
];

/// Register all `14` Shard-A2 generic `ScriptName` bindings into `reg`.
pub(super) fn register_a2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_gen_battleground_mercenary_shapeshift",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_battleground_mercenary_shapeshift,
        ),
    );
    reg.register_aura_script(
        "spell_gen_blood_reserve",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_blood_reserve),
    );
    reg.register_spell_script(
        "spell_gen_bonked",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_bonked),
    );
    reg.register_spell_script_with_args(
        "spell_gen_break_shield",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_break_shield),
        ScriptArgsLikeCpp::None,
    );
    reg.register_spell_script_with_args(
        "spell_gen_tournament_counterattack",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_break_shield),
        ScriptArgsLikeCpp::None,
    );
    reg.register_aura_script(
        "spell_gen_burning_depths_necrolyte_image",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_burning_depths_necrolyte_image,
        ),
    );
    reg.register_spell_script(
        "spell_gen_cannibalize",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHit], handle_cannibalize),
    );
    reg.register_aura_script(
        "spell_gen_chains_of_ice",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectUpdatePeriodic, Ah::AfterEffectRemove],
            handle_chains_of_ice,
        ),
    );
    reg.register_spell_script(
        "spell_gen_chaos_blast",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_chaos_blast),
    );
    reg.register_spell_script(
        "spell_clear_all",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_clear_all),
    );
    reg.register_spell_script(
        "spell_gen_clone",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_clone),
    );
    reg.register_spell_script(
        "spell_gen_clone_weapon",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_clone_weapon),
    );
    reg.register_aura_script(
        "spell_gen_clone_weapon_aura",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_clone_weapon_aura,
        ),
    );
    reg.register_spell_script(
        "spell_gen_consumption",
        SpellScriptHandlerLikeCpp::new(&[Sh::CalcDamage], handle_consumption),
    );
}

const fn race_supports_class(race_id: u8, class_id: u8) -> bool {
    match class_id {
        // Paladin
        2 => matches!(race_id, 1 | 3 | 6 | 10 | 11 | 30 | 31 | 34),
        // Rogue
        4 => !matches!(race_id, 6 | 11 | 28 | 30),
        // Priest
        5 => !matches!(race_id, 2 | 28),
        // Shaman
        7 => matches!(
            race_id,
            2 | 3 | 6 | 8 | 9 | 11 | 24 | 25 | 26 | 28 | 31 | 32 | 34 | 35 | 36
        ),
        // Mage
        8 => !matches!(race_id, 6 | 28),
        // Warlock
        9 => matches!(
            race_id,
            1 | 2 | 3 | 5 | 7 | 8 | 9 | 10 | 22 | 27 | 29 | 34 | 35 | 37
        ),
        // Monk
        10 => !matches!(race_id, 9 | 22 | 30),
        // Druid
        11 => matches!(race_id, 4 | 6 | 8 | 22 | 28 | 31 | 32),
        // Demon Hunter
        12 => matches!(race_id, 4 | 10),
        // Unspecified (0), Warrior (1), Hunter (3), Death Knight (6), and other unrestricted classes.
        _ => true,
    }
}

fn mercenary_replacement_race(native_race: u8, class_id: u8) -> u8 {
    for &(race, priorities) in &MERCENARY_RACE_PRIORITIES {
        if race != native_race {
            continue;
        }
        for other in priorities {
            if other != 0 && race_supports_class(other, class_id) {
                return other;
            }
        }
        break;
    }
    0
}

fn mercenary_display_id(race_id: u8, female: bool) -> u32 {
    for &(race, ids) in &MERCENARY_RACE_DISPLAY_IDS {
        if race == race_id {
            return ids[usize::from(female)];
        }
    }
    0
}

/// `193970` - Mercenary Shapeshift (`spell_generic.cpp:409-568`).
fn handle_battleground_mercenary_shapeshift(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            let other_race = mercenary_replacement_race(ctx.owner.race_id, ctx.owner.class_id);
            if other_race == 0 {
                return;
            }
            let female = ctx.amount == 1;
            let display_id = mercenary_display_id(other_race, female);
            let native_race = ctx.owner.race_id;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = i32::from(other_race);
                st.i32_slots[1] = i32::try_from(display_id).unwrap_or(0);
                st.i32_slots[2] = i32::from(native_race);
                st.flag_bits |= 1;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `64568` - Blood Reserve (`spell_generic.cpp:577-609`).
fn handle_blood_reserve(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let below_35 = {
                let unit = ctx.target.as_ref().unwrap_or(&ctx.owner);
                unit.max_health > 0
                    && u128::from(unit.health).saturating_mul(100)
                        < u128::from(unit.max_health).saturating_mul(35)
            };
            if !below_35 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            ctx.prevent_default_action();
            let target_guid = ctx
                .target
                .as_ref()
                .map(|unit| unit.guid)
                .filter(|guid| !guid.is_empty())
                .unwrap_or(ctx.owner.guid);
            if target_guid.is_empty() {
                return;
            }
            let heal_bp0 = ctx.amount;
            let aura_spell_id = ctx.spell_id;
            ctx.push_action(aura_cast_action(
                target_guid,
                target_guid,
                SPELL_GEN_BLOOD_RESERVE_HEAL,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(heal_bp0),
                Some(aura_spell_id),
            ));
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: target_guid,
                spell_id: SPELL_GEN_BLOOD_RESERVE_AURA,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// `spell_gen_bonked` (`spell_generic.cpp:618-641`).
fn handle_bonked(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
        return;
    }
    let Some((target_guid, stacks, has_on_guard)) = ctx.target.as_ref().and_then(|target| {
        (target.is_player && !target.guid.is_empty()).then(|| {
            let stacks = target
                .aura_stacks(SPELL_BONKED)
                .max(target.aura_stacks(ctx.spell_id));
            (target.guid, stacks, target.has_aura(SPELL_ON_GUARD))
        })
    }) else {
        return;
    };
    if stacks != 3 {
        return;
    }
    ctx.cast_triggered(target_guid, target_guid, SPELL_FOAM_SWORD_DEFEAT);
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: target_guid,
        spell_id: SPELL_BONKED,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
    if has_on_guard {
        ctx.state.flag_bits |= 1;
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: target_guid,
            spell_id: SPELL_ON_GUARD,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `spell_gen_break_shield` / `spell_gen_tournament_counterattack` (`spell_generic.cpp:676-741`).
fn handle_break_shield(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    let Some((target_guid, defend_aura_id, rider_guid)) = ctx.target.as_ref().and_then(|target| {
        (!target.guid.is_empty()).then(|| {
            let found = target
                .active_aura_spell_ids
                .iter()
                .copied()
                .find(|id| DEFEND_AURA_IDS.contains(id));
            (target.guid, found, target.vehicle_guid)
        })
    }) else {
        return;
    };
    match ctx.effect_index {
        0 => {
            let damage_spell_id = match ctx.spell_id {
                SPELL_BREAK_SHIELD_TRIGGER_UNK | SPELL_BREAK_SHIELD_TRIGGER_CAMPAIGN_WARHORSE => {
                    SPELL_BREAK_SHIELD_DAMAGE_10K
                }
                SPELL_BREAK_SHIELD_TRIGGER_FACTION_MOUNTS => SPELL_BREAK_SHIELD_DAMAGE_2K,
                _ => return,
            };
            let eff_caster = ctx
                .original_caster_guid
                .filter(|guid| !guid.is_empty())
                .unwrap_or(ctx.caster.guid);
            ctx.push_action(spell_cast_action(
                eff_caster,
                target_guid,
                damage_spell_id,
                0,
                None,
                ctx.original_caster_guid,
                ctx.cast_item_guid,
            ));
        }
        1 => {
            let Some(defend_id) = defend_aura_id else {
                return;
            };
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: target_guid,
                spell_id: defend_id,
                caster_filter: None,
                delta: -1,
            });
            let eff_rider = rider_guid
                .or(ctx.state.guid_slot)
                .filter(|guid| !guid.is_empty() && *guid != target_guid);
            if let Some(rider) = eff_rider {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: rider,
                    spell_id: defend_id,
                    caster_filter: None,
                    delta: -1,
                });
            }
        }
        _ => {}
    }
}

/// `48750` - Burning Depths Necrolyte Image (`spell_generic.cpp:744-768`).
fn handle_burning_depths_necrolyte_image(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 {
        return;
    }
    let eff2_spell = if ctx.amount > 0 {
        ctx.amount.unsigned_abs()
    } else {
        SPELL_BURNING_DEPTHS_NECROLYTE_DEFAULT_EFF2
    };
    let owner_guid = ctx.owner.guid;
    let caster_guid = ctx.caster_guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            if !caster_guid.is_empty() {
                ctx.push_action(aura_cast_action(
                    caster_guid,
                    owner_guid,
                    eff2_spell,
                    0,
                    None,
                    None,
                ));
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: eff2_spell,
                caster_filter: (!caster_guid.is_empty()).then_some(caster_guid),
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// `spell_gen_cannibalize` (`spell_generic.cpp:775-808`).
fn handle_cannibalize(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let has_corpse = ctx.target.as_ref().is_some_and(|target| !target.is_alive)
                || !ctx.target_list.is_empty()
                || (ctx.state.flag_bits & 1) != 0;
            if !has_corpse {
                ctx.reject_cast(SpellCastResult::NoEdibleCorpses as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHit if ctx.effect_index == 0 => {
            let caster_guid = ctx.caster.guid;
            ctx.push_action(spell_cast_action(
                caster_guid,
                caster_guid,
                SPELL_CANNIBALIZE_TRIGGERED,
                0,
                None,
                ctx.original_caster_guid,
                ctx.cast_item_guid,
            ));
        }
        _ => {}
    }
}

/// `66020` - Chains of Ice (`spell_generic.cpp:811-828`).
fn handle_chains_of_ice(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectUpdatePeriodic if ctx.effect_index == 1 => {
            let step = if ctx.amount > 0 {
                ctx.amount
            } else {
                CHAINS_OF_ICE_DEFAULT_STEP
            };
            let new_amount = ctx.with_runtime_state_mut(|st| {
                let current = if (st.flag_bits & 1) != 0 {
                    st.i32_slots[0]
                } else {
                    st.flag_bits |= 1;
                    CHAINS_OF_ICE_INITIAL_SLOW_AMOUNT
                };
                let next = current.saturating_add(step).min(0);
                st.i32_slots[0] = next;
                next
            });
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                effect_index: 0,
                new_amount,
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_chaos_blast` (`spell_generic.cpp:835-858`).
fn handle_chaos_blast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.push_action(spell_cast_action(
        ctx.caster.guid,
        target_guid,
        SPELL_CHAOS_BLAST,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(CHAOS_BLAST_BASEPOINTS),
        ctx.original_caster_guid,
        ctx.cast_item_guid,
    ));
}

/// `28471` - `ClearAll` (`spell_generic.cpp:861-873`).
fn handle_clear_all(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let auras = ctx.caster.active_aura_spell_ids.clone();
    for spell_id in auras {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster_guid,
            spell_id,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEATH,
        });
    }
}

/// `spell_gen_clone` (`spell_generic.cpp:880-901`).
fn handle_clone(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || !matches!(ctx.effect_index, 1 | 2) {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    ctx.cast_triggered(target_guid, ctx.caster.guid, spell_id);
}

/// `spell_gen_clone_weapon` (`spell_generic.cpp:915-927`).
fn handle_clone_weapon(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    ctx.cast_triggered(target_guid, ctx.caster.guid, spell_id);
}

const fn clone_weapon_virtual_slot(spell_id: u32) -> Option<i32> {
    match spell_id {
        SPELL_COPY_WEAPON_AURA | SPELL_COPY_WEAPON_2_AURA | SPELL_COPY_WEAPON_3_AURA => Some(0),
        SPELL_COPY_OFFHAND_AURA | SPELL_COPY_OFFHAND_2_AURA => Some(1),
        SPELL_COPY_RANGED_AURA => Some(2),
        _ => None,
    }
}

/// `spell_gen_clone_weapon_aura` (`spell_generic.cpp:929-1030`).
fn handle_clone_weapon_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let Some(slot) = clone_weapon_virtual_slot(ctx.spell_id) else {
        return;
    };
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.caster_guid.is_empty() {
                return;
            }
            let copied_item = ctx.amount;
            ctx.with_runtime_state_mut(|st| {
                let prev_item = if (st.flag_bits & 1) != 0 {
                    st.i32_slots[2]
                } else {
                    0
                };
                st.i32_slots[0] = slot;
                st.i32_slots[1] = prev_item;
                st.i32_slots[2] = copied_item;
                st.flag_bits |= 1;
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `28865` / `64208` - Consumption (`spell_generic.cpp:1056-1068`).
fn handle_consumption(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CalcDamage {
        return;
    }
    if ctx.effect_value > 0 {
        ctx.hit_damage = ctx.effect_value;
    } else if ctx.state.i32_slots[0] > 0 {
        ctx.hit_damage = ctx.state.i32_slots[0];
    }
}
