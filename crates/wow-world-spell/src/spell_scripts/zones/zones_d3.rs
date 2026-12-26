// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Northrend Zone `SpellScript` + `AuraScript` implementations (Shard D3:
//! all `12` registrations from `zone_zuldrak.cpp`).

use rand::Rng;
use wow_core::ObjectGuid;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_d1::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, aura_cast_triggered, aura_cast_unit,
    aura_remove_default, roll_chance_i, spell_cast_unit,
};

// C++ `enum Finklestein` (`zone_zuldrak.cpp:138-256`).
const NPC_FINKLESTEIN: u32 = 28_205;
const QUEST_THE_ALCHEMIST_APPRENTICE_DAILY: i32 = 12_541;
const SPELL_ALCHEMIST_APPRENTICE_INVISBUFF: u32 = 51_216;
const SPELL_RANDOM_INGREDIENT_EASY_AURA: u32 = 51_015;
const SPELL_RANDOM_INGREDIENT_MEDIUM_AURA: u32 = 51_154;
const SPELL_RANDOM_INGREDIENT_HARD_AURA: u32 = 51_157;
const SPELL_RANDOM_INGREDIENT_EASY: u32 = 51_134;
const SPELL_RANDOM_INGREDIENT_MEDIUM: u32 = 51_105;
const SPELL_RANDOM_INGREDIENT_HARD: u32 = 51_107;
const SPELL_THROW_INGREDIENT: u32 = 51_025;
const SPELL_KILL_CREDIT: u32 = 51_111;
const SAY_RUINED: i32 = 4;
const FINKLESTEIN_RANGE_SHORT: f32 = 25.0;
const FINKLESTEIN_RANGE_LONG: f32 = 100.0;

const ZULDRAK_ALCHEMIST_QUEST_INCOMPLETE_BIT: u32 = 1 << 0;
const ZULDRAK_FINKLESTEIN_TALK_BIT: u32 = 1 << 1;
const ZULDRAK_FINKLESTEIN_ADVANCE_BIT: u32 = 1 << 2;
const ZULDRAK_DESTROY_INGREDIENT_BIT: u32 = 1 << 3;
const ZULDRAK_REMOVE_ALL_ITEMS_BIT: u32 = 1 << 4;

/// Canonical 21-row `FetchIngredients` table (`zone_zuldrak.cpp:388-411`):
/// `(fetch_spell, have_spell, item_id, say_text_id)`.
const FETCH_INGREDIENTS: [(u32, u32, i32, i32); 21] = [
    // Easy (0..=10)
    (51_018, 51_047, 38_338, 5),  // Knotroot
    (51_055, 51_056, 38_341, 6),  // Pickled Eagle Egg
    (51_057, 51_058, 38_337, 7),  // Speckled Guano
    (51_059, 51_060, 38_339, 8),  // Withered Batwing
    (51_062, 51_063, 38_381, 9),  // Seasoned Slider Cider
    (51_064, 51_065, 38_384, 10), // Pulverized Gargoyle Teeth
    (51_067, 51_068, 38_386, 11), // Muddy Mire Maggot
    (51_069, 51_070, 38_393, 12), // Spiky Spider Egg
    (51_072, 51_075, 38_396, 13), // Hairy Herring Head
    (51_077, 51_078, 38_397, 14), // Putrid Pirate Perspiration
    (51_079, 51_080, 38_398, 15), // Icecrown Bottled Water
    // Medium (11..=15)
    (51_081, 51_082, 38_369, 16), // Wasps Wings
    (51_083, 51_084, 38_343, 17), // Prismatic Mojo
    (51_085, 51_086, 38_370, 18), // Raptor Claw
    (51_087, 51_088, 38_340, 19), // Amberseed
    (51_091, 51_092, 38_344, 20), // Shrunken Dragon's Claw
    // Hard (16..=20)
    (51_093, 51_094, 38_346, 21), // Chilled Serpent Mucus
    (51_095, 51_096, 38_336, 22), // Crystallized Hogsnot
    (51_097, 51_098, 38_379, 23), // Crushed Basilisk Crystals
    (51_100, 51_101, 38_342, 24), // Trollbane
    (51_102, 51_104, 38_345, 25), // Frozen Spider Ichor
];

// C++ `enum ScourgeDisguise` (`zone_zuldrak.cpp:673-680`).
const SPELL_SCOURGE_DISGUISE: u32 = 51_966;
const SPELL_SCOURGE_DISGUISE_INSTABILITY: u32 = 51_971;
const SPELL_SCOURGE_DISGUISE_EXPIRING: u32 = 52_010;
const TEXT_DISGUISE_WARNING: i32 = 28_891;
const ZULDRAK_DISGUISE_WARNED_BIT: u32 = 1 << 0;

