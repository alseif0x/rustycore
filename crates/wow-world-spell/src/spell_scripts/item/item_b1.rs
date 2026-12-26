// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard B1: `spell_item.cpp`
//! lines 1067–1716, 20 `ScriptName` registrations from `spell_item_great_feast`
//! through `spell_item_persistent_shield`, together with `SCRIPT_NAMES_B`,
//! `register_b`, and shared Shard B helpers).

use std::cmp::Ordering;

use rand::Rng;
use wow_constants::{Class, PowerType};
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 38 exact `ScriptName` registrations from Shard B of C++
/// `AddSC_item_spell_scripts()` (`spell_item.cpp:4687-4724`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_B: &[&str] = &[
    "spell_item_great_feast",
    "spell_item_fish_feast",
    "spell_item_gigantic_feast",
    "spell_item_small_feast",
    "spell_item_bountiful_feast",
    "spell_item_flask_of_the_north",
    "spell_item_frozen_shadoweave",
    "spell_item_gnomish_death_ray",
    "spell_item_harm_prevention_belt",
    "spell_item_hourglass_sand",
    "spell_item_crystal_spire_of_karabor",
    "spell_item_make_a_wish",
    "spell_item_mark_of_conquest",
    "spell_item_mercurial_shield",
    "spell_item_mingos_fortune_generator",
    "spell_item_necrotic_touch",
    "spell_item_net_o_matic",
    "spell_item_noggenfogger_elixir",
    "spell_item_pendant_of_the_violet_eye",
    "spell_item_persistent_shield",
    "spell_item_pet_healing",
    "spell_item_piccolo_of_the_flaming_fire",
    "spell_item_power_circle",
    "spell_item_savory_deviate_delight",
    "spell_item_scroll_of_recall",
    "spell_item_dimensional_ripper_everlook",
    "spell_item_ultrasafe_transporter",
    "spell_item_dimensional_ripper_area52",
    "spell_item_unsated_craving",
    "spell_item_shadows_fate",
    "spell_item_shadowmourne",
    "spell_item_shadowmourne_soul_fragment",
    "spell_item_six_demon_bag",
    "spell_item_swift_hand_justice_dummy",
    "spell_item_the_eye_of_diminution",
    "spell_item_underbelly_elixir",
    "spell_item_wormhole_pandaria",
    "spell_item_worn_troll_dice",
];

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:64`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

/// `PowerType::Mana` numeric discriminant (`0`).
const POWER_MANA_U8: u8 = PowerType::Mana as u8;

// C++ `enum Feast` (`spell_item.cpp:1067-1074`).
const TEXT_GREAT_FEAST: u32 = 31_843;
const TEXT_FISH_FEAST: u32 = 31_844;
const TEXT_GIGANTIC_FEAST: u32 = 31_846;
const TEXT_SMALL_FEAST: u32 = 31_845;
const TEXT_BOUNTIFUL_FEAST: u32 = 35_153;

/// `SpellCastScriptStateLikeCpp::flag_bits` marker for `spell_item_feast` text emote emission.
const FEAST_TEXT_EMOTE_FLAG: u32 = 1 << 0;

// C++ `enum FlaskOfTheNorthSpells` (`spell_item.cpp:1108-1113`).
const SPELL_FLASK_OF_THE_NORTH_SP: u32 = 67_016;
const SPELL_FLASK_OF_THE_NORTH_AP: u32 = 67_017;
const SPELL_FLASK_OF_THE_NORTH_STR: u32 = 67_018;

// C++ `enum FrozenShadoweave` (`spell_item.cpp:1167-1170`).
const SPELL_SHADOWMEND: u32 = 39_373;

// C++ `enum GnomishDeathRay` (`spell_item.cpp:1202-1206`).
const SPELL_GNOMISH_DEATH_RAY_SELF: u32 = 13_493;
const SPELL_GNOMISH_DEATH_RAY_TARGET: u32 = 13_279;

// C++ `enum HarmPreventionBelt` (`spell_item.cpp:1235-1238`).
const SPELL_FORCEFIELD_COLLAPSE: u32 = 13_235;

// C++ `enum HourglassSand` (`spell_item.cpp:1324-1327`).
const SPELL_BROOD_AFFLICTION_BRONZE: u32 = 23_170;

/// Canonical `EFFECT_0` basepoint (`50%`) of spell `40971` (Crystal Spire of Karabor).
const CRYSTAL_SPIRE_DEFAULT_HEALTH_PCT: i32 = 50;

// C++ `enum MakeAWish` (`spell_item.cpp:1375-1382`).
const MAKE_A_WISH_SPELLS: [u32; 5] = [
    33_053, // SPELL_MR_PINCHYS_BLESSING
    33_057, // SPELL_SUMMON_MIGHTY_MR_PINCHY
    33_059, // SPELL_SUMMON_FURIOUS_MR_PINCHY
    33_062, // SPELL_TINY_MAGICAL_CRAWDAD
    33_064, // SPELL_MR_PINCHYS_GIFT
];

// C++ `enum MarkOfConquest` (`spell_item.cpp:1423-1426`) and `SpellMgr.h:144,147`.
const SPELL_MARK_OF_CONQUEST_ENERGIZE: u32 = 39_599;
const PROC_FLAG_DEAL_RANGED_ATTACK: u32 = 0x0000_0040;
const PROC_FLAG_DEAL_RANGED_ABILITY: u32 = 0x0000_0100;

// C++ `enum MercurialShield` (`spell_item.cpp:1456-1459`).
const SPELL_MERCURIAL_SHIELD: u32 = 26_464;

// C++ `CreateFortuneSpells` (`spell_item.cpp:1479-1509`).
const CREATE_FORTUNE_SPELLS: [u32; 20] = [
    40_804, 40_805, 40_806, 40_807, 40_808, 40_809, 40_908, 40_910, 40_911, 40_912, 40_913, 40_914,
    40_915, 40_916, 40_918, 40_919, 40_920, 40_921, 40_922, 40_923,
];

// C++ `enum NecroticTouch` (`spell_item.cpp:1532-1535`).
const SPELL_ITEM_NECROTIC_TOUCH_PROC: u32 = 71_879;

// C++ `enum NetOMaticSpells` (`spell_item.cpp:1570-1575`).
const SPELL_NET_O_MATIC_TRIGGERED1: u32 = 16_566;
const SPELL_NET_O_MATIC_TRIGGERED2: u32 = 13_119;
const SPELL_NET_O_MATIC_TRIGGERED3: u32 = 13_099;

// C++ `enum NoggenfoggerElixirSpells` (`spell_item.cpp:1612-1617`).
const NOGGENFOGGER_ELIXIR_SPELLS: [u32; 3] = [
    16_595, // SPELL_NOGGENFOGGER_ELIXIR_TRIGGERED1
    16_593, // SPELL_NOGGENFOGGER_ELIXIR_TRIGGERED2
    16_591, // SPELL_NOGGENFOGGER_ELIXIR_TRIGGERED3
];

/// Runtime-state `flag_bits` hint for `spell_item_pendant_of_the_violet_eye`
/// indicating `i32_slots[0]` = power type and `i32_slots[1]` = consumed power cost.
const PENDANT_POWER_COST_SET_FLAG: u32 = 1 << 0;

// C++ `enum PersistentShieldMisc` (`spell_item.cpp:1677-1680`).
const SPELL_PERSISTENT_SHIELD_TRIGGERED: u32 = 26_470;
const PERSISTENT_SHIELD_HEAL_PCT: i32 = 15;

const SPELL_SCRIPTS_B1: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_item_flask_of_the_north",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_flask_of_the_north,
    ),
    (
        "spell_item_gnomish_death_ray",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_gnomish_death_ray,
    ),
    (
        "spell_item_hourglass_sand",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_hourglass_sand,
    ),
    (
        "spell_item_make_a_wish",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_make_a_wish,
    ),
    (
        "spell_item_mercurial_shield",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_mercurial_shield,
    ),
    (
        "spell_item_mingos_fortune_generator",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_mingos_fortune_generator,
    ),
    (
        "spell_item_net_o_matic",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_net_o_matic,
    ),
    (
        "spell_item_noggenfogger_elixir",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_noggenfogger_elixir,
    ),
];

const AURA_SCRIPTS_B1: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_item_frozen_shadoweave",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_frozen_shadoweave,
    ),
    (
        "spell_item_harm_prevention_belt",
        &[AuraHookKindLikeCpp::OnProc],
        handle_harm_prevention_belt,
    ),
    (
        "spell_item_crystal_spire_of_karabor",
        &[AuraHookKindLikeCpp::DoCheckProc],
        handle_crystal_spire_of_karabor,
    ),
    (
        "spell_item_mark_of_conquest",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_mark_of_conquest,
    ),
    (
        "spell_item_necrotic_touch",
        &[
            AuraHookKindLikeCpp::DoCheckProc,
            AuraHookKindLikeCpp::OnEffectProc,
        ],
        handle_necrotic_touch,
    ),
    (
        "spell_item_pendant_of_the_violet_eye",
        &[AuraHookKindLikeCpp::DoCheckProc],
        handle_pendant_of_the_violet_eye,
    ),
    (
        "spell_item_persistent_shield",
        &[
            AuraHookKindLikeCpp::DoCheckProc,
            AuraHookKindLikeCpp::OnEffectProc,
        ],
        handle_persistent_shield,
    ),
];

/// Register all 38 Item Shard B `ScriptName` bindings (`item_b1` + `item_b2`).
pub(crate) fn register_b(reg: &mut SpellScriptRegistryLikeCpp) {
    let feast = SpellScriptHandlerLikeCpp::new(&[SpellHookKindLikeCpp::EffectHit], handle_feast);
    for (name, text_id) in [
        ("spell_item_great_feast", TEXT_GREAT_FEAST),
        ("spell_item_fish_feast", TEXT_FISH_FEAST),
        ("spell_item_gigantic_feast", TEXT_GIGANTIC_FEAST),
        ("spell_item_small_feast", TEXT_SMALL_FEAST),
        ("spell_item_bountiful_feast", TEXT_BOUNTIFUL_FEAST),
    ] {
        reg.register_spell_script_with_args(name, feast, ScriptArgsLikeCpp::U32(text_id));
    }

    for &(name, hooks, f) in SPELL_SCRIPTS_B1 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B1 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }

    super::item_b2::register_b2(reg);
}

/// Exact integer equivalent of C++ `CalculatePct(uint64 base, int32 pct)`.
pub(super) fn calculate_pct_u64(base: u64, pct: i32) -> u64 {
    if pct <= 0 || base == 0 {
        return 0;
    }
    let scaled = (u128::from(base) * u128::from(pct.unsigned_abs())) / 100;
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// Exact integer equivalent of C++ `CalculatePct(uint32 base, int32 pct)` clamped to `i32`.
pub(super) fn calculate_pct_u32_i32(base: u32, pct: i32) -> i32 {
    let prod = (i64::from(base) * i64::from(pct)) / 100;
    i32::try_from(prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

/// C++ `roll_chance_i(int chance)`: `chance > irand(0, 99)`.
pub(super) fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0_i32..100_i32)
}

/// Emit a triggered `CastSpell` action from an `AuraScript` hook.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    original_caster: Option<ObjectGuid>,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// Emit a triggered `CastSpell` action with explicit `BP0` from an `AuraScript` hook.
pub(super) fn aura_cast_triggered_with_bp0(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: i32,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// `57301` / `57426` / `58465` / `58474` / `66476` — `spell_item_feast`
/// (`spell_item.cpp:1081-1104`).
///
/// Bound via `RegisterSpellScriptWithArgs` to `spell_item_great_feast`,
/// `spell_item_fish_feast`, `spell_item_gigantic_feast`,
/// `spell_item_small_feast`, and `spell_item_bountiful_feast`.
fn handle_feast(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let Some(text_id) = ctx.args.as_u32().filter(|&id| id != 0) else {
        return;
    };
    if ctx.caster.guid.is_empty() {
        return;
    }
    ctx.state.i32_slots[0] = i32::try_from(text_id).unwrap_or(0);
    ctx.state.i32_slots[1] = 0;
    ctx.state.guid_slot = Some(ctx.caster.guid);
    ctx.state.flag_bits |= FEAST_TEXT_EMOTE_FLAG;
}

/// `67019` — `spell_item_flask_of_the_north` (`spell_item.cpp:1115-1165`).
fn handle_flask_of_the_north(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    const WARRIOR: u8 = Class::Warrior as u8;
    const PALADIN: u8 = Class::Paladin as u8;
    const HUNTER: u8 = Class::Hunter as u8;
    const ROGUE: u8 = Class::Rogue as u8;
    const PRIEST: u8 = Class::Priest as u8;
    const DEATH_KNIGHT: u8 = Class::DeathKnight as u8;
    const SHAMAN: u8 = Class::Shaman as u8;
    const MAGE: u8 = Class::Mage as u8;
    const WARLOCK: u8 = Class::Warlock as u8;
    const DRUID: u8 = Class::Druid as u8;

    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let possible: &[u32] = match ctx.caster.class_id {
        WARLOCK | MAGE | PRIEST => &[SPELL_FLASK_OF_THE_NORTH_SP],
        DEATH_KNIGHT | WARRIOR => &[SPELL_FLASK_OF_THE_NORTH_STR],
        ROGUE | HUNTER => &[SPELL_FLASK_OF_THE_NORTH_AP],
        DRUID | PALADIN => &[SPELL_FLASK_OF_THE_NORTH_SP, SPELL_FLASK_OF_THE_NORTH_STR],
        SHAMAN => &[SPELL_FLASK_OF_THE_NORTH_SP, SPELL_FLASK_OF_THE_NORTH_AP],
        _ => return,
    };
    let spell_id = if possible.len() == 1 {
        possible[0]
    } else {
        possible[rand::thread_rng().gen_range(0..possible.len())]
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `39372` — `spell_item_frozen_shadoweave` (`spell_item.cpp:1174-1198`).
fn handle_frozen_shadoweave(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    if ctx.proc_damage == 0 {
        return;
    }
    let bp0 = calculate_pct_u32_i32(ctx.proc_damage, ctx.amount);
    let owner = ctx.owner.guid;
    let aura_spell = ctx.spell_id;
    aura_cast_triggered_with_bp0(
        ctx,
        owner,
        ObjectGuid::EMPTY,
        SPELL_SHADOWMEND,
        bp0,
        Some(aura_spell),
    );
}

/// `13280` — `spell_item_gnomish_death_ray` (`spell_item.cpp:1208-1231`).
fn handle_gnomish_death_ray(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    let caster = ctx.caster.guid;
    if roll_chance_i(15) {
        ctx.cast_triggered(caster, caster, SPELL_GNOMISH_DEATH_RAY_SELF);
    } else {
        ctx.cast_triggered(caster, target_guid, SPELL_GNOMISH_DEATH_RAY_TARGET);
    }
}

/// `13234` — `spell_item_harm_prevention_belt` (`spell_item.cpp:1240-1256`).
fn handle_harm_prevention_belt(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnProc {
        return;
    }
    let owner = ctx.owner.guid;
    aura_cast_triggered(
        ctx,
        owner,
        ObjectGuid::EMPTY,
        SPELL_FORCEFIELD_COLLAPSE,
        None,
        None,
    );
}

/// `23645` — `spell_item_hourglass_sand` (`spell_item.cpp:1330-1346`).
fn handle_hourglass_sand(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target: ctx.caster.guid,
        spell_id: SPELL_BROOD_AFFLICTION_BRONZE,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `40971` — `spell_item_crystal_spire_of_karabor` (`spell_item.cpp:1349-1371`).
fn handle_crystal_spire_of_karabor(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if ctx.proc_heal == 0 {
        ctx.allow_proc = false;
        return;
    }
    let Some((target_health, target_max_health)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty() && t.max_health > 0)
        .map(|t| (t.health, t.max_health))
    else {
        ctx.allow_proc = false;
        return;
    };
    let pct = if ctx.amount > 0 {
        ctx.amount
    } else {
        CRYSTAL_SPIRE_DEFAULT_HEALTH_PCT
    };
    let pre_heal_health = target_health.saturating_sub(u64::from(ctx.proc_heal));
    let threshold = calculate_pct_u64(target_max_health, pct);
    ctx.allow_proc = pre_heal_health <= threshold;
}

/// `33060` — `spell_item_make_a_wish` (`spell_item.cpp:1384-1421`).
fn handle_make_a_wish(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..MAKE_A_WISH_SPELLS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, MAKE_A_WISH_SPELLS[idx]);
}

/// `33510` — `spell_item_mark_of_conquest` (`spell_item.cpp:1431-1453`).
fn handle_mark_of_conquest(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    if (ctx.proc_type_mask & (PROC_FLAG_DEAL_RANGED_ATTACK | PROC_FLAG_DEAL_RANGED_ABILITY)) != 0 {
        ctx.prevent_default_action();
        let owner = ctx.owner.guid;
        let aura_spell = ctx.spell_id;
        aura_cast_triggered(
            ctx,
            owner,
            ObjectGuid::EMPTY,
            SPELL_MARK_OF_CONQUEST_ENERGIZE,
            None,
            Some(aura_spell),
        );
    }
}

/// `26465` — `spell_item_mercurial_shield` (`spell_item.cpp:1461-1477`).
fn handle_mercurial_shield(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
        target: target_guid,
        spell_id: SPELL_MERCURIAL_SHIELD,
        caster_filter: None,
        delta: -1,
    });
}

/// `40802` — `spell_item_mingos_fortune_generator` (`spell_item.cpp:1513-1529`).
fn handle_mingos_fortune_generator(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..CREATE_FORTUNE_SPELLS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, CREATE_FORTUNE_SPELLS[idx]);
}

/// `71875` / `71877` — `spell_item_necrotic_touch` (`spell_item.cpp:1537-1566`).
fn handle_necrotic_touch(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = ctx
                .target
                .as_ref()
                .is_some_and(|t| !t.guid.is_empty() && t.is_alive);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            if ctx.proc_damage == 0 {
                return;
            }
            let bp0 = calculate_pct_u32_i32(ctx.proc_damage, ctx.amount);
            let owner = ctx.owner.guid;
            let aura_spell = ctx.spell_id;
            aura_cast_triggered_with_bp0(
                ctx,
                owner,
                ObjectGuid::EMPTY,
                SPELL_ITEM_NECROTIC_TOUCH_PROC,
                bp0,
                Some(aura_spell),
            );
        }
        _ => {}
    }
}

/// `13120` — `spell_item_net_o_matic` (`spell_item.cpp:1577-1608`).
fn handle_net_o_matic(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    let roll = rand::thread_rng().gen_range(0_u32..100_u32);
    let spell_id = if roll < 2 {
        SPELL_NET_O_MATIC_TRIGGERED1
    } else if roll < 4 {
        SPELL_NET_O_MATIC_TRIGGERED2
    } else {
        SPELL_NET_O_MATIC_TRIGGERED3
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, spell_id);
}

/// `16589` — `spell_item_noggenfogger_elixir` (`spell_item.cpp:1619-1653`).
fn handle_noggenfogger_elixir(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..NOGGENFOGGER_ELIXIR_SPELLS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, NOGGENFOGGER_ELIXIR_SPELLS[idx]);
}

/// `29601` — `spell_item_pendant_of_the_violet_eye` (`spell_item.cpp:1656-1675`).
fn handle_pendant_of_the_violet_eye(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if ctx.proc_spell_id == 0 {
        ctx.allow_proc = false;
        return;
    }
    if let Some(st) = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
        && (st.flag_bits & PENDANT_POWER_COST_SET_FLAG) != 0
    {
        ctx.allow_proc = st.i32_slots[0] == i32::from(POWER_MANA_U8) && st.i32_slots[1] > 0;
        return;
    }
    ctx.allow_proc = match ctx.amount.cmp(&0) {
        Ordering::Less => false,
        Ordering::Greater => ctx.owner.power_type == POWER_MANA_U8,
        Ordering::Equal => ctx.owner.power_type == POWER_MANA_U8 && ctx.owner.max_power > 0,
    };
}

/// `26467` — `spell_item_persistent_shield` (`spell_item.cpp:1683-1716`).
fn handle_persistent_shield(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            ctx.allow_proc = ctx.proc_heal > 0;
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 || ctx.proc_heal == 0 {
                return;
            }
            let Some((target_guid, has_existing_shield)) = ctx
                .target
                .as_ref()
                .filter(|t| !t.guid.is_empty())
                .map(|t| (t.guid, t.has_aura(SPELL_PERSISTENT_SHIELD_TRIGGERED)))
            else {
                return;
            };
            let bp0 = calculate_pct_u32_i32(ctx.proc_heal, PERSISTENT_SHIELD_HEAL_PCT);
            let caster = ctx.owner.guid;
            if has_existing_shield
                && get_aura_script_state_like_cpp(
                    target_guid,
                    SPELL_PERSISTENT_SHIELD_TRIGGERED,
                    caster,
                )
                .is_some_and(|st| st.i32_slots[0] > bp0)
            {
                return;
            }
            with_aura_script_state_mut_like_cpp(
                target_guid,
                SPELL_PERSISTENT_SHIELD_TRIGGERED,
                caster,
                |st| {
                    st.i32_slots[0] = bp0;
                },
            );
            let aura_spell = ctx.spell_id;
            aura_cast_triggered_with_bp0(
                ctx,
                caster,
                target_guid,
                SPELL_PERSISTENT_SHIELD_TRIGGERED,
                bp0,
                Some(aura_spell),
            );
        }
        _ => {}
    }
}
