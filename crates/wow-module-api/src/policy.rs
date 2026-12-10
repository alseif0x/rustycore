// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pre-decision XP policy contract (#583 M0, `Player.cpp:2189-2226`).
//!
//! Modules contribute typed XP adjustments in deterministic `ModuleId` order.
//! Every contribution is validated and recorded in an explainable provenance
//! trace; conflicting exclusive policies are rejected fail-closed.

use std::fmt;

use wow_core::ObjectGuid;

use crate::ModuleId;

/// Upper bound on a single module's multiplicative XP percentage (100 = 1.0x, 1000 = 10.0x).
pub const MAX_XP_MULTIPLIER_PERCENT: u32 = 1_000;
/// Bounds on a single module's flat XP bonus.
pub const MIN_XP_FLAT_BONUS: i32 = -1_000_000;
pub const MAX_XP_FLAT_BONUS: i32 = 1_000_000;

/// Source of an XP award at the `Player::GiveXP` pre-decision boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum XpGainSource {
    Kill,
    Quest,
    Exploration,
    Other,
}

/// Immutable snapshot passed to [`XpPolicyModule::on_xp_gain`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct XpGainSnapshot {
    pub player_guid: ObjectGuid,
    pub level: u8,
    pub base_xp: u32,
    pub source: XpGainSource,
}

/// One module's typed contribution to an XP pre-decision.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum XpPolicyContribution {
    /// Make no change.
    #[default]
    Pass,
    /// Scale the running XP by `percent / 100` (clamped to `0..=MAX_XP_MULTIPLIER_PERCENT`).
    MultiplyPercent(u32),
    /// Add a signed flat XP delta (clamped to `MIN_XP_FLAT_BONUS..=MAX_XP_FLAT_BONUS`).
    FlatBonus(i32),
    /// Exclusively replace the XP value. At most one module may issue an
    /// exclusive override on a given decision; a second override produces
    /// [`XpPolicyConflict`].
    ExclusiveOverride(u32),
}

/// Explainable provenance record for one module's contribution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XpPolicyTraceEntry {
    pub module_id: ModuleId,
    pub contribution: XpPolicyContribution,
    pub resulting_xp: u32,
}

/// Final resolved XP decision and its complete ordered provenance trace.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XpPolicyResolution {
    pub base_xp: u32,
    pub final_xp: u32,
    pub trace: Vec<XpPolicyTraceEntry>,
    /// Modules whose `on_xp_gain` callback panicked and were disabled.
    pub disabled: Vec<ModuleId>,
}

/// Two modules issued conflicting exclusive XP overrides.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct XpPolicyConflict {
    pub first_module: ModuleId,
    pub second_module: ModuleId,
}

impl fmt::Display for XpPolicyConflict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "exclusive XP policy conflict between {} and {}",
            self.first_module, self.second_module
        )
    }
}

impl std::error::Error for XpPolicyConflict {}

/// Pre-decision XP policy hook mirroring C++ `ScriptMgr::OnGiveXP` (`Player.cpp:2189-2226`).
pub trait XpPolicyModule: Send + Sync {
    /// Declare whether this module claims exclusive ownership of XP policy.
    /// Registration rejects a second exclusive XP policy before startup completes.
    fn is_exclusive_xp_policy(&self) -> bool {
        false
    }

    fn on_xp_gain(&self, snapshot: &XpGainSnapshot) -> XpPolicyContribution;
}

/// Apply one validated contribution to the running XP total.
pub(crate) fn apply_xp_contribution(
    running_xp: u32,
    contribution: XpPolicyContribution,
) -> (XpPolicyContribution, u32) {
    match contribution {
        XpPolicyContribution::Pass => (XpPolicyContribution::Pass, running_xp),
        XpPolicyContribution::MultiplyPercent(pct) => {
            let clamped = pct.min(MAX_XP_MULTIPLIER_PERCENT);
            let scaled = (u64::from(running_xp) * u64::from(clamped)) / 100;
            (
                XpPolicyContribution::MultiplyPercent(clamped),
                u32::try_from(scaled).unwrap_or(u32::MAX),
            )
        }
        XpPolicyContribution::FlatBonus(delta) => {
            let clamped = delta.clamp(MIN_XP_FLAT_BONUS, MAX_XP_FLAT_BONUS);
            let adjusted = i64::from(running_xp)
                .saturating_add(i64::from(clamped))
                .clamp(0, i64::from(u32::MAX)) as u32;
            (XpPolicyContribution::FlatBonus(clamped), adjusted)
        }
        XpPolicyContribution::ExclusiveOverride(value) => {
            (XpPolicyContribution::ExclusiveOverride(value), value)
        }
    }
}
