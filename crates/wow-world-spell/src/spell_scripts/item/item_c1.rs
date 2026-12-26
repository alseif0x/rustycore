// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard C1:
//! `spell_item.cpp` lines 2479–2991, 15 `ScriptName` registrations from
//! `spell_item_red_rider_air_rifle` through `spell_item_lifegiving_gem`, plus
//! `SCRIPT_NAMES_C`, `register_c`, and shared Shard C helpers).

use rand::Rng;
use wow_constants::SpellCastResult;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 37 exact `ScriptName` registrations from Shard C of C++
/// `AddSC_item_spell_scripts()` (`spell_item.cpp:4725-4763`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_C: &[&str] = &[
    "spell_item_red_rider_air_rifle",
    "spell_item_book_of_glyph_mastery",
    "spell_item_gift_of_the_harvester",
    "spell_item_map_of_the_geyser_fields",
    "spell_item_vanquished_clutches",
    "spell_item_ashbringer",
    "spell_magic_eater_food",
    "spell_item_purify_helboar_meat",
    "spell_item_nigh_invulnerability",
    "spell_item_poultryizer",
    "spell_item_socrethars_stone",
    "spell_item_demon_broiled_surprise",
    "spell_item_complete_raptor_capture",
    "spell_item_impale_leviroth",
    "spell_item_lifegiving_gem",
    "spell_item_nitro_boosts",
    "spell_item_nitro_boosts_backfire",
    "spell_item_rocket_boots",
    "spell_item_runic_healing_injector",
    "spell_item_pygmy_oil",
    "spell_item_unusual_compass",
    "spell_item_chicken_cover",
    "spell_item_muisek_vessel",
    "spell_item_greatmothers_soulcatcher",
    "spell_item_purified_shard_of_the_scale",
    "spell_item_shiny_shard_of_the_scale",
    "spell_item_soul_preserver",
    "spell_item_sunwell_exalted_caster_neck",
    "spell_item_sunwell_exalted_melee_neck",
    "spell_item_sunwell_exalted_tank_neck",
    "spell_item_sunwell_exalted_healer_neck",
    "spell_item_toy_train_set_pulse",
    "spell_item_death_choice",
    "spell_item_lightning_capacitor",
    "spell_item_thunder_capacitor",
    "spell_item_toc25_normal_caster_trinket",
    "spell_item_toc25_heroic_caster_trinket",
];

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

// Shared `SpellCastScriptStateLikeCpp::flag_bits` markers for Shard C engine boundaries.
pub(super) const ITEM_STATE_DESPAWN_BIT: u32 = 1 << 0;
const ITEM_STATE_RESET_PLAYER_DAMAGE_REQ_BIT: u32 = 1 << 1;

// C++ `enum AirRifleSpells` (`spell_item.cpp:2479-2484`).
const SPELL_AIR_RIFLE_HOLD_VISUAL: u32 = 65_582;
const SPELL_AIR_RIFLE_SHOOT: u32 = 67_532;
const SPELL_AIR_RIFLE_SHOOT_SELF: u32 = 65_577;
const AIR_RIFLE_CANCEL_GCD_BIT: u32 = 1 << 0;

// C++ `SpellCustomErrors` (`SharedDefines.h:1819, 1827, 1859`).
const SPELL_CUSTOM_ERROR_MUST_BE_CLOSE_TO_SINKHOLE: u32 = 22;
const SPELL_CUSTOM_ERROR_TOO_MANY_GHOULS: u32 = 30;
const SPELL_CUSTOM_ERROR_LEARNED_EVERYTHING: u32 = 62;

// `spell_item_book_of_glyph_mastery` (`spell_item.cpp:2521-2554`) state bits.
const BOOK_ALL_DISCOVERED_BIT: u32 = 1 << 0;
const BOOK_DISCOVERY_REQUESTED_BIT: u32 = 1 << 1;
const BOOK_LEARN_DISCOVERED_BIT: u32 = 1 << 2;

// C++ `enum GiftOfTheHarvester` (`spell_item.cpp:2556-2560`).
const NPC_GHOUL: u32 = 28_845;
const MAX_GHOULS: usize = 5;

