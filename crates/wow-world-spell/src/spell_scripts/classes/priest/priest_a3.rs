// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Priest `SpellScript` + `AuraScript` implementations (Part A3 of A1..A3):
//! `spell_pri_holy_mending` through `spell_pri_power_leech_passive`
//! (`14` `ScriptName`s, including `RegisterSpellScriptWithArgs` `SpellPair`
//! registrations for `spell_pri_penance` and `spell_pri_dark_reprimand`).

use std::f32::consts::PI;

use wow_constants::{PowerType, SpellCastResult};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{PROC_SPELL_TYPE_DAMAGE_LIKE_CPP, PROC_SPELL_TYPE_HEAL_LIKE_CPP};
use wow_entities::{
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_GCD_LIKE_CPP,
    TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP,
};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::priest_a1::{
    AURA_REMOVE_BY_DEFAULT, SPELL_PRIEST_ATONEMENT, SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
    SPELL_PRIEST_RENEW, SPELL_PRIEST_SHADOW_WORD_PAIN, SPELL_PRIEST_SMITE,
    TRIGGERED_IGNORE_CAST_IN_PROGRESS, add_pct_i32, atonement_target_count, atonement_targets,
    cast_action,
};

// C++ `AuraRemoveMode` (`SpellAuraDefines.h:70-71`).
const AURA_REMOVE_BY_EXPIRE: u8 = 5;
const AURA_REMOVE_BY_DEATH: u8 = 6;

// C++ `enum PriestSpells` & `enum PriestSummons` (`spell_priest.cpp:42-186`).
const SPELL_PRIEST_DARK_REPRIMAND_CHANNEL_DAMAGE: u32 = 373_129;
const SPELL_PRIEST_DARK_REPRIMAND_CHANNEL_HEALING: u32 = 400_171;
const SPELL_PRIEST_DIVINE_BLESSING: u32 = 40_440;
const SPELL_PRIEST_DIVINE_WRATH: u32 = 40_441;
const SPELL_PRIEST_ESSENCE_DEVOURER: u32 = 415_479;
const SPELL_PRIEST_ESSENCE_DEVOURER_SHADOWFIEND_HEAL: u32 = 415_673;
const SPELL_PRIEST_ESSENCE_DEVOURER_MINDBENDER_HEAL: u32 = 415_676;
const SPELL_PRIEST_FLASH_HEAL: u32 = 2_061;
const SPELL_PRIEST_HEAL: u32 = 2_060;
const SPELL_PRIEST_HOLY_MENDING_HEAL: u32 = 391_156;
const SPELL_PRIEST_HOLY_WORD_CHASTISE: u32 = 88_625;
const SPELL_PRIEST_HOLY_WORD_SALVATION: u32 = 265_202;
const SPELL_PRIEST_HOLY_WORD_SANCTIFY: u32 = 34_861;
const SPELL_PRIEST_HOLY_WORD_SERENITY: u32 = 2_050;
const SPELL_PRIEST_LEAP_OF_FAITH_EFFECT: u32 = 92_832;
const SPELL_PRIEST_LEVITATE_EFFECT: u32 = 111_759;
const SPELL_PRIEST_LIGHTS_WRATH_VISUAL: u32 = 215_795;
const SPELL_PRIEST_MINDBENDER_SHADOW: u32 = 200_174;
const SPELL_PRIEST_MIND_BOMB_STUN: u32 = 226_943;
const SPELL_PRIEST_PENANCE_CHANNEL_DAMAGE: u32 = 47_758;
const SPELL_PRIEST_PENANCE_CHANNEL_HEALING: u32 = 47_757;
const SPELL_PRIEST_POWER_LEECH_PASSIVE_SHADOWFIEND: u32 = 262_484;
const SPELL_PRIEST_POWER_LEECH_MINDBENDER_MANA: u32 = 123_051;
const SPELL_PRIEST_POWER_LEECH_MINDBENDER_INSANITY: u32 = 200_010;
const SPELL_PRIEST_POWER_LEECH_SHADOWFIEND_MANA: u32 = 343_727;
const SPELL_PRIEST_POWER_LEECH_SHADOWFIEND_INSANITY: u32 = 262_485;
const SPELL_PRIEST_POWER_OF_THE_DARK_SIDE: u32 = 198_069;
const SPELL_PRIEST_PRAYER_OF_HEALING: u32 = 596;
const SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC: u32 = 204_213;
const SPELL_PRIEST_SHADOWFORM_LEGACY: u32 = 15_473;
const SPELL_PRIEST_SHADOWFORM: u32 = 232_698;

