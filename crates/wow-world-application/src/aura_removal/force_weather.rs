// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `AuraEffect::HandleForceWeather` (`SPELL_AURA_FORCE_WEATHER = 331`,
//! `SpellAuraEffects.cpp:6008-6022`, `Map::SendZoneWeather` `Map.cpp:3851-3861`):
//! - On initial apply (`AURA_EFFECT_HANDLE_REAL`): emits `SMSG_WEATHER` (`0x26A6`,
//!   `CONNECTION_TYPE_INSTANCE`) with `WeatherState = MiscValue`, `Intensity = 1.0`,
//!   `Abrupt = false`.
//! - On remove: if no other active `SPELL_AURA_FORCE_WEATHER` aura remains on the player,
//!   reads the current zone's dynamic weather (or `WEATHER_STATE_FINE` `0.0`) under a brief
//!   `MapManager` lock and emits `SMSG_WEATHER` strictly outside the lock.

use wow_data::spell::aura_types::SPELL_AURA_FORCE_WEATHER;
use wow_packet::packets::misc::Weather;

use super::AuraRemovalCxLikeCpp;

impl AuraRemovalCxLikeCpp<'_> {
    pub(super) fn sync_force_weather_phase_like_cpp(
        &self,
        spell_id: i32,
        difficulty_id: u8,
        effect_mask: u32,
        apply: bool,
    ) {
        if !self.player.is_logged_in_like_cpp() {
            return;
        }
        let Some(spell_store) = self.spell_store.map(|store| store.as_ref()) else {
            return;
        };
        let Some(effects) = spell_store
            .effects_for_difficulty_like_cpp(spell_id, difficulty_id, self.difficulty_store)
            .filter(|e| !e.is_empty())
            .or_else(|| spell_store.get(spell_id).map(|info| info.effects.as_slice()))
        else {
            return;
        };
        let weather_ids: Vec<u32> = effects
            .iter()
            .filter(|eff| {
                eff.effect_aura == SPELL_AURA_FORCE_WEATHER
                    && 1u32
                        .checked_shl(eff.effect_index)
                        .is_some_and(|bit| effect_mask & bit != 0)
            })
            .map(|eff| eff.effect_misc_value_1 as u32)
            .collect();
        if weather_ids.is_empty() {
            return;
        }

        if apply {
            for weather_id in weather_ids {
                let pkt = Weather::new(weather_id, 1.0, false);
                self.player
                    .packet_publication_like_cpp()
                    .send_packet(&pkt);
            }
            return;
        }

        // C++ `Map::SendZoneWeather` (`Map.cpp:3853`): suppress restore if another
        // `SPELL_AURA_FORCE_WEATHER` aura is still active on the player.
        let still_forced = self
            .player
            .aura_subsystem_snapshot_like_cpp()
            .is_some_and(|auras| {
                auras.runtime_applications_like_cpp().values().any(|app| {
                    spell_store
                        .effects_for_difficulty_like_cpp(
                            app.spell_id,
                            app.difficulty_id,
                            self.difficulty_store,
                        )
                        .filter(|e| !e.is_empty())
                        .or_else(|| {
                            spell_store
                                .get(app.spell_id)
                                .map(|info| info.effects.as_slice())
                        })
                        .is_some_and(|app_effects| {
                            app_effects.iter().any(|eff| {
                                eff.effect_aura == SPELL_AURA_FORCE_WEATHER
                                    && 1u32
                                        .checked_shl(eff.effect_index)
                                        .is_some_and(|bit| app.effect_mask & bit != 0)
                            })
                        })
                })
            });
        if still_forced {
            return;
        }

        if let Some((weather_id, intensity)) = self.player.zone_weather_restore_snapshot_like_cpp()
        {
            let pkt = Weather::new(weather_id, intensity, false);
            self.player
                .packet_publication_like_cpp()
                .send_packet(&pkt);
        }
    }
}
