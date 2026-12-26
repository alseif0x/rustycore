// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Generic `SpellScript` + `AuraScript` implementations (Shard B1: `spell_generic.cpp`
//! lines 2032–2535, 18 `ScriptName` registrations from `spell_pal_blessing_of_kings`
//! through `spell_gen_obsidian_armor` plus `spell_gen_orc_disguise`, together with
//! `SCRIPT_NAMES_B`, `register_b`, and shared Shard B helpers).

use rand::Rng;
use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
    get_aura_script_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, SpellHookKindLikeCpp, SpellScriptDispatchFnLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// All 60 exact `ScriptName` registrations from Shard 2 of C++
/// `AddSC_generic_spell_scripts()` (`spell_generic.cpp:5420-5481`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_B: &[&str] = &[
    "spell_pal_blessing_of_kings",
    "spell_pal_blessing_of_might",
    "spell_dru_mark_of_the_wild",
    "spell_pri_power_word_fortitude",
    "spell_pri_shadow_protection",
    "spell_gen_interrupt",
    "spell_hexlord_lifebloom",
    "spell_tur_ragepaw_lifebloom",
    "spell_cenarion_scout_lifebloom",
    "spell_twisted_visage_lifebloom",
    "spell_faction_champion_dru_lifebloom",
    "spell_gen_mounted_charge",
    "spell_gen_moss_covered_feet",
    "spell_gen_netherbloom",
    "spell_gen_nightmare_vine",
    "spell_gen_nitrous_boost",
    "spell_gen_obsidian_armor",
    "spell_gen_oracle_wolvar_reputation",
    "spell_gen_orc_disguise",
    "spell_gen_paralytic_poison",
    "spell_gen_prevent_emotes",
    "spell_gen_player_say",
    "spell_item_soul_harvesters_charm",
    "spell_item_commendation_of_kaelthas",
    "spell_item_corpse_tongue_coin",
    "spell_item_corpse_tongue_coin_heroic",
    "spell_item_petrified_twilight_scale",
    "spell_item_petrified_twilight_scale_heroic",
    "spell_gen_proc_charge_drop_only",
    "spell_gen_parachute",
    "spell_gen_pet_summoned",
    "spell_gen_pet_wait",
    "spell_gen_profession_research",
    "spell_gen_pvp_trinket",
    "spell_gen_remove_flight_auras",
    "spell_gen_remove_impairing_auras",
    "spell_gen_restoration",
    "spell_gen_replenishment",
    "spell_gen_running_wild",
    "spell_gen_two_forms",
    "spell_gen_darkflight",
    "spell_gen_remove_on_health_pct",
    "spell_gen_remove_on_full_health",
    "spell_gen_remove_on_full_health_pct",
    "spell_gen_seaforium_blast",
    "spell_gen_spectator_cheer_trigger",
    "spell_gen_spirit_healer_res",
    "spell_gen_summon_tournament_mount",
    "spell_gen_throw_shield",
    "spell_gen_tournament_duel",
    "spell_gen_tournament_pennant",
    "spell_gen_teleporting",
    "spell_gen_trigger_exclude_caster_aura_spell",
    "spell_gen_trigger_exclude_target_aura_spell",
    "spell_pvp_trinket_shared_cd",
    "spell_wotf_shared_cd",
    "spell_gen_turkey_marker",
    "spell_gen_upper_deck_create_foam_sword",
    "spell_gen_vampiric_touch",
    "spell_gen_vehicle_scaling",
];

// C++ `AuraRemoveMode` discriminants (`SpellAuraDefines.h:63-72`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_ENEMY_SPELL: u8 = 4;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

/// `PowerType::Mana` numeric discriminant (`0`).
pub(super) const POWER_MANA_U8: u8 = PowerType::Mana as u8;

// C++ `enum Interrupt` (`spell_generic.cpp:2032-2035`).
const SPELL_GEN_THROW_INTERRUPT: u32 = 32_747;

