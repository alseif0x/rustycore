// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `AuraEffect::HandleForceReaction` (`SPELL_AURA_FORCE_REACTION = 139`,
//! `SpellAuraEffects.cpp:4998-5018`): updates canonical `ReputationMgr::_forcedReactions`
//! and emits `SMSG_SET_FORCED_REACTIONS` (`0x271d`, `CONNECTION_TYPE_INSTANCE`) outside
//! `MapManager` when logged in.

use wow_data::spell::aura_types::SPELL_AURA_FORCE_REACTION;
use wow_entities::RepresentedAuraEffectAmountLikeCpp;

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn sync_force_reaction_phase_like_cpp(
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
        let changes: Vec<(u32, i32)> = effects
            .iter()
            .filter(|eff| {
                eff.effect_aura == SPELL_AURA_FORCE_REACTION
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
            })
            .filter_map(|eff| {
                let faction_id = u32::try_from(eff.effect_misc_value_1)
                    .ok()
                    .filter(|&id| id != 0)?;
                let amount = represented_effect_amounts
                    .iter()
                    .find(|r| u32::from(r.effect_index) == eff.effect_index)
                    .map_or(eff.effect_base_points, |r| r.amount);
                Some((faction_id, amount))
            })
            .collect();
        let Some(packet) = self.player.apply_force_reactions_like_cpp(&changes, apply) else {
            return;
        };
        if !self.player.is_logged_in_like_cpp() {
            return;
        }
        self.player
            .packet_publication_like_cpp()
            .send_packet(&packet);
    }
}
