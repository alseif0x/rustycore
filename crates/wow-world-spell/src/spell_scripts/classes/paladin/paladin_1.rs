// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Paladin spell scripts part 1 (`spell_paladin.cpp` lines 137-529):
//! - `spell_pal_ardent_defender` (`31850`)
//! - `spell_pal_blessing_of_protection` (`1022`)
//! - `spell_pal_consecration` (`26573`)
//! - `spell_pal_divine_shield` (`642`)
//! - `spell_pal_divine_storm` (`53385`)
//! - `spell_pal_glyph_of_holy_light` (`54968`)
//! - `spell_pal_grand_crusader` (`-85043`)
//! - `spell_pal_hammer_of_the_righteous` (`53595`)
//! - `spell_pal_hand_of_sacrifice` (`6940`)
//! - `spell_pal_infusion_of_light` (`54149`)

use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    EFFECT_0, EFFECT_1, EFFECT_2, SPELL_PALADIN_FORBEARANCE, SPELL_PALADIN_IMMUNE_SHIELD_MARKER,
    calculate_pct_u32, handle_target_forbearance_spell, is_flash_of_light_spell,
    is_holy_light_spell,
};

pub(crate) const SPELL_PALADIN_ARDENT_DEFENDER_HEAL: u32 = 66_235;
pub(crate) const SPELL_PALADIN_AVENGERS_SHIELD: u32 = 31_935;
pub(crate) const SPELL_PALADIN_CONSECRATION_DAMAGE: u32 = 81_297;
pub(crate) const SPELL_PALADIN_CONSECRATION_PROTECTION_AURA: u32 = 188_370;
pub(crate) const SPELL_PALADIN_FINAL_STAND: u32 = 204_077;
pub(crate) const SPELL_PALADIN_FINAL_STAND_EFFECT: u32 = 204_079;
pub(crate) const SPELL_PALADIN_HAMMER_OF_THE_RIGHTEOUS_AOE: u32 = 88_263;
pub(crate) const SPELL_PALADIN_HAND_OF_SACRIFICE: u32 = 6_940;
pub(crate) const SPELL_PALADIN_INFUSION_OF_LIGHT_ENERGIZE: u32 = 356_717;
pub(crate) const PALADIN_VISUAL_KIT_DIVINE_STORM: u32 = 73_892;

const DEFAULT_ARDENT_DEFENDER_HEAL_PCT: u32 = 20;
const GLYPH_OF_HOLY_LIGHT_MAX_TARGETS: usize = 5;
const HAND_OF_SACRIFICE_DEFAULT_SPLIT_PCT: u32 = 30;
const STATE_FLAG_INITIALIZED: u32 = 1 << 0;

const fn calculate_pct_u64(base: u64, pct: u32) -> u64 {
    ((base as u128 * pct as u128) / 100) as u64
}

/// Register the first 10 Paladin scripts (`spell_pal_ardent_defender` through
/// `spell_pal_infusion_of_light`).
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_pal_ardent_defender",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectAbsorbOverkill], handle_ardent_defender),
    );
    reg.register_spell_script(
        "spell_pal_blessing_of_protection",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::AfterHit],
            handle_target_forbearance_spell,
        ),
    );
    reg.register_aura_script(
        "spell_pal_consecration",
        AuraScriptHandlerLikeCpp::new(
            &[
                Ah::OnEffectApply,
                Ah::OnEffectPeriodic,
                Ah::AfterEffectRemove,
            ],
            handle_consecration,
        ),
    );
    reg.register_spell_script(
        "spell_pal_divine_shield",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::AfterCast], handle_divine_shield),
    );
    reg.register_spell_script(
        "spell_pal_divine_storm",
        SpellScriptHandlerLikeCpp::new(&[Sh::OnCast], handle_divine_storm),
    );
    reg.register_spell_script(
        "spell_pal_glyph_of_holy_light",
        SpellScriptHandlerLikeCpp::new(&[Sh::ObjectAreaTargetSelect], handle_glyph_of_holy_light),
    );
    reg.register_aura_script(
        "spell_pal_grand_crusader",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc, Ah::OnEffectProc], handle_grand_crusader),
    );
    reg.register_spell_script(
        "spell_pal_hammer_of_the_righteous",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_hammer_of_the_righteous),
    );
    reg.register_aura_script(
        "spell_pal_hand_of_sacrifice",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectApply, Ah::OnEffectSplit, Ah::AfterEffectRemove],
            handle_hand_of_sacrifice,
        ),
    );
    reg.register_aura_script(
        "spell_pal_infusion_of_light",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_infusion_of_light,
        ),
    );
}