// C++ `enum Sinkholes` (`spell_item.cpp:2583-2588`).
const NPC_SOUTH_SINKHOLE: u32 = 25_664;
const NPC_NORTHEAST_SINKHOLE: u32 = 25_665;
const NPC_NORTHWEST_SINKHOLE: u32 = 25_666;
const SINKHOLE_SEARCH_RADIUS: f32 = 30.0;
const SINKHOLE_NEARBY_BIT: u32 = 1 << 0;

// C++ `enum VanquishedClutchesSpells` (`spell_item.cpp:2610-2615`).
const VANQUISHED_CLUTCHES_SPELLS: [u32; 3] = [
    64_982, // SPELL_CRUSHER
    64_983, // SPELL_CONSTRICTOR
    64_984, // SPELL_CORRUPTOR
];

// C++ `enum AshbringerSounds` (`spell_item.cpp:2642-2656`).
const ASHBRINGER_SOUNDS: [u32; 12] = [
    8_906, // SOUND_ASHBRINGER_1
    8_907, // SOUND_ASHBRINGER_2
    8_908, // SOUND_ASHBRINGER_3
    8_920, // SOUND_ASHBRINGER_4
    8_921, // SOUND_ASHBRINGER_5
    8_922, // SOUND_ASHBRINGER_6
    8_923, // SOUND_ASHBRINGER_7
    8_924, // SOUND_ASHBRINGER_8
    8_925, // SOUND_ASHBRINGER_9
    8_926, // SOUND_ASHBRINGER_10
    8_927, // SOUND_ASHBRINGER_11
    8_928, // SOUND_ASHBRINGER_12
];

// C++ `enum MagicEater` (`spell_item.cpp:2684-2692`).
const MAGIC_EATER_SPELLS: [u32; 6] = [
    58_891, // SPELL_WILD_MAGIC
    57_288, // SPELL_WELL_FED_1
    57_139, // SPELL_WELL_FED_2
    57_111, // SPELL_WELL_FED_3
    57_286, // SPELL_WELL_FED_4
    57_291, // SPELL_WELL_FED_5
];

// C++ `enum PurifyHelboarMeat` (`spell_item.cpp:2730-2734`).
const SPELL_SUMMON_PURIFIED_HELBOAR_MEAT: u32 = 29_277;
const SPELL_SUMMON_TOXIC_HELBOAR_MEAT: u32 = 29_278;

// C++ `enum NighInvulnerability` (`spell_item.cpp:2764-2768`).
const SPELL_NIGH_INVULNERABILITY: u32 = 30_456;
const SPELL_COMPLETE_VULNERABILITY: u32 = 30_457;

// C++ `enum Poultryzer` (`spell_item.cpp:2795-2799`).
const SPELL_POULTRYIZER_SUCCESS: u32 = 30_501;
const SPELL_POULTRYIZER_BACKFIRE: u32 = 30_504;

// C++ `enum SocretharsStone` (`spell_item.cpp:2820-2824`).
const AREA_SOCRETHAR_OVERLORD: u32 = 3_900;
const AREA_SOCRETHAR_SEAT: u32 = 3_742;
const SPELL_SOCRETHAR_TO_SEAT: u32 = 35_743;
const SPELL_SOCRETHAR_FROM_SEAT: u32 = 35_744;

// C++ `enum DemonBroiledSurprise` (`spell_item.cpp:2859-2864`):
// `QUEST_SUPER_HOT_STEW = 11379`.
const SPELL_CREATE_DEMON_BROILED_SURPRISE: u32 = 43_753;
const NPC_ABYSSAL_FLAMEBRINGER: u32 = 19_973;
const ABYSSAL_FLAMEBRINGER_RADIUS: f32 = 10.0;
const DEMON_BROILED_QUEST_NOT_INCOMPLETE_BIT: u32 = 1 << 0;
const DEMON_BROILED_DEAD_FLAMEBRINGER_NEARBY_BIT: u32 = 1 << 1;

// C++ `enum CompleteRaptorCapture` (`spell_item.cpp:2905-2908`).
const SPELL_RAPTOR_CAPTURE_CREDIT: u32 = 42_337;

// C++ `enum ImpaleLeviroth` (`spell_item.cpp:2935-2939`).
const NPC_LEVIROTH: u32 = 26_452;
const SPELL_LEVIROTH_SELF_IMPALE: u32 = 49_882;
const LEVIROTH_MIN_HEALTH_PCT: i32 = 95;

