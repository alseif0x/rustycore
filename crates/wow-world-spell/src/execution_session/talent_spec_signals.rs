// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.211 deferred Dual Talent Specialization spell signals
//! (`SPELL_EFFECT_TALENT_SPEC_COUNT = 161`, `SPELL_EFFECT_TALENT_SPEC_SELECT = 162`,
//! `SpellEffects.cpp:5057-5079`, `Player.cpp:26894-27031, 28657-28668`).
//!
//! Enqueued by `wow-world-spell` during effect execution and drained by
//! `wow-world-application::post_cast_signals` strictly outside `MapManager` locks
//! so async `character_action` save/load, pet/totem/vehicle cleanup, spell/glyph
//! swaps, and packet delivery never hold map locks across `.await`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingTalentSpecSignalLikeCpp {
    /// `SPELL_EFFECT_TALENT_SPEC_COUNT (161)`: `Player::SetBonusTalentGroupCount(count)` +
    /// `Player::SendTalentsInfoData()`.
    SetBonusGroups { count: u8 },
    /// `SPELL_EFFECT_TALENT_SPEC_SELECT (162)`: `Player::ActivateTalentGroup(target_group)`.
    ActivateGroup { target_group: u8 },
}

static PENDING_TALENT_SPEC_SIGNALS: LazyLock<
    Mutex<HashMap<ObjectGuid, Vec<PendingTalentSpecSignalLikeCpp>>>,
> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn push_pending_talent_spec_signal_like_cpp(
    player_guid: ObjectGuid,
    signal: PendingTalentSpecSignalLikeCpp,
) {
    if player_guid.is_empty() {
        return;
    }
    if let Ok(mut map) = PENDING_TALENT_SPEC_SIGNALS.lock() {
        map.entry(player_guid).or_default().push(signal);
    }
}

pub fn take_pending_talent_spec_signals_like_cpp(
    player_guid: ObjectGuid,
) -> Vec<PendingTalentSpecSignalLikeCpp> {
    if player_guid.is_empty() {
        return Vec::new();
    }
    PENDING_TALENT_SPEC_SIGNALS
        .lock()
        .ok()
        .and_then(|mut map| map.remove(&player_guid))
        .unwrap_or_default()
}

/// C++ `Spell::CheckCast` (`Spell.cpp:6446-6457`): players cannot cast
/// `SPELL_EFFECT_TALENT_SPEC_SELECT` during an already-started Battleground/Arena.
#[must_use]
pub(super) fn is_talent_spec_select_blocked_by_bg_like_cpp(
    spell_info: &wow_data::SpellInfo,
    player_guid: ObjectGuid,
) -> bool {
    let is_select = spell_info.effect_type
        == wow_data::spell::spell_effect_types::SPELL_EFFECT_TALENT_SPEC_SELECT
        || spell_info.effects.iter().any(|eff| {
            eff.effect == wow_data::spell::spell_effect_types::SPELL_EFFECT_TALENT_SPEC_SELECT
        });
    is_select
        && wow_world_core::combat_res_probe::is_player_in_progress_battleground_like_cpp(
            player_guid,
        )
}
