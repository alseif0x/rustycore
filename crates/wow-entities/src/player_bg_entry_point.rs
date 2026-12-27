// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical `Player::m_bgData` return-point storage (`SetBattlegroundEntryPoint` /
//! `TeleportToBGEntryPoint`, `Player.cpp:1483-1492, 22863-22904`), owned on
//! [`crate::PlayerGameplayState`] outside the `player/` hotspot (`L27` / `L16` / `#48`).

use wow_core::Position;

use crate::{Player, RepresentedAuraEffectLikeCpp};

/// C++ `PlayerDelayedOperations` (`Player.h:883-892`) bits used on battleground / LFG return.
pub const DELAYED_BG_MOUNT_RESTORE_LIKE_CPP: u32 = 0x08;
pub const DELAYED_BG_TAXI_RESTORE_LIKE_CPP: u32 = 0x10;
pub const DELAYED_BG_GROUP_RESTORE_LIKE_CPP: u32 = 0x20;

/// C++ `BGData::joinPos`, `taxiPath`, and `mountSpell` (`Player.h:831-843`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerBattlegroundEntryPointLikeCpp {
    pub map_id: u32,
    pub position: Position,
    pub taxi_path: [u32; 2],
    pub mount_spell: u32,
}

/// Capture C++ `Player::SetBattlegroundEntryPoint` (`Player.cpp:22863-22904`)
/// from canonical `Player` state without mutating the player.
///
/// - When the player has an active taxi route (`!m_taxi.empty()`), captures
///   `taxi_path = [source, dest]`, `mount_spell = 0`, and the player's current
///   world location.
/// - Otherwise clears `taxi_path`, records the first mounted visible aura spell
///   ID (if any), and captures the current world location when neither in a
///   dungeon nor a battleground/arena.
/// - If no valid location can be determined from the current map, preserves an
///   existing entry point or falls back to `m_homebind` (`Player.cpp:22902-22903`).
#[must_use]
pub fn capture_battleground_entry_point_like_cpp(
    player: &Player,
    current_is_dungeon: bool,
    current_is_bg_or_arena: bool,
) -> Option<PlayerBattlegroundEntryPointLikeCpp> {
    let unit = player.unit();
    let taxi_dests = player.gameplay_state().taxi.destinations_like_cpp();
    if !taxi_dests.is_empty() {
        let source = taxi_dests[0];
        let dest = taxi_dests.get(1).copied().unwrap_or(0);
        return Some(PlayerBattlegroundEntryPointLikeCpp {
            map_id: unit.world().map_id(),
            position: unit.world().position(),
            taxi_path: [source, dest],
            mount_spell: 0,
        });
    }

    let mount_spell = unit
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
        .find(|app| app.represented_effect == Some(RepresentedAuraEffectLikeCpp::Mounted))
        .and_then(|app| u32::try_from(app.spell_id).ok())
        .unwrap_or(0);

    if !current_is_dungeon && !current_is_bg_or_arena {
        return Some(PlayerBattlegroundEntryPointLikeCpp {
            map_id: unit.world().map_id(),
            position: unit.world().position(),
            taxi_path: [0, 0],
            mount_spell,
        });
    }

    if let Some(existing) = player.gameplay_state().bg_entry_point {
        return Some(PlayerBattlegroundEntryPointLikeCpp {
            taxi_path: [0, 0],
            mount_spell,
            ..existing
        });
    }

    player
        .gameplay_state()
        .homebind
        .map(|hb| PlayerBattlegroundEntryPointLikeCpp {
            map_id: u32::from(hb.map_id),
            position: hb.position,
            taxi_path: [0, 0],
            mount_spell,
        })
}

/// Resolve the destination for C++ `Player::TeleportToBGEntryPoint`
/// (`Player.cpp:1483-1492`), returning the captured `bg_entry_point` or falling
/// back to `m_homebind` if no entry point was captured.
#[must_use]
pub fn resolve_battleground_entry_point_for_return_like_cpp(
    player: &Player,
) -> Option<PlayerBattlegroundEntryPointLikeCpp> {
    player.gameplay_state().bg_entry_point.or_else(|| {
        player
            .gameplay_state()
            .homebind
            .map(|hb| PlayerBattlegroundEntryPointLikeCpp {
                map_id: u32::from(hb.map_id),
                position: hb.position,
                taxi_path: [0, 0],
                mount_spell: 0,
            })
    })
}
