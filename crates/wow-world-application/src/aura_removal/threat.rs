// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::{AuraRemovalCxLikeCpp, RemovedAuraLikeCpp};
use wow_core::ObjectGuid;
use wow_world_core::session::PlayerAuraRemovalAccessLikeCpp;

/// Run after transform removal and before mount/control and AuraUpdate.
/// The consumer flag preserves World's test-only threat fixture fallback.
pub(super) fn remove_threat_phase_like_cpp(
    player: &mut PlayerAuraRemovalAccessLikeCpp<'_>,
    removed: &RemovedAuraLikeCpp,
    consumer_test: bool,
) {
    let aura = &removed.aura;
    player.remove_player_threat_aura_for_consumer_like_cpp(
        aura.spell_id,
        aura.caster_guid,
        aura.slot,
        aura.effect_mask,
        consumer_test,
    );
}

impl AuraRemovalCxLikeCpp<'_> {
    /// Synchronize secondary combat/death/resurrection aura handlers on apply/remove
    /// (`MOD_FIXATE = 128`, `MOD_TOTAL_THREAT = 103`, `SPIRIT_OF_REDEMPTION = 176`,
    /// `PREVENT_RESURRECTION = 314`).
    pub(super) fn sync_secondary_combat_auras_phase_like_cpp(
        &self,
        spell_id: i32,
        caster_guid: ObjectGuid,
        difficulty_id: u8,
        effect_mask: u32,
        apply: bool,
        real_handle: bool,
    ) {
        let Some(spell_store) = self.spell_store.map(|s| s.as_ref()) else {
            return;
        };
        let Some(effects) = spell_store.effects_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            self.difficulty_store,
        ) else {
            return;
        };
        let mut has_fixate = false;
        let mut has_total_threat = false;
        let mut has_spirit_of_redemption = false;
        let mut has_prevent_resurrection = false;
        for eff in effects {
            let Some(bit) = 1_u32.checked_shl(eff.effect_index) else {
                continue;
            };
            if effect_mask & bit == 0 {
                continue;
            }
            match eff.effect_aura {
                wow_data::spell::aura_types::SPELL_AURA_MOD_FIXATE => has_fixate = true,
                wow_data::spell::aura_types::SPELL_AURA_MOD_TOTAL_THREAT => has_total_threat = true,
                wow_data::spell::aura_types::SPELL_AURA_SPIRIT_OF_REDEMPTION => {
                    has_spirit_of_redemption = true
                }
                wow_data::spell::aura_types::SPELL_AURA_PREVENT_RESURRECTION => {
                    has_prevent_resurrection = true
                }
                _ => {}
            }
        }
        if (real_handle && has_fixate) || has_total_threat {
            self.player
                .sync_player_fixate_and_total_threat_on_map_like_cpp(
                    caster_guid,
                    real_handle && has_fixate,
                    apply,
                    has_total_threat,
                );
        }
        if real_handle && has_spirit_of_redemption {
            self.player.handle_spirit_of_redemption_aura_like_cpp(apply);
        }
        if real_handle && has_prevent_resurrection {
            self.player
                .handle_prevent_resurrection_local_flag_like_cpp(apply, self.map_store);
        }
    }
}
