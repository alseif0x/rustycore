// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard B2: all `6`
//! Terokkar Forest registrations from `Outland/zone_terokkar_forest.cpp` plus
//! all `14` Borean Tundra registrations from
//! `Northrend/zone_borean_tundra.cpp`).

use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::zones_b1::{
    AURA_REMOVE_BY_EXPIRE, ZONE_STATE_CREATURE_TALK_BIT, aura_cast_unit, find_nearby_creature_guid,
    handle_gender_disguise_aura, pick_random_i32, pick_random_u32, record_unit_say,
    roll_chance_i32, spell_cast_unit, spell_remove_default, unit_aura_count,
};

// Terokkar Forest (`zone_terokkar_forest.cpp:150-301`).
const ZONE_STATE_GROUND_Z_SET_BIT: u32 = 1 << 0;
const TEROKKAR_COCOON_SUMMON_SPELLS: [u32; 5] = [38_953, 38_955, 38_956, 38_957, 38_958];
const SPELL_FREE_WEBBED_6: u32 = 38_978;
const SPELL_SHADOWY_DISGUISE: u32 = 32_756;
const SPELL_MALE_SHADOWY_DISGUISE: u32 = 38_080;
const SPELL_FEMALE_SHADOWY_DISGUISE: u32 = 38_081;

// Quest 11590: Abduction (`zone_borean_tundra.cpp:44-58`).
const SPELL_ARCANE_CHAINS_SUMMON_CHAINED_MAGE_HUNTER: u32 = 45_626;

// Red Dragonblood (`zone_borean_tundra.cpp:415-445`).
const SPELL_DRAKE_HATCHLING_SUBDUED: u32 = 46_691;
const SPELL_SUBDUED: u32 = 46_675;
const FACTION_FRIENDLY: i32 = 35;
const RED_DRAGONBLOOD_DESPAWN_MS: i32 = 180_000;
const RED_DRAGONBLOOD_FOLLOW_DIST: f32 = 4.0_f32;
const RED_DRAGONBLOOD_SUBDUED_BITS: u32 = (1 << 0) // RemoveAllAurasExceptType(SPELL_AURA_DUMMY)
    | (1 << 1) // CombatStop(true)
    | (1 << 2) // MoveFollow(caster, 4.0, 0.0)
    | (1 << 3) // SetFaction(FACTION_FRIENDLY)
    | (1 << 4) // SetImmuneToAll(true)
    | (1 << 5); // DespawnOrUnsummon(3min)

// Windsoul Totem (`zone_borean_tundra.cpp:1237-1256`).
const SPELL_WINDSOUL_CREDIT: u32 = 46_378;

// Quest 11719: Bloodspore Ruination (`zone_borean_tundra.cpp:1258-1280`).
const NPC_BLOODMAGE_LAURITH: u32 = 25_381;
const BLOODMAGE_LAURITH_SEARCH_DIST: f32 = 100.0_f32;
const ZONE_STATE_AI_SET_GUID_BIT: u32 = 1 << 3;

// Quest 11653: Crafty's Shortening Blaster (`zone_borean_tundra.cpp:1334-1370`).
const SHORTENING_BLASTER_CASTER_SPELLS: [u32; 5] = [45_674, 45_675, 45_678, 45_682, 45_684];
const SHORTENING_BLASTER_TARGET_SPELLS: [u32; 5] = [45_673, 45_672, 45_677, 45_682, 45_683];

// Quest 11611: Taken by the Scourge (`zone_borean_tundra.cpp:1376-1477`).
const BOREAN_COCOON_SUMMON_SPELLS: [u32; 3] = [45_526, 45_527, 45_514];
const SPELL_FREED_WARSONG_PEON: u32 = 45_532;
const SPELL_FREED_SOLDIER_DEBUFF: u32 = 45_523;

// Quest 11690: Bring 'Em Back Alive (`zone_borean_tundra.cpp:1483-1536`).
const SPELL_KODO_DELIVERED: u32 = 48_203;
const KODO_DELIVERED_TEXTS: [i32; 5] = [24_881, 24_882, 26_284, 26_285, 26_286];

// Quest 11648: The Art of Persuasion (`zone_borean_tundra.cpp:1542-1664`).
const SPELL_NEURAL_NEEDLE_IMPACT: u32 = 45_702;
const SPELL_PROTOTYPE_NEURAL_NEEDLE_IMPACT: u32 = 48_254;
const NEURAL_NEEDLE_RANDOM_WHISPERS: [i32; 3] = [5, 6, 7];

// Quest 11587: Prison Break (`zone_borean_tundra.cpp:1670-1693`).
const ARCANE_PRISONER_SUMMON_SPELLS: [u32; 2] = [45_446, 45_448];

