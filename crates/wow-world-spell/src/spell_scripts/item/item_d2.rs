// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Item `SpellScript` + `AuraScript` implementations (Shard D2:
//! `spell_item.cpp` lines 4068–4409, 9 `ScriptName` registrations from
//! `spell_item_mad_alchemists_potion` through `spell_item_lightblood_elixir`).

use rand::Rng;
use wow_constants::{Class, PowerType};
use wow_core::ObjectGuid;
use wow_data::spell::{PROC_HIT_DISPEL_LIKE_CPP, aura_types};

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

use super::item_d1::{
    AURA_REMOVE_BY_DEFAULT, AURA_REMOVE_BY_EXPIRE, aura_cast_simple, aura_cast_with_bp0,
    resolve_aura_trigger_spell, roll_chance_i,
};

// C++ `PROC_HIT_INTERRUPT` (`SpellMgr.h:284`).
pub(super) const PROC_HIT_INTERRUPT_LIKE_CPP: u32 = 0x0000_1000;

// C++ `CreatureType::CREATURE_TYPE_DEMON` (`SharedDefines.h:4576`).
const CREATURE_TYPE_DEMON: i32 = 3;

// C++ `enum Eggnog` (`spell_item.cpp:4175-4179`).
const SPELL_EGG_NOG_REINDEER: u32 = 21_936;
const SPELL_EGG_NOG_SNOWMAN: u32 = 21_980;

// C++ `spell_item_mad_alchemists_potion` (`45051`) candidate pool (`spell_item.cpp:4073-4101`).
const MAD_ALCHEMIST_BASE_ELIXIRS: [u32; 18] = [
    // Battle Elixirs
    33_720, // Onslaught Elixir
    54_452, // Adept's Elixir
    33_726, // Elixir of Mastery
    28_490, // Elixir of Major Strength
    28_491, // Elixir of Healing Power
    28_493, // Elixir of Major Frost Power
    54_494, // Elixir of Major Agility
    28_501, // Elixir of Major Firepower
    28_503, // Elixir of Major Shadow Power
    38_954, // Fel Strength Elixir
    // Guardian Elixirs
    39_625, // Elixir of Major Fortitude
    39_626, // Earthen Elixir
    39_627, // Elixir of Draenic Wisdom
    39_628, // Elixir of Ironskin
    28_502, // Elixir of Major Defense
    28_514, // Elixir of Empowerment
    // Other (neither Battle nor Guardian group)
    28_489, // Elixir of Camouflage
    28_496, // Elixir of the Searching Eye
];
const SPELL_ELIXIR_OF_MAJOR_MAGEBLOOD: u32 = 28_509;

// Complete Classic/TBC/WotLK `SPELL_GROUP_ELIXIR_BATTLE` (group 1) membership.
const SPELL_GROUP_ELIXIR_BATTLE_IDS: &[u32] = &[
    2_367, 2_374, 3_160, 3_164, 7_844, 8_212, 10_667, 10_669, 11_328, 11_334, 11_390, 11_405,
    11_406, 11_474, 16_322, 16_323, 16_329, 17_038, 17_537, 17_538, 17_539, 17_626, 17_627, 17_628,
    17_629, 21_920, 26_276, 28_490, 28_491, 28_493, 28_497, 28_501, 28_503, 28_518, 28_519, 28_520,
    28_521, 28_540, 33_053, 33_720, 33_721, 33_726, 38_954, 40_567, 40_568, 40_572, 40_573, 40_575,
    40_576, 41_608, 41_609, 41_610, 41_611, 42_735, 45_373, 46_837, 46_839, 53_746, 53_748, 53_749,
    53_752, 53_755, 53_758, 53_760, 54_212, 54_452, 54_494, 60_340, 60_341, 60_344, 60_345, 60_346,
    62_380, 63_729, 67_016, 67_017, 67_018,
];