// C++ `enum GenericLifebloom` (`spell_generic.cpp:2074-2081`).
const SPELL_HEXLORD_MALACRASS_LIFEBLOOM_FINAL_HEAL: u32 = 43_422;
const SPELL_TUR_RAGEPAW_LIFEBLOOM_FINAL_HEAL: u32 = 52_552;
const SPELL_CENARION_SCOUT_LIFEBLOOM_FINAL_HEAL: u32 = 53_692;
const SPELL_TWISTED_VISAGE_LIFEBLOOM_FINAL_HEAL: u32 = 57_763;
const SPELL_FACTION_CHAMPIONS_DRU_LIFEBLOOM_FINAL_HEAL: u32 = 66_094;

// C++ `enum ChargeSpells` (`spell_generic.cpp:2144-2160`).
const SPELL_CHARGE_DAMAGE_8K5: u32 = 62_874;
const SPELL_CHARGE_DAMAGE_20K: u32 = 68_498;
const SPELL_CHARGE_DAMAGE_45K: u32 = 64_591;
const SPELL_CHARGE_CHARGING_EFFECT_8K5: u32 = 63_661;
const SPELL_CHARGE_CHARGING_EFFECT_20K_1: u32 = 68_284;
const SPELL_CHARGE_CHARGING_EFFECT_20K_2: u32 = 68_501;
const SPELL_CHARGE_CHARGING_EFFECT_45K_1: u32 = 62_563;
const SPELL_CHARGE_CHARGING_EFFECT_45K_2: u32 = 66_481;
const SPELL_CHARGE_TRIGGER_FACTION_MOUNTS: u32 = 62_960;
const SPELL_CHARGE_TRIGGER_TRIAL_CHAMPION: u32 = 68_282;
const SPELL_CHARGE_MISS_EFFECT: u32 = 62_977;

/// Defend aura IDs stripped by `spell_gen_mounted_charge` (`spell_generic.cpp:2166,2209`).
const MOUNTED_CHARGE_DEFEND_AURAS: [u32; 4] = [62_552, 62_719, 64_100, 66_482];

// C++ `enum MossCoveredFeet` (`spell_generic.cpp:2266-2269`).
const SPELL_FALL_DOWN: u32 = 6_869;

// C++ `enum Netherbloom` (`spell_generic.cpp:2292-2295`).
const SPELL_NETHERBLOOM_POLLEN_1: u32 = 28_703;
const NETHERBLOOM_POLLEN_COUNT: u32 = 5;

// C++ `enum NightmareVine` (`spell_generic.cpp:2338-2341`).
const SPELL_NIGHTMARE_POLLEN: u32 = 28_721;

/// C++ `spell_gen_nitrous_boost::PeriodicTick` mana cost per tick (`spell_generic.cpp:2376-2377`).
const NITROUS_BOOST_MANA_COST: i32 = 10;

// C++ `enum ObsidianArmor` (`spell_generic.cpp:2388-2396`).
const SPELL_GEN_OBSIDIAN_ARMOR_HOLY: u32 = 27_536;
const SPELL_GEN_OBSIDIAN_ARMOR_FIRE: u32 = 27_533;
const SPELL_GEN_OBSIDIAN_ARMOR_NATURE: u32 = 27_538;
const SPELL_GEN_OBSIDIAN_ARMOR_FROST: u32 = 27_534;
const SPELL_GEN_OBSIDIAN_ARMOR_SHADOW: u32 = 27_535;
const SPELL_GEN_OBSIDIAN_ARMOR_ARCANE: u32 = 27_540;

// C++ `enum OrcDisguiseSpells` (`spell_generic.cpp:2499-2504`).
const SPELL_ORC_DISGUISE_MALE: u32 = 45_760;
const SPELL_ORC_DISGUISE_FEMALE: u32 = 45_762;

/// `SpellCastScriptStateLikeCpp::flag_bits` hint for `spell_gen_increase_stats_buff`
/// indicating `GetHitUnit()->IsInRaidWith(GetCaster())`.
const INCREASE_STATS_BUFF_IN_RAID_FLAG: u32 = 1 << 0;

/// `SpellCastScriptStateLikeCpp::flag_bits` hint for `spell_gen_orc_disguise`
/// indicating `target->GetNativeGender() != GENDER_MALE`.
const ORC_DISGUISE_TARGET_FEMALE_FLAG: u32 = 1 << 0;