const NPC_PRIEST_MINDBENDER: u32 = 62_982;
const NPC_PRIEST_SHADOWFIEND: u32 = 19_668;

/// Default `265202` `EFFECT_1` Prayer of Mending stacks applied by Holy Word: Salvation.
const HOLY_WORD_SALVATION_DEFAULT_POM_STACKS: u8 = 2;
/// Default `265202` `EFFECT_2` cooldown reduction (`30s`) when casting Serenity/Sanctify.
const HOLY_WORD_SALVATION_CD_REDUCTION_SECS: i32 = 30;
/// Default `373178` `EFFECT_1` Light's Wrath damage bonus per active Atonement (`15%`).
const LIGHTS_WRATH_DEFAULT_PCT_PER_ATONEMENT: i32 = 15;
/// Default `390686` `EFFECT_0` Painful Punishment duration extension (`1500 ms`).
const PAINFUL_PUNISHMENT_DEFAULT_MS: i32 = 1_500;
/// Fallback remaining periodic duration (`16s`) when `ctx.duration_ms` is unset.
const DOT_BASE_DURATION_MS: i32 = 16_000;

pub(super) fn register_a3(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_aura_script(
        "spell_pri_holy_mending",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_holy_mending,
        ),
    );
    reg.register_aura_script(
        "spell_pri_holy_words",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_holy_words),
    );
    reg.register_spell_script(
        "spell_pri_holy_word_salvation",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_holy_word_salvation),
    );
    reg.register_spell_script(
        "spell_pri_holy_word_salvation_cooldown_reduction",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::AfterCast],
            handle_holy_word_salvation_cooldown_reduction,
        ),
    );
    reg.register_aura_script(
        "spell_pri_item_t6_trinket",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_item_t6_trinket),
    );
    reg.register_spell_script(
        "spell_pri_leap_of_faith_effect_trigger",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_leap_of_faith_effect_trigger),
    );
    reg.register_spell_script(
        "spell_pri_levitate",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_levitate),
    );
    reg.register_spell_script(
        "spell_pri_lights_wrath",
        SpellScriptHandlerLikeCpp::new(&[Sh::BeforeCast, Sh::CalcDamage], handle_lights_wrath),
    );
    reg.register_aura_script(
        "spell_pri_mind_bomb",
        AuraScriptHandlerLikeCpp::new(&[Ah::AfterEffectRemove], handle_mind_bomb),
    );
    reg.register_aura_script(
        "spell_pri_painful_punishment",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectProc], handle_painful_punishment),
    );
    reg.register_spell_script_with_args(
        "spell_pri_penance",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_penance),
        ScriptArgsLikeCpp::SpellPair(
            SPELL_PRIEST_PENANCE_CHANNEL_DAMAGE,
            SPELL_PRIEST_PENANCE_CHANNEL_HEALING,
        ),
    );
    reg.register_spell_script_with_args(
        "spell_pri_dark_reprimand",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast, Sh::EffectHitTarget], handle_penance),
        ScriptArgsLikeCpp::SpellPair(
            SPELL_PRIEST_DARK_REPRIMAND_CHANNEL_DAMAGE,
            SPELL_PRIEST_DARK_REPRIMAND_CHANNEL_HEALING,
        ),
    );
    reg.register_aura_script(
        "spell_pri_penance_or_dark_reprimand_channeled",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectRemove],
            handle_penance_or_dark_reprimand_channeled,
        ),
    );
    reg.register_aura_script(
        "spell_pri_power_leech_passive",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckProc, Ah::OnEffectProc],
            handle_power_leech_passive,
        ),
    );
}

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

/// `391154` - Holy Mending (`spell_priest.cpp:1166-1189`).
fn handle_holy_mending(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            ctx.allow_proc = ctx
                .target
                .as_ref()
                .is_some_and(|target| target.has_aura(SPELL_PRIEST_RENEW));
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            let Some(target_guid) = ctx
                .target
                .as_ref()
                .map(|target| target.guid)
                .filter(|guid| !guid.is_empty())
            else {
                return;
            };
            ctx.push_action(cast_action(
                ctx.owner.guid,
                target_guid,
                SPELL_PRIEST_HOLY_MENDING_HEAL,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                None,
                Some(ctx.spell_id),
            ));
        }
        _ => {}
    }
}

