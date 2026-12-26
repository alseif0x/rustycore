// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part B2: `spell_priest.cpp`
//! lines 1913–2290, 9 `ScriptName` registrations from
//! `spell_pri_prayer_of_mending_dummy` through `spell_pri_purge_the_wicked_dummy`,
//! including the `spell_pri_prayer_of_mending` `SpellAndAuraScriptPair`).

use wow_core::ObjectGuid;
use wow_entities::{TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_GCD_LIKE_CPP};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::priest_b1::{
    AURA_REMOVE_BY_DEFAULT, TRIGGERED_IGNORE_CAST_IN_PROGRESS, aura_cast_bp, aura_cast_simple,
    aura_state_pct_or_default, emit_spell_cast_flags, roll_chance_i,
    select_random_priority_targets,
};

// C++ `enum PriestSpells` (`spell_priest.cpp:42-173`) used in Part B2.
const SPELL_PRIEST_EPIPHANY: u32 = 414_553;
const SPELL_PRIEST_EPIPHANY_HIGHLIGHT: u32 = 414_556;
const SPELL_PRIEST_HOLY_10_1_CLASS_SET_2P_CHOOSER: u32 = 411_097;
const SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P: u32 = 405_556;
const SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P_EFFECT: u32 = 409_479;
const SPELL_PRIEST_PRAYER_OF_MENDING_AURA: u32 = 41_635;
const SPELL_PRIEST_PRAYER_OF_MENDING_HEAL: u32 = 33_110;
const SPELL_PRIEST_PRAYER_OF_MENDING_JUMP: u32 = 155_793;
const SPELL_PRIEST_PURGE_THE_WICKED_DUMMY: u32 = 204_215;
const SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC: u32 = 204_213;
const SPELL_PRIEST_REVEL_IN_PURITY: u32 = 373_003;
const SPELL_PRIEST_SAY_YOUR_PRAYERS: u32 = 391_186;

