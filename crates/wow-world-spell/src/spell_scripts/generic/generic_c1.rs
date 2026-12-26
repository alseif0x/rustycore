// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard C1:
//! `spell_generic.cpp` lines 3586–4172, 16 `ScriptName` registrations from
//! `spell_gen_vendor_bark_trigger` through `spell_gen_clear_debuffs`, plus
//! `SCRIPT_NAMES_C`, `register_c`, and shared Shard C helpers).

use rand::Rng;
use wow_constants::{Class, SpellCastResult};
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, ScriptArgsLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 56 exact `ScriptName` registrations from Shard 3 of C++
/// `AddSC_generic_spell_scripts()` (`spell_generic.cpp:5482-5537`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_C: &[&str] = &[
    "spell_gen_vendor_bark_trigger",
    "spell_gen_wg_water",
    "spell_gen_whisper_gulch_yogg_saron_whisper",
    "spell_gen_whisper_to_controller",
    "spell_future_you_whisper_to_controller_random",
    "spell_wyrmrest_defender_whisper_to_controller_random",
    "spell_past_you_whisper_to_controller_random",
    "spell_gen_eject_all_passengers",
    "spell_gen_eject_passenger",
    "spell_gen_eject_passenger_1",
    "spell_gen_eject_passenger_3",
    "spell_gen_gm_freeze",
    "spell_gen_stand",
    "spell_gen_mixology_bonus",
    "spell_gen_landmine_knockback_achievement",
    "spell_gen_clear_debuffs",
    "spell_gen_pony_mount_check",
    "spell_corrupting_plague_aura",
    "spell_stasis_field_aura",
    "spell_gen_vehicle_control_link",
    "spell_freezing_circle",
    "spell_gen_charmed_unit_spell_cooldown",
    "spell_gen_cannon_blast",
    "spell_gen_submerged",
    "spell_gen_decimatus_transformation_sickness",
    "spell_gen_anetheron_summon_towering_infernal",
    "spell_gen_mark_of_kazrogal_hellfire",
    "spell_gen_azgalor_rain_of_fire_hellfire_citadel",
    "spell_gen_face_rage",
    "spell_gen_impatient_mind",
    "spell_gen_boost_2_0_paladin_priest_watch_for_shield",
    "spell_gen_war_mode_enlisted",
    "spell_defender_of_azeroth_death_gate_selector",
    "spell_defender_of_azeroth_speak_with_mograine",
    "spell_summon_battle_pet",
    "spell_gen_trainer_heal_cooldown",
    "spell_gen_anchor_here",
    "spell_gen_mount_check_aura",
    "spell_gen_ancestral_call",
    "spell_gen_eject_passengers_3_8",
    "spell_gen_reverse_cast_target_to_caster_triggered",
    "spell_gen_despawn_all_summons_owned_by_caster",
    "spell_gen_skinning",
    "spell_sha_bloodlust",
    "spell_sha_heroism",
    "spell_mage_time_warp",
    "spell_hun_primal_rage",
    "spell_evo_fury_of_the_aspects",
    "spell_item_bloodlust_drums",
    "spell_gen_spirit_heal_aoe",
    "spell_gen_spirit_heal_personal",
    "spell_gen_spirit_heal_channel",
    "spell_gen_waiting_to_resurrect",
    "spell_gen_major_healing_cooldown_modifier",
    "spell_gen_major_healing_cooldown_modifier_aura",
    "spell_gen_random_aggro_taunt",
];

// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-72`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

// C++ `enum VendorBarkTrigger` (`spell_generic.cpp:3586-3590`).
const NPC_AMPHITHEATER_VENDOR: u32 = 30_098;
const SAY_AMPHITHEATER_VENDOR: i32 = 0;

// C++ `enum WhisperGulchYoggSaronWhisper` (`spell_generic.cpp:3622-3625`).
const SPELL_YOGG_SARON_WHISPER_DUMMY: u32 = 29_072;

// C++ `enum WhisperToControllerTexts` (`spell_generic.cpp:3666-3671`).
const WHISPER_FUTURE_YOU: u32 = 2;
const WHISPER_DEFENDER: u32 = 1;
const WHISPER_PAST_YOU: u32 = 2;