/// `63733` - Holy Words (`spell_priest.cpp:1191-1256`).
fn handle_holy_words(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let (target_spell_id, reduction_secs) = match ctx.proc_spell_id {
        SPELL_PRIEST_HEAL | SPELL_PRIEST_FLASH_HEAL => (SPELL_PRIEST_HOLY_WORD_SERENITY, 6),
        SPELL_PRIEST_PRAYER_OF_HEALING => (SPELL_PRIEST_HOLY_WORD_SANCTIFY, 6),
        SPELL_PRIEST_RENEW => (SPELL_PRIEST_HOLY_WORD_SANCTIFY, 2),
        SPELL_PRIEST_SMITE => (SPELL_PRIEST_HOLY_WORD_CHASTISE, 4),
        _ => return,
    };
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target: ctx.owner.guid,
        spell_id: target_spell_id,
        delta_ms: -reduction_secs * 1_000,
    });
}

/// `265202` - Holy Word: Salvation (`spell_priest.cpp:1258-1306`).
fn handle_holy_word_salvation(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 1 {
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
    let caster_guid = ctx.caster.guid;
    let stacks = if ctx.effect_value > 0 {
        ctx.effect_value.clamp(1, i32::from(u8::MAX)) as u8
    } else {
        HOLY_WORD_SALVATION_DEFAULT_POM_STACKS
    };
    let pom_bp0 = if ctx.hit_heal > 0 {
        ctx.hit_heal
    } else {
        ctx.caster.spell_power.max(0)
    };
    ctx.push_action(cast_action(
        caster_guid,
        target_guid,
        SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        Some(pom_bp0),
        None,
    ));
    if stacks > 1 {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: target_guid,
            spell_id: SPELL_PRIEST_PRAYER_OF_MENDING_AURA,
            caster_filter: Some(caster_guid),
            delta: i32::from(stacks - 1),
        });
    }
    ctx.cast_triggered(caster_guid, target_guid, SPELL_PRIEST_RENEW);
}

/// `2050` / `34861` - Holy Word: Salvation cooldown reduction (`spell_priest.cpp:1308-1335`).
fn handle_holy_word_salvation_cooldown_reduction(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterCast {
        return;
    }
    if !ctx.caster.has_known_spell(SPELL_PRIEST_HOLY_WORD_SALVATION) {
        return;
    }
    let reduction_secs = if ctx.effect_value > 0 {
        ctx.effect_value
    } else {
        HOLY_WORD_SALVATION_CD_REDUCTION_SECS
    };
    ctx.push_action(ScriptActionLikeCpp::ModifyCooldown {
        target: ctx.caster.guid,
        spell_id: SPELL_PRIEST_HOLY_WORD_SALVATION,
        delta_ms: reduction_secs.saturating_mul(-1_000),
    });
}

/// `40438` - Priest Tier 6 Trinket (`spell_priest.cpp:1337-1360`).
fn handle_item_t6_trinket(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let owner_guid = ctx.owner.guid;
    if (ctx.proc_type_mask & PROC_SPELL_TYPE_HEAL_LIKE_CPP) != 0 {
        ctx.push_action(cast_action(
            owner_guid,
            ObjectGuid::EMPTY,
            SPELL_PRIEST_DIVINE_BLESSING,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
            None,
        ));
    }
    if (ctx.proc_type_mask & PROC_SPELL_TYPE_DAMAGE_LIKE_CPP) != 0 {
        ctx.push_action(cast_action(
            owner_guid,
            ObjectGuid::EMPTY,
            SPELL_PRIEST_DIVINE_WRATH,
            TRIGGERED_FULL_MASK_LIKE_CPP,
            None,
            None,
        ));
    }
}

/// `92833` - Leap of Faith effect trigger (`spell_priest.cpp:1362-1384`).
fn handle_leap_of_faith_effect_trigger(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    let dest = ctx
        .hit_dest
        .or(ctx.expl_dest)
        .or(Some((ctx.caster.x, ctx.caster.y, ctx.caster.z)));
    let effect_spell_id = u32::try_from(ctx.effect_value)
        .ok()
        .filter(|&id| id != 0)
        .unwrap_or(SPELL_PRIEST_LEAP_OF_FAITH_EFFECT);
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster: target_guid,
        target: ctx.caster.guid,
        spell_id: effect_spell_id,
        dest,
        triggered_flags: 0,
        bp: [None; 3],
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
}

