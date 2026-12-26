// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Death Knight `SpellScript` + `AuraScript` implementations faithfully ported
//! from `src/server/scripts/Spells/spell_dk.cpp` (all 27 classes, all 26
//! distinct `ScriptName` registrations from `AddSC_deathknight_spell_scripts`).

mod dk_1;
mod dk_2;

#[cfg(test)]
pub(crate) use dk_2::rime_effective_proc_chance;

use wow_core::ObjectGuid;

use crate::spell_scripts::context::AuraScriptCtxLikeCpp;
use crate::spell_scripts::hooks::ScriptActionLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

/// Shared C++ `SPELL_DK_BLOOD_PLAGUE` (`55078`), used in both `dk_1` and `dk_2`.
pub(super) const SPELL_DK_BLOOD_PLAGUE: u32 = 55_078;

/// All 26 exact `ScriptName` values registered by C++
/// `AddSC_deathknight_spell_scripts()` (`spell_dk.cpp:896-924`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_dk_advantage_t10_4p",
    "spell_dk_anti_magic_shell",
    "spell_dk_army_transform",
    "spell_dk_blood_boil",
    "spell_dk_dancing_rune_weapon",
    "spell_dk_death_and_decay",
    "spell_dk_death_coil",
    "spell_dk_death_gate",
    "spell_dk_death_grip_initial",
    "spell_dk_death_pact",
    "spell_dk_death_strike",
    "spell_dk_death_strike_enabler",
    "spell_dk_festering_strike",
    "spell_dk_ghoul_explode",
    "spell_dk_glyph_of_scourge_strike_script",
    "spell_dk_howling_blast",
    "spell_dk_mark_of_blood",
    "spell_dk_necrosis",
    "spell_dk_obliteration",
    "spell_dk_pet_geist_transform",
    "spell_dk_pet_skeleton_transform",
    "spell_dk_pvp_4p_bonus",
    "spell_dk_raise_dead",
    "spell_dk_rime",
    "spell_dk_t20_2p_rune_empowered",
    "spell_dk_vampiric_blood",
];

/// Register all 26 Death Knight `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    dk_1::register(reg);
    dk_2::register(reg);
}

/// Integer-safe C++ `CalculatePct(base, pct)` (`base * pct / 100`).
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Integer-safe C++ `Unit::CountPctFromMaxHealth(pct)`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let val = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    i32::try_from(val).unwrap_or(i32::MAX)
}

/// Canonical runtime-state caster key for self-owned Death Knight auras
/// (normalizes empty `caster_guid` from snapshot absorb/proc dispatch to
/// `ctx.owner.guid` so all hooks hit the same state entry).
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Construct a [`ScriptActionLikeCpp::CastSpell`] action with optional
/// destination, trigger flags, and triggering aura provenance.
pub(super) fn cast_triggered_simple(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    dest: Option<(f32, f32, f32)>,
    triggered_flags: u32,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest,
        triggered_flags,
        bp: [None; 3],
        original_caster: None,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}