// Complete Classic/TBC/WotLK `SPELL_GROUP_ELIXIR_GUARDIAN` (group 2) membership.
const SPELL_GROUP_ELIXIR_GUARDIAN_IDS: &[u32] = &[
    673, 2_378, 2_380, 3_166, 3_219, 3_220, 3_222, 3_223, 3_593, 10_668, 10_692, 10_693, 11_319,
    11_348, 11_349, 11_371, 11_396, 15_231, 15_233, 16_321, 16_325, 16_326, 16_327, 17_535, 17_626,
    17_627, 17_628, 17_629, 24_361, 24_363, 24_382, 24_383, 24_417, 27_652, 27_653, 28_502, 28_509,
    28_514, 28_518, 28_519, 28_520, 28_521, 28_540, 29_348, 39_625, 39_626, 39_627, 39_628, 40_567,
    40_568, 40_572, 40_573, 40_575, 40_576, 41_608, 41_609, 41_610, 41_611, 42_735, 46_837, 46_839,
    53_747, 53_751, 53_752, 53_755, 53_758, 53_760, 53_763, 53_764, 54_212, 60_343, 60_347, 62_380,
    67_016, 67_017, 67_018,
];

// C++ `spell_item_crazy_alchemists_potion` (`53750`) candidate pool (`spell_item.cpp:4142-4163`).
const CRAZY_ALCHEMIST_BASE_POTIONS: [u32; 11] = [
    43_185, // Runic Healing Potion
    53_750, // Crazy Alchemist's Potion
    53_761, // Powerful Rejuvenation Potion
    53_762, // Indestructible Potion
    53_908, // Potion of Speed
    53_909, // Potion of Wild Magic
    53_910, // Mighty Arcane Protection Potion
    53_911, // Mighty Fire Protection Potion
    53_913, // Mighty Frost Protection Potion
    53_914, // Mighty Nature Protection Potion
    53_915, // Mighty Shadow Protection Potion
];
const SPELL_POTION_OF_NIGHTMARES: u32 = 53_753;
const SPELL_RUNIC_MANA_POTION: u32 = 43_186;

// C++ `enum SephuzsSecret` (`spell_item.cpp:4201-4204`) + verified `208051` buff (`208052`).
const SPELL_SEPHUZS_SECRET_BASE: u32 = 208_051;
const SPELL_SEPHUZS_SECRET_BUFF: u32 = 208_052;
const SPELL_SEPHUZS_SECRET_COOLDOWN: u32 = 226_262;
const MIN_TRIGGER_SPELL_AMOUNT: u32 = 500;

// C++ `enum AmalgamsSeventhSpine` (`spell_item.cpp:4258-4267`) + `ChrSpecialization` (`DBCEnums.h`).
const SPELL_AMALGAMS_SEVENTH_SPINE: u32 = 215_266;
const SPELL_FRAGILE_ECHOES_MONK: u32 = 225_281;
const SPELL_FRAGILE_ECHOES_SHAMAN: u32 = 225_292;
const SPELL_FRAGILE_ECHOES_PRIEST_DISCIPLINE: u32 = 225_294;
const SPELL_FRAGILE_ECHOES_PALADIN: u32 = 225_297;
const SPELL_FRAGILE_ECHOES_DRUID: u32 = 225_298;
const SPELL_FRAGILE_ECHOES_PRIEST_HOLY: u32 = 225_366;
const SPELL_FRAGILE_ECHO_ENERGIZE: u32 = 215_270;
const AMALGAMS_HEARTBEAT_PERIOD_MS: u32 = 5_000;

const CLASS_PALADIN: u8 = Class::Paladin as u8;
const CLASS_PRIEST: u8 = Class::Priest as u8;
const CLASS_SHAMAN: u8 = Class::Shaman as u8;
const CLASS_MONK: u8 = Class::Monk as u8;
const CLASS_DRUID: u8 = Class::Druid as u8;

const SPEC_PALADIN_HOLY: u32 = 65;
const SPEC_DRUID_RESTORATION: u32 = 105;
const SPEC_PRIEST_DISCIPLINE: u32 = 256;
const SPEC_PRIEST_HOLY: u32 = 257;
const SPEC_SHAMAN_RESTORATION: u32 = 264;
const SPEC_MONK_MISTWEAVER: u32 = 270;

const PASSIVE_DRUID_RESTORATION: u32 = 137_012;
const PASSIVE_MONK_MISTWEAVER: u32 = 137_024;
const PASSIVE_PRIEST_DISCIPLINE: u32 = 137_030;
const PASSIVE_PRIEST_HOLY: u32 = 137_031;
const PASSIVE_PALADIN_HOLY: u32 = 137_033;
const PASSIVE_SHAMAN_RESTORATION: u32 = 137_041;