// C++ `spell_gen_gm_freeze`, `spell_gen_stand`, `spell_gen_wg_water` constants.
const FACTION_FRIENDLY: i32 = 35;
const GM_FREEZE_ACTIVE_BIT: u32 = 1 << 0;
const GM_FREEZE_DISMISSED_PET_BIT: u32 = 1 << 1;
const UNIT_STAND_STATE_STAND: i32 = 0;
const EMOTE_STATE_NONE: i32 = 0;
const WG_WATER_TYPE_MISMATCH_BIT: u32 = 1 << 0;

// C++ `enum LandmineKnockbackAchievement` (`spell_generic.cpp:4128-4131`).
const SPELL_LANDMINE_KNOCKBACK_ACHIEVEMENT: u32 = 57_064;
const LANDMINE_REQUIRED_STACKS: u8 = 10;

// All 9 non-zero WoW `DispelType` bits (1..=9) for `spell_gen_clear_debuffs`.
const ALL_DEBUFF_DISPEL_MASK: u32 = 0x03FE;
const CLEAR_DEBUFFS_MAX_COUNT: u32 = 255;

// C++ `enum RequiredMixologySpells` (`spell_generic.cpp:3842-3928`).
const SPELL_MIXOLOGY: u32 = 53_042;

const MIXOLOGY_PCT_100: &[u32] = &[
    3_219,  // SPELL_WEAK_TROLLS_BLOOD_ELIXIR
    24_363, // SPELL_MAGEBLOOD_ELIXIR
];

const MIXOLOGY_PCT_80: &[u32] = &[
    21_920, // SPELL_ELIXIR_OF_FROST_POWER
    53_752, // SPELL_LESSER_FLASK_OF_TOUGHNESS
    62_380, // SPELL_LESSER_FLASK_OF_RESISTANCE
];

const MIXOLOGY_PCT_50: &[u32] = &[
    673,    // SPELL_ELIXIR_OF_MINOR_DEFENSE
    2_367,  // SPELL_ELIXIR_OF_LIONS_STRENGTH
    2_374,  // SPELL_ELIXIR_OF_MINOR_AGILITY
    3_223,  // SPELL_MAJOR_TROLLS_BLLOOD_ELIXIR
    11_474, // SPELL_ELIXIR_OF_SHADOW_POWER
    17_537, // SPELL_ELIXIR_OF_BRUTE_FORCE
    17_626, // SPELL_FLASK_OF_THE_TITANS
    24_361, // SPELL_MIGHTY_TROLLS_BLOOD_ELIXIR
    26_276, // SPELL_ELIXIR_OF_GREATER_FIREPOWER
    28_520, // SPELL_FLASK_OF_RELENTLESS_ASSAULT
    33_720, // SPELL_ONSLAUGHT_ELIXIR
    39_626, // SPELL_EARTHEN_ELIXIR
    53_758, // SPELL_FLASK_OF_STONEBLOOD
    54_494, // SPELL_ELIXIR_OF_MAJOR_AGILITY
    63_729, // SPELL_ELIXIR_OF_MINOR_ACCURACY
];

