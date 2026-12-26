// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Paladin spell scripts part 2 (`spell_paladin.cpp` lines 531-901):
//! - `spell_pal_judgment` (`20271`)
//! - `spell_pal_holy_shock` (`20473`)
//! - `spell_pal_holy_shock_damage_visual` (`25912`)
//! - `spell_pal_holy_shock_heal_visual` (`25914`)
//! - `spell_pal_item_healing_discount` (`37705`)
//! - `spell_pal_item_t6_trinket` (`40470`)
//! - `spell_pal_lay_on_hands` (`633`)
//! - `spell_pal_light_s_beacon` (`53651`)
//! - `spell_pal_t3_6p_bonus` (`28789`)
//! - `spell_pal_t8_2p_bonus` (`64890`)

use std::f32::consts::PI;

use wow_constants::{Class, SpellCastResult};
use wow_core::Position;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::{
    EFFECT_0, SPELL_STATE_FLAG_HIT_CRIT, calculate_pct_u32, handle_target_forbearance_spell,
    is_flash_of_light_spell, is_holy_light_spell,
};

pub(crate) const SPELL_PALADIN_BEACON_OF_LIGHT: u32 = 53_563;
pub(crate) const SPELL_PALADIN_BEACON_OF_LIGHT_HEAL: u32 = 53_652;
pub(crate) const SPELL_PALADIN_ENDURING_LIGHT: u32 = 40_471;
pub(crate) const SPELL_PALADIN_ENDURING_JUDGEMENT: u32 = 40_472;
pub(crate) const SPELL_PALADIN_HOLY_MENDING: u32 = 64_891;
pub(crate) const SPELL_PALADIN_HOLY_POWER_ARMOR: u32 = 28_790;
pub(crate) const SPELL_PALADIN_HOLY_POWER_ATTACK_POWER: u32 = 28_791;
pub(crate) const SPELL_PALADIN_HOLY_POWER_SPELL_POWER: u32 = 28_793;
pub(crate) const SPELL_PALADIN_HOLY_POWER_MP5: u32 = 28_795;
pub(crate) const SPELL_PALADIN_HOLY_SHOCK_DAMAGE: u32 = 25_912;
pub(crate) const SPELL_PALADIN_HOLY_SHOCK_HEALING: u32 = 25_914;
pub(crate) const SPELL_PALADIN_ITEM_HEALING_TRANCE: u32 = 37_706;
pub(crate) const SPELL_PALADIN_JUDGMENT_GAIN_HOLY_POWER: u32 = 220_637;
pub(crate) const SPELL_PALADIN_JUDGMENT_HOLY_R3: u32 = 231_644;
pub(crate) const SPELL_PALADIN_JUDGMENT_HOLY_R3_DEBUFF: u32 = 214_222;
pub(crate) const SPELL_PALADIN_JUDGMENT_PROT_RET_R3: u32 = 315_867;

pub(crate) const PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE: u32 = 83_731;
pub(crate) const PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE_CRIT: u32 = 83_881;
pub(crate) const PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL: u32 = 83_732;
pub(crate) const PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL_CRIT: u32 = 83_880;

const T6_TRINKET_HEAL_PROC_CHANCE: i32 = 15;
const T6_TRINKET_JUDGEMENT_PROC_CHANCE: i32 = 50;
const DEFAULT_BEACON_OF_LIGHT_PCT: u32 = 100;
const DEFAULT_T8_2P_HOLY_MENDING_PCT: i32 = 15;
/// `64891` (Holy Mending): 9s duration / 3s periodic interval = 3 ticks.
const HOLY_MENDING_MAX_TICKS: i32 = 3;

const CLASS_WARRIOR: u8 = Class::Warrior as u8;
const CLASS_PALADIN: u8 = Class::Paladin as u8;
const CLASS_HUNTER: u8 = Class::Hunter as u8;
const CLASS_ROGUE: u8 = Class::Rogue as u8;
const CLASS_PRIEST: u8 = Class::Priest as u8;
const CLASS_SHAMAN: u8 = Class::Shaman as u8;
const CLASS_MAGE: u8 = Class::Mage as u8;
const CLASS_WARLOCK: u8 = Class::Warlock as u8;
const CLASS_DRUID: u8 = Class::Druid as u8;

const fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    ((base as i64 * pct as i64) / 100) as i32
}

/// WotLK 3.4.3 Paladin Judgement spells (`SpellFamilyFlags[0] & 0x0080_0000`).
const fn is_judgement_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        20_184
            | 20_185
            | 20_186
            | 20_187
            | 20_271
            | 20_467
            | 31_804
            | 31_898
            | 53_407
            | 53_408
            | 53_726
            | 53_733
            | 54_158
    )
}