/// C++ `SPELL_VISUAL_PRIEST_PRAYER_OF_MENDING` (`spell_priest.cpp:178`).
const SPELL_VISUAL_PRIEST_PRAYER_OF_MENDING: u32 = 38_945;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_EXPIRE` (`SpellAuraDefines.h:70`).
const AURA_REMOVE_BY_EXPIRE: u8 = 5;

const DEFAULT_PRAYER_OF_MENDING_STACKS: i32 = 4;
const DEFAULT_SAY_YOUR_PRAYERS_CHANCE_PCT: i32 = 15;
const DEFAULT_REVEL_IN_PURITY_EXTRA_SPREAD: usize = 1;

/// `SpellCastScriptStateLikeCpp::flag_bits` / `AuraScriptRuntimeStateLikeCpp::flag_bits`
/// bits for `Focused Mending` empowerment passed into `spell_pri_prayer_of_mending`.
const POM_CUSTOM_ARG_PRESENT_BIT: u32 = 1 << 0;
const POM_FOCUSED_MENDING_BIT: u32 = 1 << 1;

/// `SpellCastScriptStateLikeCpp::flag_bits` hint for `spell_pri_holy_10_1_class_set_4pc`
/// when `original_caster_guid` differs from `caster` and `target` snapshots.
const HOLY_4PC_ORIG_CASTER_HAS_AURA_BIT: u32 = 1 << 0;

/// Register all 9 Priest Part B2 `ScriptName` bindings into `reg`.
pub(super) fn register_b2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_pri_prayer_of_mending_dummy",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_prayer_of_mending_dummy),
    );
    reg.register_spell_and_aura_script(
        "spell_pri_prayer_of_mending",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_prayer_of_mending_spell),
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectProc, Ah::AfterEffectRemove],
            handle_prayer_of_mending_aura,
        ),
    );
    reg.register_spell_script(
        "spell_pri_prayer_of_mending_jump",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_prayer_of_mending_jump,
        ),
    );
    reg.register_aura_script(
        "spell_pri_holy_10_1_class_set_2pc",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_holy_10_1_class_set_2pc,
        ),
    );
    reg.register_spell_script(
        "spell_pri_holy_10_1_class_set_2pc_chooser",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_holy_10_1_class_set_2pc_chooser,
        ),
    );
    reg.register_spell_script(
        "spell_pri_holy_10_1_class_set_4pc",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_holy_10_1_class_set_4pc),
    );
    reg.register_aura_script(
        "spell_pri_holy_10_1_class_set_4pc_aura",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectRemove], handle_holy_10_1_class_set_4pc_aura),
    );
    reg.register_spell_script(
        "spell_pri_purge_the_wicked",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_purge_the_wicked),
    );
    reg.register_spell_script(
        "spell_pri_purge_the_wicked_dummy",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::ObjectAreaTargetSelect, Sh::EffectHitTarget],
            handle_purge_the_wicked_dummy,
        ),
    );
}

/// Shared C++ `spell_pri_prayer_of_mending_SpellScriptBase::CastPrayerOfMendingAura`
/// (`spell_priest.cpp:1930-1947`).
fn cast_prayer_of_mending_aura(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    visual_sender_guid: ObjectGuid,
    stack: u8,
    first_cast: bool,
) {
    with_aura_script_state_mut_like_cpp(
        target_guid,
        SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
        caster_guid,
        |st| {
            st.i32_slots[0] = i32::from(stack);
            if first_cast {
                st.flag_bits |= POM_FOCUSED_MENDING_BIT;
            } else {
                st.flag_bits &= !POM_FOCUSED_MENDING_BIT;
            }
        },
    );
    let base_points = ctx.caster.spell_power.max(0);
    emit_spell_cast_flags(
        ctx,
        caster_guid,
        target_guid,
        SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        [Some(base_points), None, None],
    );
    if stack > 1 {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: target_guid,
            spell_id: SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
            caster_filter: Some(caster_guid),
            delta: i32::from(stack) - 1,
        });
    }
    ctx.state.i32_slots[0] =
        i32::try_from(SPELL_VISUAL_PRIEST_PRAYER_OF_MENDING).unwrap_or(i32::MAX);
    ctx.state.f32_slots[0] = 40.0;
    ctx.state.guid_slot = Some(visual_sender_guid);
}

/// `33076` — Prayer of Mending dummy (`spell_pri_prayer_of_mending_dummy`, `spell_priest.cpp:1955-1986`).
fn handle_prayer_of_mending_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, target_has_pom)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(SPELL_PRIEST_PRAYER_OF_MENDING_AURA)))
    else {
        return;
    };
    let base_val = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        DEFAULT_PRAYER_OF_MENDING_STACKS
    };
    let stacks = if target_has_pom {
        base_val
    } else {
        base_val.saturating_add(1)
    };
    let stack_u8 = stacks.clamp(1, i32::from(u8::MAX)) as u8;
    let caster_guid = ctx.caster.guid;
    cast_prayer_of_mending_aura(ctx, caster_guid, target_guid, caster_guid, stack_u8, true);
    if ctx.caster.has_aura(SPELL_PRIEST_EPIPHANY) {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: caster_guid,
            spell_id: SPELL_PRIEST_EPIPHANY_HIGHLIGHT,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `41635` — Prayer of Mending `SpellScript` half (`spell_pri_prayer_of_mending`, `spell_priest.cpp:2044-2064`).
fn handle_prayer_of_mending_spell(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    if (ctx.state.flag_bits & POM_CUSTOM_ARG_PRESENT_BIT) != 0 {
        let is_empowered = (ctx.state.flag_bits & POM_FOCUSED_MENDING_BIT) != 0;
        with_aura_script_state_mut_like_cpp(
            target_guid,
            SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
            ctx.caster.guid,
            |st| {
                if is_empowered {
                    st.flag_bits |= POM_FOCUSED_MENDING_BIT;
                } else {
                    st.flag_bits &= !POM_FOCUSED_MENDING_BIT;
                }
            },
        );
    }
}

/// `41635` — Prayer of Mending `AuraScript` half (`spell_pri_prayer_of_mending_aura`, `spell_priest.cpp:1989-2042`).
fn handle_prayer_of_mending_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.caster_guid.is_empty() {
                return;
            }
            let caster_guid = ctx.caster_guid;
            let owner_guid = ctx.owner.guid;
            let caster_has_syp = if caster_guid == owner_guid {
                ctx.owner.has_aura(SPELL_PRIEST_SAY_YOUR_PRAYERS)
            } else {
                ctx.target.as_ref().is_some_and(|u| {
                    u.guid == caster_guid && u.has_aura(SPELL_PRIEST_SAY_YOUR_PRAYERS)
                })
            };
            ctx.push_action(aura_cast_simple(
                caster_guid,
                owner_guid,
                SPELL_PRIEST_PRAYER_OF_MENDING_HEAL,
                Some(ctx.spell_id),
            ));
            let stack_amount = i32::from(ctx.stack_amount);
            if stack_amount > 1 {
                let mut new_stack = stack_amount - 1;
                if caster_has_syp {
                    let chance = aura_state_pct_or_default(
                        caster_guid,
                        SPELL_PRIEST_SAY_YOUR_PRAYERS,
                        DEFAULT_SAY_YOUR_PRAYERS_CHANCE_PCT,
                    );
                    if roll_chance_i(chance) {
                        new_stack += 1;
                    }
                }
                ctx.push_action(ScriptActionLikeCpp::CastSpell {
                    caster: owner_guid,
                    target: owner_guid,
                    spell_id: SPELL_PRIEST_PRAYER_OF_MENDING_JUMP,
                    dest: None,
                    triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                    bp: [Some(new_stack), None, None],
                    original_caster: Some(caster_guid),
                    triggering_aura_spell_id: Some(ctx.spell_id),
                    cast_item_guid: None,
                });
            }
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: owner_guid,
                spell_id: ctx.spell_id,
                caster_filter: Some(caster_guid),
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            cleanup_aura_state_like_cpp(
                owner_guid,
                SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
                caster_guid,
            );
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(
                ctx.owner.guid,
                SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
                ctx.caster_guid,
            );
        }
        _ => {}
    }
}

/// `155793` — Prayer of Mending jump (`spell_pri_prayer_of_mending_jump`, `spell_priest.cpp:2067-2086`).
fn handle_prayer_of_mending_jump(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            select_random_priority_targets(&mut ctx.target_list, 1);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let Some(orig_caster) = ctx.original_caster_guid.filter(|g| !g.is_empty()) else {
                return;
            };
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
            else {
                return;
            };
            let stack_u8 = ctx.effect_value.clamp(1, i32::from(u8::MAX)) as u8;
            let visual_sender = ctx.caster.guid;
            cast_prayer_of_mending_aura(
                ctx,
                orig_caster,
                target_guid,
                visual_sender,
                stack_u8,
                false,
            );
        }
        _ => {}
    }
}

/// `405554` — Priest Holy 10.1 Class Set 2pc (`spell_pri_holy_10_1_class_set_2pc`, `spell_priest.cpp:2089-2116`).
fn handle_holy_10_1_class_set_2pc(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            if !roll_chance_i(ctx.amount) {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.push_action(aura_cast_bp(
                ctx.owner.guid,
                ctx.owner.guid,
                SPELL_PRIEST_HOLY_10_1_CLASS_SET_2P_CHOOSER,
                [Some(DEFAULT_PRAYER_OF_MENDING_STACKS), None, None],
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `411097` — Priest Holy 10.1 Class Set 2pc Chooser (`spell_priest.cpp:2119-2147`).
fn handle_holy_10_1_class_set_2pc_chooser(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            select_random_priority_targets(&mut ctx.target_list, 1);
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            let Some((target_guid, target_has_pom)) = ctx
                .target
                .as_ref()
                .filter(|t| !t.guid.is_empty())
                .map(|t| (t.guid, t.has_aura(SPELL_PRIEST_PRAYER_OF_MENDING_AURA)))
            else {
                return;
            };
            let base_val = if ctx.effect_value > 0 {
                ctx.effect_value
            } else {
                DEFAULT_PRAYER_OF_MENDING_STACKS
            };
            let stacks = if target_has_pom {
                base_val
            } else {
                base_val.saturating_add(1)
            };
            let stack_u8 = stacks.clamp(1, i32::from(u8::MAX)) as u8;
            let caster_guid = ctx.caster.guid;
            cast_prayer_of_mending_aura(ctx, caster_guid, target_guid, caster_guid, stack_u8, true);
        }
        _ => {}
    }
}

/// `155793` — Priest Holy 10.1 Class Set 4pc (`spell_pri_holy_10_1_class_set_4pc`, `spell_priest.cpp:2150-2167`).
fn handle_holy_10_1_class_set_4pc(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let orig_guid = ctx
        .original_caster_guid
        .filter(|g| !g.is_empty())
        .unwrap_or(ctx.caster.guid);
    let orig_has_4p = if orig_guid == ctx.caster.guid {
        ctx.caster.has_aura(SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P)
    } else {
        ctx.target
            .as_ref()
            .is_some_and(|t| t.guid == orig_guid && t.has_aura(SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P))
            || (ctx.state.flag_bits & HOLY_4PC_ORIG_CASTER_HAS_AURA_BIT) != 0
    };
    if orig_has_4p {
        emit_spell_cast_flags(
            ctx,
            orig_guid,
            orig_guid,
            SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P_EFFECT,
            TRIGGERED_IGNORE_GCD_LIKE_CPP,
            [None; 3],
        );
    }
}

/// `41635` — Priest Holy 10.1 Class Set 4pc aura (`spell_priest.cpp:2170-2190`).
fn handle_holy_10_1_class_set_4pc_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster_guid;
    let caster_has_4p = if caster_guid == ctx.owner.guid {
        ctx.owner.has_aura(SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P)
    } else {
        ctx.target.as_ref().is_some_and(|c| {
            c.guid == caster_guid && c.has_aura(SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P)
        })
    };
    if caster_has_4p {
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: caster_guid,
            target: caster_guid,
            spell_id: SPELL_PRIEST_HOLY_10_1_CLASS_SET_4P_EFFECT,
            dest: None,
            triggered_flags: TRIGGERED_IGNORE_GCD_LIKE_CPP,
            bp: [None; 3],
            original_caster: Some(caster_guid),
            triggering_aura_spell_id: Some(ctx.spell_id),
            cast_item_guid: None,
        });
    }
}

/// `204197` — Purge the Wicked (`spell_pri_purge_the_wicked`, `spell_priest.cpp:2194-2218`).
fn handle_purge_the_wicked(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, has_ptw)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC)))
    else {
        return;
    };
    if has_ptw {
        let caster_guid = ctx.caster.guid;
        emit_spell_cast_flags(
            ctx,
            caster_guid,
            target_guid,
            SPELL_PRIEST_PURGE_THE_WICKED_DUMMY,
            TRIGGERED_IGNORE_GCD_LIKE_CPP | TRIGGERED_IGNORE_CAST_IN_PROGRESS,
            [None; 3],
        );
    }
}

/// `204215` — Purge the Wicked dummy spread (`spell_pri_purge_the_wicked_dummy`, `spell_priest.cpp:2221-2289`).
fn handle_purge_the_wicked_dummy(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if ctx.effect_index != 1 {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::ObjectAreaTargetSelect => {
            let expl_guid = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .or(ctx.state.guid_slot)
                .filter(|g| !g.is_empty());
            ctx.target_list
                .retain(|&guid| !guid.is_empty() && Some(guid) != expl_guid);
            if ctx.target_list.is_empty() {
                return;
            }
            let mut spread_count: usize = 1;
            if ctx.caster.has_aura(SPELL_PRIEST_REVEL_IN_PURITY) {
                let extra = usize::try_from(ctx.effect_value)
                    .ok()
                    .filter(|&v| v > 0)
                    .unwrap_or(DEFAULT_REVEL_IN_PURITY_EXTRA_SPREAD);
                spread_count = spread_count.saturating_add(extra);
            }
            if ctx.target_list.len() > spread_count {
                ctx.target_list.truncate(spread_count);
            }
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
            emit_spell_cast_flags(
                ctx,
                caster_guid,
                target_guid,
                SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC,
                TRIGGERED_IGNORE_GCD_LIKE_CPP | TRIGGERED_IGNORE_CAST_IN_PROGRESS,
                [None; 3],
            );
        }
        _ => {}
    }
}