// C++ `enum LifegivingGem` (`spell_item.cpp:2966-2970`).
const SPELL_GIFT_OF_LIFE_1: u32 = 23_782;
const SPELL_GIFT_OF_LIFE_2: u32 = 23_783;

/// Register all 37 Item Shard C `ScriptName` bindings (`item_c1` + `item_c2`).
pub(crate) fn register_c(reg: &mut SpellScriptRegistryLikeCpp) {
    register_c1_exploration_and_fun(reg);
    register_c1_engineering_and_quests(reg);
    super::item_c2::register_c2(reg);
}

fn register_c1_exploration_and_fun(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_item_red_rider_air_rifle",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_red_rider_air_rifle),
    );
    reg.register_spell_script(
        "spell_item_book_of_glyph_mastery",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::EffectHitTarget],
            handle_book_of_glyph_mastery,
        ),
    );
    reg.register_spell_script(
        "spell_item_gift_of_the_harvester",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_gift_of_the_harvester),
    );
    reg.register_spell_script(
        "spell_item_map_of_the_geyser_fields",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_map_of_the_geyser_fields),
    );
    reg.register_spell_script(
        "spell_item_vanquished_clutches",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_vanquished_clutches),
    );
    reg.register_spell_script(
        "spell_item_ashbringer",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_ashbringer),
    );
    reg.register_aura_script(
        "spell_magic_eater_food",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectPeriodic], handle_magic_eater_food),
    );
    reg.register_spell_script(
        "spell_item_purify_helboar_meat",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_purify_helboar_meat),
    );
    reg.register_spell_script(
        "spell_item_nigh_invulnerability",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_nigh_invulnerability),
    );
}

fn register_c1_engineering_and_quests(reg: &mut SpellScriptRegistryLikeCpp) {
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_item_poultryizer",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_poultryizer),
    );
    reg.register_spell_script(
        "spell_item_socrethars_stone",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_socrethars_stone),
    );
    reg.register_spell_script(
        "spell_item_demon_broiled_surprise",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::CheckCast, Sh::EffectHitTarget],
            handle_demon_broiled_surprise,
        ),
    );
    reg.register_spell_script(
        "spell_item_complete_raptor_capture",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_complete_raptor_capture),
    );
    reg.register_spell_script(
        "spell_item_impale_leviroth",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_impale_leviroth),
    );
    reg.register_spell_script(
        "spell_item_lifegiving_gem",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_lifegiving_gem),
    );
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

/// True iff the cast carries a non-empty `cast_item_guid` or `cast_item_entry`.
pub(super) fn has_cast_item(ctx: &SpellScriptCtxLikeCpp<'_>) -> bool {
    ctx.cast_item_guid.is_some_and(|g| !g.is_empty()) || ctx.cast_item_entry.is_some()
}

/// Build an explicit `ScriptActionLikeCpp::CastSpell` for a `SpellScript` hook
/// with caller-chosen `triggered_flags` (e.g. `0` for C++ `triggered = false`).
pub(super) fn spell_cast_with_flags(
    ctx: &SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    }
}

/// Build an aura-triggered `ScriptActionLikeCpp::CastSpell` with full trigger mask.
pub(super) fn aura_cast_simple(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// `spell_item_red_rider_air_rifle` (`spell_item.cpp:2486-2519`).
fn handle_red_rider_air_rifle(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_AIR_RIFLE_HOLD_VISUAL);
    if ctx.caster.is_player {
        ctx.state.guid_slot = Some(caster);
        ctx.state.i32_slots[0] = i32::try_from(ctx.spell_id).unwrap_or(i32::MAX);
        ctx.state.flag_bits |= AIR_RIFLE_CANCEL_GCD_BIT;
    }
    let (shot_target, shot_spell) = if rand::thread_rng().gen_range(0_u32..=4_u32) != 0 {
        (target_guid, SPELL_AIR_RIFLE_SHOOT)
    } else {
        (caster, SPELL_AIR_RIFLE_SHOOT_SELF)
    };
    let action = spell_cast_with_flags(ctx, caster, shot_target, shot_spell, 0);
    ctx.push_action(action);
}