const SPELL_SCRIPTS_B1: &[(&str, &[SpellHookKindLikeCpp], SpellScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_mounted_charge",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_mounted_charge,
    ),
    (
        "spell_gen_netherbloom",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_netherbloom,
    ),
    (
        "spell_gen_nightmare_vine",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_nightmare_vine,
    ),
    (
        "spell_gen_orc_disguise",
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_orc_disguise,
    ),
];

const AURA_SCRIPTS_B1: &[(&str, &[AuraHookKindLikeCpp], AuraScriptDispatchFnLikeCpp)] = &[
    (
        "spell_gen_interrupt",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_interrupt,
    ),
    (
        "spell_gen_moss_covered_feet",
        &[AuraHookKindLikeCpp::OnEffectProc],
        handle_moss_covered_feet,
    ),
    (
        "spell_gen_nitrous_boost",
        &[AuraHookKindLikeCpp::OnEffectPeriodic],
        handle_nitrous_boost,
    ),
    (
        "spell_gen_obsidian_armor",
        &[
            AuraHookKindLikeCpp::DoCheckProc,
            AuraHookKindLikeCpp::OnEffectProc,
            AuraHookKindLikeCpp::AfterEffectRemove,
        ],
        handle_obsidian_armor,
    ),
];

/// Register all 60 Generic Shard B `ScriptName` bindings (`generic_b1` + `generic_b2` + `generic_b3`).
pub(crate) fn register_b(reg: &mut SpellScriptRegistryLikeCpp) {
    let stats_buff = SpellScriptHandlerLikeCpp::new(
        &[SpellHookKindLikeCpp::EffectHitTarget],
        handle_increase_stats_buff,
    );
    for name in [
        "spell_pal_blessing_of_kings",
        "spell_pal_blessing_of_might",
        "spell_dru_mark_of_the_wild",
        "spell_pri_power_word_fortitude",
        "spell_pri_shadow_protection",
    ] {
        reg.register_spell_script(name, stats_buff);
    }

    let lifebloom =
        AuraScriptHandlerLikeCpp::new(&[AuraHookKindLikeCpp::AfterEffectRemove], handle_lifebloom);
    for (name, heal_id) in [
        (
            "spell_hexlord_lifebloom",
            SPELL_HEXLORD_MALACRASS_LIFEBLOOM_FINAL_HEAL,
        ),
        (
            "spell_tur_ragepaw_lifebloom",
            SPELL_TUR_RAGEPAW_LIFEBLOOM_FINAL_HEAL,
        ),
        (
            "spell_cenarion_scout_lifebloom",
            SPELL_CENARION_SCOUT_LIFEBLOOM_FINAL_HEAL,
        ),
        (
            "spell_twisted_visage_lifebloom",
            SPELL_TWISTED_VISAGE_LIFEBLOOM_FINAL_HEAL,
        ),
        (
            "spell_faction_champion_dru_lifebloom",
            SPELL_FACTION_CHAMPIONS_DRU_LIFEBLOOM_FINAL_HEAL,
        ),
    ] {
        reg.register_aura_script_with_args(name, lifebloom, ScriptArgsLikeCpp::SpellId(heal_id));
    }

    for &(name, hooks, f) in SPELL_SCRIPTS_B1 {
        reg.register_spell_script(name, SpellScriptHandlerLikeCpp::new(hooks, f));
    }
    for &(name, hooks, f) in AURA_SCRIPTS_B1 {
        reg.register_aura_script(name, AuraScriptHandlerLikeCpp::new(hooks, f));
    }

    super::generic_b2::register_b2(reg);
    super::generic_b3::register_b3(reg);
}

