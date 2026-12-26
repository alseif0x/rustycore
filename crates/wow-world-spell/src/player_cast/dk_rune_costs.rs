// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 Death Knight `CheckRuneCost`, `TakeRunePower`, `54261` rune wire
//! packet builders, and online rune recharge ticking.
//!
//! C++ anchors:
//! - AzerothCore `Spell.cpp:5411-5532` (`Spell::CheckRuneCost`, `Spell::TakeRunePower`)
//! - TrinityCore 3.4.3 `Spell.cpp:5419-5502`, `Player.cpp:1618-1638, 25537-25635`
//! - `WowClassic.exe` `3.4.3.54261` `0x140718f40` (`RuneData`), `0x140749b3e`
//!   (`SMSG_RESYNC_RUNES = 0x2C5C`), `0x140749bad` (`SMSG_CONVERT_RUNE = 0x2C5D`),
//!   `SMSG_ADD_RUNE_POWER = 0x26B8`, `SMSG_RUNE_REGEN_DEBUG = 0x25B6`.

use wow_constants::{PowerType, SpellCastResult};
use wow_data::SpellPowerCostLikeCpp;
use wow_entities::{
    ConvertRuneResultLikeCpp, Player, RuneDataSnapshotLikeCpp, RuneSpendResultLikeCpp,
    RuneTypeLikeCpp,
};
use wow_packet::packets::spell::{
    AddRunePowerPkt, ConvertRunePkt, ResyncRunesPkt, RuneData, RuneDataWireLikeCpp,
    RuneRegenDebugPkt,
};

/// C++ `CLASS_DEATH_KNIGHT` (`SharedDefines.h`).
pub const CLASS_DEATH_KNIGHT_LIKE_CPP: u8 = 6;

/// Returns `true` for any WotLK/3.4.3 Death Knight rune power type in `SpellPower.db2`.
#[must_use]
pub const fn is_rune_power_type_like_cpp(power_type: i8) -> bool {
    power_type == PowerType::Runes as i8
        || power_type == PowerType::RuneBlood as i8
        || power_type == PowerType::RuneFrost as i8
        || power_type == PowerType::RuneUnholy as i8
}

/// Aggregated Death Knight rune cost extracted from `SpellPower.db2` rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DkRuneSpellCostLikeCpp {
    pub blood: u8,
    pub frost: u8,
    pub unholy: u8,
    pub generic: u8,
}

impl DkRuneSpellCostLikeCpp {
    /// Extract typed (`RuneBlood`/`RuneFrost`/`RuneUnholy`) and generic (`Runes`)
    /// costs from calculated `SpellPower.db2` rows.
    #[must_use]
    pub fn from_power_costs(costs: &[SpellPowerCostLikeCpp]) -> Self {
        let mut out = Self::default();
        for cost in costs {
            if cost.amount <= 0 {
                continue;
            }
            let amount = cost.amount.min(i32::from(u8::MAX)) as u8;
            if cost.power_type == PowerType::RuneBlood as i8 {
                out.blood = out.blood.saturating_add(amount);
            } else if cost.power_type == PowerType::RuneFrost as i8 {
                out.frost = out.frost.saturating_add(amount);
            } else if cost.power_type == PowerType::RuneUnholy as i8 {
                out.unholy = out.unholy.saturating_add(amount);
            } else if cost.power_type == PowerType::Runes as i8 {
                out.generic = out.generic.saturating_add(amount);
            }
        }
        out
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.blood == 0 && self.frost == 0 && self.unholy == 0 && self.generic == 0
    }

    #[must_use]
    pub const fn total_runes(self) -> u8 {
        self.blood
            .saturating_add(self.frost)
            .saturating_add(self.unholy)
            .saturating_add(self.generic)
    }
}

/// C++ `Spell::CheckRuneCost` over canonical `Player::dk_runes()`.
///
/// For non-Death Knight casters or spells with zero rune cost, returns `Ok(())`.
/// For Death Knights with initialized 6-slot `dk_runes`, evaluates typed
/// Blood/Frost/Unholy costs (with Death Rune wildcards) and generic `Runes`
/// count atomically, rejecting insufficient runes with `SpellCastResult::NoPower`.
pub fn check_dk_rune_costs_like_cpp(
    player: &Player,
    costs: &[SpellPowerCostLikeCpp],
) -> Result<(), SpellCastResult> {
    let rune_cost = DkRuneSpellCostLikeCpp::from_power_costs(costs);
    if rune_cost.is_empty() || player.unit().data().class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
        return Ok(());
    }

    let Some(dk_runes) = player.dk_runes() else {
        // Legacy test fixtures that only configured scalar `PowerType::Runes` without
        // calling `init_dk_runes_like_cpp()` keep their scalar check.
        if rune_cost.generic > 0
            && player.get_power(PowerType::Runes) < i32::from(rune_cost.generic)
        {
            return Err(SpellCastResult::NoPower);
        }
        return Ok(());
    };

    if !dk_runes.check_full_rune_cost(
        rune_cost.blood,
        rune_cost.frost,
        rune_cost.unholy,
        rune_cost.generic,
        true,
    ) {
        return Err(SpellCastResult::NoPower);
    }

    Ok(())
}

