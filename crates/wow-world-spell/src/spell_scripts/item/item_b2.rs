// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard B2: `spell_item.cpp`
//! lines 1718–2477, 18 `ScriptName` registrations from `spell_item_pet_healing`
//! through `spell_item_worn_troll_dice`).

use rand::Rng;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_b1::{
    AURA_REMOVE_BY_DEFAULT, aura_cast_triggered, aura_cast_triggered_with_bp0,
    calculate_pct_u32_i32, calculate_pct_u64, roll_chance_i,
};

// C++ `enum PetHealing` (`spell_item.cpp:1718-1721`).
const SPELL_HEALTH_LINK: u32 = 37_382;

// C++ `Emote::EMOTE_STATE_DANCE` (`SharedDefines.h:3238`).
const EMOTE_STATE_DANCE: i32 = 10;
const PICCOLO_EMOTE_TRIGGERED_FLAG: u32 = 1 << 0;

// C++ `enum PowerCircle` (`spell_item.cpp:1767-1770`).
const SPELL_LIMITLESS_POWER: u32 = 45_044;

// C++ `enum SavoryDeviateDelight` (`spell_item.cpp:1808-1814`).
const SPELL_FLIP_OUT_MALE: u32 = 8_219;
const SPELL_FLIP_OUT_FEMALE: u32 = 8_220;
const SPELL_YAAARRRR_MALE: u32 = 8_221;
const SPELL_YAAARRRR_FEMALE: u32 = 8_222;
const SAVORY_DEVIATE_CASTER_FEMALE_FLAG: u32 = 1 << 0;

// C++ `enum ScrollOfRecall` (`spell_item.cpp:1857-1865`).
const SPELL_SCROLL_OF_RECALL_I: u32 = 48_129;
const SPELL_SCROLL_OF_RECALL_II: u32 = 60_320;
const SPELL_SCROLL_OF_RECALL_III: u32 = 60_321;
const SPELL_LOST: u32 = 60_444;
const SPELL_SCROLL_OF_RECALL_FAIL_ALLIANCE_1: u32 = 60_323;
const SPELL_SCROLL_OF_RECALL_FAIL_HORDE_1: u32 = 60_328;

// C++ `enum TransporterSpells` (`spell_item.cpp:1914-1925`).
const SPELL_EVIL_TWIN: u32 = 23_445;
const SPELL_TRANSPORTER_MALFUNCTION_FIRE: u32 = 23_449;
const SPELL_TRANSPORTER_MALFUNCTION_SMALLER: u32 = 36_893;
const SPELL_TRANSPORTER_MALFUNCTION_BIGGER: u32 = 36_895;
const SPELL_TRANSPORTER_MALFUNCTION_CHICKEN: u32 = 36_940;
const SPELL_TRANSFORM_HORDE: u32 = 36_897;
const SPELL_TRANSFORM_ALLIANCE: u32 = 36_899;
const SPELL_SOUL_SPLIT_EVIL: u32 = 36_900;
const SPELL_SOUL_SPLIT_GOOD: u32 = 36_901;

// C++ `enum ShadowsFate` (`spell_item.cpp:2089-2093`).
const SPELL_SOUL_FEAST: u32 = 71_203;
const NPC_SINDRAGOSA: u32 = 36_853;
const UNSATED_CRAVING_TARGET_CRITTER_FLAG: u32 = 1 << 0;
const UNSATED_CRAVING_TARGET_SUMMON_FLAG: u32 = 1 << 1;

// C++ `enum Shadowmourne` (`spell_item.cpp:2136-2143`).
const SPELL_SHADOWMOURNE_CHAOS_BANE_DAMAGE: u32 = 71_904;
const SPELL_SHADOWMOURNE_SOUL_FRAGMENT: u32 = 71_905;
const SPELL_SHADOWMOURNE_VISUAL_LOW: u32 = 72_521;
const SPELL_SHADOWMOURNE_VISUAL_HIGH: u32 = 72_523;
const SPELL_SHADOWMOURNE_CHAOS_BANE_BUFF: u32 = 73_422;
const SHADOWMOURNE_CHAOS_BANE_STACKS: u8 = 10;

// C++ `enum SixDemonBagSpells` (`spell_item.cpp:2244-2252`).
const SPELL_FROSTBOLT: u32 = 11_538;
const SPELL_POLYMORPH: u32 = 14_621;
const SPELL_SUMMON_FELHOUND_MINION: u32 = 14_642;
const SPELL_FIREBALL: u32 = 15_662;
const SPELL_CHAIN_LIGHTNING: u32 = 21_179;
const SPELL_ENVELOPING_WINDS: u32 = 25_189;