const MIXOLOGY_FLAT_BONUSES: &[(u32, i32)] = &[
    (53_763, 280), // SPELL_ELIXIR_OF_PROTECTION
    (28_502, 200), // SPELL_ELIXIR_OF_MAJOR_DEFENSE
    (11_348, 140), // SPELL_ELIXIR_OF_SUPERIOR_DEFENSE
    (11_349, 140), // SPELL_ELIXIR_OF_GREATER_DEFENSE
    (3_593, 100),  // SPELL_ELIXIR_OF_FORTITUDE
    (53_760, 82),  // SPELL_FLASK_OF_ENDLESS_RAGE
    (3_220, 70),   // SPELL_ELIXIR_OF_DEFENSE
    (11_406, 50),  // SPELL_ELIXIR_OF_DEMONSLAYING
    (53_755, 47),  // SPELL_FLASK_OF_THE_FROST_WYRM
    (53_746, 32),  // SPELL_WRATH_ELIXIR
    (28_493, 29),  // SPELL_ELIXIR_OF_MAJOR_FROST_POWER
    (28_501, 29),  // SPELL_ELIXIR_OF_MAJOR_FIREPOWER
    (28_503, 29),  // SPELL_ELIXIR_OF_MAJOR_SHADOW_POWER
    (60_347, 27),  // SPELL_ELIXIR_OF_MIGHTY_TOUGHTS
    (17_628, 23),  // SPELL_FLASK_OF_SUPREME_POWER
    (28_521, 23),  // SPELL_FLASK_OF_BLINDING_LIGHT
    (28_540, 23),  // SPELL_FLASK_OF_PURE_DEATH
    (33_721, 23),  // SPELL_SHADOWPOWER_ELIXIR
    (17_627, 20),  // SPELL_FLASK_OF_DISTILLED_WISDOM
    (28_497, 20),  // SPELL_ELIXIR_OF_MIGHTY_AGILITY
    (53_747, 20),  // SPELL_ELIXIR_OF_SPIRIT
    (53_748, 20),  // SPELL_ELIXIR_OF_MIGHTY_STRENGTH
    (54_212, 20),  // SPELL_FLASK_OF_PURE_MOJO
    (60_340, 20),  // SPELL_ELIXIR_OF_ACCURACY
    (60_341, 20),  // SPELL_ELIXIR_OF_DEADLY_STRIKES
    (60_343, 20),  // SPELL_ELIXIR_OF_MIGHTY_DEFENSE
    (60_344, 20),  // SPELL_ELIXIR_OF_EXPERTISE
    (60_345, 20),  // SPELL_ELIXIR_OF_ARMOR_PIERCING
    (60_346, 20),  // SPELL_ELIXIR_OF_LIGHTNING_SPEED
    (17_629, 17),  // SPELL_FLASK_OF_CHROMATIC_RESISTANCE
    (2_378, 15),   // SPELL_ELIXIR_OF_MINOR_FORTITUDE
    (28_490, 15),  // SPELL_ELIXIR_OF_MAJOR_STRENGTH
    (28_519, 13),  // SPELL_FLASK_OF_MIGHTY_RESTORATION
    (11_390, 12),  // SPELL_ARCANE_ELIXIR
    (11_334, 11),  // SPELL_ELIXIR_OF_GREATER_AGILITY
    (11_405, 11),  // SPELL_ELIXIR_OF_GIANTS
    (11_328, 10),  // SPELL_ELIXIR_OF_AGILITY
    (11_396, 10),  // SPELL_ELIXIR_OF_GREATER_INTELLECT
    (17_535, 10),  // SPELL_ELIXIR_OF_SAGES
    (39_628, 10),  // SPELL_ELIXIR_OF_IRONSKIN
    (53_764, 10),  // SPELL_ELIXIR_OF_MIGHTY_MAGEBLOOD
    (28_491, 9),   // SPELL_ELIXIR_OF_HEALING_POWER
    (39_627, 8),   // SPELL_ELIXIR_OF_DRAENIC_WISDOM
    (53_749, 8),   // SPELL_GURUS_ELIXIR
    (7_844, 6),    // SPELL_ELIXIR_OF_FIREPOWER
    (28_509, 6),   // SPELL_ELIXIR_OF_MAJOR_MAGEBLOOD
    (33_726, 6),   // SPELL_ELIXIR_OF_MASTERY
    (3_160, 5),    // SPELL_ELIXIR_OF_LESSER_AGILITY
    (3_164, 5),    // SPELL_ELIXIR_OF_OGRES_STRENGTH
    (3_166, 5),    // SPELL_ELIXIR_OF_WISDOM
    (17_538, 5),   // SPELL_ELIXIR_OF_THE_MONGOOSE
    (3_222, 4),    // SPELL_STRONG_TROLLS_BLOOD_ELIXIR
    (42_735, 4),   // SPELL_FLASK_OF_CHROMATIC_WONDER
    (28_514, -10), // SPELL_ELIXIR_OF_EMPOWERMENT
];

/// Register all 56 Generic Shard C `ScriptName` bindings (`generic_c1` + `generic_c2` + `generic_c3`).
pub(crate) fn register_c(reg: &mut SpellScriptRegistryLikeCpp) {
    register_c1_whispers(reg);
    register_c1_vehicles_and_misc(reg);
    super::generic_c2::register_c2(reg);
    super::generic_c3::register_c3(reg);
}