// C++ `enum Cocooned` (`zone_zuldrak.cpp:774-778`).
const SPELL_SUMMON_SCOURGED_CAPTIVE: u32 = 51_597;
const SPELL_SUMMON_CAPTIVE_FOOTMAN: u32 = 51_599;

// C++ `enum Sabotage` (`zone_zuldrak.cpp:822-828`).
const SCOURGEWAGON_EXPLOSION_SPELLS: [u32; 7] = [
    52_325, // SPELL_EXPLODE_SCOURGEWAGON_ROLLER
    52_329, // SPELL_EXPLODE_SCOURGEWAGON_FRAME
    52_330, // SPELL_EXPLODE_SCOURGEWAGON_GRILL
    52_332, // SPELL_EXPLODE_SCOURGEWAGON_WHEEL (x4)
    52_332, 52_332, 52_332,
];

const SPELL_SCRIPTS_D3: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_random_ingredient",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_random_ingredient,
    ),
    (
        "spell_pot_check",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_pot_check,
    ),
    (
        "spell_zuldrak_drop_disguise",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_zuldrak_drop_disguise,
    ),
    (
        "spell_zuldrak_cocooned_not_on_quest",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_zuldrak_cocooned_not_on_quest,
    ),
    (
        "spell_zuldrak_cocooned_on_quest",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_zuldrak_cocooned_on_quest,
    ),
    (
        "spell_zuldrak_scourgewagon_explosion",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_zuldrak_scourgewagon_explosion,
    ),
    (
        "spell_zuldrak_chains_of_the_scourge",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_zuldrak_chains_of_the_scourge,
    ),
];

const AURA_SCRIPTS_D3: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_random_ingredient_aura",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_random_ingredient_aura,
    ),
    (
        "spell_fetch_ingredient_aura",
        &[AuraHookKindLikeCpp::OnEffectRemove],
        handle_fetch_ingredient_aura,
    ),
    (
        "spell_zuldrak_scourge_disguise",
        &[
            AuraHookKindLikeCpp::OnEffectApply,
            AuraHookKindLikeCpp::OnEffectRemove,
        ],
        handle_zuldrak_scourge_disguise,
    ),
    (
        "spell_zuldrak_scourge_disguise_instability",
        &[
            AuraHookKindLikeCpp::DoEffectCalcPeriodic,
            AuraHookKindLikeCpp::OnEffectPeriodic,
            AuraHookKindLikeCpp::OnEffectUpdatePeriodic,
        ],
        handle_zuldrak_scourge_disguise_instability,
    ),
    (
        "spell_zuldrak_scourge_disguise_expiring",
        &[
            AuraHookKindLikeCpp::OnEffectApply,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_zuldrak_scourge_disguise_expiring,
    ),
];

/// Register all `12` Northrend Zone Shard D3 (`zone_zuldrak.cpp`) bindings.
pub(super) fn register_d3(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_D3 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_D3 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
}

/// Resolve nearby `NPC_FINKLESTEIN` within `FINKLESTEIN_RANGE_SHORT` yards of
/// `(px, py, pz)` from `ctx.caster` or `ctx.state.guid_slot`.
fn resolve_nearby_finklestein(
    ctx: &SpellScriptCtxLikeCpp<'_>,
    px: f32,
    py: f32,
    pz: f32,
) -> Option<ObjectGuid> {
    if ctx.caster.is_creature
        && ctx.caster.entry == NPC_FINKLESTEIN
        && !ctx.caster.guid.is_empty()
        && ctx.caster.distance_3d(px, py, pz) <= FINKLESTEIN_RANGE_SHORT
    {
        return Some(ctx.caster.guid);
    }
    ctx.state.guid_slot.filter(|g| !g.is_empty())
}

/// `51015` / `51154` / `51157` — `spell_random_ingredient_aura`
/// (`zone_zuldrak.cpp:416-448`).
fn handle_random_ingredient_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let ingredient_spell = match ctx.spell_id {
        SPELL_RANDOM_INGREDIENT_EASY_AURA => SPELL_RANDOM_INGREDIENT_EASY,
        SPELL_RANDOM_INGREDIENT_MEDIUM_AURA => SPELL_RANDOM_INGREDIENT_MEDIUM,
        SPELL_RANDOM_INGREDIENT_HARD_AURA => SPELL_RANDOM_INGREDIENT_HARD,
        _ => return,
    };
    let owner = ctx.owner.guid;
    aura_cast_unit(ctx, owner, owner, ingredient_spell, 0);
}

