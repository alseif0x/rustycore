// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Persistence state for Player trait configurations (`Player.cpp:26691-26860`).

/// Persistence state mirroring C++ `Player::m_traitConfigStates` (`PlayerSpellState`,
/// `Player.cpp:26806`).
///
/// C++ `Player::_LoadTraits` (`Player.cpp:26691-26698`) calls `AddTraitConfig`
/// even after `ValidateConfig` replaces invalid persisted entries with granted
/// entries, leaving the config `Unchanged` so `_SaveTraits` does not rewrite
/// rows solely because login normalized them. Only runtime mutations
/// (`CreateTraitConfig` / `UpdateTraitConfig` / delete) mark a config dirty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayerTraitConfigSaveState {
    #[default]
    Unchanged,
    Changed,
    Removed,
}
