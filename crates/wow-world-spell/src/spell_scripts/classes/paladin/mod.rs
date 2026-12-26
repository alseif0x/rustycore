// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Paladin spell and aura scripts ported 1:1 from C++ 3.4.3
//! `src/server/scripts/Spells/spell_paladin.cpp` (`AddSC_paladin_spell_scripts`,
//! all 20 `RegisterSpellScript` bindings across 19 classes + 1 struct).

pub(crate) mod paladin_1;
pub(crate) mod paladin_2;

use wow_constants::SpellCastResult;

use crate::spell_scripts::context::SpellScriptCtxLikeCpp;
use crate::spell_scripts::hooks::SpellHookKindLikeCpp;
use crate::spell_scripts::registry::SpellScriptRegistryLikeCpp;

pub(crate) const EFFECT_0: u8 = 0;
pub(crate) const EFFECT_1: u8 = 1;
pub(crate) const EFFECT_2: u8 = 2;

pub(crate) const SPELL_PALADIN_FORBEARANCE: u32 = 25_771;
pub(crate) const SPELL_PALADIN_HOLY_LIGHT: u32 = 82_326;
pub(crate) const SPELL_PALADIN_IMMUNE_SHIELD_MARKER: u32 = 61_988;

/// Bit in `SpellCastScriptStateLikeCpp::flag_bits` indicating the spell hit
/// was a critical strike (for `spell_pal_holy_shock_{damage,heal}_visual`).
pub(crate) const SPELL_STATE_FLAG_HIT_CRIT: u32 = 1 << 0;

/// All 20 `ScriptName`s registered by `AddSC_paladin_spell_scripts()` in
/// `spell_paladin.cpp` (exact registration order).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) const SCRIPT_NAMES: &[&str] = &[
    "spell_pal_ardent_defender",
    "spell_pal_blessing_of_protection",
    "spell_pal_consecration",
    "spell_pal_divine_shield",
    "spell_pal_divine_storm",
    "spell_pal_glyph_of_holy_light",
    "spell_pal_grand_crusader",
    "spell_pal_hammer_of_the_righteous",
    "spell_pal_hand_of_sacrifice",
    "spell_pal_infusion_of_light",
    "spell_pal_judgment",
    "spell_pal_holy_shock",
    "spell_pal_holy_shock_damage_visual",
    "spell_pal_holy_shock_heal_visual",
    "spell_pal_item_healing_discount",
    "spell_pal_item_t6_trinket",
    "spell_pal_lay_on_hands",
    "spell_pal_light_s_beacon",
    "spell_pal_t3_6p_bonus",
    "spell_pal_t8_2p_bonus",
];

/// Register all 20 Paladin `SpellScript` and `AuraScript` bindings.
pub(crate) fn register(reg: &mut SpellScriptRegistryLikeCpp) {
    paladin_1::register(reg);
    paladin_2::register(reg);
}

/// Exact integer `CalculatePct(base, pct)` for unsigned 32-bit values.
pub(crate) const fn calculate_pct_u32(base: u32, pct: u32) -> u32 {
    ((base as u64 * pct as u64) / 100) as u32
}

/// WotLK 3.4.3 Flash of Light spell ranks (Ranks 1-9).
pub(crate) const fn is_flash_of_light_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        19_750 | 19_939 | 19_940 | 19_941 | 19_942 | 19_943 | 27_137 | 48_784 | 48_785
    )
}

/// WotLK 3.4.3 Holy Light spell ranks (Ranks 1-13 + `SPELL_PALADIN_HOLY_LIGHT`).
pub(crate) const fn is_holy_light_spell(spell_id: u32) -> bool {
    matches!(
        spell_id,
        635 | 639
            | 647
            | 1_026
            | 1_042
            | 3_472
            | 10_328
            | 10_329
            | 25_292
            | 27_135
            | 27_136
            | 48_781
            | 48_782
            | SPELL_PALADIN_HOLY_LIGHT
    )
}

/// Shared Forbearance gate (`CheckCast`) and marker application (`AfterHit`)
/// for `spell_pal_blessing_of_protection` (`1022`) and `spell_pal_lay_on_hands` (`633`).
pub(crate) fn handle_target_forbearance_spell(
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
    hook: SpellHookKindLikeCpp,
) {
    match hook {
        SpellHookKindLikeCpp::CheckCast => {
            let blocked = ctx
                .target
                .as_ref()
                .is_none_or(|target| target.has_aura(SPELL_PALADIN_FORBEARANCE));
            if blocked {
                ctx.reject_cast(SpellCastResult::TargetAurastate as u8);
            }
        }
        SpellHookKindLikeCpp::AfterHit => {
            if let Some(target_guid) = ctx.target.as_ref().map(|target| target.guid) {
                let caster_guid = ctx.caster.guid;
                ctx.cast_triggered(caster_guid, target_guid, SPELL_PALADIN_FORBEARANCE);
                ctx.cast_triggered(caster_guid, target_guid, SPELL_PALADIN_IMMUNE_SHIELD_MARKER);
            }
        }
        _ => {}
    }
}
