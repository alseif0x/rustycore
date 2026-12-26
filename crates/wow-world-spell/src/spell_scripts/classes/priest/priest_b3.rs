// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part B3: `spell_priest.cpp`
//! lines 2291–2739, 14 `ScriptName` registrations from `spell_pri_rapture`
//! through `spell_pri_vampiric_touch`).

use wow_core::ObjectGuid;
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_GCD_LIKE_CPP,
    TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};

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

use super::priest_b1::{
    AURA_REMOVE_BY_DEFAULT, SPELL_PRIEST_POWER_WORD_SHIELD, TRIGGERED_IGNORE_CAST_IN_PROGRESS,
    aura_cast_bp, aura_cast_simple, calculate_pct_i32, calculate_pct_u32, emit_spell_cast_flags,
    select_random_priority_targets,
};

// C++ `enum PriestSpells` / `enum MiscSpells` (`spell_priest.cpp:42-191`) used in Part B3.
const SPELL_PRIEST_ARMOR_OF_FAITH: u32 = 28_810;
const SPELL_PRIEST_BLESSED_HEALING: u32 = 70_772;
const SPELL_PRIEST_ITEM_EFFICIENCY: u32 = 37_595;
const SPELL_PRIEST_MASOCHISM_TALENT: u32 = 193_063;
const SPELL_PRIEST_MASOCHISM_PERIODIC_HEAL: u32 = 193_065;
const SPELL_PRIEST_SHADOW_MEND_DAMAGE: u32 = 186_439;
const SPELL_PRIEST_SHADOW_MEND_PERIODIC_DUMMY: u32 = 187_464;
const SPELL_PRIEST_SINS_OF_THE_MANY: u32 = 280_398;
const SPELL_PRIEST_SPIRIT_OF_REDEMPTION: u32 = 27_827;
const SPELL_PRIEST_TRAIL_OF_LIGHT_HEAL: u32 = 234_946;
const SPELL_PRIEST_VAMPIRIC_EMBRACE_HEAL: u32 = 15_290;
const SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL: u32 = 64_085;
const SPELL_GEN_REPLENISHMENT: u32 = 57_669;

/// Default total target count for `314867` Shadow Covenant (`EFFECT_2` = `5`: target + 4 allies).
const DEFAULT_SHADOW_COVENANT_MAX_TARGETS: usize = 5;
/// `70772` Blessed Healing ticks: 9s duration / 3s period = 3 ticks.
const BLESSED_HEALING_MAX_TICKS: i32 = 3;
/// Default `70770` T10 Healer 2P Blessed Healing percentage (`33%`).
const DEFAULT_T10_HEAL_2P_PCT: i32 = 33;
/// Default `200128` Trail of Light replicated heal percentage (`35%`) and max range (`40 yd`).
const DEFAULT_TRAIL_OF_LIGHT_PCT: i32 = 35;
const TRAIL_OF_LIGHT_MAX_RANGE: f32 = 40.0;
/// Default `109142` / `265259` Twist of Fate health threshold (`35%`).
const DEFAULT_TWIST_OF_FATE_HEALTH_PCT: i32 = 35;
/// Default `15286` Vampiric Embrace heal percentage (`50%`).
const DEFAULT_VAMPIRIC_EMBRACE_PCT: i32 = 50;
/// C++ `spell_pri_vampiric_touch::HandleDispel`: `bp *= 8` (`spell_priest.cpp:2711`).
const VAMPIRIC_TOUCH_DISPEL_DAMAGE_MULT: i32 = 8;

/// Runtime-state flag marking `187464` Shadow Mend remaining-damage counter initialized.
const SHADOW_MEND_THRESHOLD_INIT_BIT: u32 = 1 << 0;