/// Resolve the triggered spell ID and proc chance (`15%` or `50%`) for
/// `spell_pal_item_t6_trinket` (`40470`) from `proc_spell_id`.
pub(crate) const fn resolve_t6_trinket_proc_spell_and_chance(
    proc_spell_id: u32,
) -> Option<(u32, i32)> {
    if is_holy_light_spell(proc_spell_id) || is_flash_of_light_spell(proc_spell_id) {
        Some((SPELL_PALADIN_ENDURING_LIGHT, T6_TRINKET_HEAL_PROC_CHANCE))
    } else if is_judgement_spell(proc_spell_id) {
        Some((
            SPELL_PALADIN_ENDURING_JUDGEMENT,
            T6_TRINKET_JUDGEMENT_PROC_CHANCE,
        ))
    } else {
        None
    }
}

/// Determine whether two unit snapshots are friendly (self, own pet, or same
/// player faction; non-pet creatures are treated as hostile targets).
fn snapshots_are_friendly(
    caster: &UnitScriptSnapshotLikeCpp,
    target: &UnitScriptSnapshotLikeCpp,
) -> bool {
    if caster.guid == target.guid {
        return true;
    }
    if caster.pet_guid == Some(target.guid) || target.pet_guid == Some(caster.guid) {
        return true;
    }
    if caster.is_player && target.is_player {
        return caster.team_is_horde == target.team_is_horde;
    }
    false
}

/// C++ `WorldObject::isInFront(target, M_PI)` check on unit snapshots.
fn snapshot_is_in_front(
    caster: &UnitScriptSnapshotLikeCpp,
    target: &UnitScriptSnapshotLikeCpp,
) -> bool {
    let dx = target.x - caster.x;
    let dy = target.y - caster.y;
    if dx * dx + dy * dy < 1e-4 {
        return true;
    }
    let caster_pos = Position::new(caster.x, caster.y, caster.z, caster.o);
    let target_pos = Position::new(target.x, target.y, target.z, target.o);
    caster_pos.is_in_front(&target_pos, PI)
}

/// Register the remaining 10 Paladin scripts (`spell_pal_judgment` through
/// `spell_pal_t8_2p_bonus`).
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    reg.register_spell_script(
        "spell_pal_judgment",
        SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::OnHit], handle_judgment),
    );
    reg.register_spell_script(
        "spell_pal_holy_shock",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::EffectHitTarget,
            ],
            handle_holy_shock,
        ),
    );
    reg.register_spell_script(
        "spell_pal_holy_shock_damage_visual",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::AfterHit],
            handle_holy_shock_damage_visual,
        ),
    );
    reg.register_spell_script(
        "spell_pal_holy_shock_heal_visual",
        SpellScriptHandlerLikeCpp::new(
            &[SpellHookKindLikeCpp::AfterHit],
            handle_holy_shock_heal_visual,
        ),
    );
    reg.register_aura_script(
        "spell_pal_item_healing_discount",
        AuraScriptHandlerLikeCpp::new(
            &[AuraHookKindLikeCpp::OnEffectProc],
            handle_item_healing_discount,
        ),
    );
    reg.register_aura_script(
        "spell_pal_item_t6_trinket",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_item_t6_trinket),
    );
    reg.register_spell_script(
        "spell_pal_lay_on_hands",
        SpellScriptHandlerLikeCpp::new(
            &[
                SpellHookKindLikeCpp::CheckCast,
                SpellHookKindLikeCpp::AfterHit,
            ],
            handle_target_forbearance_spell,
        ),
    );
    reg.register_aura_script(
        "spell_pal_light_s_beacon",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectApply,
                AuraHookKindLikeCpp::DoCheckProc,
                AuraHookKindLikeCpp::OnEffectProc,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_light_s_beacon,
        ),
    );
    reg.register_aura_script(
        "spell_pal_t3_6p_bonus",
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::OnEffectProc], handle_t3_6p_bonus),
    );
    reg.register_aura_script(
        "spell_pal_t8_2p_bonus",
        AuraScriptHandlerLikeCpp::new(
            &[
                AuraHookKindLikeCpp::OnEffectApply,
                AuraHookKindLikeCpp::OnEffectProc,
                AuraHookKindLikeCpp::AfterEffectRemove,
            ],
            handle_t8_2p_bonus,
        ),
    );
}

