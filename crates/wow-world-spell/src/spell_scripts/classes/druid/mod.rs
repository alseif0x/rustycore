// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Druid `SpellScript` + `AuraScript` implementations faithfully ported from
//! TrinityCore 3.4.3 `src/server/scripts/Spells/spell_druid.cpp` (all 69 C++
//! classes, all 62 exact `ScriptName` registrations from
//! `AddSC_druid_spell_scripts`, including all 5 `RegisterSpellAndAuraScriptPair`
//! pairs).

mod druid_1;
mod druid_2;
mod druid_3;
mod druid_4;

#[cfg(test)]
pub(crate) use druid_2::item_t6_trinket_proc_entry;
#[cfg(test)]
pub(crate) use druid_4::travel_form_get_form_spell_id;

use rand::Rng;
use wow_constants::ShapeShiftForm;
use wow_core::ObjectGuid;
use wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP;

use crate::spell_scripts::context::{
    AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp, UnitScriptSnapshotLikeCpp,
};
use crate::spell_scripts::hooks::{ScriptActionLikeCpp, SpellHookKindLikeCpp};
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

// ── Shared C++ `enum DruidSpells` constants (`spell_druid.cpp:37-125`) ───────
pub(super) const SPELL_DRUID_BEAR_FORM: u32 = 5_487;
pub(super) const SPELL_DRUID_CAT_FORM: u32 = 768;
pub(super) const SPELL_DRUID_MANGLE: u32 = 33_917;
pub(super) const SPELL_DRUID_MOONFIRE_DAMAGE: u32 = 164_812;
pub(super) const SPELL_DRUID_REGROWTH: u32 = 8_936;
pub(super) const SPELL_DRUID_REJUVENATION: u32 = 774;
pub(super) const SPELL_DRUID_REJUVENATION_GERMINATION: u32 = 155_777;
pub(super) const SPELL_DRUID_THRASH_BEAR: u32 = 77_758;

/// Master Riding (`SKILL_RIDING >= 375`) passive spell ID.
pub(super) const SPELL_MASTER_RIDING: u32 = 90_265;
/// Artisan Riding (`SKILL_RIDING >= 300`) passive spell ID.
pub(super) const SPELL_ARTISAN_RIDING: u32 = 34_091;
/// Expert Riding (`SKILL_RIDING >= 225`) passive spell ID.
pub(super) const SPELL_EXPERT_RIDING: u32 = 34_090;

// ── C++ `TriggerCastFlags` (`SpellDefines.h:247, 260`) ───────────────────────
pub(super) const TRIGGERED_IGNORE_CAST_IN_PROGRESS: u32 = 0x0000_0020;
pub(super) const TRIGGERED_DONT_REPORT_CAST_ERROR: u32 = 0x0004_0000;

// ── C++ `AuraRemoveMode` / `AuraEffectHandleModes` (`SpellAuraDefines.h`) ────
pub(super) const AURA_REMOVE_BY_DEFAULT: u8 = 1;
pub(super) const AURA_REMOVE_BY_INTERRUPT: u8 = 2;
pub(super) const AURA_REMOVE_BY_ENEMY_SPELL: u8 = 4;
pub(super) const AURA_REMOVE_BY_EXPIRE: u8 = 5;
/// Sentinel carried in `ctx.remove_mode` for `AURA_EFFECT_HANDLE_REAPPLY`.
pub(super) const AURA_EFFECT_HANDLE_REAPPLY: u8 = 0x08;