/// Register all 9 Item Shard D2 `ScriptName` bindings into `reg`.
pub(super) fn register_d2(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_item_mad_alchemists_potion",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_mad_alchemists_potion),
    );
    reg.register_spell_script(
        "spell_item_crazy_alchemists_potion",
        SpellScriptHandlerLikeCpp::new(&[Sh::AfterCast], handle_crazy_alchemists_potion),
    );
    reg.register_spell_script(
        "spell_item_eggnog",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_eggnog),
    );
    reg.register_aura_script(
        "spell_item_sephuzs_secret",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoCheckEffectProc, Ah::OnEffectProc],
            handle_sephuzs_secret,
        ),
    );
    reg.register_aura_script(
        "spell_item_amalgams_seventh_spine",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::DoEffectCalcPeriodic, Ah::OnEffectPeriodic],
            handle_amalgams_seventh_spine,
        ),
    );
    reg.register_aura_script(
        "spell_item_amalgams_seventh_spine_mana_restore",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectRemove],
            handle_amalgams_seventh_spine_mana_restore,
        ),
    );
    let demon_check_handler =
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckEffectProc], handle_proc_target_is_demon);
    reg.register_aura_script("spell_item_set_march_of_the_legion", demon_check_handler);
    reg.register_aura_script(
        "spell_item_seal_of_darkshire_nobility",
        AuraScriptHandlerLikeCpp::new(&[Ah::DoCheckProc], handle_seal_of_darkshire_nobility),
    );
    reg.register_aura_script("spell_item_lightblood_elixir", demon_check_handler);
}

/// True iff `aura_type` matches any of the 8 C++ crowd-control `AuraType`s
/// checked by `spell_item_sephuzs_secret` and `spell_item_infurious_crafted_gear_mettle`.
const fn is_crowd_control_aura_type(aura_type: i32) -> bool {
    matches!(
        aura_type,
        aura_types::SPELL_AURA_MOD_CONFUSE
            | aura_types::SPELL_AURA_MOD_FEAR
            | aura_types::SPELL_AURA_MOD_STUN
            | aura_types::SPELL_AURA_MOD_PACIFY
            | aura_types::SPELL_AURA_MOD_ROOT
            | aura_types::SPELL_AURA_MOD_SILENCE
            | aura_types::SPELL_AURA_MOD_PACIFY_SILENCE
            | aura_types::SPELL_AURA_MOD_ROOT_2
    )
}

/// Core WoW crowd-control spell IDs carrying one of the 8 C++ CC `AuraType`s.
const fn is_crowd_control_spell_id(spell_id: u32) -> bool {
    matches!(
        spell_id,
        // Confuse / Incapacitate / Polymorph / Blind / Sap / Freezing Trap / Repentance
        118 | 1_776 | 2_094 | 3_355 | 6_770 | 19_503 | 20_066 | 31_661 | 51_514 | 115_078
            // Fear
            | 5_246 | 5_484 | 5_782 | 8_122 | 10_326 | 118_699
            // Stun
            | 408 | 853 | 1_833 | 5_211 | 20_549 | 24_394 | 30_283 | 44_572 | 46_968 | 89_766
            | 107_570 | 108_194 | 118_905 | 119_381 | 132_168 | 163_505 | 221_562
            // Pacify / Cyclone / Banish
            | 710 | 33_786
            // Root
            | 122 | 339 | 19_386 | 33_395 | 64_695 | 102_359
            // Silence / PacifySilence
            | 1_330 | 15_487 | 28_730 | 47_476 | 78_675
    )
}

/// Shared C++ crowd-control check for `spell_item_sephuzs_secret` and
/// `spell_item_infurious_crafted_gear_mettle`.
pub(super) const fn is_crowd_control_proc(proc_spell_id: u32, aura_type_hint: i32) -> bool {
    proc_spell_id != 0
        && (is_crowd_control_aura_type(aura_type_hint) || is_crowd_control_spell_id(proc_spell_id))
}

/// Known Demon creature entries and Metamorphosis auras when creature type is not passed directly.
fn is_demon_unit(target: &UnitScriptSnapshotLikeCpp) -> bool {
    const METAMORPHOSIS_AURAS: [u32; 5] = [47_241, 59_672, 103_958, 187_827, 191_427];
    if METAMORPHOSIS_AURAS.iter().any(|&id| target.has_aura(id)) {
        return true;
    }
    target.is_creature
        && matches!(
            target.entry,
            89 | 416
                | 417
                | 1_860
                | 1_863
                | 11_859
                | 17_252
                | 17_711
                | 17_968
                | 18_708
                | 19_044
                | 22_917
                | 24_882
                | 24_892
                | 25_315
                | 34_780
                | 95_406
                | 95_407
                | 95_408
        )
}