const SPELL_SCRIPTS_B2: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    // Terokkar Forest (5 SpellScripts)
    (
        "spell_skyguard_flare",
        &[SpellHookKindLikeCpp::DestinationTargetSelect],
        handle_skyguard_flare,
    ),
    (
        "spell_terokkar_free_webbed",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_terokkar_free_webbed,
    ),
    (
        "spell_terokkar_free_webbed_on_quest",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_terokkar_free_webbed_on_quest,
    ),
    (
        "spell_terokkar_shadowy_disguise_cast_from_questgiver",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_terokkar_shadowy_disguise_cast_from_questgiver,
    ),
    (
        "spell_terokkar_cancel_shadowy_disguise",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_terokkar_cancel_shadowy_disguise,
    ),
    // Borean Tundra (12 SpellScripts)
    (
        "spell_arcane_chains_character_force_cast",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_arcane_chains_character_force_cast,
    ),
    (
        "spell_q11719_bloodspore_ruination_45997",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_q11719_bloodspore_ruination_45997,
    ),
    (
        "spell_q11653_shortening_blaster",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_q11653_shortening_blaster,
    ),
    (
        "spell_borean_tundra_nerubar_web_random_unit_not_on_quest",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_borean_tundra_nerubar_web_not_on_quest,
    ),
    (
        "spell_borean_tundra_nerubar_web_random_unit_not_on_quest_dummy",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_borean_tundra_nerubar_web_not_on_quest_dummy,
    ),
    (
        "spell_borean_tundra_nerubar_web_random_unit_on_quest_dummy",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_borean_tundra_nerubar_web_on_quest_dummy,
    ),
    (
        "spell_borean_tundra_dispel_freed_soldier_debuff",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_borean_tundra_dispel_freed_soldier_debuff,
    ),
    (
        "spell_borean_tundra_deliver_kodo",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_borean_tundra_deliver_kodo,
    ),
    (
        "spell_borean_tundra_kodo_delivered",
        &[SpellHookKindLikeCpp::EffectHit],
        handle_borean_tundra_kodo_delivered,
    ),
    (
        "spell_borean_tundra_neural_needle",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_borean_tundra_neural_needle,
    ),
    (
        "spell_borean_tundra_prototype_neural_needle",
        &[SpellHookKindLikeCpp::AfterHit],
        handle_borean_tundra_prototype_neural_needle,
    ),
    (
        "spell_borean_tundra_arcane_prisoner_rescue",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_borean_tundra_arcane_prisoner_rescue,
    ),
];

const AURA_SCRIPTS_B2: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_terokkar_shadowy_disguise",
        &[
            AuraHookKindLikeCpp::AfterEffectApply,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_terokkar_shadowy_disguise,
    ),
    (
        "spell_red_dragonblood",
        &[AuraHookKindLikeCpp::AfterEffectRemove],
        handle_red_dragonblood,
    ),
    (
        "spell_windsoul_totem_aura",
        &[AuraHookKindLikeCpp::OnEffectRemove],
        handle_windsoul_totem_aura,
    ),
];

/// Register all `20` Shard B2 `ScriptName` bindings into `reg`.
pub(super) fn register_b2(reg: &mut SpellScriptRegistryLikeCpp) {
    for &(name, hooks, f) in SPELL_SCRIPTS_B2 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B2 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }
}

/// `40655` — `spell_skyguard_flare` (`zone_terokkar_forest.cpp:150-161`).
fn handle_skyguard_flare(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::DestinationTargetSelect || ctx.effect_index != 0 {
        return;
    }
    let (x, y, _) =
        ctx.hit_dest
            .or(ctx.expl_dest)
            .unwrap_or((ctx.caster.x, ctx.caster.y, ctx.caster.z));
    let ground_z = if (ctx.state.flag_bits & ZONE_STATE_GROUND_Z_SET_BIT) != 0 {
        ctx.state.f32_slots[0]
    } else {
        ctx.caster.z
    };
    ctx.hit_dest = Some((x, y, ground_z));
}

/// `38949` — `spell_terokkar_free_webbed` (`zone_terokkar_forest.cpp:183-199`).
fn handle_terokkar_free_webbed(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let spell_id = pick_random_u32(&TEROKKAR_COCOON_SUMMON_SPELLS);
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}

/// `38950` — `spell_terokkar_free_webbed_on_quest`
/// (`zone_terokkar_forest.cpp:202-224`).
fn handle_terokkar_free_webbed_on_quest(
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
    let caster_guid = ctx.caster.guid;
    if roll_chance_i32(66) {
        let spell_id = pick_random_u32(&TEROKKAR_COCOON_SUMMON_SPELLS);
        ctx.cast_triggered(caster_guid, caster_guid, spell_id);
    } else {
        ctx.cast_triggered(target_guid, caster_guid, SPELL_FREE_WEBBED_6);
    }
}