/// Register all 14 Priest Part B3 `ScriptName` bindings into `reg`.
pub(super) fn register_b3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_pri_rapture",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget, Sh::AfterCast], handle_rapture),
    );
    reg.register_aura_script(
        "spell_pri_sins_of_the_many",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectRemove],
            handle_sins_of_the_many,
        ),
    );
    reg.register_aura_script(
        "spell_pri_spirit_of_redemption",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectAbsorbOverkill], handle_spirit_of_redemption),
    );
    reg.register_spell_script(
        "spell_pri_shadow_covenant",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_shadow_covenant),
    );
    reg.register_spell_script(
        "spell_pri_shadow_mend",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_shadow_mend),
    );
    reg.register_aura_script(
        "spell_pri_shadow_mend_periodic_damage",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::OnEffectPeriodic,
                Ah::DoCheckProc,
                Ah::OnEffectProc,
                Ah::AfterEffectRemove,
            ],
            handle_shadow_mend_periodic_damage,
        ),
    );
    reg.register_aura_script(
        "spell_pri_trail_of_light",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_trail_of_light,
        ),
    );
    reg.register_aura_script(
        "spell_pri_t3_4p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t3_4p_bonus),
    );
    reg.register_aura_script(
        "spell_pri_t5_heal_2p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_t5_heal_2p_bonus,
        ),
    );
    reg.register_aura_script(
        "spell_pri_t10_heal_2p_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_t10_heal_2p_bonus),
    );
    reg.register_aura_script(
        "spell_pri_twist_of_fate",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_twist_of_fate),
    );
    reg.register_aura_script(
        "spell_pri_vampiric_embrace",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_vampiric_embrace,
        ),
    );
    reg.register_spell_script(
        "spell_pri_vampiric_embrace_target",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect],
            handle_vampiric_embrace_target,
        ),
    );
    reg.register_aura_script(
        "spell_pri_vampiric_touch",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterDispel, Ah::DoCheckProc, Ah::OnEffectProc],
            handle_vampiric_touch,
        ),
    );
}

fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

fn is_valid_assist_target(
    caster: &UnitScriptSnapshotLikeCpp,
    target: &UnitScriptSnapshotLikeCpp,
) -> bool {
    if !target.is_alive || target.guid.is_empty() {
        return false;
    }
    if caster.guid == target.guid
        || caster.pet_guid == Some(target.guid)
        || target.pet_guid == Some(caster.guid)
    {
        return true;
    }
    if caster.is_player && target.is_player {
        return caster.team_is_horde == target.team_is_horde;
    }
    false
}

/// Priest Mind Sear spell IDs (`SpellFamilyFlags[1] & 0x80000`, `spell_priest.cpp:2652`).
const fn is_mind_sear_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        48_045 | 49_821 | 53_022 | 53_023 | 391_090 | 391_092 | 391_099
    )
}

/// `47536` — Rapture (`spell_pri_rapture`, `spell_priest.cpp:2292-2322`).
fn handle_rapture(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 {
                return;
            }
            if let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            {
                ctx.state.guid_slot = Some(target_guid);
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            let Some(target_guid) = ctx.state.guid_slot.filter(|g| !g.is_empty()) else {
                return;
            };
            let caster_guid = ctx.caster.guid;
            let flags = TRIGGERED_IGNORE_GCD_LIKE_CPP
                | TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP
                | TRIGGERED_IGNORE_CAST_IN_PROGRESS;
            emit_spell_cast_flags(
                ctx,
                caster_guid,
                target_guid,
                SPELL_PRIEST_POWER_WORD_SHIELD,
                flags,
                [None; 3],
            );
        }
        _ => {}
    }
}

/// `280391` — Sins of the Many (`spell_pri_sins_of_the_many`, `spell_priest.cpp:2325-2347`).
fn handle_sins_of_the_many(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            ctx.push_action(aura_cast_simple(
                owner_guid,
                owner_guid,
                SPELL_PRIEST_SINS_OF_THE_MANY,
                None,
            ));
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: SPELL_PRIEST_SINS_OF_THE_MANY,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
        }
        _ => {}
    }
}