// C++ `enum SwiftHandJusticeMisc` (`spell_item.cpp:2306-2309`).
const SPELL_SWIFT_HAND_OF_JUSTICE_HEAL: u32 = 59_913;

// C++ `enum UnderbellyElixirSpells` (`spell_item.cpp:2353-2358`).
const UNDERBELLY_ELIXIR_SPELLS: [u32; 3] = [
    59_645, // SPELL_UNDERBELLY_ELIXIR_TRIGGERED1
    59_831, // SPELL_UNDERBELLY_ELIXIR_TRIGGERED2
    59_843, // SPELL_UNDERBELLY_ELIXIR_TRIGGERED3
];

// C++ `WormholeTargetLocations` (`spell_item.cpp:2394-2418`).
const WORMHOLE_PANDARIA_LOCATIONS: [u32; 9] = [
    126_756, // SPELL_WORMHOLE_PANDARIA_ISLE_OF_RECKONING
    126_757, // SPELL_WORMHOLE_PANDARIA_KUNLAI_UNDERWATER
    126_758, // SPELL_WORMHOLE_PANDARIA_SRA_VESS
    126_759, // SPELL_WORMHOLE_PANDARIA_RIKKITUN_VILLAGE
    126_760, // SPELL_WORMHOLE_PANDARIA_ZANVESS_TREE
    126_761, // SPELL_WORMHOLE_PANDARIA_ANGLERS_WHARF
    126_762, // SPELL_WORMHOLE_PANDARIA_CRANE_STATUE
    126_763, // SPELL_WORMHOLE_PANDARIA_EMPERORS_OMEN
    126_764, // SPELL_WORMHOLE_PANDARIA_WHITEPETAL_LAKE
];

// C++ `spell_item_worn_troll_dice` (`spell_item.cpp:2442-2477`).
const TEXT_WORN_TROLL_DICE: i32 = 26_152;
const WORN_TROLL_DICE_MIN: i32 = 1;
const WORN_TROLL_DICE_MAX: i32 = 6;
const WORN_TROLL_DICE_ROLLED_FLAG: u32 = 1 << 0;

const SPELL_SCRIPTS_B2: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_item_piccolo_of_the_flaming_fire",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_piccolo_of_the_flaming_fire,
    ),
    (
        "spell_item_savory_deviate_delight",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_savory_deviate_delight,
    ),
    (
        "spell_item_scroll_of_recall",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_scroll_of_recall,
    ),
    (
        "spell_item_dimensional_ripper_everlook",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_dimensional_ripper_everlook,
    ),
    (
        "spell_item_ultrasafe_transporter",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_ultrasafe_transporter,
    ),
    (
        "spell_item_dimensional_ripper_area52",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_dimensional_ripper_area52,
    ),
    (
        "spell_item_six_demon_bag",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_six_demon_bag,
    ),
    (
        "spell_item_underbelly_elixir",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_underbelly_elixir,
    ),
    (
        "spell_item_wormhole_pandaria",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_wormhole_pandaria,
    ),
    (
        "spell_item_worn_troll_dice",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_worn_troll_dice,
    ),
];

