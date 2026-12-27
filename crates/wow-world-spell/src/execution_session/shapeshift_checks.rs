// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cast-time shapeshift form & stealth validation (`Spell::CheckCast`,
//! `Spell.cpp:5744-5768`; `SpellInfo::CheckShapeshift`, `SpellInfo.cpp:1921-1968`).

use wow_constants::SpellCastResult;
use wow_data::spell::{attributes, aura_types};
use wow_entities::{
    RepresentedAuraEffectLikeCpp, SpellCastMetadata, TRIGGERED_IGNORE_SHAPESHIFT_LIKE_CPP,
};

use super::SpellExecutionHostLikeCpp;

/// Enforce C++ `Spell::CheckCast` shapeshift and stealth requirements
/// (`Spell.cpp:5744-5768`):
/// - Skipped when `!strict` or `TRIGGERED_IGNORE_SHAPESHIFT` is set.
/// - Bypassed when the caster carries an active `SPELL_AURA_MOD_IGNORE_SHAPESHIFT`
///   (`275`) aura whose `SpellClassOptions` mask matches `spell_id`.
/// - Otherwise runs `SpellStore::check_shapeshift_like_cpp` (`NotShapeshift` /
///   `OnlyShapeshift`) and enforces `SPELL_ATTR0_ONLY_STEALTHED` (`OnlyStealthed`).
pub(super) fn check_player_shapeshift_and_stealth_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    strict: bool,
    metadata: SpellCastMetadata,
    attributes: &[u32; 15],
) -> Option<SpellCastResult> {
    if !strict || (metadata.trigger_cast_flags_like_cpp & TRIGGERED_IGNORE_SHAPESHIFT_LIKE_CPP) != 0
    {
        return None;
    }

    let (spell_state, hub) = host.split_spell_state_ref();
    // C++ `Spell.cpp:5748-5756`: `SPELL_AURA_MOD_IGNORE_SHAPESHIFT` (`275`)
    // matching `m_spellInfo` bypasses both form and stealth checks.
    if spell_state.represented_has_aura_type_with_affect_mask_like_cpp(
        hub,
        aura_types::SPELL_AURA_MOD_IGNORE_SHAPESHIFT,
        spell_id,
    ) {
        return None;
    }

    let spell_store = hub.catalogs.spell_store()?;
    let current_form = hub
        .core
        .canonical_player_snapshot_like_cpp(|player| {
            u32::from(player.unit().shapeshift_form_id_like_cpp())
        })
        .unwrap_or(0);
    let form_store = hub
        .catalogs
        .spell_catalogs
        .spell_shapeshift_form_store
        .as_deref();

    if let Some(res) = spell_store.check_shapeshift_like_cpp(spell_id, current_form, |form| {
        form_store.and_then(|store| store.get(form))
    }) && res != SpellCastResult::Success
    {
        return Some(res);
    }

    if attributes[0] & attributes::SPELL_ATTR0_ONLY_STEALTHED != 0 {
        let has_stealth = player_has_stealth_aura_like_cpp(host, spell_store);
        if !has_stealth {
            return Some(SpellCastResult::OnlyStealthed);
        }
    }

    None
}

/// C++ `Unit::HasStealthAura()` (`Unit.h`): true when the canonical player has an
/// active `SPELL_AURA_MOD_STEALTH` (`16`) applied or visible runtime aura.
fn player_has_stealth_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_store: &wow_data::SpellStore,
) -> bool {
    let difficulties = host
        .hub_ref()
        .catalogs
        .difficulty_store()
        .map(AsRef::as_ref);
    host.core()
        .canonical_player_snapshot_like_cpp(|player| {
            let auras = &player.unit().subsystems().auras;
            if auras.has_aura_type_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH) {
                return true;
            }
            auras.runtime_applications_like_cpp().values().any(|app| {
                if app.represented_effect == Some(RepresentedAuraEffectLikeCpp::Stealth) {
                    return true;
                }
                let effects = spell_store
                    .effects_for_difficulty_like_cpp(app.spell_id, app.difficulty_id, difficulties)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        spell_store
                            .get(app.spell_id)
                            .map(wow_data::SpellInfo::effects)
                    });
                effects.is_some_and(|list| {
                    list.iter().any(|eff| {
                        1u32.checked_shl(eff.effect_index)
                            .is_some_and(|bit| app.effect_mask & bit != 0)
                            && eff.effect_aura == aura_types::SPELL_AURA_MOD_STEALTH
                    })
                })
            })
        })
        .unwrap_or(false)
}
