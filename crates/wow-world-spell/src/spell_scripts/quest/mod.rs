// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Quest `SpellScript` + `AuraScript` implementations faithfully ported from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_quest.cpp` (all `61`
//! exact `ScriptName` registrations in `AddSC_quest_spell_scripts`, including
//! all `5` `SpellScriptLoader` classes).

mod quest_1;
mod quest_2;
mod quest_3;
mod quest_4;

#[cfg(test)]
pub(crate) use quest_1::select_fruit_tosser_spell;
#[cfg(test)]
pub(crate) use quest_3::compute_near_position;
#[cfg(test)]
pub(crate) use quest_4::{
    compute_random_health_target, select_mixing_vrykul_blood_spell, taming_the_beast_final_spell,
    uther_grom_tribute_spell_for_race,
};

use wow_constants::ShapeShiftForm;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp};
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
/// C++ `AuraRemoveMode::AURA_REMOVE_BY_EXPIRE` (`SpellAuraDefines.h:70`).
pub(crate) const AURA_REMOVE_BY_EXPIRE: u8 = 5;

/// C++ `TriggerCastFlags::TRIGGERED_IGNORE_CASTER_MOUNTED_OR_ON_VEHICLE`
/// (`SpellDefines.h:255`).
pub(crate) const TRIGGERED_IGNORE_CASTER_MOUNTED_OR_ON_VEHICLE: u32 = 0x0000_2000;

/// C++ `Emote::EMOTE_ONESHOT_ROAR` (`SharedDefines.h:3243`).
pub(crate) const EMOTE_ONESHOT_ROAR: i32 = 15;

/// Druid Flight Form (`33943`) and Swift Flight Form (`40120`) spell IDs used
/// alongside `ShapeShiftForm` and `QUEST_STATE_HAS_FLY_AURA_BIT`.
const SPELL_DRUID_FLIGHT_FORM: u32 = 33_943;
const SPELL_DRUID_SWIFT_FLIGHT_FORM: u32 = 40_120;

/// `SpellCastScriptStateLikeCpp::flag_bits` markers shared by quest scripts for
/// engine-boundary metadata (creature entry updates, despawn requests, flying
/// aura hints, quest status checks, emote/talk/creator/charm notifications).
pub(crate) const QUEST_STATE_UPDATE_ENTRY_BIT: u32 = 1 << 0;
pub(crate) const QUEST_STATE_DESPAWN_BIT: u32 = 1 << 1;
pub(crate) const QUEST_STATE_HAS_FLY_AURA_BIT: u32 = 1 << 2;
pub(crate) const QUEST_STATE_EMOTE_BIT: u32 = 1 << 3;
pub(crate) const QUEST_STATE_REMOVE_ALL_AURAS_BIT: u32 = 1 << 4;
pub(crate) const QUEST_STATE_QUEST_ACTIVE_BIT: u32 = 1 << 5;
pub(crate) const QUEST_STATE_QUEST_INACTIVE_BIT: u32 = 1 << 6;
pub(crate) const QUEST_STATE_QUEST_NOT_INCOMPLETE_BIT: u32 = 1 << 7;
pub(crate) const QUEST_STATE_STOP_CHARM_BIT: u32 = 1 << 8;
pub(crate) const QUEST_STATE_STOP_BIND_SIGHT_BIT: u32 = 1 << 9;
pub(crate) const QUEST_STATE_SET_CREATOR_BIT: u32 = 1 << 10;
pub(crate) const QUEST_STATE_CREATURE_TALK_BIT: u32 = 1 << 11;

/// `AuraScriptRuntimeStateLikeCpp::flag_bits` markers for
/// `spell_q11396_11399_force_shield_arcane_purple_x3` (`43874`).
pub(crate) const FORCE_SHIELD_IMMUNE_TO_PC_BIT: u32 = 1 << 0;
pub(crate) const FORCE_SHIELD_ROOTED_BIT: u32 = 1 << 1;

/// `AuraScriptRuntimeStateLikeCpp::flag_bits` markers for
/// `spell_q13264_q13276_q13288_q13289_bloated_abom_feign_death` (`52593`).
pub(crate) const ABOM_FLAG_FAKE_DEAD_BIT: u32 = 1 << 0;
pub(crate) const ABOM_FLAG_FEIGN_DEATH_BIT: u32 = 1 << 1;
pub(crate) const ABOM_FLAG_REACT_PASSIVE_BIT: u32 = 1 << 2;
pub(crate) const ABOM_FLAG_DESPAWNED_BIT: u32 = 1 << 3;