fn register_c1_whispers(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_gen_vendor_bark_trigger",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_vendor_bark_trigger),
    );
    reg.register_spell_script(
        "spell_gen_wg_water",
        SpellScriptHandlerLikeCpp::new(&[Sh::CheckCast], handle_wg_water),
    );
    reg.register_aura_script(
        "spell_gen_whisper_gulch_yogg_saron_whisper",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::OnEffectPeriodic],
            handle_whisper_gulch_yogg_saron_whisper,
        ),
    );
    reg.register_spell_script(
        "spell_gen_whisper_to_controller",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_whisper_to_controller),
    );
    let whisper_random_handler =
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_whisper_to_controller_random);
    reg.register_spell_script_with_args(
        "spell_future_you_whisper_to_controller_random",
        whisper_random_handler,
        ScriptArgsLikeCpp::U32(WHISPER_FUTURE_YOU),
    );
    reg.register_spell_script_with_args(
        "spell_wyrmrest_defender_whisper_to_controller_random",
        whisper_random_handler,
        ScriptArgsLikeCpp::U32(WHISPER_DEFENDER),
    );
    reg.register_spell_script_with_args(
        "spell_past_you_whisper_to_controller_random",
        whisper_random_handler,
        ScriptArgsLikeCpp::U32(WHISPER_PAST_YOU),
    );
}

fn register_c1_vehicles_and_misc(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_gen_eject_all_passengers",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterHit], handle_eject_all_passengers),
    );
    reg.register_spell_script(
        "spell_gen_eject_passenger",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_eject_passenger),
    );
    let eject_seat_handler =
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_eject_passenger_with_seat_id);
    reg.register_spell_script_with_args(
        "spell_gen_eject_passenger_1",
        eject_seat_handler,
        ScriptArgsLikeCpp::I32(0),
    );
    reg.register_spell_script_with_args(
        "spell_gen_eject_passenger_3",
        eject_seat_handler,
        ScriptArgsLikeCpp::I32(2),
    );
    reg.register_aura_script(
        "spell_gen_gm_freeze",
        AuraScriptHandlerLikeCpp::new(&[Ah::OnEffectApply, Ah::OnEffectRemove], handle_gm_freeze),
    );
    reg.register_spell_script(
        "spell_gen_stand",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_stand),
    );
    reg.register_aura_script(
        "spell_gen_mixology_bonus",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoEffectCalcAmount], handle_mixology_bonus),
    );
    reg.register_spell_script(
        "spell_gen_landmine_knockback_achievement",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_landmine_knockback_achievement,
        ),
    );
    reg.register_spell_script(
        "spell_gen_clear_debuffs",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_clear_debuffs),
    );
}