/// `48917` — `spell_terokkar_shadowy_disguise_cast_from_questgiver`
/// (`zone_terokkar_forest.cpp:238-254`).
fn handle_terokkar_shadowy_disguise_cast_from_questgiver(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_SHADOWY_DISGUISE, 0);
}

/// `32756` — `spell_terokkar_shadowy_disguise`
/// (`zone_terokkar_forest.cpp:257-282`).
fn handle_terokkar_shadowy_disguise(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    handle_gender_disguise_aura(
        ctx,
        hook,
        SPELL_MALE_SHADOWY_DISGUISE,
        SPELL_FEMALE_SHADOWY_DISGUISE,
    );
}

/// `32780` — `spell_terokkar_cancel_shadowy_disguise`
/// (`zone_terokkar_forest.cpp:285-301`).
fn handle_terokkar_cancel_shadowy_disguise(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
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
    spell_remove_default(ctx, target_guid, SPELL_SHADOWY_DISGUISE);
}

/// `45625` — `spell_arcane_chains_character_force_cast`
/// (`zone_borean_tundra.cpp:156-167`).
fn handle_arcane_chains_character_force_cast(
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
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(
        ctx,
        target_guid,
        caster_guid,
        SPELL_ARCANE_CHAINS_SUMMON_CHAINED_MAGE_HUNTER,
        0,
    );
}

/// `46620` — `spell_red_dragonblood` (`zone_borean_tundra.cpp:422-445`).
fn handle_red_dragonblood(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 0
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
        || !ctx.owner.is_creature
        || ctx.owner.guid.is_empty()
    {
        return;
    }
    let owner_guid = ctx.owner.guid;
    let caster_guid = ctx.caster_guid;
    ctx.with_runtime_state_mut(|st| {
        st.guid_slots[0] = Some(caster_guid);
        st.i32_slots[0] = FACTION_FRIENDLY;
        st.i32_slots[1] = RED_DRAGONBLOOD_DESPAWN_MS;
        st.i32_slots[2] = aura_types::SPELL_AURA_DUMMY;
        st.f32_slots[0] = RED_DRAGONBLOOD_FOLLOW_DIST;
        st.f32_slots[1] = 0.0_f32;
        st.flag_bits |= RED_DRAGONBLOOD_SUBDUED_BITS;
    });
    aura_cast_unit(
        ctx,
        owner_guid,
        owner_guid,
        SPELL_SUBDUED,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
    aura_cast_unit(
        ctx,
        caster_guid,
        caster_guid,
        SPELL_DRAKE_HATCHLING_SUBDUED,
        TRIGGERED_FULL_MASK_LIKE_CPP,
    );
}

/// `46374` — `spell_windsoul_totem_aura` (`zone_borean_tundra.cpp:1243-1256`).
fn handle_windsoul_totem_aura(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectRemove
        || ctx.effect_index != 0
        || ctx.owner.is_alive
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster_guid;
    aura_cast_unit(
        ctx,
        caster_guid,
        ObjectGuid::EMPTY,
        SPELL_WINDSOUL_CREDIT,
        0,
    );
}

/// `45997` — `spell_q11719_bloodspore_ruination_45997`
/// (`zone_borean_tundra.cpp:1267-1280`).
fn handle_q11719_bloodspore_ruination_45997(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 1
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(laurith_guid) =
        find_nearby_creature_guid(ctx, NPC_BLOODMAGE_LAURITH, BLOODMAGE_LAURITH_SEARCH_DIST)
    else {
        return;
    };
    ctx.state.guid_slot = Some(laurith_guid);
    ctx.state.i32_slots[0] = i32::try_from(NPC_BLOODMAGE_LAURITH).unwrap_or(0);
    ctx.state.u64_slots[0] = ctx.caster.guid.high_value() as u64;
    ctx.state.u64_slots[1] = ctx.caster.guid.low_value() as u64;
    ctx.state.flag_bits |= ZONE_STATE_AI_SET_GUID_BIT;
}

/// `45668` — `spell_q11653_shortening_blaster`
/// (`zone_borean_tundra.cpp:1350-1370`).
fn handle_q11653_shortening_blaster(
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
    let caster_guid = ctx.caster.guid;
    let caster_spell = pick_random_u32(&SHORTENING_BLASTER_CASTER_SPELLS);
    let target_spell = pick_random_u32(&SHORTENING_BLASTER_TARGET_SPELLS);
    ctx.cast_triggered(caster_guid, caster_guid, caster_spell);
    ctx.cast_triggered(target_guid, target_guid, target_spell);
}

/// `45516` — `spell_borean_tundra_nerubar_web_random_unit_not_on_quest`
/// (`zone_borean_tundra.cpp:1391-1407`).
fn handle_borean_tundra_nerubar_web_not_on_quest(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Ok(spell_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if spell_id == 0 {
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
    ctx.cast_triggered(target_guid, target_guid, spell_id);
}

/// `45515` — `spell_borean_tundra_nerubar_web_random_unit_not_on_quest_dummy`
/// (`zone_borean_tundra.cpp:1410-1431`).
fn handle_borean_tundra_nerubar_web_not_on_quest_dummy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    if unit_aura_count(&ctx.caster, SPELL_FREED_SOLDIER_DEBUFF) < 3 {
        let caster_guid = ctx.caster.guid;
        let spell_id = pick_random_u32(&BOREAN_COCOON_SUMMON_SPELLS);
        ctx.cast_triggered(caster_guid, caster_guid, spell_id);
    }
}

/// `45535` — `spell_borean_tundra_nerubar_web_random_unit_on_quest_dummy`
/// (`zone_borean_tundra.cpp:1434-1457`).
fn handle_borean_tundra_nerubar_web_on_quest_dummy(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if unit_aura_count(&ctx.caster, SPELL_FREED_SOLDIER_DEBUFF) < 3 && roll_chance_i32(75) {
        let spell_id = pick_random_u32(&BOREAN_COCOON_SUMMON_SPELLS);
        ctx.cast_triggered(caster_guid, caster_guid, spell_id);
    } else {
        ctx.cast_triggered(caster_guid, ObjectGuid::EMPTY, SPELL_FREED_WARSONG_PEON);
    }
}

/// `45522` — `spell_borean_tundra_dispel_freed_soldier_debuff`
/// (`zone_borean_tundra.cpp:1460-1477`).
fn handle_borean_tundra_dispel_freed_soldier_debuff(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Ok(aura_id) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if aura_id == 0 {
        return;
    }
    let Some((target_guid, has_aura)) = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .map(|t| (t.guid, t.has_aura(aura_id)))
    else {
        return;
    };
    if has_aura {
        ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
            target: target_guid,
            spell_id: aura_id,
            caster_filter: None,
            delta: -1,
        });
    }
}