/// `20711` — Spirit of Redemption (`spell_pri_spirit_of_redemption`, `spell_priest.cpp:2350-2368`).
fn handle_spirit_of_redemption(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorbOverkill || ctx.effect_index != 0 {
        return;
    }
    if ctx.absorb_damage == 0
        || ctx.owner.max_health == 0
        || u64::from(ctx.absorb_damage) < ctx.owner.health
    {
        return;
    }
    ctx.absorbed_amount = ctx.absorb_damage;
    let owner_guid = ctx.owner.guid;
    let missing = ctx.owner.max_health.saturating_sub(ctx.owner.health);
    let restore = if missing > 0 {
        missing
    } else {
        ctx.owner.max_health
    };
    ctx.push_action(aura_cast_simple(
        owner_guid,
        owner_guid,
        SPELL_PRIEST_SPIRIT_OF_REDEMPTION,
        Some(ctx.spell_id),
    ));
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: owner_guid,
        delta: i64::try_from(restore).unwrap_or(i64::MAX),
    });
}

/// `314867` — Shadow Covenant (`spell_pri_shadow_covenant`, `spell_priest.cpp:2371-2396`).
fn handle_shadow_covenant(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 1 {
        return;
    }
    let expl_guid = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .or(ctx.state.guid_slot)
        .filter(|g| !g.is_empty());
    if let Some(expl) = expl_guid {
        ctx.target_list.retain(|&guid| guid != expl);
    }
    let total_targets = usize::try_from(ctx.effect_value)
        .ok()
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_SHADOW_COVENANT_MAX_TARGETS);
    let extra_targets = total_targets.saturating_sub(1);
    select_random_priority_targets(&mut ctx.target_list, extra_targets);
    if let Some(expl) = expl_guid {
        ctx.target_list.insert(0, expl);
    }
}

/// `186263` — Shadow Mend (`spell_pri_shadow_mend`, `spell_priest.cpp:2399-2441`).
fn handle_shadow_mend(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some((target_guid, target_in_combat)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.is_in_combat))
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    let periodic_amount = ctx.hit_heal / 20;
    let damage_for_remove = periodic_amount.saturating_mul(10);
    if ctx.caster.has_aura(SPELL_PRIEST_MASOCHISM_TALENT) && caster_guid == target_guid {
        emit_spell_cast_flags(
            ctx,
            caster_guid,
            caster_guid,
            SPELL_PRIEST_MASOCHISM_PERIODIC_HEAL,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            [Some(periodic_amount), None, None],
        );
    } else if target_in_combat && periodic_amount != 0 {
        emit_spell_cast_flags(
            ctx,
            caster_guid,
            target_guid,
            SPELL_PRIEST_SHADOW_MEND_PERIODIC_DUMMY,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            [Some(periodic_amount), Some(damage_for_remove), None],
        );
    }
}