/// `45051` — Mad Alchemist's Potion (`spell_item_mad_alchemists_potion`,
/// `spell_item.cpp:4068-4135`).
fn handle_mad_alchemists_potion(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast || ctx.caster.guid.is_empty() {
        return;
    }
    let has_mana = ctx.caster.power_type == PowerType::Mana as u8;
    let pool_len = MAD_ALCHEMIST_BASE_ELIXIRS.len() + usize::from(has_mana);
    let idx = rand::thread_rng().gen_range(0..pool_len);
    let chosen_elixir = if idx < MAD_ALCHEMIST_BASE_ELIXIRS.len() {
        MAD_ALCHEMIST_BASE_ELIXIRS[idx]
    } else {
        SPELL_ELIXIR_OF_MAJOR_MAGEBLOOD
    };

    let chosen_group = if SPELL_GROUP_ELIXIR_GUARDIAN_IDS.contains(&chosen_elixir) {
        Some(SPELL_GROUP_ELIXIR_GUARDIAN_IDS)
    } else if SPELL_GROUP_ELIXIR_BATTLE_IDS.contains(&chosen_elixir) {
        Some(SPELL_GROUP_ELIXIR_BATTLE_IDS)
    } else {
        None
    };

    if let Some(group_ids) = chosen_group {
        let blocked = ctx
            .caster
            .active_aura_spell_ids
            .iter()
            .any(|&sid| sid != chosen_elixir && group_ids.contains(&sid));
        if blocked {
            return;
        }
    }

    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, chosen_elixir);
}

/// `53750` — Crazy Alchemist's Potion (`spell_item_crazy_alchemists_potion`,
/// `spell_item.cpp:4137-4173`).
fn handle_crazy_alchemists_potion(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::AfterCast || ctx.caster.guid.is_empty() {
        return;
    }
    let mut extras = [0_u32; 2];
    let mut extra_count = 0usize;
    if !ctx.caster.is_in_combat {
        extras[extra_count] = SPELL_POTION_OF_NIGHTMARES;
        extra_count += 1;
    }
    if ctx.caster.power_type == PowerType::Mana as u8 {
        extras[extra_count] = SPELL_RUNIC_MANA_POTION;
        extra_count += 1;
    }
    let pool_len = CRAZY_ALCHEMIST_BASE_POTIONS.len() + extra_count;
    let idx = rand::thread_rng().gen_range(0..pool_len);
    let chosen_potion = if idx < CRAZY_ALCHEMIST_BASE_POTIONS.len() {
        CRAZY_ALCHEMIST_BASE_POTIONS[idx]
    } else {
        extras[idx - CRAZY_ALCHEMIST_BASE_POTIONS.len()]
    };

    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, caster_guid, chosen_potion);
}

/// `21149` — Egg Nog (`spell_item_eggnog`, `spell_item.cpp:4175-4199`).
fn handle_eggnog(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget
        || ctx.effect_index != 2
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
    if !roll_chance_i(40) {
        return;
    }
    let spell_id = if roll_chance_i(50) {
        SPELL_EGG_NOG_REINDEER
    } else {
        SPELL_EGG_NOG_SNOWMAN
    };
    let caster_guid = ctx.caster.guid;
    ctx.cast_triggered(caster_guid, target_guid, spell_id);
}