/// `spell_item_book_of_glyph_mastery` (`spell_item.cpp:2521-2554`).
fn handle_book_of_glyph_mastery(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if (ctx.state.flag_bits & BOOK_ALL_DISCOVERED_BIT) != 0 {
                ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_LEARNED_EVERYTHING);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 0 || (ctx.state.flag_bits & BOOK_ALL_DISCOVERED_BIT) != 0 {
                return;
            }
            ctx.state.guid_slot = Some(ctx.caster.guid);
            ctx.state.i32_slots[1] = i32::try_from(ctx.spell_id).unwrap_or(i32::MAX);
            ctx.state.flag_bits |= BOOK_DISCOVERY_REQUESTED_BIT;
            if let Ok(candidate) = u32::try_from(ctx.state.i32_slots[0])
                && candidate > 0
            {
                if ctx.caster.has_known_spell(candidate) {
                    ctx.state.i32_slots[0] = 0;
                } else {
                    ctx.state.flag_bits |= BOOK_LEARN_DISCOVERED_BIT;
                }
            }
        }
        _ => {}
    }
}

/// `spell_item_gift_of_the_harvester` (`spell_item.cpp:2562-2581`).
fn handle_gift_of_the_harvester(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let state_ghouls = usize::try_from(ctx.state.i32_slots[0]).unwrap_or(0);
    let list_ghouls = ctx
        .target_list
        .iter()
        .filter(|g| g.is_any_type_creature() && g.entry() == NPC_GHOUL)
        .count();
    if state_ghouls.max(list_ghouls) >= MAX_GHOULS {
        ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_TOO_MANY_GHOULS);
    }
}

const fn is_sinkhole_entry(entry: u32) -> bool {
    matches!(
        entry,
        NPC_SOUTH_SINKHOLE | NPC_NORTHEAST_SINKHOLE | NPC_NORTHWEST_SINKHOLE
    )
}

/// `spell_item_map_of_the_geyser_fields` (`spell_item.cpp:2590-2608`).
fn handle_map_of_the_geyser_fields(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let has_sinkhole_snap = ctx.target.as_ref().is_some_and(|t| {
        t.is_creature
            && t.is_alive
            && is_sinkhole_entry(t.entry)
            && ctx.caster.distance_3d(t.x, t.y, t.z) <= SINKHOLE_SEARCH_RADIUS
    });
    let has_sinkhole_list = ctx
        .target_list
        .iter()
        .any(|g| g.is_any_type_creature() && is_sinkhole_entry(g.entry()));
    let has_sinkhole_flag = (ctx.state.flag_bits & SINKHOLE_NEARBY_BIT) != 0;
    if !(has_sinkhole_snap || has_sinkhole_list || has_sinkhole_flag) {
        ctx.set_custom_cast_result_message(SPELL_CUSTOM_ERROR_MUST_BE_CLOSE_TO_SINKHOLE);
    }
}