/// All 62 exact `ScriptName` registrations from C++
/// `AddSC_druid_spell_scripts()` (`spell_druid.cpp:2073-2137`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_dru_abundance",
    "spell_dru_barkskin",
    "spell_dru_berserk",
    "spell_dru_brambles",
    "spell_dru_bristling_fur",
    "spell_dru_cat_form",
    "spell_dru_cultivation",
    "spell_dru_dash",
    "spell_dru_earthwarden",
    "spell_dru_eclipse_aura",
    "spell_dru_eclipse_dummy",
    "spell_dru_eclipse_ooc",
    "spell_dru_efflorescence",
    "spell_dru_efflorescence_dummy",
    "spell_dru_efflorescence_heal",
    "spell_dru_embrace_of_the_dream",
    "spell_dru_embrace_of_the_dream_effect",
    "spell_dru_entangling_roots",
    "spell_dru_ferocious_bite",
    "spell_dru_forms_trinket",
    "spell_dru_galactic_guardian",
    "spell_dru_germination",
    "spell_dru_glyph_of_stars",
    "spell_dru_gore",
    "spell_dru_incapacitating_roar",
    "spell_dru_incarnation",
    "spell_dru_incarnation_tree_of_life",
    "spell_dru_inner_peace",
    "spell_dru_innervate",
    "spell_dru_item_t6_trinket",
    "spell_dru_lifebloom",
    "spell_dru_lunar_inspiration",
    "spell_dru_luxuriant_soil",
    "spell_dru_moonfire",
    "spell_dru_omen_of_clarity",
    "spell_dru_power_of_the_archdruid",
    "spell_dru_prowl",
    "spell_dru_rip",
    "spell_dru_savage_roar",
    "spell_dru_shooting_stars",
    "spell_dru_skull_bash",
    "spell_dru_spring_blossoms",
    "spell_dru_stampeding_roar",
    "spell_dru_starfall_dummy",
    "spell_dru_sudden_ambush",
    "spell_dru_sunfire",
    "spell_dru_survival_instincts",
    "spell_dru_swift_flight_passive",
    "spell_dru_t3_6p_bonus",
    "spell_dru_t3_8p_bonus",
    "spell_dru_t4_2p_bonus",
    "spell_dru_t10_balance_4p_bonus",
    "spell_dru_t10_restoration_4p_bonus",
    "spell_dru_t10_restoration_4p_bonus_dummy",
    "spell_dru_thrash",
    "spell_dru_thrash_aura",
    "spell_dru_travel_form",
    "spell_dru_travel_form_dummy",
    "spell_dru_tiger_dash",
    "spell_dru_wild_growth",
    "spell_dru_yseras_gift",
    "spell_dru_yseras_gift_group_heal",
];

/// Register all 62 Druid `ScriptName` bindings into `reg`.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    druid_1::register(reg);
    druid_2::register(reg);
    druid_3::register(reg);
    druid_4::register(reg);
}

/// Shared `spell_dru_base_transformer` (`spell_druid.cpp:166-190`): shifts the
/// caster into Cat Form (`768`) or Bear Form (`5487`) on `BeforeCast` if not
/// already in that form.
pub(super) fn handle_base_transformer(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
    to_cat_form: bool,
) {
    if hook != SpellHookKindLikeCpp::BeforeCast {
        return;
    }
    let required_form = if to_cat_form {
        ShapeShiftForm::CatForm as u8
    } else {
        ShapeShiftForm::BearForm as u8
    };
    let form_spell = if to_cat_form {
        SPELL_DRUID_CAT_FORM
    } else {
        SPELL_DRUID_BEAR_FORM
    };
    if ctx.caster.shapeshift_form != required_form {
        let caster_guid = ctx.caster.guid;
        ctx.cast_triggered(caster_guid, caster_guid, form_spell);
    }
}

/// Canonical runtime-state caster key for self-owned Druid auras.
pub(super) fn effective_self_caster(ctx: &AuraScriptCtxLikeCpp) -> ObjectGuid {
    if ctx.caster_guid.is_empty() {
        ctx.owner.guid
    } else {
        ctx.caster_guid
    }
}

/// Resolve a read-only snapshot of the aura caster when available in `ctx`
/// (self-cast `ctx.owner`, or cross-unit `ctx.target` matching `ctx.caster_guid`).
pub(super) fn caster_snapshot(ctx: &AuraScriptCtxLikeCpp) -> Option<&UnitScriptSnapshotLikeCpp> {
    if ctx.caster_guid.is_empty() {
        return None;
    }
    if ctx.caster_guid == ctx.owner.guid {
        return Some(&ctx.owner);
    }
    ctx.target
        .as_ref()
        .filter(|snap| snap.guid == ctx.caster_guid)
}