/// `208051`, `234867`, `236763` — Sephuz's Secret (`spell_item_sephuzs_secret`,
/// `spell_item.cpp:4201-4256`).
fn handle_sephuzs_secret(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoCheckEffectProc => {
            if ctx.owner.has_aura(SPELL_SEPHUZS_SECRET_COOLDOWN) {
                ctx.allow_proc = false;
                return;
            }
            if (ctx.proc_hit_mask & (PROC_HIT_INTERRUPT_LIKE_CPP | PROC_HIT_DISPEL_LIKE_CPP)) != 0 {
                ctx.allow_proc = true;
                return;
            }
            ctx.allow_proc = is_crowd_control_proc(ctx.proc_spell_id, ctx.amount);
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.owner.guid.is_empty() {
                return;
            }
            ctx.prevent_default_action();
            let owner_guid = ctx.owner.guid;
            let spell_id = ctx.spell_id;
            let proc_target = ctx
                .target
                .as_ref()
                .map(|t| t.guid)
                .filter(|g| !g.is_empty())
                .unwrap_or(owner_guid);
            let default_buff =
                (spell_id == SPELL_SEPHUZS_SECRET_BASE).then_some(SPELL_SEPHUZS_SECRET_BUFF);
            let trigger_spell =
                resolve_aura_trigger_spell(ctx, false, MIN_TRIGGER_SPELL_AMOUNT, default_buff);

            ctx.push_action(aura_cast_simple(
                owner_guid,
                owner_guid,
                SPELL_SEPHUZS_SECRET_COOLDOWN,
                None,
            ));
            if let Some(trigger_spell) = trigger_spell {
                ctx.push_action(aura_cast_simple(
                    owner_guid,
                    proc_target,
                    trigger_spell,
                    Some(spell_id),
                ));
            }
        }
        _ => {}
    }
}

fn resolve_player_primary_spec(ctx: &AuraScriptCtxLikeCpp) -> u32 {
    if let Some(st) = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
        && let Ok(spec) = u32::try_from(st.i32_slots[1])
        && spec > 0
    {
        return spec;
    }
    for (passive, spec) in [
        (PASSIVE_MONK_MISTWEAVER, SPEC_MONK_MISTWEAVER),
        (PASSIVE_SHAMAN_RESTORATION, SPEC_SHAMAN_RESTORATION),
        (PASSIVE_PRIEST_DISCIPLINE, SPEC_PRIEST_DISCIPLINE),
        (PASSIVE_PRIEST_HOLY, SPEC_PRIEST_HOLY),
        (PASSIVE_PALADIN_HOLY, SPEC_PALADIN_HOLY),
        (PASSIVE_DRUID_RESTORATION, SPEC_DRUID_RESTORATION),
    ] {
        if ctx.owner.has_aura(passive) || ctx.owner.has_known_spell(passive) {
            return spec;
        }
    }
    let Ok(amount_u32) = u32::try_from(ctx.amount) else {
        return 0;
    };
    if matches!(
        amount_u32,
        SPEC_PALADIN_HOLY
            | SPEC_DRUID_RESTORATION
            | SPEC_PRIEST_DISCIPLINE
            | SPEC_PRIEST_HOLY
            | SPEC_SHAMAN_RESTORATION
            | SPEC_MONK_MISTWEAVER
    ) {
        amount_u32
    } else {
        0
    }
}