/// `20271` — Judgment (`spell_pal_judgment`, `spell_paladin.cpp:532-560`).
fn handle_judgment(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::OnHit {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if ctx
        .caster
        .has_known_spell(SPELL_PALADIN_JUDGMENT_PROT_RET_R3)
    {
        ctx.cast_triggered(
            caster_guid,
            caster_guid,
            SPELL_PALADIN_JUDGMENT_GAIN_HOLY_POWER,
        );
    }
    if ctx.caster.has_known_spell(SPELL_PALADIN_JUDGMENT_HOLY_R3)
        && let Some(target_guid) = ctx.target.as_ref().map(|target| target.guid)
    {
        ctx.cast_triggered(
            caster_guid,
            target_guid,
            SPELL_PALADIN_JUDGMENT_HOLY_R3_DEBUFF,
        );
    }
}

/// `20473` — Holy Shock (`spell_pal_holy_shock`, `spell_paladin.cpp:563-614`).
fn handle_holy_shock(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let Some(target) = ctx.target.as_ref() else {
                ctx.reject_cast(SpellCastResult::BadTargets as u8);
                return;
            };
            if !snapshots_are_friendly(&ctx.caster, target) {
                if target.guid.is_empty() || !target.is_alive {
                    ctx.reject_cast(SpellCastResult::BadTargets as u8);
                    return;
                }
                if !snapshot_is_in_front(&ctx.caster, target) {
                    ctx.reject_cast(SpellCastResult::UnitNotInfront as u8);
                }
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != EFFECT_0 {
                return;
            }
            let Some(target) = ctx.target.as_ref() else {
                return;
            };
            let target_guid = target.guid;
            let caster_guid = ctx.caster.guid;
            let triggered_spell = if snapshots_are_friendly(&ctx.caster, target) {
                SPELL_PALADIN_HOLY_SHOCK_HEALING
            } else {
                SPELL_PALADIN_HOLY_SHOCK_DAMAGE
            };
            ctx.cast_triggered(caster_guid, target_guid, triggered_spell);
        }
        _ => {}
    }
}

/// `25912` — Holy Shock damage visual (`spell_pal_holy_shock_damage_visual`,
/// `spell_paladin.cpp:617-634`).
fn handle_holy_shock_damage_visual(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let is_crit = (ctx.state.flag_bits & SPELL_STATE_FLAG_HIT_CRIT) != 0;
    let visual = if is_crit {
        PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE_CRIT
    } else {
        PALADIN_VISUAL_SPELL_HOLY_SHOCK_DAMAGE
    };
    ctx.state.i32_slots[0] = i32::try_from(visual).unwrap_or(i32::MAX);
    ctx.state.guid_slot = ctx.target.as_ref().map(|target| target.guid);
}

/// `25914` — Holy Shock heal visual (`spell_pal_holy_shock_heal_visual`,
/// `spell_paladin.cpp:637-654`).
fn handle_holy_shock_heal_visual(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let is_crit = (ctx.state.flag_bits & SPELL_STATE_FLAG_HIT_CRIT) != 0;
    let visual = if is_crit {
        PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL_CRIT
    } else {
        PALADIN_VISUAL_SPELL_HOLY_SHOCK_HEAL
    };
    ctx.state.i32_slots[0] = i32::try_from(visual).unwrap_or(i32::MAX);
    ctx.state.guid_slot = ctx.target.as_ref().map(|target| target.guid);
}

/// `37705` — Healing Discount (`spell_pal_item_healing_discount`,
/// `spell_paladin.cpp:657-674`).
fn handle_item_healing_discount(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != EFFECT_0 {
        return;
    }
    ctx.prevent_default_action();
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: ctx.owner.guid,
        target: ctx.owner.guid,
        spell_id: SPELL_PALADIN_ITEM_HEALING_TRANCE,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
        triggering_aura_spell_id: Some(ctx.spell_id),
        cast_item_guid: None,
    });
}

/// `40470` — Paladin Tier 6 Trinket (`spell_pal_item_t6_trinket`,
/// `spell_paladin.cpp:677-721`).
fn handle_item_t6_trinket(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != EFFECT_0 {
        return;
    }
    ctx.prevent_default_action();
    let Some((spell_id, chance)) = resolve_t6_trinket_proc_spell_and_chance(ctx.proc_spell_id)
    else {
        return;
    };
    if rand::Rng::gen_range(&mut rand::thread_rng(), 0_i32..100) < chance {
        let target_guid = ctx
            .target
            .as_ref()
            .map_or(ctx.owner.guid, |target| target.guid);
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: ctx.owner.guid,
            target: target_guid,
            spell_id,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            triggering_aura_spell_id: Some(ctx.spell_id),
            cast_item_guid: None,
        });
    }
}

