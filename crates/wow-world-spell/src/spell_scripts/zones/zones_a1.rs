// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zone `SpellScript` + `AuraScript` implementations (Shard A1 of A1..A3):
//! the `7` non-Silverpine Eastern Kingdoms scripts (`zone_blasted_lands.cpp`,
//! `zone_dun_morogh_area_coldridge_valley.cpp`, `zone_eastern_plaguelands.cpp`,
//! `zone_elwynn_forest.cpp`, `zone_undercity.cpp`), `SCRIPT_NAMES_A` (`33`
//! exact names across Eastern Kingdoms and Kalimdor), `register_a`, and shared
//! Shard-A helpers.

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, cleanup_aura_state_like_cpp,
};
use crate::spell_scripts::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptActionLikeCpp, SpellHookKindLikeCpp,
    SpellScriptHandlerLikeCpp,
};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

// Shared `SpellCastScriptStateLikeCpp::flag_bits` markers across Shard A.
pub(super) const ZONE_STATE_DESPAWN_BIT: u32 = 1 << 1;
pub(super) const ZONE_STATE_CREATURE_TALK_BIT: u32 = 1 << 2;

// `zone_blasted_lands.cpp:27-31` — Quest 3628: You Are Rakh'likh, Demon.
const SPELL_TELEPORT_SINGLE: u32 = 12_885;
const SPELL_TELEPORT_SINGLE_IN_GROUP: u32 = 13_142;
const RAZELIKH_PARTY_RANGE: f32 = 20.0_f32;
const RAZELIKH_IN_GROUP_BIT: u32 = 1 << 0;

// `zone_dun_morogh_area_coldridge_valley.cpp:431-457` — Low Health (`76143`).
const LOW_HEALTH_PCT: u128 = 10;
const DISABLE_HEALTH_REGEN_BIT: u32 = 1 << 0;

// `zone_eastern_plaguelands.cpp:26-30` — Quest 5206: Marauders of Darrowshire.
const SPELL_CREATE_RESONATING_SKULL: u32 = 17_269;
const SPELL_CREATE_BONE_DUST: u32 = 17_270;

// `zone_elwynn_forest.cpp:307-308` — Vanessa VanCleef Human Heritage Stealth.
const DISPLAY_VANESSA_INVISIBLE: i32 = 71_887;
const DISPLAY_VANESSA_VISIBLE: i32 = 110_980;
const VANESSA_DISPLAY_SET_BIT: u32 = 1 << 0;

// `zone_undercity.cpp:325-329` — Quest 1846: Dragonmaw Shinbones.
const SPELL_BENDING_SHINBONE1: u32 = 8_854;
const SPELL_BENDING_SHINBONE2: u32 = 8_855;

/// All `33` exact `ScriptName` registrations from Shard A of zone scripts
/// (`19` Eastern Kingdoms + `14` Kalimdor).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES_A: &[&str] = &[
    // `EasternKingdoms/zone_blasted_lands.cpp` (1)
    "spell_razelikh_teleport_group",
    // `EasternKingdoms/zone_dun_morogh_area_coldridge_valley.cpp` (3)
    "spell_a_trip_to_ironforge_quest_complete",
    "spell_follow_that_gyrocopter_quest_start",
    "spell_low_health",
    // `EasternKingdoms/zone_eastern_plaguelands.cpp` (1)
    "spell_eastern_plaguelands_test_fetid_skull",
    // `EasternKingdoms/zone_elwynn_forest.cpp` (1)
    "spell_stealth_vanessa_human_heritage",
    // `EasternKingdoms/zone_silverpine_forest.cpp` (12)
    "spell_silverpine_magical_chains_hauler",
    "spell_silverpine_raise_forsaken_83173",
    "spell_silverpine_forsaken_trooper_masterscript_high_command",
    "spell_silverpine_flurry_of_claws",
    "spell_silverpine_despawn_all_summons_steel_thunder",
    "spell_silverpine_pick_up_orc_crate",
    "spell_silverpine_release_diseased_mutant_bush_chicken",
    "spell_silverpine_free_webbed_victim_random",
    "spell_silverpine_bond_of_the_valkyr",
    "spell_silverpine_notify_agatha",
    "spell_silverpine_forsaken_trooper_masterscript_fenris_isle",
    "spell_silverpine_summon_fenris_keep_actors",
    // `EasternKingdoms/zone_undercity.cpp` (1)
    "spell_undercity_bending_shinbone",
    // `Kalimdor/zone_ashenvale.cpp` (1)
    "spell_destroy_karangs_banner",
    // `Kalimdor/zone_azuremyst_isle.cpp` (2)
    "spell_inoculate_nestlewood",
    "spell_azuremyst_isle_cast_fishing_net",
    // `Kalimdor/zone_bloodmyst_isle.cpp` (2)
    "spell_free_webbed",
    "spell_free_webbed_on_quest",
    // `Kalimdor/zone_durotar.cpp` (1)
    "spell_voodoo",
    // `Kalimdor/zone_dustwallow_marsh.cpp` (4)
    "spell_ooze_zap",
    "spell_ooze_zap_channel_end",
    "spell_energize_aoe",
    "spell_dustwallow_marsh_salvage_wreckage",
    // `Kalimdor/zone_felwood.cpp` (3)
    "spell_swipe_honey",
    "spell_beesbees",
    "spell_ruumbos_silly_dance",
    // `Kalimdor/zone_silithus.cpp` (1)
    "spell_silithus_summon_cultist_periodic",
];