/// Exact integer equivalent of C++ `CalculatePct(uint64 base, int32 pct)`.
pub(super) fn calculate_pct_u64(base: u64, pct: i32) -> u64 {
    if pct <= 0 || base == 0 {
        return 0;
    }
    let scaled = (u128::from(base) * u128::from(pct.unsigned_abs())) / 100;
    u64::try_from(scaled).unwrap_or(u64::MAX)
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

/// C++ `roll_chance_f(float chance)`: `chance > frand(0.0f, 100.0f)`.
fn roll_chance_f(chance: f32) -> bool {
    if chance <= 0.0 {
        return false;
    }
    if chance >= 100.0 {
        return true;
    }
    rand::thread_rng().gen_range(0.0_f32..100.0_f32) < chance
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

/// Emit a `CastSpell` action from a `SpellScript` hook with explicit `triggered_flags` and `bp`.
pub(super) fn emit_spell_cast(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp: [Option<i32>; 3],
) {
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp,
        original_caster: ctx.original_caster_guid,
        triggering_aura_spell_id: None,
        cast_item_guid: ctx.cast_item_guid,
    });
}

/// Exact C++ `GetFirstSchoolInMask(SpellSchoolMask mask)` (`SharedDefines.h:355-365`).
const fn first_school_in_mask(mask: u32) -> u8 {
    let mut school = 0_u8;
    while school < 7 {
        if (mask & (1_u32 << school)) != 0 {
            return school;
        }
        school += 1;
    }
    0
}

/// `spell_gen_increase_stats_buff` (`spell_generic.cpp:2058-2072`).
///
/// Bound via `RegisterSpellScriptWithArgs` to `spell_pal_blessing_of_kings`,
/// `spell_pal_blessing_of_might`, `spell_dru_mark_of_the_wild`,
/// `spell_pri_power_word_fortitude`, and `spell_pri_shadow_protection`.
fn handle_increase_stats_buff(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    let Ok(base_spell) = u32::try_from(ctx.effect_value) else {
        return;
    };
    if base_spell == 0 {
        return;
    }
    let caster = ctx.caster.guid;
    let in_raid_with_caster =
        (ctx.state.flag_bits & INCREASE_STATS_BUFF_IN_RAID_FLAG) != 0 || ctx.target_list.len() > 1;
    if in_raid_with_caster {
        ctx.cast_triggered(caster, caster, base_spell.saturating_add(1));
    } else {
        ctx.cast_triggered(caster, target_guid, base_spell);
    }
}

/// `32748` / `44835` — `spell_gen_interrupt` (`spell_generic.cpp:2039-2056`).
fn handle_interrupt(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let proc_target = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty());
    let Some(target) = proc_target else {
        return;
    };
    let owner = ctx.owner.guid;
    let aura_spell = ctx.spell_id;
    aura_cast_triggered(
        ctx,
        owner,
        target,
        SPELL_GEN_THROW_INTERRUPT,
        None,
        Some(aura_spell),
    );
}

/// `spell_gen_lifebloom` (`spell_generic.cpp:2083-2110`).
///
/// Triggered final heal on `AURA_REMOVE_BY_EXPIRE` or `AURA_REMOVE_BY_ENEMY_SPELL`
/// using the static `ScriptArgsLikeCpp::SpellId` bound per NPC variant.
fn handle_lifebloom(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::AfterEffectRemove || ctx.effect_index != 0 {
        return;
    }
    if !matches!(
        ctx.remove_mode,
        AURA_REMOVE_BY_EXPIRE | AURA_REMOVE_BY_ENEMY_SPELL
    ) {
        return;
    }
    let Some(final_heal_spell) = ctx.args.spell_id() else {
        return;
    };
    let owner = ctx.owner.guid;
    let original_caster = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    let aura_spell = ctx.spell_id;
    aura_cast_triggered(
        ctx,
        owner,
        owner,
        final_heal_spell,
        original_caster,
        Some(aura_spell),
    );
}

