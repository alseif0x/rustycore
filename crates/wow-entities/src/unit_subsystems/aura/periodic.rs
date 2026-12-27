// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical periodic aura tick timer (`AuraEffect::Update`,
//! `SpellAuraEffects.cpp:1080-1102`) owned by `Unit`'s `AuraSubsystem`.

/// Per-`(aura_slot, effect_index)` periodic tick timer state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicAuraTickStateLikeCpp {
    /// Period between ticks in milliseconds (`AuraEffect::_period`).
    pub period_ms: u32,
    /// Accumulated elapsed time since the previous tick (`AuraEffect::_periodicTimer`).
    pub timer_ms: u32,
    /// Number of ticks already fired (`AuraEffect::_ticksDone`).
    pub ticks_done: u32,
    /// Maximum ticks over the aura's duration (`AuraEffect::GetTotalTicks()`),
    /// or `None` for permanent/passive auras.
    pub total_ticks: Option<u32>,
    /// Whether `SPELL_ATTR5_EXTRA_INITIAL_PERIOD` adds an immediate tick on apply
    /// and increases `total_ticks` by 1 (`SpellAuraEffects.cpp:792, 806`).
    pub extra_initial_period: bool,
}

impl PeriodicAuraTickStateLikeCpp {
    /// Construct from C++ `period_ms` and aura `duration_total_ms` (`<= 0` means permanent).
    #[allow(dead_code)]
    pub const fn new(period_ms: u32, duration_total_ms: i32) -> Self {
        Self::new_with_extra_initial_period(period_ms, duration_total_ms, false)
    }

    /// Construct with C++ `SPELL_ATTR5_EXTRA_INITIAL_PERIOD` support
    /// (`SpellAuraEffects.cpp:786-809`).
    pub const fn new_with_extra_initial_period(
        period_ms: u32,
        duration_total_ms: i32,
        extra_initial_period: bool,
    ) -> Self {
        let total_ticks = if duration_total_ms > 0 && period_ms > 0 {
            let base = (duration_total_ms as u32) / period_ms;
            Some(if extra_initial_period {
                base.saturating_add(1)
            } else {
                base
            })
        } else {
            None
        };
        let timer_ms = if extra_initial_period { period_ms } else { 0 };
        Self {
            period_ms,
            timer_ms,
            ticks_done: 0,
            total_ticks,
            extra_initial_period,
        }
    }

    /// Refresh duration without resetting `_periodicTimer` (exact C++ `Aura::RefreshDuration`
    /// behavior — preserves in-flight tick cadence across refreshes).
    pub fn refresh_duration(&mut self, duration_total_ms: i32) {
        self.ticks_done = 0;
        self.total_ticks = if duration_total_ms > 0 && self.period_ms > 0 {
            let base = (duration_total_ms as u32) / self.period_ms;
            Some(if self.extra_initial_period {
                base.saturating_add(1)
            } else {
                base
            })
        } else {
            None
        };
    }

    /// Advance by `diff_ms` and return the exact number of periodic ticks fired
    /// (`SpellAuraEffects.cpp:1085-1101`), preserving lag remainder and honoring `total_ticks`.
    pub fn advance(&mut self, diff_ms: u32) -> u32 {
        if self.period_ms == 0 {
            return 0;
        }
        self.timer_ms = self.timer_ms.saturating_add(diff_ms);
        let mut fired = 0_u32;
        while self.timer_ms >= self.period_ms {
            self.timer_ms -= self.period_ms;
            if let Some(max_ticks) = self.total_ticks
                && self.ticks_done.saturating_add(1) > max_ticks
            {
                break;
            }
            self.ticks_done = self.ticks_done.saturating_add(1);
            fired = fired.saturating_add(1);
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_timer_preserves_lag_remainder_and_caps_at_total_ticks() {
        // 9000ms aura with 3000ms period -> 3 total ticks.
        let mut state = PeriodicAuraTickStateLikeCpp::new(3_000, 9_000);
        assert_eq!(state.total_ticks, Some(3));
        assert_eq!(state.advance(1_500), 0);
        assert_eq!(state.advance(2_000), 1); // 3500 -> fires 1, 500ms remainder
        assert_eq!(state.timer_ms, 500);
        assert_eq!(state.advance(6_000), 2); // 6500 -> fires ticks 2 & 3, 500ms remainder
        assert_eq!(state.ticks_done, 3);
        assert_eq!(state.advance(3_000), 0); // capped at total_ticks = 3

        // Refresh resets ticks_done while preserving 500ms timer remainder!
        state.refresh_duration(9_000);
        assert_eq!(state.ticks_done, 0);
        assert_eq!(state.timer_ms, 500);
        assert_eq!(state.advance(2_500), 1);
    }

    #[test]
    fn extra_initial_period_fires_immediately_and_adds_one_total_tick() {
        // 9000ms aura with 3000ms period + SPELL_ATTR5_EXTRA_INITIAL_PERIOD -> 4 total ticks!
        let mut state =
            PeriodicAuraTickStateLikeCpp::new_with_extra_initial_period(3_000, 9_000, true);
        assert_eq!(state.total_ticks, Some(4));
        assert_eq!(state.timer_ms, 3_000);
        assert_eq!(state.advance(1), 1); // fires immediate tick 1, 1ms elapsed toward tick 2
        assert_eq!(state.ticks_done, 1);
        assert_eq!(state.timer_ms, 1);
        assert_eq!(state.advance(9_000), 3); // fires ticks 2, 3, 4
        assert_eq!(state.ticks_done, 4);
        assert_eq!(state.advance(3_000), 0); // capped at total_ticks = 4
    }
}