/// Exact integer equivalent of C++ `CalculatePct(int32 base, int32 pct)`.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = (i64::from(base) * i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// C++ `roll_chance_i(int chance)`: `chance > irand(0, 99)`.
fn roll_chance_i(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    chance > rand::thread_rng().gen_range(0_i32..100_i32)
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

/// `spell_gen_vendor_bark_trigger` (`spell_generic.cpp:3586-3605`).
fn handle_vendor_bark_trigger(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if ctx.caster.is_creature && ctx.caster.entry == NPC_AMPHITHEATER_VENDOR {
        ctx.state.guid_slot = Some(ctx.caster.guid);
        ctx.state.i32_slots[0] = SAY_AMPHITHEATER_VENDOR;
        ctx.state.i32_slots[1] = i32::try_from(NPC_AMPHITHEATER_VENDOR).unwrap_or(i32::MAX);
        ctx.state.flag_bits |= 1;
    }
}

/// `36444` — Wintergrasp Water (`spell_gen_wg_water`, `spell_generic.cpp:3607-3620`).
fn handle_wg_water(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::CheckCast {
        return;
    }
    let valid_caster_type = (ctx.caster.is_creature || ctx.caster.guid.is_vehicle())
        && !ctx.caster.is_player
        && !ctx.caster.guid.is_empty()
        && (ctx.state.flag_bits & WG_WATER_TYPE_MISMATCH_BIT) == 0;
    if !valid_caster_type {
        ctx.reject_cast(SpellCastResult::DontReport as u8);
    }
}

/// `spell_gen_whisper_gulch_yogg_saron_whisper` (`spell_generic.cpp:3622-3644`).
fn handle_whisper_gulch_yogg_saron_whisper(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    ctx.push_action(aura_cast_simple(
        ctx.owner.guid,
        ObjectGuid::EMPTY,
        SPELL_YOGG_SARON_WHISPER_DUMMY,
        Some(ctx.spell_id),
    ));
}

/// `spell_gen_whisper_to_controller` (`spell_generic.cpp:3646-3664`).
fn handle_whisper_to_controller(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit
        || ctx.effect_index != 0
        || !ctx.caster.is_creature
        || ctx.effect_value <= 0
    {
        return;
    }
    let target_player = ctx
        .target
        .as_ref()
        .filter(|t| t.is_player && !t.guid.is_empty())
        .map(|t| t.guid);
    let controller = ctx
        .original_caster_guid
        .filter(|g| g.is_player() && !g.is_empty())
        .or(target_player);
    let Some(player_guid) = controller else {
        return;
    };
    ctx.state.guid_slot = Some(player_guid);
    ctx.state.i32_slots[0] = ctx.effect_value;
    ctx.state.flag_bits |= 1;
}

/// `50037` / `50287` / `60709` — Whisper to Controller Random
/// (`spell_gen_whisper_to_controller_random`, `spell_generic.cpp:3666-3701`).
fn handle_whisper_to_controller_random(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    if !roll_chance_i(20) {
        return;
    }
    if !ctx.target.as_ref().is_some_and(|t| t.is_creature) {
        return;
    }
    let summoner = if ctx.caster.is_player && !ctx.caster.guid.is_empty() {
        Some(ctx.caster.guid)
    } else {
        ctx.original_caster_guid
            .filter(|g| g.is_player() && !g.is_empty())
    };
    let Some(player_guid) = summoner else {
        return;
    };
    let text_id = ctx.args.as_u32().unwrap_or(0);
    ctx.state.guid_slot = Some(player_guid);
    ctx.state.i32_slots[0] = i32::try_from(text_id).unwrap_or(0);
    ctx.state.flag_bits |= 1;
}

/// `spell_gen_eject_all_passengers` (`spell_generic.cpp:3703-3715`).
fn handle_eject_all_passengers(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterHit {
        return;
    }
    let Some(vehicle_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
        vehicle_guid,
        seat_id: None,
    });
}

/// `spell_gen_eject_passenger` (`spell_generic.cpp:3717-3741`).
fn handle_eject_passenger(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 0
        || ctx.effect_value < 1
    {
        return;
    }
    let Some(vehicle_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Ok(seat_id) = i8::try_from(ctx.effect_value - 1) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
        vehicle_guid,
        seat_id: Some(seat_id),
    });
}

/// `spell_gen_eject_passenger_1` / `spell_gen_eject_passenger_3`
/// (`spell_gen_eject_passenger_with_seatId`, `spell_generic.cpp:3743-3764`).
fn handle_eject_passenger_with_seat_id(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(vehicle_guid) = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
    else {
        return;
    };
    let Some(seat_id) = ctx.args.as_i32().and_then(|v| i8::try_from(v).ok()) else {
        return;
    };
    ctx.push_action(ScriptActionLikeCpp::EjectVehiclePassenger {
        vehicle_guid,
        seat_id: Some(seat_id),
    });
}