/// `spell_gen_mounted_charge` (`spell_generic.cpp:2162-2264`).
///
/// Handles both `HandleChargeEffect` (`EFFECT_0`, `SPELL_EFFECT_CHARGE` for the
/// 5 charging-effect spells) and `HandleScriptEffect` (`EFFECT_0` trigger spells,
/// `EFFECT_1`/`EFFECT_2` Defend layer strip).
fn handle_mounted_charge(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget {
        return;
    }
    let Some((target_guid, target_is_player, defend_aura)) = ctx.target.as_ref().map(|t| {
        let defend = t
            .active_aura_spell_ids
            .iter()
            .copied()
            .find(|id| MOUNTED_CHARGE_DEFEND_AURAS.contains(id));
        (t.guid, t.is_player, defend)
    }) else {
        return;
    };

    match ctx.effect_index {
        0 => {
            if let Some(dmg_spell) = match ctx.spell_id {
                SPELL_CHARGE_CHARGING_EFFECT_8K5 => Some(SPELL_CHARGE_DAMAGE_8K5),
                SPELL_CHARGE_CHARGING_EFFECT_20K_1 | SPELL_CHARGE_CHARGING_EFFECT_20K_2 => {
                    Some(SPELL_CHARGE_DAMAGE_20K)
                }
                SPELL_CHARGE_CHARGING_EFFECT_45K_1 | SPELL_CHARGE_CHARGING_EFFECT_45K_2 => {
                    Some(SPELL_CHARGE_DAMAGE_45K)
                }
                _ => None,
            } {
                let rider_or_caster = ctx
                    .original_caster_guid
                    .filter(|g| !g.is_empty())
                    .unwrap_or(ctx.caster.guid);
                emit_spell_cast(ctx, rider_or_caster, target_guid, dmg_spell, 0, [None; 3]);
                return;
            }

            let mut charge_spell = match ctx.spell_id {
                SPELL_CHARGE_TRIGGER_TRIAL_CHAMPION => SPELL_CHARGE_CHARGING_EFFECT_20K_1,
                SPELL_CHARGE_TRIGGER_FACTION_MOUNTS => SPELL_CHARGE_CHARGING_EFFECT_8K5,
                _ => return,
            };
            if !target_is_player && roll_chance_f(12.5) {
                charge_spell = SPELL_CHARGE_MISS_EFFECT;
            }
            let vehicle_or_caster = ctx
                .caster
                .vehicle_guid
                .filter(|g| !g.is_empty())
                .unwrap_or(ctx.caster.guid);
            emit_spell_cast(
                ctx,
                vehicle_or_caster,
                target_guid,
                charge_spell,
                0,
                [None; 3],
            );
        }
        1 | 2 => {
            let Some(defend_id) = defend_aura else {
                return;
            };
            ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                target: target_guid,
                spell_id: defend_id,
                caster_filter: None,
                delta: -1,
            });
            if let Some(rider) = ctx
                .state
                .guid_slot
                .filter(|g| !g.is_empty() && *g != target_guid)
            {
                ctx.push_action(ScriptActionLikeCpp::ModAuraStack {
                    target: rider,
                    spell_id: defend_id,
                    caster_filter: None,
                    delta: -1,
                });
            }
        }
        _ => {}
    }
}

/// `6870` / `31399` — `spell_gen_moss_covered_feet` (`spell_generic.cpp:2273-2290`).
fn handle_moss_covered_feet(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectProc || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_default_action();
    let action_target = ctx
        .target
        .as_ref()
        .map(|t| t.guid)
        .filter(|g| !g.is_empty())
        .unwrap_or(ctx.owner.guid);
    let aura_spell = ctx.spell_id;
    aura_cast_triggered(
        ctx,
        action_target,
        ObjectGuid::EMPTY,
        SPELL_FALL_DOWN,
        None,
        Some(aura_spell),
    );
}

/// `28702` — `spell_gen_netherbloom` (`spell_generic.cpp:2298-2336`).
fn handle_netherbloom(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some((target_guid, already_has_pollen)) = ctx.target.as_ref().map(|t| {
        let has_any = (0..NETHERBLOOM_POLLEN_COUNT)
            .any(|offset| t.has_aura(SPELL_NETHERBLOOM_POLLEN_1 + offset));
        (t.guid, has_any)
    }) else {
        return;
    };
    if roll_chance_i(75) || already_has_pollen {
        return;
    }
    let offset = rand::thread_rng().gen_range(0_u32..NETHERBLOOM_POLLEN_COUNT);
    ctx.cast_triggered(
        target_guid,
        target_guid,
        SPELL_NETHERBLOOM_POLLEN_1 + offset,
    );
}

