// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.206 authoritative per-tick zone weather broadcast drain & empty-zone cleanup
//! (`Weather::Update` / `Weather::UpdateWeather`, `Weather.cpp:58-60, 206-271`,
//! `Map::SetZoneWeather`, `Map.cpp:3927-3944`).

use wow_data::SpellStore;
use wow_data::spell::aura_types::SPELL_AURA_FORCE_WEATHER;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::Weather;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{PlayerRegistration, PlayerRegistry};

/// Drain all pending dynamic (`DefaultWeather`) and scripted (`SetZoneWeather`)
/// weather transitions across canonical maps under one brief `MapManager` lock,
/// destroy idle `DefaultWeather` when 0 players occupy its zone (`Weather.cpp:58-60`),
/// skip players carrying `SPELL_AURA_FORCE_WEATHER` (`331`) on dynamic updates, and
/// deliver `SMSG_WEATHER` (`0x26A6`) strictly outside the `MapManager` lock.
pub fn drain_and_broadcast_zone_weather_updates_like_cpp(
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    spell_store: Option<&SpellStore>,
) -> usize {
    let recipients = registry.runtime_recipients();
    let deliveries: Vec<(PlayerRegistration, Vec<u8>)> = {
        let Ok(mut guard) = manager.lock() else {
            return 0;
        };
        let mut out = Vec::new();
        guard.do_for_all_maps_mut(|managed| {
            let Ok(map_id) = u16::try_from(managed.map_id()) else {
                return;
            };
            let instance_id = managed.instance_id();
            let map = managed.map_mut();
            let broadcasts = map.take_pending_weather_broadcasts_like_cpp();
            if broadcasts.is_empty() {
                return;
            }
            for bc in broadcasts {
                let mut total_in_zone = 0usize;
                let mut eligible = Vec::new();
                for r in &recipients {
                    if !r.is_in_world || r.map_id != map_id || r.instance_id != instance_id {
                        continue;
                    }
                    let Some(player) = map.get_typed_player(r.guid) else {
                        continue;
                    };
                    let p_zone = {
                        let local = player.gameplay_state().world_local.zone_id_like_cpp();
                        if local != 0 {
                            local
                        } else {
                            player.unit().world().zone_id()
                        }
                    };
                    if p_zone != bc.zone_id {
                        continue;
                    }
                    total_in_zone += 1;
                    if bc.is_default_weather && player_has_force_weather_aura(player, spell_store) {
                        continue;
                    }
                    eligible.push(r.registration);
                }
                if total_in_zone == 0 && bc.is_default_weather {
                    // C++ `Weather::Update` (`Weather.cpp:58-60, 219-220`):
                    // weather is removed when SendZoneMessage finds 0 players in the zone.
                    let _ = map.remove_zone_default_weather_if_empty_like_cpp(bc.zone_id);
                    continue;
                }
                if eligible.is_empty() {
                    continue;
                }
                let pkt_bytes = Weather::new(bc.weather_state, bc.intensity, bc.abrupt).to_bytes();
                for reg in eligible {
                    out.push((reg, pkt_bytes.clone()));
                }
            }
        });
        out
    };

    let mut delivered = 0usize;
    for (reg, bytes) in deliveries {
        if registry.send_current_packet(reg, bytes).is_ok() {
            delivered += 1;
        }
    }
    delivered
}

fn player_has_force_weather_aura(
    player: &wow_entities::Player,
    spell_store: Option<&SpellStore>,
) -> bool {
    let Some(store) = spell_store else {
        return false;
    };
    player
        .unit()
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .any(|aura| {
            store
                .effects_for_difficulty_like_cpp(aura.spell_id, aura.difficulty_id, None)
                .or_else(|| store.get(aura.spell_id).map(|info| info.effects()))
                .is_some_and(|effects| {
                    effects
                        .iter()
                        .any(|eff| eff.effect_aura == SPELL_AURA_FORCE_WEATHER)
                })
        })
}