/// `187464` — Shadow Mend periodic damage (`spell_pri_shadow_mend_periodic_damage`, `spell_priest.cpp:2444-2480`).
fn handle_shadow_mend_periodic_damage(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: ctx.owner.guid,
                target: ctx.owner.guid,
                spell_id: SPELL_PRIEST_SHADOW_MEND_DAMAGE,
                dest: None,
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [Some(ctx.amount), None, None],
                original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                triggering_aura_spell_id: Some(ctx.spell_id),
                cast_item_guid: None,
            });
        }
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 1 || ctx.proc_damage == 0 {
                return;
            }
            let current =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
                    .filter(|st| (st.flag_bits & SHADOW_MEND_THRESHOLD_INIT_BIT) != 0)
                    .map_or(ctx.amount, |st| st.i32_slots[0]);
            let dmg_i32 = i32::try_from(ctx.proc_damage).unwrap_or(i32::MAX);
            let new_amount = current.saturating_sub(dmg_i32);
            ctx.amount = new_amount;
            ctx.push_action(ScriptActionLikeCpp::ChangeAuraEffectAmount {
                target: ctx.owner.guid,
                spell_id: ctx.spell_id,
                effect_index: 1,
                new_amount,
            });
            if new_amount < 0 {
                cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: ctx.owner.guid,
                    spell_id: ctx.spell_id,
                    caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
            } else {
                with_aura_script_state_mut_like_cpp(
                    ctx.owner.guid,
                    ctx.spell_id,
                    ctx.caster_guid,
                    |st| {
                        st.i32_slots[0] = new_amount;
                        st.flag_bits |= SHADOW_MEND_THRESHOLD_INIT_BIT;
                    },
                );
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// Update the 2-element Trail of Light FIFO (`guid_slots[0]` = front, `guid_slots[1]` = back).
fn push_trail_of_light_target(
    owner_guid: ObjectGuid,
    spell_id: u32,
    caster_key: ObjectGuid,
    action_target: ObjectGuid,
) -> usize {
    with_aura_script_state_mut_like_cpp(owner_guid, spell_id, caster_key, |st| {
        match (st.guid_slots[0], st.guid_slots[1]) {
            (None, None) => {
                st.guid_slots[0] = Some(action_target);
                1
            }
            (Some(first), None) => {
                if first == action_target {
                    1
                } else {
                    st.guid_slots[1] = Some(action_target);
                    2
                }
            }
            (Some(_first), Some(second)) => {
                if second != action_target {
                    st.guid_slots[0] = Some(second);
                    st.guid_slots[1] = Some(action_target);
                }
                2
            }
            (None, Some(second)) => {
                st.guid_slots[0] = Some(second);
                if second == action_target {
                    st.guid_slots[1] = None;
                    1
                } else {
                    st.guid_slots[1] = Some(action_target);
                    2
                }
            }
        }
    })
}

/// `200128` — Trail of Light (`spell_pri_trail_of_light`, `spell_priest.cpp:2571-2624`).
fn handle_trail_of_light(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    let caster_key = effective_self_caster(ctx);
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            let Some(action_target) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                ctx.allow_proc = false;
                return;
            };
            ctx.allow_proc =
                push_trail_of_light_target(ctx.owner.guid, ctx.spell_id, caster_key, action_target)
                    == 2;
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 || ctx.proc_heal == 0 {
                return;
            }
            let Some(old_target) =
                get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key)
                    .and_then(|st| st.guid_slots[0])
                    .filter(|g| !g.is_empty())
            else {
                return;
            };
            if let Some(snap) = ctx.target.as_ref().filter(|t| t.guid == old_target)
                && (!is_valid_assist_target(&ctx.owner, snap)
                    || ctx.owner.distance_3d(snap.x, snap.y, snap.z) > TRAIL_OF_LIGHT_MAX_RANGE)
            {
                return;
            }
            let pct = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_TRAIL_OF_LIGHT_PCT
            };
            let heal_bp = i32::try_from(calculate_pct_u32(ctx.proc_heal, pct)).unwrap_or(i32::MAX);
            ctx.push_action(aura_cast_bp(
                ctx.owner.guid,
                old_target,
                SPELL_PRIEST_TRAIL_OF_LIGHT_HEAL,
                [Some(heal_bp), None, None],
                Some(ctx.spell_id),
            ));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, caster_key);
        }
        _ => {}
    }
}

/// `28809` — Greater Heal T3 4P bonus (`spell_pri_t3_4p_bonus`, `spell_priest.cpp:2483-2500`).
fn handle_t3_4p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_target = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
    if !proc_target.is_empty() {
        ctx.push_action(aura_cast_simple(
            ctx.owner.guid,
            proc_target,
            SPELL_PRIEST_ARMOR_OF_FAITH,
            Some(ctx.spell_id),
        ));
    }
}