/// `31850` — Ardent Defender (`spell_pal_ardent_defender`, `spell_paladin.cpp:138-174`).
///
/// On a lethal blow (`OnEffectAbsorbOverkill`), prevents death by either:
/// - absorbing the entire blow and casting `SPELL_PALADIN_ARDENT_DEFENDER_HEAL`
///   (`66235`) for `targetHealth - currentHealth` when already below the target
///   health percentage (`EFFECT_1`, passed via `ctx.amount` when in `1..=100`,
///   defaulting to `20%`), or
/// - absorbing `damage - (currentHealth - targetHealth)` when above that threshold
///   so the Paladin lands on exact `targetHealth`.
/// Always removes the Ardent Defender aura afterwards.
fn handle_ardent_defender(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectAbsorbOverkill {
        return;
    }
    if ctx.absorb_damage == 0
        || ctx.owner.health == 0
        || ctx.owner.max_health == 0
        || u64::from(ctx.absorb_damage) < ctx.owner.health
    {
        return;
    }

    ctx.prevent_default_action();

    let target_health_pct = if (1..=100).contains(&ctx.amount) {
        ctx.amount as u32
    } else {
        DEFAULT_ARDENT_DEFENDER_HEAL_PCT
    };
    let target_health = calculate_pct_u64(ctx.owner.max_health, target_health_pct);

    if ctx.owner.health < target_health {
        ctx.absorbed_amount = ctx.absorb_damage;
        let heal_bp = i32::try_from(target_health - ctx.owner.health).unwrap_or(i32::MAX);
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: ctx.owner.guid,
            target: ctx.owner.guid,
            spell_id: SPELL_PALADIN_ARDENT_DEFENDER_HEAL,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [Some(heal_bp), None, None],
            original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            triggering_aura_spell_id: Some(ctx.spell_id),
            cast_item_guid: None,
        });
    } else {
        let excess_health = u32::try_from(ctx.owner.health - target_health).unwrap_or(u32::MAX);
        ctx.absorbed_amount = ctx.absorb_damage.saturating_sub(excess_health);
    }

    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.owner.guid,
        spell_id: ctx.spell_id,
        caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
        remove_mode: 0,
    });
}

/// `26573` — Consecration (`spell_pal_consecration`, `spell_paladin.cpp:270-294`).
///
/// Anchors the ground position on `OnEffectApply`, casts
/// `SPELL_PALADIN_CONSECRATION_DAMAGE` (`81297`) at that ground destination on
/// each `EFFECT_0` periodic tick, and cleans up state on `AfterEffectRemove`.
fn handle_consecration(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != EFFECT_0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let (x, y, z) = (ctx.owner.x, ctx.owner.y, ctx.owner.z);
            ctx.with_runtime_state_mut(|st| {
                st.f32_slots[0] = x;
                st.f32_slots[1] = y;
                st.f32_slots[2] = z;
                st.flag_bits |= STATE_FLAG_INITIALIZED;
            });
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let fallback = (ctx.owner.x, ctx.owner.y, ctx.owner.z);
            let dest = ctx.with_runtime_state_mut(|st| {
                if (st.flag_bits & STATE_FLAG_INITIALIZED) == 0 {
                    fallback
                } else {
                    (st.f32_slots[0], st.f32_slots[1], st.f32_slots[2])
                }
            });
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: ctx.owner.guid,
                target: ObjectGuid::EMPTY,
                spell_id: SPELL_PALADIN_CONSECRATION_DAMAGE,
                dest: Some(dest),
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [None; 3],
                original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
                triggering_aura_spell_id: Some(ctx.spell_id),
                cast_item_guid: None,
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `642` — Divine Shield (`spell_pal_divine_shield`, `spell_paladin.cpp:326-367`).
fn handle_divine_shield(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if ctx.caster.has_aura(SPELL_PALADIN_FORBEARANCE) {
                ctx.reject_cast(SpellCastResult::TargetAurastate as u8);
            }
        }
        SpellHookKindLikeCpp::AfterCast => {
            let caster_guid = ctx.caster.guid;
            if ctx.caster.has_aura(SPELL_PALADIN_FINAL_STAND) {
                ctx.cast_triggered(
                    caster_guid,
                    ObjectGuid::EMPTY,
                    SPELL_PALADIN_FINAL_STAND_EFFECT,
                );
            }
            ctx.cast_triggered(caster_guid, caster_guid, SPELL_PALADIN_FORBEARANCE);
            ctx.cast_triggered(caster_guid, caster_guid, SPELL_PALADIN_IMMUNE_SHIELD_MARKER);
        }
        _ => {}
    }
}