/// `28720` — `spell_gen_nightmare_vine` (`spell_generic.cpp:2344-2367`).
fn handle_nightmare_vine(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx.target.as_ref().map(|t| t.guid) else {
        return;
    };
    if roll_chance_i(25) {
        ctx.cast_triggered(target_guid, target_guid, SPELL_NIGHTMARE_POLLEN);
    }
}

/// `27746` — `spell_gen_nitrous_boost` (`spell_generic.cpp:2370-2386`).
fn handle_nitrous_boost(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    if hook != AuraHookKindLikeCpp::OnEffectPeriodic || ctx.effect_index != 1 {
        return;
    }
    ctx.prevent_default_action();
    let owner = ctx.owner.guid;
    if !ctx.caster_guid.is_empty()
        && ctx.owner.power_type == POWER_MANA_U8
        && ctx.owner.power >= NITROUS_BOOST_MANA_COST
    {
        ctx.push_action(ScriptActionLikeCpp::ModifyPower {
            target: owner,
            power_type: POWER_MANA_U8,
            delta: -NITROUS_BOOST_MANA_COST,
        });
    } else {
        ctx.push_action(ScriptActionLikeCpp::RemoveAura {
            target: owner,
            spell_id: ctx.spell_id,
            caster_filter: (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid),
            remove_mode: AURA_REMOVE_BY_DEFAULT,
        });
    }
}

fn resolve_obsidian_armor_school_mask(ctx: &AuraScriptCtxLikeCpp) -> u32 {
    if let Some(st) = get_aura_script_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid)
        && let Ok(mask) = u32::try_from(st.i32_slots[0])
        && mask != 0
    {
        return mask;
    }
    u32::try_from(ctx.amount).unwrap_or(0)
}

/// `27539` — `spell_gen_obsidian_armor` (`spell_generic.cpp:2399-2461`).
///
/// Reads proc `SpellSchoolMask` from runtime state `i32_slots[0]` (or `ctx.amount`
/// fallback), rejects `SPELL_SCHOOL_NORMAL`, and casts the matching elemental armor
/// buff on the aura owner.
fn handle_obsidian_armor(ctx: &mut AuraScriptCtxLikeCpp, hook: AuraHookKindLikeCpp) {
    match hook {
        AuraHookKindLikeCpp::DoCheckProc => {
            if ctx.proc_spell_id == 0 {
                ctx.allow_proc = false;
                return;
            }
            let mask = resolve_obsidian_armor_school_mask(ctx);
            if first_school_in_mask(mask) == 0 {
                ctx.allow_proc = false;
            }
        }
        AuraHookKindLikeCpp::OnEffectProc => {
            if ctx.effect_index != 0 {
                return;
            }
            ctx.prevent_default_action();
            let mask = resolve_obsidian_armor_school_mask(ctx);
            let spell_id = match first_school_in_mask(mask) {
                1 => SPELL_GEN_OBSIDIAN_ARMOR_HOLY,
                2 => SPELL_GEN_OBSIDIAN_ARMOR_FIRE,
                3 => SPELL_GEN_OBSIDIAN_ARMOR_NATURE,
                4 => SPELL_GEN_OBSIDIAN_ARMOR_FROST,
                5 => SPELL_GEN_OBSIDIAN_ARMOR_SHADOW,
                6 => SPELL_GEN_OBSIDIAN_ARMOR_ARCANE,
                _ => return,
            };
            let owner = ctx.owner.guid;
            let aura_spell = ctx.spell_id;
            aura_cast_triggered(ctx, owner, owner, spell_id, None, Some(aura_spell));
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            cleanup_aura_state_like_cpp(ctx.owner.guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `45759` — `spell_gen_orc_disguise` (`spell_generic.cpp:2506-2535`).
fn handle_orc_disguise(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, is_player)) = ctx.target.as_ref().map(|t| (t.guid, t.is_player)) else {
        return;
    };
    if !is_player {
        return;
    }
    let disguise_spell = if (ctx.state.flag_bits & ORC_DISGUISE_TARGET_FEMALE_FLAG) != 0 {
        SPELL_ORC_DISGUISE_FEMALE
    } else {
        SPELL_ORC_DISGUISE_MALE
    };
    let caster = ctx.caster.guid;
    ctx.cast_triggered(caster, target_guid, disguise_spell);
}