fn update_fragile_echoes_spec_aura(
    ctx: &mut AuraScriptCtxLikeCpp,
    current_spec: u32,
    expected_spec: u32,
    aura_spell: u32,
) {
    let owner_guid = ctx.owner.guid;
    if current_spec == expected_spec {
        if !ctx.owner.has_aura(aura_spell) {
            let spell_id = ctx.spell_id;
            ctx.push_action(aura_cast_simple(
                owner_guid,
                owner_guid,
                aura_spell,
                Some(spell_id),
            ));
        }
    } else {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner_guid,
            spell_id: aura_spell,
            caster_filter: None,
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

/// `215266` — Fragile Echoes (`spell_item_amalgams_seventh_spine`,
/// `spell_item.cpp:4258-4334`).
fn handle_amalgams_seventh_spine(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if ctx.effect_index != 0 {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::DoEffectCalcPeriodic => {
            ctx.is_periodic = true;
            ctx.amplitude_ms = AMALGAMS_HEARTBEAT_PERIOD_MS;
        }
        AuraHookKindLikeCpp::OnEffectPeriodic => {
            ctx.prevent_default_action();
            if !ctx.owner.is_player || ctx.owner.guid.is_empty() {
                return;
            }
            let current_spec = resolve_player_primary_spec(ctx);
            match ctx.owner.class_id {
                CLASS_MONK => update_fragile_echoes_spec_aura(
                    ctx,
                    current_spec,
                    SPEC_MONK_MISTWEAVER,
                    SPELL_FRAGILE_ECHOES_MONK,
                ),
                CLASS_SHAMAN => update_fragile_echoes_spec_aura(
                    ctx,
                    current_spec,
                    SPEC_SHAMAN_RESTORATION,
                    SPELL_FRAGILE_ECHOES_SHAMAN,
                ),
                CLASS_PRIEST => {
                    update_fragile_echoes_spec_aura(
                        ctx,
                        current_spec,
                        SPEC_PRIEST_DISCIPLINE,
                        SPELL_FRAGILE_ECHOES_PRIEST_DISCIPLINE,
                    );
                    update_fragile_echoes_spec_aura(
                        ctx,
                        current_spec,
                        SPEC_PRIEST_HOLY,
                        SPELL_FRAGILE_ECHOES_PRIEST_HOLY,
                    );
                }
                CLASS_PALADIN => update_fragile_echoes_spec_aura(
                    ctx,
                    current_spec,
                    SPEC_PALADIN_HOLY,
                    SPELL_FRAGILE_ECHOES_PALADIN,
                ),
                CLASS_DRUID => update_fragile_echoes_spec_aura(
                    ctx,
                    current_spec,
                    SPEC_DRUID_RESTORATION,
                    SPELL_FRAGILE_ECHOES_DRUID,
                ),
                _ => {}
            }
        }
        _ => {}
    }
}

/// `215267` — Fragile Echo (`spell_item_amalgams_seventh_spine_mana_restore`,
/// `spell_item.cpp:4336-4361`).
fn handle_amalgams_seventh_spine_mana_restore(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove
        || ctx.effect_index != 1
        || ctx.remove_mode != AURA_REMOVE_BY_EXPIRE
        || ctx.caster_guid.is_empty()
    {
        return;
    }
    let caster_guid = ctx.caster_guid;
    let trinket_spell = ctx
        .args
        .spell_id()
        .or_else(|| (ctx.proc_spell_id > 0).then_some(ctx.proc_spell_id))
        .unwrap_or(SPELL_AMALGAMS_SEVENTH_SPINE);

    let trinket_state = get_aura_script_state_like_cpp(caster_guid, trinket_spell, caster_guid)
        .or_else(|| get_aura_script_state_like_cpp(caster_guid, trinket_spell, ObjectGuid::EMPTY));

    let caster_has_trinket = if caster_guid == ctx.owner.guid {
        ctx.owner.has_aura(trinket_spell)
    } else if let Some(caster_snap) = ctx.target.as_ref().filter(|t| t.guid == caster_guid) {
        caster_snap.has_aura(trinket_spell)
    } else {
        trinket_state.is_some()
    };
    if !caster_has_trinket {
        return;
    }

    let bp0 = trinket_state
        .map(|st| st.i32_slots[0])
        .filter(|&v| v > 0)
        .unwrap_or(ctx.amount);
    let spell_id = ctx.spell_id;
    ctx.push_action(aura_cast_with_bp0(
        caster_guid,
        caster_guid,
        SPELL_FRAGILE_ECHO_ENERGIZE,
        bp0,
        Some(spell_id),
    ));
}

/// `228445` — March of the Legion (`spell_item_set_march_of_the_legion`) and
/// `247625` — Lightblood Elixir (`spell_item_lightblood_elixir`,
/// `spell_item.cpp:4363-4409`).
fn handle_proc_target_is_demon(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckEffectProc || ctx.effect_index != 0 {
        return;
    }
    let has_target = ctx.target.as_ref().is_some_and(|t| !t.guid.is_empty());
    if !has_target {
        ctx.allow_proc = false;
        return;
    }
    if ctx.amount > 0 {
        ctx.allow_proc = ctx.amount == CREATURE_TYPE_DEMON;
        return;
    }
    if let Some(st) = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
        && st.i32_slots[0] > 0
    {
        ctx.allow_proc = st.i32_slots[0] == CREATURE_TYPE_DEMON;
        return;
    }
    let is_demon = ctx.target.as_ref().is_some_and(is_demon_unit);
    ctx.allow_proc = is_demon;
}

/// `234113` — Arrogance (`spell_item_seal_of_darkshire_nobility`,
/// `spell_item.cpp:4377-4395`).
fn handle_seal_of_darkshire_nobility(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::DoCheckProc {
        return;
    }
    let cooldown_aura = resolve_aura_trigger_spell(ctx, false, 1, None);
    let allow = ctx
        .target
        .as_ref()
        .filter(|t| !t.guid.is_empty())
        .is_some_and(|target| cooldown_aura.is_none_or(|cd_spell| !target.has_aura(cd_spell)));
    ctx.allow_proc = allow;
}