/// `1706` - Levitate (`spell_priest.cpp:1386-1403`).
fn handle_levitate(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.cast_triggered(ctx.caster.guid, target_guid, SPELL_PRIEST_LEVITATE_EFFECT);
}

/// `373178` - Light's Wrath (`spell_priest.cpp:1405-1448`).
fn handle_lights_wrath(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.has_aura(SPELL_PRIEST_ATONEMENT) {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::BeforeCast => {
            let caster_guid = ctx.caster.guid;
            for target_guid in atonement_targets(caster_guid) {
                if target_guid.is_empty() {
                    continue;
                }
                ctx.push_action(cast_action(
                    target_guid,
                    caster_guid,
                    SPELL_PRIEST_LIGHTS_WRATH_VISUAL,
                    TRIGGERED_IGNORE_CAST_IN_PROGRESS,
                    None,
                    None,
                ));
            }
        }
        SpellHookKindLikeCpp::CalcDamage => {
            if ctx.hit_damage <= 0 {
                return;
            }
            let count = atonement_target_count(ctx.caster.guid);
            if count == 0 {
                return;
            }
            let per_target_pct = if ctx.effect_value > 0 {
                ctx.effect_value
            } else {
                LIGHTS_WRATH_DEFAULT_PCT_PER_ATONEMENT
            };
            let count_i32 = i32::try_from(count).unwrap_or(i32::MAX);
            ctx.hit_damage = add_pct_i32(ctx.hit_damage, per_target_pct.saturating_mul(count_i32));
        }
        _ => {}
    }
}

/// `205369` - Mind Bomb (`spell_priest.cpp:1450-1469`).
fn handle_mind_bomb(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if (ctx.remove_mode == AURA_REMOVE_BY_DEATH || ctx.remove_mode == AURA_REMOVE_BY_EXPIRE)
        && !ctx.caster_guid.is_empty()
    {
        ctx.push_action(ScriptActionLikeCpp::CastSpell {
            caster: ctx.caster_guid,
            target: ObjectGuid::EMPTY,
            spell_id: SPELL_PRIEST_MIND_BOMB_STUN,
            dest: Some((ctx.owner.x, ctx.owner.y, ctx.owner.z)),
            triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
            bp: [None; 3],
            original_caster: None,
            triggering_aura_spell_id: None,
            cast_item_guid: None,
        });
    }
}

/// `390686` - Painful Punishment (`spell_priest.cpp:1471-1503`).
fn handle_painful_punishment(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, has_swp, has_ptw)) = ctx
        .target
        .as_ref()
        .filter(|target| !target.guid.is_empty())
        .map(|target| {
            (
                target.guid,
                target.has_aura(SPELL_PRIEST_SHADOW_WORD_PAIN),
                target.has_aura(SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC),
            )
        })
    else {
        return;
    };
    let additional_ms = if ctx.amount > 0 {
        ctx.amount
    } else {
        PAINFUL_PUNISHMENT_DEFAULT_MS
    };
    let base_duration_ms = if ctx.duration_ms > 0 {
        ctx.duration_ms
    } else {
        DOT_BASE_DURATION_MS
    };
    let next_duration_ms = base_duration_ms.saturating_add(additional_ms);
    let caster_guid = ctx.owner.guid;
    for (spell_id, has_dot) in [
        (SPELL_PRIEST_SHADOW_WORD_PAIN, has_swp),
        (SPELL_PRIEST_PURGE_THE_WICKED_PERIODIC, has_ptw),
    ] {
        if has_dot {
            ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                target: target_guid,
                spell_id,
                caster_filter: Some(caster_guid),
                duration_ms: next_duration_ms,
                refresh_max: false,
            });
        }
    }
}