/// `53651` — Light's Beacon / Beacon of Light (`spell_pal_light_s_beacon`,
/// `spell_paladin.cpp:762-811`).
///
/// Rejects procs when healing the Beacon target itself (`HasAura(53563)`),
/// caches the Beacon target GUID and transfer percentage on apply, and triggers
/// `SPELL_PALADIN_BEACON_OF_LIGHT_HEAL` (`53652`) with `bp0 = CalculatePct(heal, pct)`.
fn handle_light_s_beacon(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.effect_index != EFFECT_0 {
                return;
            }
            let amount = ctx.amount;
            let beacon_target = ctx
                .target
                .as_ref()
                .filter(|target| !target.guid.is_empty())
                .map(|target| target.guid)
                .or_else(|| {
                    (!ctx.caster_guid.is_empty() && ctx.caster_guid != ctx.owner.guid)
                        .then_some(ctx.caster_guid)
                });
            ctx.with_runtime_state_mut(|st| {
                if amount > 0 {
                    st.i32_slots[0] = amount;
                }
                if beacon_target.is_some() {
                    st.guid_slots[0] = beacon_target;
                }
            });
        }
        AuraHookKindLikeCpp::DoCheckProc => {
            let Some(action_target) = ctx.target.as_ref() else {
                ctx.allow_proc = false;
                return;
            };
            ctx.allow_proc = !action_target.has_aura(SPELL_PALADIN_BEACON_OF_LIGHT);
        }
        AuraHookKindLikeCpp::OnEffectProc => handle_light_s_beacon_proc(ctx),
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.effect_index == EFFECT_0 {
                cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
            }
        }
        _ => {}
    }
}

fn handle_light_s_beacon_proc(ctx: &mut AuraScriptCtxLikeCpp) {
    if ctx.effect_index != EFFECT_0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_heal == 0 {
        return;
    }
    let (cached_pct, cached_target) =
        ctx.with_runtime_state_mut(|st| (st.i32_slots[0], st.guid_slots[0]));
    let pct = if ctx.amount > 0 {
        ctx.amount as u32
    } else if cached_pct > 0 {
        cached_pct as u32
    } else {
        DEFAULT_BEACON_OF_LIGHT_PCT
    };
    let heal = calculate_pct_u32(ctx.proc_heal, pct);
    if heal == 0 {
        return;
    }
    let beacon_target = cached_target.or_else(|| {
        (!ctx.caster_guid.is_empty() && ctx.caster_guid != ctx.owner.guid)
            .then_some(ctx.caster_guid)
    });
    if let Some(target_guid) = beacon_target {
        let heal_bp = i32::try_from(heal).unwrap_or(i32::MAX);
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: ctx.owner.guid,
            target: target_guid,
            spell_id: SPELL_PALADIN_BEACON_OF_LIGHT_HEAL,
            dest: None,
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [Some(heal_bp), None, None],
            original_caster: None,
            triggering_aura_spell_id: Some(ctx.spell_id),
            cast_item_guid: None,
        });
    }
}

/// `28789` — Holy Power (`spell_pal_t3_6p_bonus`, `spell_paladin.cpp:814-865`).
fn handle_t3_6p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != EFFECT_0 {
        return;
    }
    ctx.prevent_default_action();
    let Some(target) = ctx.target.as_ref() else {
        return;
    };
    let spell_id = match target.class_id {
        CLASS_PALADIN | CLASS_PRIEST | CLASS_SHAMAN | CLASS_DRUID => SPELL_PALADIN_HOLY_POWER_MP5,
        CLASS_MAGE | CLASS_WARLOCK => SPELL_PALADIN_HOLY_POWER_SPELL_POWER,
        CLASS_HUNTER | CLASS_ROGUE => SPELL_PALADIN_HOLY_POWER_ATTACK_POWER,
        CLASS_WARRIOR => SPELL_PALADIN_HOLY_POWER_ARMOR,
        _ => return,
    };
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: ctx.owner.guid,
        target: target.guid,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
        triggering_aura_spell_id: Some(ctx.spell_id),
        cast_item_guid: None,
    });
}

/// `64890` — Item - Paladin T8 Holy 2P Bonus (`spell_pal_t8_2p_bonus`,
/// `spell_paladin.cpp:868-901`).
fn handle_t8_2p_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != EFFECT_0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.amount > 0 {
                let amount = ctx.amount;
                ctx.with_runtime_state_mut(|st| {
                    st.i32_slots[0] = amount;
                });
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            ctx.prevent_default_action();
            if ctx.proc_heal == 0 {
                return;
            }
            let Some(target_guid) = ctx.target.as_ref().map(|target| target.guid) else {
                return;
            };
            let cached_pct = ctx.with_runtime_state_mut(|st| st.i32_slots[0]);
            let pct = if ctx.amount > 0 {
                ctx.amount
            } else if cached_pct > 0 {
                cached_pct
            } else {
                DEFAULT_T8_2P_HOLY_MENDING_PCT
            };
            let heal_i32 = i32::try_from(ctx.proc_heal).unwrap_or(i32::MAX);
            let total_amount = calculate_pct_i32(heal_i32, pct);
            let per_tick_amount = total_amount / HOLY_MENDING_MAX_TICKS;
            ctx.push_action(ScriptActionLikeCpp::CastSpell {
                caster: ctx.owner.guid,
                target: target_guid,
                spell_id: SPELL_PALADIN_HOLY_MENDING,
                dest: None,
                triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
                bp: [Some(per_tick_amount), None, None],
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