/// `9454` — GM Freeze (`spell_gen_gm_freeze`, `spell_generic.cpp:3766-3822`).
fn handle_gm_freeze(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 || !ctx.owner.is_player {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::OnEffectApply => {
            let class_id = ctx.owner.class_id;
            let race_id = i32::from(ctx.owner.race_id);
            let pet_to_dismiss =
                if class_id == Class::Hunter as u8 || class_id == Class::Warlock as u8 {
                    ctx.owner.pet_guid.filter(|g| !g.is_empty())
                } else {
                    None
                };
            ctx.with_runtime_state_mut(|st| {
                st.flag_bits |= GM_FREEZE_ACTIVE_BIT;
                st.i32_slots[0] = FACTION_FRIENDLY;
                st.i32_slots[1] = race_id;
                if let Some(pet_guid) = pet_to_dismiss {
                    st.guid_slots[0] = Some(pet_guid);
                    st.flag_bits |= GM_FREEZE_DISMISSED_PET_BIT;
                }
            });
        }
        AuraHookKindLikeCpp::OnEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `spell_gen_stand` (`spell_generic.cpp:3824-3840`).
fn handle_stand(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.state.i32_slots[0] = UNIT_STAND_STATE_STAND;
    ctx.state.i32_slots[1] = EMOTE_STATE_NONE;
    ctx.state.flag_bits |= 1;
}

fn mixology_bonus_for_spell(spell_id: u32, effect_index: u8, amount: i32) -> i32 {
    if MIXOLOGY_PCT_100.contains(&spell_id) {
        return amount;
    }
    if MIXOLOGY_PCT_80.contains(&spell_id) {
        return calculate_pct_i32(amount, 80);
    }
    if MIXOLOGY_PCT_50.contains(&spell_id) {
        return calculate_pct_i32(amount, 50);
    }
    if let Some(&(_, flat)) = MIXOLOGY_FLAT_BONUSES
        .iter()
        .find(|&&(id, _)| id == spell_id)
    {
        return flat;
    }
    match (spell_id, effect_index) {
        (54_452, 0 | 1) => 13, // SPELL_ADEPTS_ELIXIR
        (54_452, 2) => 8,      // SPELL_ADEPTS_ELIXIR
        (53_751, 0) => 160,    // SPELL_ELIXIR_OF_MIGHTY_FORTITUDE
        (39_625, 0) => 116,    // SPELL_ELIXIR_OF_MAJOR_FORTITUDE
        (39_625, 1) => 6,      // SPELL_ELIXIR_OF_MAJOR_FORTITUDE
        (38_954, 0 | 1) => 40, // SPELL_FEL_STRENGTH_ELIXIR
        (28_518, 0) => 210,    // SPELL_FLASK_OF_FORTIFICATION
        (28_518, 1) => 5,      // SPELL_FLASK_OF_FORTIFICATION
        (17_539, 0 | 1) => 19, // SPELL_GREATER_ARCANE_ELIXIR
        (17_539, 2) => 5,      // SPELL_GREATER_ARCANE_ELIXIR
        (8_212, 0) => 5,       // SPELL_ELIXIR_OF_GIANTH_GROWTH
        _ => 0,
    }
}

/// Mixology flask/elixir bonus (`spell_gen_mixology_bonus`, `spell_generic.cpp:3842-4126`).
fn handle_mixology_bonus(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoEffectCalcAmount || ctx.caster_guid.is_empty() {
        return;
    }
    let caster_snap = if ctx.caster_guid == ctx.owner.guid {
        &ctx.owner
    } else {
        ctx.target.as_ref().unwrap_or(&ctx.owner)
    };
    if !caster_snap.is_player || !caster_snap.has_aura(SPELL_MIXOLOGY) {
        return;
    }
    if let Some(required_recipe) = ctx.args.spell_id()
        && !caster_snap.has_known_spell(required_recipe)
    {
        return;
    }
    let bonus = mixology_bonus_for_spell(ctx.spell_id, ctx.effect_index, ctx.amount);
    ctx.amount = ctx.amount.saturating_add(bonus);
}

/// `spell_gen_landmine_knockback_achievement` (`spell_generic.cpp:4128-4151`).
fn handle_landmine_knockback_achievement(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player, stacks)) = ctx
        .target
        .as_ref()
        .map(|t| (t.guid, t.is_player, t.aura_stacks(ctx.spell_id)))
    else {
        return;
    };
    if !is_player || target_guid.is_empty() || stacks < LANDMINE_REQUIRED_STACKS {
        return;
    }
    ctx.cast_triggered(
        target_guid,
        target_guid,
        SPELL_LANDMINE_KNOCKBACK_ACHIEVEMENT,
    );
}

/// `34098` — Clear All Debuffs (`spell_gen_clear_debuffs`, `spell_generic.cpp:4153-4172`).
fn handle_clear_debuffs(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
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
    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= 1;
    ctx.push_action(ScriptActionLikeCpp::RemoveAurasByDispelMask {
        target: target_guid,
        dispel_mask: ALL_DEBUFF_DISPEL_MASK,
        max_count: CLEAR_DEBUFFS_MAX_COUNT,
    });
}