/// `51105` / `51107` / `51134` — `spell_random_ingredient`
/// (`zone_zuldrak.cpp:453-514`).
fn handle_random_ingredient(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((player_guid, px, py, pz)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| (t.guid, t.x, t.y, t.z))
    else {
        return;
    };
    let ingredient_idx = match ctx.spell_id {
        SPELL_RANDOM_INGREDIENT_EASY => rand::thread_rng().gen_range(0usize..=10usize),
        SPELL_RANDOM_INGREDIENT_MEDIUM => rand::thread_rng().gen_range(11usize..=15usize),
        SPELL_RANDOM_INGREDIENT_HARD => rand::thread_rng().gen_range(16usize..=20usize),
        _ => 0,
    };
    let Some(finklestein_guid) = resolve_nearby_finklestein(ctx, px, py, pz) else {
        return;
    };
    let (fetch_spell, _, _, say_text_id) = FETCH_INGREDIENTS[ingredient_idx];
    ctx.cast_triggered(finklestein_guid, player_guid, fetch_spell);
    ctx.state.guid_slot = Some(finklestein_guid);
    ctx.state.i32_slots[0] = say_text_id;
    ctx.state.flag_bits |= ZULDRAK_FINKLESTEIN_TALK_BIT;
}

/// `51046` — `spell_pot_check` (`zone_zuldrak.cpp:521-604`).
fn handle_pot_check(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((player_guid, px, py, pz, aura_matches)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| {
            let mut flags = [(false, false); 21];
            for (idx, &(fetch_spell, have_spell, _, _)) in FETCH_INGREDIENTS.iter().enumerate() {
                flags[idx] = (t.has_aura(fetch_spell), t.has_aura(have_spell));
            }
            (t.guid, t.x, t.y, t.z, flags)
        })
    else {
        return;
    };
    let finklestein_guid = resolve_nearby_finklestein(ctx, px, py, pz);
    let quest_incomplete = (ctx.state.flag_bits & ZULDRAK_ALCHEMIST_QUEST_INCOMPLETE_BIT) != 0
        || ctx.state.i32_slots[0] == QUEST_THE_ALCHEMIST_APPRENTICE_DAILY;

    for (idx, &(fetch_spell, have_spell, item_id, _)) in FETCH_INGREDIENTS.iter().enumerate() {
        let (has_fetch, has_have) = aura_matches[idx];
        if !has_fetch {
            continue;
        }
        spell_cast_unit(ctx, player_guid, player_guid, SPELL_THROW_INGREDIENT, 0);
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: player_guid,
            spell_id: fetch_spell,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
        if has_have {
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: player_guid,
                spell_id: have_spell,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            ctx.state.i32_slots[1] = item_id;
            ctx.state.flag_bits |= ZULDRAK_DESTROY_INGREDIENT_BIT;
            if idx < 15 {
                if let Some(fink) = finklestein_guid {
                    ctx.state.guid_slot = Some(fink);
                    ctx.state.flag_bits |= ZULDRAK_FINKLESTEIN_ADVANCE_BIT;
                }
                return;
            }
            if quest_incomplete {
                ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                    target: player_guid,
                    spell_id: SPELL_ALCHEMIST_APPRENTICE_INVISBUFF,
                    caster_filter: None,
                    remove_mode: AURA_REMOVE_BY_DEFAULT,
                });
                spell_cast_unit(ctx, player_guid, player_guid, SPELL_KILL_CREDIT, 0);
            }
        } else {
            ctx.state.flag_bits |= ZULDRAK_REMOVE_ALL_ITEMS_BIT;
            ctx.push_action(ScriptActionLikeCpp::RemoveAura {
                target: player_guid,
                spell_id: SPELL_ALCHEMIST_APPRENTICE_INVISBUFF,
                caster_filter: None,
                remove_mode: AURA_REMOVE_BY_DEFAULT,
            });
            if let Some(fink) = finklestein_guid {
                ctx.state.guid_slot = Some(fink);
                ctx.state.i32_slots[2] = SAY_RUINED;
                ctx.state.flag_bits |= ZULDRAK_FINKLESTEIN_TALK_BIT;
            }
            return;
        }
    }
}