/// `45877` — `spell_borean_tundra_deliver_kodo`
/// (`zone_borean_tundra.cpp:1495-1512`).
fn handle_borean_tundra_deliver_kodo(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, SPELL_KODO_DELIVERED);
}

/// `48204` — `spell_borean_tundra_kodo_delivered`
/// (`zone_borean_tundra.cpp:1515-1536`).
fn handle_borean_tundra_kodo_delivered(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let speaker = ctx.caster.guid;
    let text_id = pick_random_i32(&KODO_DELIVERED_TEXTS);
    record_unit_say(ctx, speaker, text_id);
}

/// `45634` — `spell_borean_tundra_neural_needle`
/// (`zone_borean_tundra.cpp:1569-1618`).
fn handle_borean_tundra_neural_needle(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit || !ctx.caster.is_player || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some((target_guid, target_entry)) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| (t.guid, t.entry))
    else {
        return;
    };
    let caster_guid = ctx.caster.guid;
    spell_cast_unit(ctx, target_guid, target_guid, SPELL_NEURAL_NEEDLE_IMPACT, 0);

    let stacks = unit_aura_count(&ctx.caster, ctx.spell_id);
    let talk_id = match stacks {
        1..=5 => i32::from(stacks - 1),
        6 => pick_random_i32(&NEURAL_NEEDLE_RANDOM_WHISPERS),
        _ => return,
    };
    ctx.state.i32_slots[0] = talk_id;
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT;
    if stacks == 5 {
        ctx.push_action(ScriptActionLikeCpp::KillCredit {
            player: caster_guid,
            creature_entry: target_entry,
        });
    }
}

/// `48252` — `spell_borean_tundra_prototype_neural_needle`
/// (`zone_borean_tundra.cpp:1621-1664`).
fn handle_borean_tundra_prototype_neural_needle(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::AfterHit || !ctx.caster.is_player || ctx.caster.guid.is_empty()
    {
        return;
    }
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    spell_cast_unit(
        ctx,
        target_guid,
        target_guid,
        SPELL_PROTOTYPE_NEURAL_NEEDLE_IMPACT,
        0,
    );

    let stacks = unit_aura_count(&ctx.caster, ctx.spell_id);
    if (1..=10).contains(&stacks) {
        ctx.state.i32_slots[0] = i32::from(stacks) + 7;
        ctx.state.guid_slot = Some(target_guid);
        ctx.state.flag_bits |= ZONE_STATE_CREATURE_TALK_BIT;
    }
}

/// `45449` — `spell_borean_tundra_arcane_prisoner_rescue`
/// (`zone_borean_tundra.cpp:1677-1693`).
fn handle_borean_tundra_arcane_prisoner_rescue(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.caster.guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster.guid;
    let spell_id = pick_random_u32(&ARCANE_PRISONER_SUMMON_SPELLS);
    spell_cast_unit(ctx, caster_guid, caster_guid, spell_id, 0);
}