/// All `61` exact `ScriptName` registrations from C++
/// `AddSC_quest_spell_scripts()` (`spell_quest.cpp:1896-1959`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_q55_sacred_cleansing",
    "spell_q2203_thaumaturgy_channel",
    "spell_q6124_6129_apply_salve",
    "spell_q10255_administer_antidote",
    "spell_q11396_11399_force_shield_arcane_purple_x3",
    "spell_q11396_11399_scourging_crystal_controller",
    "spell_q11396_11399_scourging_crystal_controller_dummy",
    "spell_q11515_fel_siphon_dummy",
    "spell_q11730_ultrasonic_screwdriver",
    "spell_q12459_seeds_of_natures_wrath",
    "spell_q12634_despawn_fruit_tosser",
    "spell_q12851_going_bearback",
    "spell_q12659_ahunaes_knife",
    "spell_q12805_lifeblood_dummy",
    "spell_q13280_13283_plant_battle_standard",
    "spell_q13280_13283_jump_jets",
    "spell_q12066_bunny_kill_credit",
    "spell_q12372_cast_from_gossip_trigger",
    "spell_q12372_destabilize_azure_dragonshrine_dummy",
    "spell_q11010_q11102_q11023_aggro_check_aura",
    "spell_q11010_q11102_q11023_aggro_check",
    "spell_q11010_q11102_q11023_aggro_burst",
    "spell_q11010_q11102_q11023_choose_loc",
    "spell_q11010_q11102_q11023_q11008_check_fly_mount",
    "spell_q12527_zuldrak_rat",
    "spell_q12661_q12669_q12676_q12677_q12713_summon_stefan",
    "spell_q12730_quenching_mist",
    "spell_q13291_q13292_q13239_q13261_frostbrood_skytalon_grab_decoy",
    "spell_q13291_q13292_q13239_q13261_armored_decoy_summon_skytalon",
    "spell_q12847_summon_soul_moveto_bunny",
    "spell_q13086_cannons_target",
    "spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59576",
    "spell_q13264_q13276_q13288_q13289_burst_at_the_seams_59579",
    "spell_q13264_q13276_q13288_q13289_bloated_abom_feign_death",
    "spell_q13264_q13276_q13288_q13289_area_restrict_abom",
    "spell_q13264_q13276_q13288_q13289_assign_credit_to_master",
    "spell_q12690_burst_at_the_seams_52510",
    "spell_q11896_weakness_to_lightning_46444",
    "spell_q12308_escape_from_silverbrook_summon_worgen",
    "spell_q12308_escape_from_silverbrook",
    "spell_q12641_death_comes_from_on_high",
    "spell_q12641_recall_eye_of_acherus",
    "spell_q12619_emblazon_runeblade",
    "spell_q12619_emblazon_runeblade_effect",
    "spell_q12919_gymers_grab",
    "spell_q12919_gymers_throw",
    "spell_q13400_illidan_kill_master",
    "spell_q14100_q14111_make_player_destroy_totems",
    "spell_q10929_fumping",
    "spell_q28813_get_our_boys_back_dummy",
    "spell_q28813_set_health_random",
    "spell_q12414_hand_over_reins",
    "spell_q13665_q13790_bested_trigger",
    "spell_q11306_mixing_blood",
    "spell_q11306_mixing_vrykul_blood",
    "spell_q11306_failed_mix_43376",
    "spell_q11306_failed_mix_43378",
    "spell_quest_taming_the_beast",
    "spell_quest_portal_with_condition",
    "spell_quest_uther_grom_tribute",
    "spell_q14386_call_attack_mastiffs",
];

/// Register all `61` Quest `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    quest_1::register(reg);
    quest_2::register(reg);
    quest_3::register(reg);
    quest_4::register(reg);
}

/// Canonical runtime-state caster key for self-owned quest auras when snapshot
/// dispatch omits `caster_guid`.
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Check whether `unit` has an active flying mount or flight form aura,
/// mirroring C++ `HasAuraType(SPELL_AURA_FLY) || HasAuraType(SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED)`.
pub(super) fn unit_has_flying_aura(unit: &UnitScriptSnapshotLikeCpp, state_flag_bits: u32) -> bool {
    (state_flag_bits & QUEST_STATE_HAS_FLY_AURA_BIT) != 0
        || unit.shapeshift_form == ShapeShiftForm::FlightForm as u8
        || unit.shapeshift_form == ShapeShiftForm::FlightEpicForm as u8
        || unit.has_aura(SPELL_DRUID_FLIGHT_FORM)
        || unit.has_aura(SPELL_DRUID_SWIFT_FLIGHT_FORM)
        || unit.has_aura(aura_types::SPELL_AURA_FLY as u32)
        || unit.has_aura(aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED as u32)
}

/// Construct a [`ScriptActionLikeCpp::CastSpell`] action with explicit flags,
/// optional destination, optional `bp0`, optional triggering aura spell ID, and
/// optional `cast_item_guid`.
#[allow(clippy::too_many_arguments)]
pub(super) fn cast_spell_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    dest: Option<(f32, f32, f32)>,
    triggered_flags: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
    cast_item_guid: Option<ObjectGuid>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid,
    }
}

/// Construct a fully-triggered [`ScriptActionLikeCpp::CastSpell`] action for
/// aura hooks (`AuraScriptCtxLikeCpp` has no `cast_triggered` helper).
pub(super) fn cast_triggered_aura(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
) -> ScriptActionLikeCpp {
    cast_spell_action(
        caster,
        target,
        spell_id,
        None,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        None,
        None,
        None,
    )
}