/// Exact integer C++ `CalculatePct(int32 base, int32 pct)`.
pub(super) fn calculate_pct_i32(base: i32, pct: i32) -> i32 {
    let prod = i64::from(base).saturating_mul(i64::from(pct)) / 100;
    prod.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Exact integer C++ `int32(Unit::CountPctFromMaxHealth(pct))`.
pub(super) fn count_pct_from_max_health_i32(max_health: u64, pct: i32) -> i32 {
    if pct <= 0 || max_health == 0 {
        return 0;
    }
    let raw = u128::from(max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    i32::try_from(raw).unwrap_or(i32::MAX)
}

/// C++ `Unit::HealthBelowPct(pct)`: strictly below `pct%` of max health.
pub(super) fn health_below_pct(unit: &UnitScriptSnapshotLikeCpp, pct: i32) -> bool {
    if pct <= 0 || unit.max_health == 0 {
        return false;
    }
    let threshold =
        u128::from(unit.max_health).saturating_mul(u128::from(pct.unsigned_abs())) / 100;
    u128::from(unit.health) < threshold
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

/// C++ `Trinity::Containers::RandomResize(targets, max_count)` over `Vec<ObjectGuid>`.
pub(super) fn select_random_targets(targets: &mut Vec<ObjectGuid>, max_count: usize) {
    if targets.len() <= max_count {
        return;
    }
    if max_count == 0 {
        targets.clear();
        return;
    }
    let mut rng = rand::thread_rng();
    let len = targets.len();
    for i in 0..max_count {
        let j = rng.gen_range(i..len);
        targets.swap(i, j);
    }
    targets.truncate(max_count);
}

/// Infer riding skill level (`225` / `300` / `375`) from known spells or active auras.
pub(super) fn inferred_riding_skill(unit: &UnitScriptSnapshotLikeCpp) -> i32 {
    if unit.has_known_spell(SPELL_MASTER_RIDING) || unit.has_aura(SPELL_MASTER_RIDING) {
        375
    } else if unit.has_known_spell(SPELL_ARTISAN_RIDING) || unit.has_aura(SPELL_ARTISAN_RIDING) {
        300
    } else if unit.has_known_spell(SPELL_EXPERT_RIDING) || unit.has_aura(SPELL_EXPERT_RIDING) {
        225
    } else {
        0
    }
}

/// Matches Druid `Starfire` family (`SpellFamilyFlags[0] & 0x0000_0004`).
pub(super) const fn is_starfire_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        2_912
            | 8_949
            | 8_950
            | 8_951
            | 9_875
            | 9_876
            | 25_298
            | 26_986
            | 48_464
            | 48_465
            | 194_153
            | 197_628
    )
}

/// Matches Druid `Wrath` family (`SpellFamilyFlags[0] & 0x0000_0001`).
pub(super) const fn is_wrath_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        5_176
            | 5_177
            | 5_178
            | 5_179
            | 5_180
            | 6_780
            | 8_905
            | 9_912
            | 26_984
            | 26_985
            | 48_459
            | 48_461
            | 190_984
    )
}

/// Matches Druid `Rejuvenation` family (`SpellFamilyFlags[0] & 0x0000_0010`).
pub(super) const fn is_rejuvenation_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        SPELL_DRUID_REJUVENATION
            | 1_058
            | 1_430
            | 2_090
            | 2_091
            | 3_627
            | 8_910
            | 9_839
            | 9_840
            | 9_841
            | 25_299
            | 26_981
            | 26_982
            | 48_440
            | 48_441
            | SPELL_DRUID_REJUVENATION_GERMINATION
    )
}

/// Matches Druid `Mangle (Bear)` and `Mangle (Cat)` (`SpellFamilyFlags[1] & 0x0000_0440`).
pub(super) const fn is_mangle_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        SPELL_DRUID_MANGLE
            | 33_876
            | 33_878
            | 33_982
            | 33_983
            | 33_986
            | 33_987
            | 48_563
            | 48_564
            | 48_565
            | 48_566
    )
}

/// Emit a triggered `CastSpell` action with explicit flags, `BP0`, and aura provenance.
pub(super) fn cast_action(
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    triggered_flags: u32,
    bp0: Option<i32>,
    original_caster: Option<ObjectGuid>,
    triggering_aura_spell_id: Option<u32>,
) -> ScriptActionLikeCpp {
    ScriptActionLikeCpp::CastSpell {
        caster,
        target,
        spell_id,
        dest: None,
        triggered_flags,
        bp: [bp0, None, None],
        original_caster,
        triggering_aura_spell_id,
        cast_item_guid: None,
    }
}

/// Convenience wrapper for `TRIGGERED_FULL_MASK` aura-hook triggered casts.
pub(super) fn aura_cast_triggered(
    ctx: &mut AuraScriptCtxLikeCpp,
    caster: ObjectGuid,
    target: ObjectGuid,
    spell_id: u32,
    bp0: Option<i32>,
    triggering_aura_spell_id: Option<u32>,
) {
    ctx.push_action(cast_action(
        caster,
        target,
        spell_id,
        TRIGGERED_FULL_MASK_LIKE_CPP,
        bp0,
        None,
        triggering_aura_spell_id,
    ));
}