/// `53385` — Divine Storm (`spell_pal_divine_storm`, `spell_paladin.cpp:370-386`).
///
/// Records `PALADIN_VISUAL_KIT_DIVINE_STORM` (`73892`) on `OnCast`.
fn handle_divine_storm(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnCast {
        return;
    }
    ctx.state.i32_slots[0] = i32::try_from(PALADIN_VISUAL_KIT_DIVINE_STORM).unwrap_or(i32::MAX);
    ctx.state.guid_slot = Some(ctx.caster.guid);
}

/// `54968` — Glyph of Holy Light (`spell_pal_glyph_of_holy_light`, `spell_paladin.cpp:414-431`).
///
/// Enforces `MaxAffectedTargets` (`5` in DB2 for `54968`) on `EFFECT_0`
/// `TARGET_UNIT_DEST_AREA_ALLY`.
fn handle_glyph_of_holy_light(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::ObjectAreaTargetSelect || ctx.effect_index != EFFECT_0 {
        return;
    }
    if ctx.target_list.len() > GLYPH_OF_HOLY_LIGHT_MAX_TARGETS {
        ctx.target_list.truncate(GLYPH_OF_HOLY_LIGHT_MAX_TARGETS);
    }
}

/// `-85043` — Grand Crusader (`spell_pal_grand_crusader`, `spell_paladin.cpp:389-411`).
///
/// Allows proc only on players (`TYPEID_PLAYER`) and resets Avenger's Shield
/// (`31935`) cooldown on `EFFECT_0` proc while preserving the default triggered buff.
fn handle_grand_crusader(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = ctx.owner.is_player;
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != EFFECT_0 {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::ResetCooldown {
                target: ctx.owner.guid,
                spell_id: SPELL_PALADIN_AVENGERS_SHIELD,
            });
        }
        _ => {}
    }
}

/// `53595` — Hammer of the Righteous (`spell_pal_hammer_of_the_righteous`,
/// `spell_paladin.cpp:434-455`).
///
/// When the caster stands inside Consecration (`SPELL_PALADIN_CONSECRATION_PROTECTION_AURA`),
/// triggers `SPELL_PALADIN_HAMMER_OF_THE_RIGHTEOUS_AOE` (`88263`) on the hit target.
fn handle_hammer_of_the_righteous(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != EFFECT_0 {
        return;
    }
    if ctx
        .caster
        .has_aura(SPELL_PALADIN_CONSECRATION_PROTECTION_AURA)
        && let Some(target_guid) = ctx.target.as_ref().map(|target| target.guid)
    {
        let caster_guid = ctx.caster.guid;
        ctx.cast_triggered(
            caster_guid,
            target_guid,
            SPELL_PALADIN_HAMMER_OF_THE_RIGHTEOUS_AOE,
        );
    }
}

