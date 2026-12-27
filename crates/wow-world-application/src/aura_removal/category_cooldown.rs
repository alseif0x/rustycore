// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `AuraEffect::HandleModSpellCategoryCooldown` (`SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN = 341`,
//! `SpellAuraEffects.cpp:6042-6055`, `Player.cpp:28597-28645`, `UpdateFields.h:641`).
//!
//! Recorded boundaries: login-time `PlayerCreateData` (`state_2.rs:818`) does not yet serialize
//! `CategoryCooldownMods` (only live `UpdateObject` VALUES updates are emitted when
//! `is_logged_in_like_cpp()` is true); `AtEndOfEncounter` direct `MapManager` aura removal and
//! generic multi-effect `SPELL_EFFECT_APPLY_AURA` (`execution_auras.rs`) remain deferred.

use wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN;
use wow_entities::{RepresentedAuraEffectAmountLikeCpp, TYPEID_ACTIVE_PLAYER};
use wow_packet::packets::update::{
    ActivePlayerDataValuesUpdate, CategoryCooldownModValuesUpdate, PlayerDataValuesDeltaUpdate,
    UpdateObject,
};

use super::AuraRemovalCxLikeCpp;

/// `UF::ActivePlayerData::CategoryCooldownMods` (`UpdateFields.h:641`): dynamic-field section bit
/// `0` plus field bit `18`.
const ACTIVE_PLAYER_CATEGORY_COOLDOWN_MODS_MASK0_LIKE_CPP: u32 = (1 << 0) | (1 << 18);

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn sync_category_cooldown_mod_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
        represented_effect_amounts: &[RepresentedAuraEffectAmountLikeCpp],
        apply: bool,
    ) {
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return;
        };
        let Some(effects) = spell_store
            .effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
            .filter(|e| !e.is_empty())
            .or_else(|| {
                spell_store
                    .get(spell_id)
                    .map(|info| info.effects.as_slice())
            })
        else {
            return;
        };
        let deltas: Vec<(i32, i32)> = effects
            .iter()
            .filter(|eff| {
                eff.effect_aura == SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
            })
            .map(|eff| {
                let amount = represented_effect_amounts
                    .iter()
                    .find(|r| u32::from(r.effect_index) == eff.effect_index)
                    .map_or(eff.effect_base_points, |r| r.amount);
                (eff.effect_misc_value_1, amount)
            })
            .collect();
        let Some((guid, map_id, snapshot)) = self
            .player
            .apply_category_cooldown_mods_like_cpp(&deltas, apply)
        else {
            return;
        };
        if !self.player.is_logged_in_like_cpp() {
            return;
        }
        let mut active = ActivePlayerDataValuesUpdate::default();
        active.active_player_data_mask[0] = ACTIVE_PLAYER_CATEGORY_COOLDOWN_MODS_MASK0_LIKE_CPP;
        active.category_cooldown_mods = snapshot
            .into_iter()
            .map(
                |(spell_category_id, mod_cooldown)| CategoryCooldownModValuesUpdate {
                    spell_category_id,
                    mod_cooldown,
                },
            )
            .collect();
        let delta = PlayerDataValuesDeltaUpdate {
            changed_object_type_mask: 1 << TYPEID_ACTIVE_PLAYER,
            active_player_data: Some(active),
            ..Default::default()
        };
        self.player.packet_publication_like_cpp().send_packet(
            &UpdateObject::full_player_values_update(guid, map_id, delta),
        );
    }
}