const AURA_SCRIPTS_B2: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_item_pet_healing",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_pet_healing,
    ),
    (
        "spell_item_power_circle",
        &[
            AuraHookKindLikeCpp::DoCheckAreaTarget,
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_power_circle,
    ),
    (
        "spell_item_unsated_craving",
        &[AuraHookKindLikeCpp::DoCheckProc],
        handle_unsated_craving,
    ),
    (
        "spell_item_shadows_fate",
        &[AuraHookKindLikeCpp::OnProc],
        handle_shadows_fate,
    ),
    (
        "spell_item_shadowmourne",
        &[
            AuraHookKindLikeCpp::DoCheckProc,
            AuraHookKindLikeCpp::OnEffectProc,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_shadowmourne,
    ),
    (
        "spell_item_shadowmourne_soul_fragment",
        &[
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_shadowmourne_soul_fragment,
    ),
    (
        "spell_item_swift_hand_justice_dummy",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_swift_hand_justice_dummy,
    ),
    (
        "spell_item_the_eye_of_diminution",
        &[AuraHookKindLikeCpp::DoEffectCalcAmount],
        handle_the_eye_of_diminution,
    ),
];

/// Register all 18 Item Shard B2 `ScriptName` bindings into `reg`.
pub(super) fn register_b2(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B2 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B2 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
}

fn aura_remove_default(ctx: &mut AuraScriptCtxLikeCpp, target: ObjectGuid, spell_id: u32) {
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// `37381` — `spell_item_pet_healing` (`spell_item.cpp:1726-1749`).
fn handle_pet_healing(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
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
        SPELL_HEALTH_LINK,
        bp0,
        Some(aura_spell),
    );
}

/// `17512` — `spell_item_piccolo_of_the_flaming_fire` (`spell_item.cpp:1752-1765`).
fn handle_piccolo_of_the_flaming_fire(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    if let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid)
    {
        ctx.state.i32_slots[0] = EMOTE_STATE_DANCE;
        ctx.state.guid_slot = Some(target_guid);
        ctx.state.flag_bits |= PICCOLO_EMOTE_TRIGGERED_FLAG;
    }
}

/// `45043` — `spell_item_power_circle` (`spell_item.cpp:1773-1804`).
fn handle_power_circle(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckAreaTarget => {
            let candidate_guid = ctx.target.as_ref().map_or(ctx.owner.guid, |t| t.guid);
            let allowed = !ctx.caster_guid.is_empty() && candidate_guid == ctx.caster_guid;
            ctx.allow_proc = allowed;
            if !allowed {
                ctx.prevent_default_action();
            }
        }
        AuraHookKindLikeCpp::AfterEffectApply => {
            if ctx.effect_index != 0 {
                return;
            }
            let owner = ctx.owner.guid;
            aura_cast_triggered(
                ctx,
                owner,
                ObjectGuid::EMPTY,
                SPELL_LIMITLESS_POWER,
                None,
                None,
            );
            if ctx.duration_ms > 0 {
                ctx.push_action(ScriptActionLikeCpp::SetAuraDuration {
                    target: owner,
                    spell_id: SPELL_LIMITLESS_POWER,
                    caster_filter: None,
                    duration_ms: ctx.duration_ms,
                    refresh_max: false,
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.effect_index != 0 {
                return;
            }
            let owner = ctx.owner.guid;
            aura_remove_default(ctx, owner, SPELL_LIMITLESS_POWER);
        }
        _ => {}
    }
}

/// `8213` — `spell_item_savory_deviate_delight` (`spell_item.cpp:1816-1852`).
fn handle_savory_deviate_delight(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    let is_female = (ctx.state.flag_bits & SAVORY_DEVIATE_CASTER_FEMALE_FLAG) != 0;
    let spell_id = match (rand::thread_rng().gen_range(1_u32..=2_u32), is_female) {
        (1, false) => SPELL_FLIP_OUT_MALE,
        (1, true) => SPELL_FLIP_OUT_FEMALE,
        (_, false) => SPELL_YAAARRRR_MALE,
        (_, true) => SPELL_YAAARRRR_FEMALE,
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `48129` / `60320` / `60321` — `spell_item_scroll_of_recall` (`spell_item.cpp:1867-1912`).
fn handle_scroll_of_recall(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let max_safe_level: u8 = match ctx.spell_id {
        SPELL_SCROLL_OF_RECALL_I => 40,
        SPELL_SCROLL_OF_RECALL_II => 70,
        SPELL_SCROLL_OF_RECALL_III => 80,
        _ => 0,
    };
    if ctx.caster.level > max_safe_level {
        let caster = ctx.caster.guid;
        let fail_base = if ctx.caster.team_is_horde {
            SPELL_SCROLL_OF_RECALL_FAIL_HORDE_1
        } else {
            SPELL_SCROLL_OF_RECALL_FAIL_ALLIANCE_1
        };
        let fail_spell = fail_base + rand::thread_rng().gen_range(0_u32..=7_u32);
        ctx.cast_triggered(caster, caster, SPELL_LOST);
        ctx.cast_triggered(caster, caster, fail_spell);
        ctx.prevent_hit_default_effect();
    }
}

/// `23442` — `spell_item_dimensional_ripper_everlook` (`spell_item.cpp:1928-1958`).
fn handle_dimensional_ripper_everlook(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let r = rand::thread_rng().gen_range(0_i32..=119_i32);
    if r <= 70 {
        return;
    }
    let caster = ctx.caster.guid;
    let spell_id = if r < 100 {
        SPELL_EVIL_TWIN
    } else {
        SPELL_TRANSPORTER_MALFUNCTION_FIRE
    };
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `36941` — `spell_item_ultrasafe_transporter` (`spell_item.cpp:1961-2028`).
fn handle_ultrasafe_transporter(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    if !roll_chance_i(50) {
        return;
    }
    let spell_id = match rand::thread_rng().gen_range(0_u32..=6_u32) {
        0 => SPELL_TRANSPORTER_MALFUNCTION_SMALLER,
        1 => SPELL_TRANSPORTER_MALFUNCTION_BIGGER,
        2 => SPELL_SOUL_SPLIT_EVIL,
        3 => SPELL_SOUL_SPLIT_GOOD,
        4 => {
            if ctx.caster.team_is_horde {
                SPELL_TRANSFORM_ALLIANCE
            } else {
                SPELL_TRANSFORM_HORDE
            }
        }
        5 => SPELL_TRANSPORTER_MALFUNCTION_CHICKEN,
        _ => SPELL_EVIL_TWIN,
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `36890` — `spell_item_dimensional_ripper_area52` (`spell_item.cpp:2031-2086`).
fn handle_dimensional_ripper_area52(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    if !roll_chance_i(50) {
        return;
    }
    let spell_id = match rand::thread_rng().gen_range(0_u32..=3_u32) {
        0 => SPELL_TRANSPORTER_MALFUNCTION_BIGGER,
        1 => SPELL_SOUL_SPLIT_EVIL,
        2 => SPELL_SOUL_SPLIT_GOOD,
        _ => {
            if ctx.caster.team_is_horde {
                SPELL_TRANSFORM_ALLIANCE
            } else {
                SPELL_TRANSFORM_HORDE
            }
        }
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `71168` — `spell_item_unsated_craving` (`spell_item.cpp:2095-2114`).
fn handle_unsated_craving(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    if !ctx.owner.is_player || ctx.owner.guid.is_empty() {
        ctx.allow_proc = false;
        return;
    }
    let Some((target_guid, target_entry)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.is_player && !t.guid.is_empty())
        .map(|t| (t.guid, t.entry))
    else {
        ctx.allow_proc = false;
        return;
    };
    let (is_critter, is_summon_hint) =
        get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid).map_or(
            (false, false),
            |st| {
                (
                    (st.flag_bits & UNSATED_CRAVING_TARGET_CRITTER_FLAG) != 0,
                    (st.flag_bits & UNSATED_CRAVING_TARGET_SUMMON_FLAG) != 0,
                )
            },
        );
    let is_summon = is_summon_hint || target_guid.is_pet();
    if is_critter || (target_entry != NPC_SINDRAGOSA && is_summon) {
        ctx.allow_proc = false;
        return;
    }
    ctx.allow_proc = true;
}

/// `71169` — `spell_item_shadows_fate` (`spell_item.cpp:2116-2134`).
fn handle_shadows_fate(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnProc {
        return;
    }
    ctx.prevent_default_action();
    if ctx.owner.guid.is_empty() || ctx.caster_guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    let target = ctx.caster_guid;
    aura_cast_triggered(ctx, owner, target, SPELL_SOUL_FEAST, None, None);
}

/// `71903` — `spell_item_shadowmourne` (`spell_item.cpp:2146-2192`).
fn handle_shadowmourne(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.owner.has_aura(SPELL_SHADOWMOURNE_CHAOS_BANE_BUFF) {
                ctx.allow_proc = false;
                return;
            }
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
            let owner = ctx.owner.guid;
            let aura_spell = ctx.spell_id;
            let proc_target = ctx.target.as_ref().map_or(ObjectGuid::EMPTY, |t| t.guid);
            let next_stacks = ctx
                .owner
                .aura_stacks(SPELL_SHADOWMOURNE_SOUL_FRAGMENT)
                .saturating_add(1);
            aura_cast_triggered(
                ctx,
                owner,
                owner,
                SPELL_SHADOWMOURNE_SOUL_FRAGMENT,
                None,
                Some(aura_spell),
            );
            if next_stacks >= SHADOWMOURNE_CHAOS_BANE_STACKS {
                aura_cast_triggered(
                    ctx,
                    owner,
                    proc_target,
                    SPELL_SHADOWMOURNE_CHAOS_BANE_DAMAGE,
                    None,
                    Some(aura_spell),
                );
                aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_SOUL_FRAGMENT);
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            if ctx.effect_index != 0 {
                return;
            }
            let owner = ctx.owner.guid;
            aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_SOUL_FRAGMENT);
        }
        _ => {}
    }
}

/// `71905` — `spell_item_shadowmourne_soul_fragment` (`spell_item.cpp:2195-2240`).
fn handle_shadowmourne_soul_fragment(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => match ctx.stack_amount {
            1 => {
                aura_cast_triggered(ctx, owner, owner, SPELL_SHADOWMOURNE_VISUAL_LOW, None, None);
            }
            6 => {
                aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_VISUAL_LOW);
                aura_cast_triggered(
                    ctx,
                    owner,
                    owner,
                    SPELL_SHADOWMOURNE_VISUAL_HIGH,
                    None,
                    None,
                );
            }
            10 => {
                aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_VISUAL_HIGH);
                aura_cast_triggered(
                    ctx,
                    owner,
                    owner,
                    SPELL_SHADOWMOURNE_CHAOS_BANE_BUFF,
                    None,
                    None,
                );
            }
            _ => {}
        },
        AuraHookKindLikeCpp::AfterEffectRemove => {
            aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_VISUAL_LOW);
            aura_remove_default(ctx, owner, SPELL_SHADOWMOURNE_VISUAL_HIGH);
        }
        _ => {}
    }
}

/// `14537` — `spell_item_six_demon_bag` (`spell_item.cpp:2254-2304`).
fn handle_six_demon_bag(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(mut target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let caster = ctx.caster.guid;
    let mut rng = rand::thread_rng();
    let roll = rng.gen_range(0_u32..100_u32);
    let spell_id = if roll < 25 {
        SPELL_FIREBALL
    } else if roll < 50 {
        SPELL_FROSTBOLT
    } else if roll < 70 {
        SPELL_CHAIN_LIGHTNING
    } else if roll < 80 {
        if rng.gen_range(0_u32..=100_u32) <= 30 {
            target_guid = caster;
        }
        SPELL_POLYMORPH
    } else if roll < 95 {
        SPELL_ENVELOPING_WINDS
    } else {
        target_guid = caster;
        SPELL_SUMMON_FELHOUND_MINION
    };
    ctx.cast_triggered(caster, target_guid, spell_id);
}

/// `59906` — `spell_item_swift_hand_justice_dummy` (`spell_item.cpp:2312-2333`).
fn handle_swift_hand_justice_dummy(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let bp0_u64 = calculate_pct_u64(ctx.owner.max_health, ctx.amount);
    let bp0 = i32::try_from(bp0_u64).unwrap_or(i32::MAX);
    let owner = ctx.owner.guid;
    let aura_spell = ctx.spell_id;
    aura_cast_triggered_with_bp0(
        ctx,
        owner,
        ObjectGuid::EMPTY,
        SPELL_SWIFT_HAND_OF_JUSTICE_HEAL,
        bp0,
        Some(aura_spell),
    );
}

/// `28862` — `spell_item_the_eye_of_diminution` (`spell_item.cpp:2336-2349`).
fn handle_the_eye_of_diminution(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.effect_index != 0 {
        return;
    }
    let diff = i32::from(ctx.owner.level) - 60;
    if diff > 0 {
        ctx.amount = ctx.amount.saturating_add(diff);
    }
}

/// `59640` — `spell_item_underbelly_elixir` (`spell_item.cpp:2360-2392`).
fn handle_underbelly_elixir(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..UNDERBELLY_ELIXIR_SPELLS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, UNDERBELLY_ELIXIR_SPELLS[idx]);
}

/// `126755` — `spell_item_wormhole_pandaria` (`spell_item.cpp:2421-2439`).
fn handle_wormhole_pandaria(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let idx = rand::thread_rng().gen_range(0..WORMHOLE_PANDARIA_LOCATIONS.len());
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, WORMHOLE_PANDARIA_LOCATIONS[idx]);
}

/// `47776` — `spell_item_worn_troll_dice` (`spell_item.cpp:2442-2477`).
fn handle_worn_troll_dice(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let target_guid = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty());
    let mut rng = rand::thread_rng();
    let first_roll = rng.gen_range(WORN_TROLL_DICE_MIN..=WORN_TROLL_DICE_MAX);
    let second_roll = rng.gen_range(WORN_TROLL_DICE_MIN..=WORN_TROLL_DICE_MAX);
    ctx.state.i32_slots[0] = TEXT_WORN_TROLL_DICE;
    ctx.state.i32_slots[1] = first_roll;
    ctx.state.i32_slots[2] = second_roll;
    ctx.state.i32_slots[3] = WORN_TROLL_DICE_MAX;
    ctx.state.guid_slot = target_guid;
    ctx.state.flag_bits |= WORN_TROLL_DICE_ROLLED_FLAG;
}