/// C++ `Spell::TakeRunePower` over canonical `Player::dk_runes()`.
///
/// Consumes typed Blood/Frost/Unholy (and Death wildcard) plus generic rune
/// costs atomically, syncing scalar `PowerType::Runes` and returning any
/// resulting rune conversions (`SMSG_CONVERT_RUNE = 0x2C5D`).
pub fn take_dk_rune_power_like_cpp(
    player: &mut Player,
    costs: &[SpellPowerCostLikeCpp],
    did_hit: bool,
    convert_to_death_mask: u8,
) -> Result<Option<RuneSpendResultLikeCpp>, SpellCastResult> {
    let rune_cost = DkRuneSpellCostLikeCpp::from_power_costs(costs);
    if rune_cost.is_empty() || player.unit().data().class_id != CLASS_DEATH_KNIGHT_LIKE_CPP {
        return Ok(None);
    }

    if player.dk_runes().is_none() {
        return Ok(None);
    }

    player
        .take_dk_rune_power_with_options_like_cpp(
            rune_cost.blood,
            rune_cost.frost,
            rune_cost.unholy,
            rune_cost.generic,
            did_hit,
            convert_to_death_mask,
        )
        .map(Some)
        .ok_or(SpellCastResult::NoPower)
}

/// Convert a canonical entity [`RuneDataSnapshotLikeCpp`] to wire [`RuneData`].
#[must_use]
pub fn rune_data_from_snapshot_like_cpp(snapshot: RuneDataSnapshotLikeCpp) -> RuneData {
    RuneData {
        start: snapshot.start,
        count: snapshot.count,
        cooldowns: snapshot.cooldowns,
    }
}

/// Build `SMSG_RESYNC_RUNES` (`0x2C5C`, `CONNECTION_TYPE_REALM`) from a snapshot.
#[must_use]
pub fn resync_runes_packet_from_snapshot_like_cpp(
    snapshot: RuneDataSnapshotLikeCpp,
) -> ResyncRunesPkt {
    ResyncRunesPkt {
        runes: RuneDataWireLikeCpp {
            start: snapshot.start,
            count: snapshot.count,
            cooldowns: snapshot.cooldowns,
        },
    }
}

/// Build `SMSG_CONVERT_RUNE` (`0x2C5D`, `CONNECTION_TYPE_REALM`) matching `54261` `0x140749bad`.
#[must_use]
pub fn convert_rune_packet_from_result_like_cpp(
    snapshot: RuneDataSnapshotLikeCpp,
    converted: ConvertRuneResultLikeCpp,
) -> ConvertRunePkt {
    ConvertRunePkt {
        runes: RuneDataWireLikeCpp {
            start: converted.start_mask,
            count: converted.available_mask,
            cooldowns: snapshot.cooldowns,
        },
        index: u32::from(converted.slot),
        rune_type: converted.new_type.as_u32(),
    }
}

/// Build `SMSG_ADD_RUNE_POWER` (`0x26B8`, `CONNECTION_TYPE_INSTANCE`).
#[must_use]
pub const fn add_rune_power_packet_from_mask_like_cpp(added_runes_mask: u32) -> AddRunePowerPkt {
    AddRunePowerPkt { added_runes_mask }
}

/// Build `SMSG_RUNE_REGEN_DEBUG` (`0x25B6`, `CONNECTION_TYPE_REALM`) from canonical player runes.
#[must_use]
pub fn rune_regen_debug_packet_for_player_like_cpp(player: &Player) -> Option<RuneRegenDebugPkt> {
    let dk_runes = player.dk_runes()?;
    Some(RuneRegenDebugPkt {
        rune_regen: dk_runes.debug_regen_cooldowns_ms(),
    })
}

/// Map a spell effect's `effect_misc_value_1` to a typed WotLK rune slot type.
#[must_use]
pub const fn rune_type_from_effect_misc_like_cpp(misc_value_1: i32) -> Option<RuneTypeLikeCpp> {
    RuneTypeLikeCpp::from_i32(misc_value_1)
}

/// Advance canonical Death Knight rune recharge for an online session
/// (`Player::RegenerateAll`, `Player.cpp:1618-1638`).
///
/// Emits `PlayerValuesUpdate` and `SMSG_RESYNC_RUNES` (`0x2C5C`, `CONNECTION_TYPE_REALM`)
/// outside the map/player lock whenever at least one recharging rune becomes ready.
pub fn tick_dk_runes_for_session_like_cpp<H: crate::SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
) -> bool {
    if diff_ms == 0 || host.player_guid().is_none() {
        return false;
    }

    let completed = host
        .core()
        .mutate_canonical_player_like_cpp(|player| {
            if player.unit().data().class_id != CLASS_DEATH_KNIGHT_LIKE_CPP
                || !player.unit().is_alive()
                || player.dk_runes().is_none()
            {
                return None;
            }
            let haste_mod = player.unit().data().mod_haste_regen;
            let ready_mask = player.tick_dk_runes_recharge_with_mask_like_cpp(diff_ms, haste_mod);
            if ready_mask == 0 {
                return None;
            }
            let snapshot = player.dk_runes_resync_snapshot_like_cpp()?;
            let update = player.values_update(true);
            Some((update, snapshot))
        })
        .flatten();

    let Some((update, snapshot)) = completed else {
        return false;
    };

    host.core().send_player_values_update_like_cpp(&update);
    host.core()
        .send_packet_realm(&resync_runes_packet_from_snapshot_like_cpp(snapshot));
    true
}

#[cfg(test)]
#[path = "../../unit_tests/dk_runes_tests.rs"]
mod tests;
