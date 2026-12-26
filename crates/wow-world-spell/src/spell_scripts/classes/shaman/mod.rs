// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shaman `SpellScript` + `AuraScript` implementations faithfully ported
//! from `src/server/scripts/Spells/spell_shaman.cpp` (all 28 spell/aura classes,
//! all 27 distinct `ScriptName` registrations from `AddSC_shaman_spell_scripts`;
//! the 2 `RegisterAreaTriggerAI` scripts are owned by the `AreaTrigger` wave).

mod shaman_1;
mod shaman_2;

#[cfg(test)]
pub(crate) use shaman_1::resolve_t6_trinket_proc_spell_and_chance;
#[cfg(test)]
pub(crate) use shaman_2::lava_surge_effective_proc_chance;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// C++ `AuraRemoveMode::AURA_REMOVE_BY_DEFAULT` (`SpellAuraDefines.h:66`).
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;

// Shared `enum ShamanSpells` IDs (`spell_shaman.cpp:39-124`) used by both `shaman_1` and `shaman_2`.
pub(super) const SPELL_SHAMAN_LAVA_BURST: u32 = 51_505;
pub(super) const SPELL_SHAMAN_LAVA_SURGE: u32 = 77_762;
pub(super) const SPELL_SHAMAN_MAELSTROM_CONTROLLER: u32 = 343_725;

/// All 27 exact `SpellScript` / `AuraScript` `ScriptName` registrations from
/// C++ `AddSC_shaman_spell_scripts()` (`spell_shaman.cpp:1020-1051`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_sha_chain_lightning_overload",
    "spell_sha_earth_shock",
    "spell_sha_earthquake",
    "spell_sha_earthquake_tick",
    "spell_sha_healing_rain",
    "spell_sha_healing_rain_target_limit",
    "spell_sha_healing_stream_totem_heal",
    "spell_sha_item_lightning_shield",
    "spell_sha_item_lightning_shield_trigger",
    "spell_sha_item_mana_surge",
    "spell_sha_item_t6_trinket",
    "spell_sha_item_t10_elemental_2p_bonus",
    "spell_sha_lava_burst",
    "spell_sha_lava_surge",
    "spell_sha_lava_surge_proc",
    "spell_sha_lightning_bolt_overload",
    "spell_sha_mastery_elemental_overload_proc",
    "spell_sha_natures_guardian",
    "spell_sha_spirit_wolf",
    "spell_sha_tidal_waves",
    "spell_sha_t3_6p_bonus",
    "spell_sha_t3_8p_bonus",
    "spell_sha_t8_elemental_4p_bonus",
    "spell_sha_t9_elemental_4p_bonus",
    "spell_sha_t10_elemental_4p_bonus",
    "spell_sha_t10_restoration_4p_bonus",
    "spell_sha_windfury_weapon",
];

/// Register all 27 Shaman `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    shaman_1::register(reg);
    shaman_2::register(reg);
}

/// Integer-safe C++ `CalculatePct(base, pct)` (`base * pct / 100`).
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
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

/// Emit a triggered `ScriptActionLikeCpp::CastSpell` from an `AuraScript` hook
/// cast by `ctx.owner.guid` onto `target`.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    target: ObjectGuid,
    spell_id: u32,
    bp0: Option<i32>,
    with_triggering_aura: bool,
) {
    let caster = ctx.owner.guid;
    let original_caster = (!ctx.caster_guid.is_empty()).then_some(ctx.caster_guid);
    let triggering_aura_spell_id = with_triggering_aura.then_some(ctx.spell_id);
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [bp0, None, None],
        original_caster,
        triggering_aura_spell_id,
        cast_item_guid: None,
    });
}

/// Emit an Elemental Overload Maelstrom energize cast (`CastSpellExtraArgs(energizeAmount)`).
pub(super) fn overload_energize_cast(ctx: &mut SpellScriptCtxLikeCpp<'_>, spell_id: u32, bp0: i32) {
    let caster = ctx.caster.guid;
    let original_caster = ctx.original_caster_guid;
    let cast_item_guid = ctx.cast_item_guid;
    ctx.push_action(ScriptActionLikeCpp::CastSpell {
        caster,
        target: caster,
        spell_id,
        dest: None,
        triggered_flags: TRIGGERED_FULL_MASK_LIKE_CPP,
        bp: [Some(bp0), None, None],
        original_caster,
        triggering_aura_spell_id: Some(SPELL_SHAMAN_MAELSTROM_CONTROLLER),
        cast_item_guid,
    });
}