/// `spell_item_vanquished_clutches` (`spell_item.cpp:2617-2640`).
fn handle_vanquished_clutches(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let idx = rand::thread_rng().gen_range(0..VANQUISHED_CLUTCHES_SPELLS.len());
    let spell_id = VANQUISHED_CLUTCHES_SPELLS[idx];
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `28441` — Ashbringer (`spell_item_ashbringer`, `spell_item.cpp:2658-2682`).
fn handle_ashbringer(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 || !ctx.caster.is_player {
        return;
    }
    ctx.prevent_hit_default_effect();
    let idx = rand::thread_rng().gen_range(0..ASHBRINGER_SOUNDS.len());
    let sound_id = ASHBRINGER_SOUNDS[idx];
    if rand::thread_rng().gen_range(0_u32..=60_u32) == 0 {
        ctx.state.guid_slot = Some(ctx.caster.guid);
        ctx.state.i32_slots[0] = i32::try_from(sound_id).unwrap_or(0);
        ctx.state.flag_bits |= 1;
    }
}

/// `58886` — Food (`spell_magic_eater_food`, `spell_item.cpp:2695-2728`).
fn handle_magic_eater_food(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_default_action();
    let idx = rand::thread_rng().gen_range(0..MAGIC_EATER_SPELLS.len());
    let spell_id = MAGIC_EATER_SPELLS[idx];
    let owner = ctx.owner.guid;
    ctx.push_action(aura_cast_simple(owner, owner, spell_id, None));
}

/// `spell_item_purify_helboar_meat` (`spell_item.cpp:2736-2762`).
fn handle_purify_helboar_meat(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || !ctx.caster.is_player
    {
        return;
    }
    let spell_id = if roll_chance_i(50) {
        SPELL_SUMMON_PURIFIED_HELBOAR_MEAT
    } else {
        SPELL_SUMMON_TOXIC_HELBOAR_MEAT
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `spell_item_nigh_invulnerability` (`spell_item.cpp:2770-2793`).
fn handle_nigh_invulnerability(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 || !has_cast_item(ctx)
    {
        return;
    }
    let spell_id = if roll_chance_i(86) {
        SPELL_NIGH_INVULNERABILITY
    } else {
        SPELL_COMPLETE_VULNERABILITY
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `spell_item_poultryizer` (`spell_item.cpp:2801-2818`).
fn handle_poultryizer(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 || !has_cast_item(ctx)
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
    let spell_id = if roll_chance_i(80) {
        SPELL_POULTRYIZER_SUCCESS
    } else {
        SPELL_POULTRYIZER_BACKFIRE
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, spell_id);
}

/// `spell_item_socrethars_stone` (`spell_item.cpp:2826-2857`).
fn handle_socrethars_stone(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let spell_id = match ctx.caster.area_id {
        AREA_SOCRETHAR_OVERLORD => SPELL_SOCRETHAR_TO_SEAT,
        AREA_SOCRETHAR_SEAT => SPELL_SOCRETHAR_FROM_SEAT,
        _ => return,
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, spell_id);
}

/// `spell_item_demon_broiled_surprise` (`spell_item.cpp:2866-2903`).
fn handle_demon_broiled_surprise(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if !ctx.caster.is_player {
        return;
    }
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            if (ctx.state.flag_bits & DEMON_BROILED_QUEST_NOT_INCOMPLETE_BIT) != 0 {
                ctx.reject_cast(SpellCastResult::CantDoThatRightNow as u8);
                return;
            }
            let has_dead_flamebringer =
                (ctx.state.flag_bits & DEMON_BROILED_DEAD_FLAMEBRINGER_NEARBY_BIT) != 0
                    || ctx.target.as_ref().is_some_and(|t| {
                        t.is_creature
                            && !t.is_alive
                            && t.entry == NPC_ABYSSAL_FLAMEBRINGER
                            && ctx.caster.distance_3d(t.x, t.y, t.z) <= ABYSSAL_FLAMEBRINGER_RADIUS
                    });
            if !has_dead_flamebringer {
                ctx.reject_cast(SpellCastResult::NotHere as u8);
            }
        }
        SpellHookKindLikeCpp::EffectHitTarget => {
            if ctx.effect_index != 1 {
                return;
            }
            let caster = ctx.caster.guid;
            let action =
                spell_cast_with_flags(ctx, caster, caster, SPELL_CREATE_DEMON_BROILED_SURPRISE, 0);
            ctx.push_action(action);
        }
        _ => {}
    }
}

/// `spell_item_complete_raptor_capture` (`spell_item.cpp:2910-2933`).
fn handle_complete_raptor_capture(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(creature_guid) = ctx
        .target
        .as_ref()
        .filter(|t| t.is_creature && !t.guid.is_empty())
        .map(|t| t.guid)
    else {
        return;
    };
    ctx.state.guid_slot = Some(creature_guid);
    ctx.state.flag_bits |= ITEM_STATE_DESPAWN_BIT;
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_RAPTOR_CAPTURE_CREDIT);
}

/// `spell_item_impale_leviroth` (`spell_item.cpp:2941-2964`).
fn handle_impale_leviroth(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_creature, entry, health, max_health)) = ctx
        .target
        .as_ref()
        .map(|t| (t.guid, t.is_creature, t.entry, t.health, t.max_health))
    else {
        return;
    };
    if !is_creature || target_guid.is_empty() || entry != NPC_LEVIROTH {
        return;
    }
    let min_health = crate::count_pct_from_max_health_like_cpp(max_health, LEVIROTH_MIN_HEALTH_PCT);
    if health < min_health {
        return;
    }
    ctx.cast_triggered(target_guid, target_guid, SPELL_LEVIROTH_SELF_IMPALE);
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= ITEM_STATE_RESET_PLAYER_DAMAGE_REQ_BIT;
}

/// `23725` — Gift of Life (`spell_item_lifegiving_gem`, `spell_item.cpp:2973-2991`).
fn handle_lifegiving_gem(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, caster, SPELL_GIFT_OF_LIFE_1);
    ctx.cast_triggered(caster, caster, SPELL_GIFT_OF_LIFE_2);
}