/// `37594` — Greater Heal Refund T5 2P bonus (`spell_pri_t5_heal_2p_bonus`, `spell_priest.cpp:2503-2532`).
fn handle_t5_heal_2p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = ctx.proc_heal > 0
                && ctx
                    .target
                    .as_ref()
                    .is_some_and(|t| t.max_health > 0 && t.health >= t.max_health);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            ctx.push_action(aura_cast_simple(
                ctx.owner.guid,
                ctx.owner.guid,
                SPELL_PRIEST_ITEM_EFFICIENCY,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `70770` — Priest T10 Healer 2P bonus (`spell_pri_t10_heal_2p_bonus`, `spell_priest.cpp:2535-2568`).
fn handle_t10_heal_2p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_heal == 0 {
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
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        DEFAULT_T10_HEAL_2P_PCT
    };
    let heal_i32 = i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX);
    let per_tick = calculate_pct_i32(heal_i32, pct) / BLESSED_HEALING_MAX_TICKS;
    ctx.push_action(aura_cast_bp(
        ctx.owner.guid,
        target_guid,
        SPELL_PRIEST_BLESSED_HEALING,
        [Some(per_tick), None, None],
        Some(ctx.spell_id),
    ));
}

/// `109142` / `265259` — Twist of Fate (`spell_pri_twist_of_fate`, `spell_priest.cpp:2628-2639`).
fn handle_twist_of_fate(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let threshold = if ctx.amount > 0 {
        f64::from(ctx.amount)
    } else {
        f64::from(DEFAULT_TWIST_OF_FATE_HEALTH_PCT)
    };
    ctx.allow_proc = ctx
        .target
        .as_ref()
        .is_some_and(|t| t.max_health > 0 && f64::from(t.health_pct()) < threshold);
}

/// `15286` — Vampiric Embrace (`spell_pri_vampiric_embrace`, `spell_priest.cpp:2642-2676`).
fn handle_vampiric_embrace(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 || is_mind_sear_spell(ctx.proc_spell_id) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            if ctx.proc_damage == 0 {
                return;
            }
            let pct = if ctx.amount > 0 {
                ctx.amount
            } else {
                DEFAULT_VAMPIRIC_EMBRACE_PCT
            };
            let self_heal =
                i32::try_from(calculate_pct_u32(ctx.proc_damage, pct)).unwrap_or(i32::MAX);
            let team_heal = self_heal / 2;
            ctx.push_action(aura_cast_bp(
                ctx.owner.guid,
                ObjectGuid::EMPTY,
                SPELL_PRIEST_VAMPIRIC_EMBRACE_HEAL,
                [Some(team_heal), Some(self_heal), None],
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `15290` — Vampiric Embrace heal target filter (`spell_pri_vampiric_embrace_target`, `spell_priest.cpp:2679-2690`).
fn handle_vampiric_embrace_target(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.target_list.retain(|&guid| guid != caster_guid);
}

/// `34914` — Vampiric Touch (`spell_pri_vampiric_touch`, `spell_priest.cpp:2693-2738`).
fn handle_vampiric_touch(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::AfterDispel => {
            if ctx.caster_guid.is_empty() || ctx.owner.guid.is_empty() {
                return;
            }
            let bp0 = ctx
                .amount
                .max(0)
                .saturating_mul(VAMPIRIC_TOUCH_DISPEL_DAMAGE_MULT);
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: ctx.caster_guid,
                target: ctx.owner.guid,
                spell_id: SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL,
                dest: None,
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [Some(bp0), None, None],
                original_caster: Some(ctx.caster_guid),
                triggering_aura_spell_id: Some(ctx.spell_id),
                cast_item_guid: None,
            });
        }
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = !ctx.caster_guid.is_empty()
                && ctx
                    .target
                    .as_ref()
                    .is_some_and(|t| t.guid == ctx.caster_guid);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 2 {
                return;
            }
            ctx.prevent_default_action();
            let Some(proc_target) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            ctx.push_action(aura_cast_simple(
                proc_target,
                ObjectGuid::EMPTY,
                SPELL_GEN_REPLENISHMENT,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}