/// `6940` — Hand of Sacrifice (`spell_pal_hand_of_sacrifice`, `spell_paladin.cpp:458-493`).
///
/// Tracks `remainingAmount` initialized to the caster's max health on apply,
/// splits incoming damage (default `30%` or `ctx.amount` when `1..=100`) up to
/// the remaining cap, redirects that damage to the caster, and removes
/// `SPELL_PALADIN_HAND_OF_SACRIFICE` (`6940`) once `remainingAmount <= 0`.
fn handle_hand_of_sacrifice(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != EFFECT_0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let cap_u64 = ctx
                .target
                .as_ref()
                .filter(|snap| snap.max_health > 0)
                .map_or(ctx.owner.max_health, |snap| snap.max_health);
            let cap_i32 = i32::try_from(cap_u64).unwrap_or(i32::MAX);
            let caster_opt = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
            with_aura_script_state_mut_like_cpp(
                ctx.owner.guid,
                SPELL_PALADIN_HAND_OF_SACRIFICE,
                ObjectGuid::EMPTY,
                |st| {
                    st.i32_slots[0] = cap_i32;
                    st.guid_slots[0] = caster_opt;
                    st.flag_bits |= STATE_FLAG_INITIALIZED;
                },
            );
        }
        AuraHookKindLikeCpp::OnEffectSplit => handle_hand_of_sacrifice_split(ctx),
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(
                ctx.owner.guid,
                SPELL_PALADIN_HAND_OF_SACRIFICE,
                ObjectGuid::EMPTY,
            );
        }
        _ => {}
    }
}

fn handle_hand_of_sacrifice_split(ctx: &mut AuraScriptCtxLikeCpp) {
    let split_amount = if ctx.split_damage > 0 {
        ctx.split_damage
    } else if ctx.absorb_damage > 0 {
        let split_pct = if (1..=100).contains(&ctx.amount) {
            ctx.amount as u32
        } else {
            HAND_OF_SACRIFICE_DEFAULT_SPLIT_PCT
        };
        calculate_pct_u32(ctx.absorb_damage, split_pct)
    } else {
        return;
    };

    let fallback_cap = i32::try_from(ctx.owner.max_health).unwrap_or(i32::MAX);
    let caster_hint = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    let (redirected, depleted, caster_guid) = with_aura_script_state_mut_like_cpp(
        ctx.owner.guid,
        SPELL_PALADIN_HAND_OF_SACRIFICE,
        ObjectGuid::EMPTY,
        |st| {
            if (st.flag_bits & STATE_FLAG_INITIALIZED) == 0 {
                st.i32_slots[0] = fallback_cap;
                st.guid_slots[0] = caster_hint;
                st.flag_bits |= STATE_FLAG_INITIALIZED;
            }
            let effective_caster = caster_hint.or(st.guid_slots[0]);
            let before = st.i32_slots[0];
            if before <= 0 {
                return (0u32, true, effective_caster);
            }
            let redirected = split_amount.min(before as u32);
            let delta = i32::try_from(split_amount).unwrap_or(i32::MAX);
            st.i32_slots[0] = before.saturating_sub(delta);
            (redirected, st.i32_slots[0] <= 0, effective_caster)
        },
    );

    ctx.split_damage = redirected;
    if redirected > 0
        && let Some(caster) = caster_guid
        && caster != ctx.owner.guid
    {
        ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
            target: caster,
            delta: -i64::from(redirected),
        });
    }
    if depleted {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.owner.guid,
            spell_id: SPELL_PALADIN_HAND_OF_SACRIFICE,
            caster_filter: None,
            remove_mode: 0,
        });
    }
}

/// `54149` — Infusion of Light (`spell_pal_infusion_of_light`, `spell_paladin.cpp:496-529`).
///
/// - `EFFECT_0` (`ADD_PCT_MODIFIER`) & `EFFECT_2` (`ADD_FLAT_MODIFIER`):
///   procs only on Flash of Light casts.
/// - `EFFECT_1` (`DUMMY`): procs only on Holy Light (`HolyLightSpellClassMask`)
///   and triggers `SPELL_PALADIN_INFUSION_OF_LIGHT_ENERGIZE` (`356717`).
fn handle_infusion_of_light(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => match ctx.effect_index {
            EFFECT_0 | EFFECT_2 => {
                ctx.allow_proc = is_flash_of_light_spell(ctx.proc_spell_id);
            }
            EFFECT_1 => {
                ctx.allow_proc = is_holy_light_spell(ctx.proc_spell_id);
            }
            _ => {}
        },
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != EFFECT_1 {
                return;
            }
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: ctx.owner.guid,
                target: ctx.owner.guid,
                spell_id: SPELL_PALADIN_INFUSION_OF_LIGHT_ENERGIZE,
                dest: None,
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [None; 3],
                original_caster: None,
                triggering_aura_spell_id: Some(ctx.spell_id),
                cast_item_guid: None,
            });
        }
        _ => {}
    }
}