/// `spell_fetch_ingredient_aura` (`zone_zuldrak.cpp:610-628`).
fn handle_fetch_ingredient_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.guid.is_empty()
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || !ctx.owner.has_aura(SPELL_ALCHEMIST_APPRENTICE_INVISBUFF)
    {
        return;
    }
    let finklestein_guid = match ctx.target.as_ref() {
        Some(candidate) => {
            let in_range = candidate.is_creature
                && candidate.entry == NPC_FINKLESTEIN
                && !candidate.guid.is_empty()
                && ctx.owner.distance_3d(candidate.x, candidate.y, candidate.z)
                    <= FINKLESTEIN_RANGE_LONG;
            in_range.then_some(candidate.guid)
        }
        None => (!ctx.caster_guid.is_empty()
            && ctx.caster_guid.is_any_type_creature()
            && ctx.caster_guid.entry() == NPC_FINKLESTEIN)
            .then_some(ctx.caster_guid),
    };
    let Some(fink_guid) = finklestein_guid else {
        return;
    };
    let owner = ctx.owner.guid;
    aura_remove_default(ctx, owner, SPELL_ALCHEMIST_APPRENTICE_INVISBUFF);
    ctx.with_runtime_state_mut(|st| {
        st.guid_slots[0] = Some(fink_guid);
        st.i32_slots[0] = SAY_RUINED;
        st.flag_bits |= ZULDRAK_FINKLESTEIN_TALK_BIT;
    });
}

/// `51966` — `spell_zuldrak_scourge_disguise` (`zone_zuldrak.cpp:683-702`).
fn handle_zuldrak_scourge_disguise(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            aura_cast_triggered(ctx, owner, owner, SPELL_SCOURGE_DISGUISE_INSTABILITY);
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            aura_remove_default(ctx, owner, SPELL_SCOURGE_DISGUISE_INSTABILITY);
        }
        _ => {}
    }
}

/// `51971` — `spell_zuldrak_scourge_disguise_instability`
/// (`zone_zuldrak.cpp:705-729`).
fn handle_zuldrak_scourge_disguise_instability(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcPeriodic | AuraHookKindLikeCpp::OnEffectUpdatePeriodic => {
            ctx.is_periodic = true;
            ctx.amplitude_ms = rand::thread_rng().gen_range(30u32..=240u32) * 1_000;
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            let owner = ctx.owner.guid;
            aura_cast_triggered(ctx, owner, owner, SPELL_SCOURGE_DISGUISE_EXPIRING);
        }
        _ => {}
    }
}

/// `52010` — `spell_zuldrak_scourge_disguise_expiring`
/// (`zone_zuldrak.cpp:732-751`).
fn handle_zuldrak_scourge_disguise_expiring(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 0 || ctx.owner.guid.is_empty() {
        return;
    }
    let owner = ctx.owner.guid;
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            if ctx.owner.is_player && ctx.owner.has_aura(SPELL_SCOURGE_DISGUISE) {
                ctx.with_runtime_state_mut(|st| {
                    st.i32_slots[0] = TEXT_DISGUISE_WARNING;
                    st.flag_bits |= ZULDRAK_DISGUISE_WARNED_BIT;
                });
            }
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(owner, ctx.spell_id, ctx.caster_guid);
            aura_remove_default(ctx, owner, SPELL_SCOURGE_DISGUISE);
        }
        _ => {}
    }
}

/// `52335` / `54089` — `spell_zuldrak_drop_disguise`
/// (`zone_zuldrak.cpp:755-768`).
fn handle_zuldrak_drop_disguise(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty() && t.has_aura(SPELL_SCOURGE_DISGUISE))
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.cast_triggered(target_guid, target_guid, SPELL_SCOURGE_DISGUISE_EXPIRING);
}

/// `51596` — `spell_zuldrak_cocooned_not_on_quest` (`zone_zuldrak.cpp:781-797`).
fn handle_zuldrak_cocooned_not_on_quest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    spell_cast_unit(ctx, target_guid, caster, SPELL_SUMMON_SCOURGED_CAPTIVE, 0);
}

/// `51598` — `spell_zuldrak_cocooned_on_quest` (`zone_zuldrak.cpp:800-816`).
fn handle_zuldrak_cocooned_on_quest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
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
    let spell_id = if roll_chance_i(66) {
        SPELL_SUMMON_SCOURGED_CAPTIVE
    } else {
        SPELL_SUMMON_CAPTIVE_FOOTMAN
    };
    spell_cast_unit(ctx, target_guid, caster, spell_id, 0);
}

/// `52324` — `spell_zuldrak_scourgewagon_explosion`
/// (`zone_zuldrak.cpp:831-860`).
fn handle_zuldrak_scourgewagon_explosion(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster = ctx.caster.guid;
    for spell_id in SCOURGEWAGON_EXPLOSION_SPELLS {
        spell_cast_unit(ctx, caster, caster, spell_id, 0);
    }
}

/// `54990` — `spell_zuldrak_chains_of_the_scourge`
/// (`zone_zuldrak.cpp:867-883`).
fn handle_zuldrak_chains_of_the_scourge(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
    {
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
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
        return;
    }
    let caster = ctx.caster.guid;
    spell_cast_unit(ctx, target_guid, caster, spell_id, 0);
}