/// Register all `33` Shard-A Zone `ScriptName` bindings (`zones_a1`..=`zones_a3`)
/// into `reg`.
pub(crate) fn register_a(reg: &mut SpellScriptRegistryLikeCpp) {
    register_a1(reg);
    super::zones_a2::register_a2(reg);
    super::zones_a3::register_a3(reg);
}

fn register_a1(reg: &mut SpellScriptRegistryLikeCpp) {
    use AuraHookKindLikeCpp as Ah;
    use SpellHookKindLikeCpp as Sh;

    reg.register_spell_script(
        "spell_razelikh_teleport_group",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_razelikh_teleport_group),
    );
    reg.register_spell_script(
        "spell_a_trip_to_ironforge_quest_complete",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_a_trip_to_ironforge_quest_complete,
        ),
    );
    reg.register_spell_script(
        "spell_follow_that_gyrocopter_quest_start",
        SpellScriptHandlerLikeCpp::new(
            &[Sh::EffectHitTarget],
            handle_follow_that_gyrocopter_quest_start,
        ),
    );
    reg.register_spell_script(
        "spell_low_health",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHitTarget], handle_low_health),
    );
    reg.register_spell_script(
        "spell_eastern_plaguelands_test_fetid_skull",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_test_fetid_skull),
    );
    reg.register_aura_script(
        "spell_stealth_vanessa_human_heritage",
        AuraScriptHandlerLikeCpp::new(
            &[Ah::AfterEffectApply, Ah::AfterEffectRemove],
            handle_stealth_vanessa_human_heritage,
        ),
    );
    reg.register_spell_script(
        "spell_undercity_bending_shinbone",
        SpellScriptHandlerLikeCpp::new(&[Sh::EffectHit], handle_undercity_bending_shinbone),
    );
}

/// Exact C++ `roll_chance_i(int chance)`.
pub(super) fn roll_chance_i32(chance: i32) -> bool {
    if chance <= 0 {
        return false;
    }
    if chance >= 100 {
        return true;
    }
    rand::thread_rng().gen_range(0_i32..100_i32) < chance
}

/// Pick one uniform random element from a non-empty `u32` slice.
pub(super) fn pick_random_u32(values: &[u32]) -> u32 {
    values[rand::thread_rng().gen_range(0..values.len())]
}

/// Build a [`ScriptActionLikeCpp::CastSpell`] action from an `AuraScript` hook.
pub(super) fn aura_cast_action(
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
        original_caster: None,
        triggering_aura_spell_id: None,
        cast_item_guid: None,
    }
}

/// Push a default-mode [`ScriptActionLikeCpp::RemoveAura`] on an `AuraScript` context.
pub(super) fn aura_remove_default(
    ctx: &mut AuraScriptCtxLikeCpp,
    target: ObjectGuid,
    spell_id: u32,
) {
    ctx.push_action(ScriptActionLikeCpp::RemoveAura {
        target,
        spell_id,
        caster_filter: None,
        remove_mode: AURA_REMOVE_BY_DEFAULT,
    });
}

/// Push a [`ScriptActionLikeCpp::CastSpell`] with explicit `triggered_flags`
/// from a `SpellScript` hook.
pub(super) fn spell_cast_with_flags(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
) {
    let orig = ctx.original_caster_guid;
    let cast_item = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [None; 3],
        original_caster: orig,
        triggering_aura_spell_id: None,
        cast_item_guid: cast_item,
    });
}

/// `27686` - Teleport to Razelikh (GROUP) (`zone_blasted_lands.cpp:34-61`).
fn handle_razelikh_teleport_group(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((player_guid, player_is_alive)) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_player && !target.guid.is_empty())
        .map(|target| (target.guid, target.is_alive))
    else {
        return;
    };

    if !ctx.target_list.is_empty() {
        let member_dist = ctx.state.f32_slots[0];
        let members = ctx.target_list.clone();
        for member_guid in members {
            if !member_guid.is_player() || member_guid.is_empty() {
                continue;
            }
            if member_guid == player_guid && !player_is_alive {
                continue;
            }
            if member_guid != player_guid && member_dist > RAZELIKH_PARTY_RANGE {
                continue;
            }
            ctx.cast_triggered(member_guid, member_guid, SPELL_TELEPORT_SINGLE_IN_GROUP);
        }
        return;
    }

    if (ctx.state.flag_bits & RAZELIKH_IN_GROUP_BIT) == 0 {
        ctx.cast_triggered(player_guid, player_guid, SPELL_TELEPORT_SINGLE);
    } else if player_is_alive {
        ctx.cast_triggered(player_guid, player_guid, SPELL_TELEPORT_SINGLE_IN_GROUP);
    }
}