/// `47540` - Penance & `400169` - Dark Reprimand (`spell_priest.cpp:1505-1562`).
///
/// Parameterized via `ScriptArgsLikeCpp::SpellPair(damage_channel_id, healing_channel_id)`.
fn handle_penance(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let Some(target) = ctx.target.as_ref() else {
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
        SpellHookKindLikeCpp::EffectHitTarget if ctx.effect_index == 0 => {
            let Some((damage_spell_id, healing_spell_id)) = ctx.args.spell_pair() else {
                return;
            };
            let Some((target_guid, is_friendly)) = ctx
                .target
                .as_ref()
                .filter(|target| !target.guid.is_empty())
                .map(|target| (target.guid, snapshots_are_friendly(&ctx.caster, target)))
            else {
                return;
            };
            let triggered_spell = if is_friendly {
                healing_spell_id
            } else {
                damage_spell_id
            };
            ctx.push_action(cast_action(
                ctx.caster.guid,
                target_guid,
                triggered_spell,
                TRIGGERED_IGNORE_GCD_LIKE_CPP | TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP,
                None,
                None,
            ));
        }
        _ => {}
    }
}

/// `47758`, `47757`, `373129`, `400171` - Penance / Dark Reprimand Channeled
/// (`spell_priest.cpp:1564-1583`).
fn handle_penance_or_dark_reprimand_channeled(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if !ctx.caster_guid.is_empty() {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: ctx.caster_guid,
            spell_id: SPELL_PRIEST_POWER_OF_THE_DARK_SIDE,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `262484` / `284621` - Power Leech (Passive for Shadowfiend / Mindbender)
/// (`spell_priest.cpp:1585-1658`).
fn handle_power_leech_passive(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_damage == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc if ctx.effect_index == 0 => {
            let summoner_snap = ctx.target.as_ref().filter(|snap| snap.is_player);
            let summoner_guid = if ctx.caster_guid.is_empty() {
                let Some(snap) = summoner_snap else {
                    return;
                };
                snap.guid
            } else {
                ctx.caster_guid
            };
            let is_player_summoner = summoner_guid.is_player()
                || summoner_snap.is_some_and(|snap| snap.guid == summoner_guid);
            if !is_player_summoner {
                return;
            }
            let is_shadow_spec = summoner_snap
                .filter(|snap| snap.guid == summoner_guid)
                .is_some_and(|snap| {
                    snap.power_type == PowerType::Insanity as u8
                        || snap.has_aura(SPELL_PRIEST_SHADOWFORM)
                        || snap.has_aura(SPELL_PRIEST_SHADOWFORM_LEGACY)
                        || snap.has_known_spell(SPELL_PRIEST_MINDBENDER_SHADOW)
                });
            let has_essence_devourer = summoner_snap
                .filter(|snap| snap.guid == summoner_guid)
                .is_some_and(|snap| snap.has_aura(SPELL_PRIEST_ESSENCE_DEVOURER));
            let is_shadowfiend = ctx.owner.entry == NPC_PRIEST_SHADOWFIEND
                || (ctx.owner.entry != NPC_PRIEST_MINDBENDER
                    && ctx.spell_id == SPELL_PRIEST_POWER_LEECH_PASSIVE_SHADOWFIEND);

            let (energize_spell_id, default_raw, divisor) = if is_shadow_spec {
                if is_shadowfiend {
                    (SPELL_PRIEST_POWER_LEECH_SHADOWFIEND_INSANITY, 3, 1)
                } else {
                    (SPELL_PRIEST_POWER_LEECH_MINDBENDER_INSANITY, 2, 1)
                }
            } else if is_shadowfiend {
                (SPELL_PRIEST_POWER_LEECH_SHADOWFIEND_MANA, 5, 10)
            } else {
                (SPELL_PRIEST_POWER_LEECH_MINDBENDER_MANA, 20, 100)
            };
            let raw_val = if ctx.amount > 0 {
                ctx.amount
            } else {
                default_raw
            };
            let bp0 = raw_val / divisor;
            ctx.push_action(cast_action(
                ctx.owner.guid,
                summoner_guid,
                energize_spell_id,
                TRIGGERED_FULL_MASK_LIKE_CPP,
                Some(bp0),
                Some(ctx.spell_id),
            ));

            if has_essence_devourer {
                let heal_spell_id = if is_shadowfiend {
                    SPELL_PRIEST_ESSENCE_DEVOURER_SHADOWFIEND_HEAL
                } else {
                    SPELL_PRIEST_ESSENCE_DEVOURER_MINDBENDER_HEAL
                };
                ctx.push_action(cast_action(
                    summoner_guid,
                    ObjectGuid::EMPTY,
                    heal_spell_id,
                    TRIGGERED_FULL_MASK_LIKE_CPP,
                    None,
                    Some(ctx.spell_id),
                ));
            }
        }
        _ => {}
    }
}