fn handle_force_cast_self(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
    expected_effect: u8,
) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != expected_effect {
        return;
    }
    ctx.prevent_hit_default_effect();
    let Some(target_guid) = ctx
        .target
        .as_ref()
        .map(|target| target.guid)
        .filter(|guid| !guid.is_empty())
    else {
        return;
    };
    let trigger_spell = ctx
        .args
        .spell_id()
        .or_else(|| u32::try_from(ctx.effect_value).ok().filter(|&id| id > 0))
        .or_else(|| {
            u32::try_from(ctx.state.i32_slots[0])
                .ok()
                .filter(|&id| id > 0)
        });
    if let Some(spell_id) = trigger_spell {
        ctx.cast_triggered(target_guid, target_guid, spell_id);
    }
}

/// `70046` - A Trip to Ironforge - Quest Complete
/// (`zone_dun_morogh_area_coldridge_valley.cpp:371-394`).
fn handle_a_trip_to_ironforge_quest_complete(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    handle_force_cast_self(ctx, hook, 0);
}

/// `70047` - Follow That Gyro-Copter - Quest Start
/// (`zone_dun_morogh_area_coldridge_valley.cpp:401-424`).
fn handle_follow_that_gyrocopter_quest_start(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    handle_force_cast_self(ctx, hook, 1);
}

/// `76143` - Low Health (`zone_dun_morogh_area_coldridge_valley.cpp:431-457`).
fn handle_low_health(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHitTarget || ctx.effect_index != 0 {
        return;
    }
    let Some((target_guid, health, max_health)) = ctx
        .target
        .as_ref()
        .filter(|target| target.is_creature && !target.guid.is_empty())
        .map(|target| (target.guid, target.health, target.max_health))
    else {
        return;
    };

    ctx.state.guid_slot = Some(target_guid);
    ctx.state.flag_bits |= DISABLE_HEALTH_REGEN_BIT;
    if max_health == 0 {
        return;
    }
    let desired_hp = u64::try_from(u128::from(max_health) * LOW_HEALTH_PCT / 100).unwrap_or(0);
    let delta_i128 = i128::from(desired_hp) - i128::from(health);
    let delta = delta_i128.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    ctx.state.u64_slots[0] = desired_hp;
    ctx.push_action(ScriptActionLikeCpp::ModifyHealth {
        target: target_guid,
        delta,
    });
}

/// `17271` - Test Fetid Skull (`zone_eastern_plaguelands.cpp:33-49`).
fn handle_test_fetid_skull(ctx: &mut SpellScriptCtxLikeCpp<'_>, hook: SpellHookKindLikeCpp) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = if roll_chance_i32(50) {
        SPELL_CREATE_RESONATING_SKULL
    } else {
        SPELL_CREATE_BONE_DUST
    };
    spell_cast_with_flags(
        ctx,
        caster_guid,
        caster_guid,
        spell_id,
        TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
    );
}

/// `228928` - Stealth (`zone_elwynn_forest.cpp:693-710`).
fn handle_stealth_vanessa_human_heritage(
    ctx: &mut AuraScriptCtxLikeCpp,
    hook: AuraHookKindLikeCpp,
) {
    if ctx.effect_index != 1 {
        return;
    }
    let owner_guid = ctx.owner.guid;
    if owner_guid.is_empty() {
        return;
    }
    match hook {
        AuraHookKindLikeCpp::AfterEffectApply => {
            ctx.amount = DISPLAY_VANESSA_INVISIBLE;
            ctx.with_runtime_state_mut(|st| {
                st.i32_slots[0] = DISPLAY_VANESSA_INVISIBLE;
                st.guid_slots[0] = Some(owner_guid);
                st.flag_bits |= VANESSA_DISPLAY_SET_BIT;
            });
        }
        AuraHookKindLikeCpp::AfterEffectRemove => {
            ctx.amount = DISPLAY_VANESSA_VISIBLE;
            cleanup_aura_state_like_cpp(owner_guid, ctx.spell_id, ctx.caster_guid);
        }
        _ => {}
    }
}

/// `8856` - Bending Shinbone (`zone_undercity.cpp:332-348`).
fn handle_undercity_bending_shinbone(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    if hook != SpellHookKindLikeCpp::EffectHit || ctx.effect_index != 0 {
        return;
    }
    let caster_guid = ctx.caster.guid;
    if caster_guid.is_empty() {
        return;
    }
    let spell_id = if roll_chance_i32(20) {
        SPELL_BENDING_SHINBONE1
    } else {
        SPELL_BENDING_SHINBONE2
    };
    ctx.cast_triggered(caster_guid, caster_guid, spell_id);
}
