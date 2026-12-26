// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://github.com/TrinityCore/TrinityCore

//! Canonical `Unit` reactive timers (`Unit.h:588-595, 1651-1653`; `Unit.cpp:467-477, 10093-10136`)
//! and health-threshold `UNIT_FIELD_AURASTATE` synchronization.

use super::super::{AURA_STATE_DEFENSIVE, AURA_STATE_DEFENSIVE_2, AURA_STATE_WOUNDED_20_PERCENT};
use super::AuraSubsystem;

/// C++ `REACTIVE_TIMER_START` (`Unit.h:588`): 4 seconds, NOT 5 seconds.
pub const REACTIVE_TIMER_START_MS_LIKE_CPP: u32 = 4_000;

/// C++ `AuraStateType` health-threshold indices (`SharedDefines.h:2512-2530`).
pub const AURA_STATE_WOUNDED_25_PERCENT: u8 = 6;
pub const AURA_STATE_WOUNDED_35_PERCENT: u8 = 13;
pub const AURA_STATE_WOUND_HEALTH_20_80: u8 = 21;
pub const AURA_STATE_HEALTHY_75_PERCENT: u8 = 23;
pub const AURA_STATE_WOUND_HEALTH_35_80: u8 = 24;

/// Bitmask of all six health-threshold aura states maintained by `Unit::Update` (`Unit.cpp:469-477`).
pub const HEALTH_THRESHOLD_AURA_STATE_MASK_ALL_LIKE_CPP: u32 = (1_u32
    << (AURA_STATE_WOUNDED_20_PERCENT - 1))
    | (1_u32 << (AURA_STATE_WOUNDED_25_PERCENT - 1))
    | (1_u32 << (AURA_STATE_WOUNDED_35_PERCENT - 1))
    | (1_u32 << (AURA_STATE_WOUND_HEALTH_20_80 - 1))
    | (1_u32 << (AURA_STATE_HEALTHY_75_PERCENT - 1))
    | (1_u32 << (AURA_STATE_WOUND_HEALTH_35_80 - 1));

/// C++ `ReactiveType` (`Unit.h:590-595`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum ReactiveTypeLikeCpp {
    Defense = 0,
    Defense2 = 1,
}

impl ReactiveTypeLikeCpp {
    /// Corresponding C++ `AuraStateType` (`Unit.cpp:10098-10101, 10117-10129`).
    #[must_use]
    pub const fn aura_state_like_cpp(self) -> u8 {
        match self {
            Self::Defense => AURA_STATE_DEFENSIVE,
            Self::Defense2 => AURA_STATE_DEFENSIVE_2,
        }
    }
}

/// C++ `Unit::Update` health-derived `UNIT_FIELD_AURASTATE` bits (`Unit.cpp:469-477`).
#[must_use]
pub fn health_threshold_aura_state_mask_like_cpp(
    current_health: u64,
    max_health: u64,
    alive: bool,
) -> u32 {
    if !alive || max_health == 0 {
        return 0;
    }
    let below = |p: u64| current_health.saturating_mul(100) < max_health.saturating_mul(p);
    let above = |p: u64| current_health.saturating_mul(100) > max_health.saturating_mul(p);
    let bit = |state: u8, active: bool| if active { 1_u32 << (state - 1) } else { 0 };
    bit(AURA_STATE_WOUNDED_20_PERCENT, below(20))
        | bit(AURA_STATE_WOUNDED_25_PERCENT, below(25))
        | bit(AURA_STATE_WOUNDED_35_PERCENT, below(35))
        | bit(AURA_STATE_WOUND_HEALTH_20_80, below(20) || above(80))
        | bit(AURA_STATE_HEALTHY_75_PERCENT, above(75))
        | bit(AURA_STATE_WOUND_HEALTH_35_80, below(35) || above(80))
}

impl AuraSubsystem {
    /// Remaining ms for `reactive` (`Unit::m_reactiveTimer[reactive]`).
    #[must_use]
    pub const fn reactive_timer_ms_like_cpp(&self, reactive: ReactiveTypeLikeCpp) -> u32 {
        self.reactive_timers_ms_like_cpp[reactive as usize]
    }

    /// C++ `Unit::StartReactiveTimer` (`Unit.h:1652`): starts 4s timer; returns `true` iff mask changed.
    pub fn start_reactive_timer_like_cpp(&mut self, reactive: ReactiveTypeLikeCpp) -> bool {
        self.reactive_timers_ms_like_cpp[reactive as usize] = REACTIVE_TIMER_START_MS_LIKE_CPP;
        let state = reactive.aura_state_like_cpp();
        if self.has_aura_state(state) {
            return false;
        }
        self.modify_aura_state(state, true);
        true
    }

    /// C++ `Unit::UpdateReactives` (`Unit.cpp:10104-10136`): ticks active timers and clears unheld bits.
    pub fn update_reactives_like_cpp(&mut self, diff_ms: u32) -> bool {
        let mut changed = false;
        for reactive in [ReactiveTypeLikeCpp::Defense, ReactiveTypeLikeCpp::Defense2] {
            let idx = reactive as usize;
            let timer = self.reactive_timers_ms_like_cpp[idx];
            if timer > 0 {
                let next = timer.saturating_sub(diff_ms);
                self.reactive_timers_ms_like_cpp[idx] = next;
                if next == 0 {
                    changed |= self.clear_reactive_bit_if_unheld(reactive);
                }
            }
        }
        changed
    }

    /// C++ `Unit::ClearAllReactives` (`Unit.cpp:10093-10102`): zeros timers and clears unheld bits.
    pub fn clear_all_reactives_with_timers_like_cpp(&mut self) -> bool {
        self.reactive_timers_ms_like_cpp = [0; 2];
        let d1 = self.clear_reactive_bit_if_unheld(ReactiveTypeLikeCpp::Defense);
        let d2 = self.clear_reactive_bit_if_unheld(ReactiveTypeLikeCpp::Defense2);
        d1 || d2
    }

    /// Updates only `HEALTH_THRESHOLD_AURA_STATE_MASK_ALL_LIKE_CPP` bits; returns `true` iff changed.
    pub fn sync_health_threshold_aura_states_like_cpp(
        &mut self,
        current_health: u64,
        max_health: u64,
        alive: bool,
    ) -> bool {
        let desired = health_threshold_aura_state_mask_like_cpp(current_health, max_health, alive);
        let next =
            (self.aura_state_mask & !HEALTH_THRESHOLD_AURA_STATE_MASK_ALL_LIKE_CPP) | desired;
        if next == self.aura_state_mask {
            return false;
        }
        self.aura_state_mask = next;
        self.invalidate_spell_hit_aura_authority_like_cpp();
        true
    }

    fn clear_reactive_bit_if_unheld(&mut self, reactive: ReactiveTypeLikeCpp) -> bool {
        let state = reactive.aura_state_like_cpp();
        if self.has_aura_state(state) && self.aura_state_auras.get(&state).is_none_or(Vec::is_empty)
        {
            self.modify_aura_state(state, false);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::ReactiveTypeLikeCpp as R;
    use super::*;
    use crate::unit_subsystems::AppliedAuraRef;
    use wow_core::ObjectGuid;

    #[test]
    fn reactive_timers_start_refresh_expire_clear_and_respect_aura_state_auras() {
        let mut auras = AuraSubsystem::default();
        let t = |a: &AuraSubsystem, r| a.reactive_timer_ms_like_cpp(r);
        assert_eq!(t(&auras, R::Defense), 0);
        assert!(auras.start_reactive_timer_like_cpp(R::Defense));
        assert_eq!(t(&auras, R::Defense), 4_000);
        assert!(auras.has_aura_state(AURA_STATE_DEFENSIVE));
        assert!(!auras.update_reactives_like_cpp(2_500));
        assert_eq!(t(&auras, R::Defense), 1_500);
        // Refresh resets to 4s without mutating aura_state_mask.
        assert!(!auras.start_reactive_timer_like_cpp(R::Defense));
        assert_eq!(t(&auras, R::Defense), 4_000);
        assert!(!auras.update_reactives_like_cpp(3_999));
        assert!(auras.update_reactives_like_cpp(1));
        assert_eq!(t(&auras, R::Defense), 0);
        assert!(!auras.has_aura_state(AURA_STATE_DEFENSIVE));
        // Aura-held state survives both expiry and clear_all_reactives_with_timers_like_cpp.
        let held = AppliedAuraRef::new(900, ObjectGuid::EMPTY, 0, 1);
        auras.register_applied_aura(held, Some(AURA_STATE_DEFENSIVE_2), 0, 0);
        assert!(!auras.start_reactive_timer_like_cpp(R::Defense2));
        assert!(!auras.update_reactives_like_cpp(4_000));
        assert_eq!(t(&auras, R::Defense2), 0);
        assert!(auras.has_aura_state(AURA_STATE_DEFENSIVE_2));
        assert!(auras.start_reactive_timer_like_cpp(R::Defense));
        assert!(!auras.start_reactive_timer_like_cpp(R::Defense2));
        assert!(auras.clear_all_reactives_with_timers_like_cpp());
        assert_eq!((t(&auras, R::Defense), t(&auras, R::Defense2)), (0, 0));
        assert!(!auras.has_aura_state(AURA_STATE_DEFENSIVE));
        assert!(auras.has_aura_state(AURA_STATE_DEFENSIVE_2));
        assert!(!auras.clear_all_reactives_with_timers_like_cpp());
    }

    #[test]
    fn sync_health_thresholds_covers_all_six_bits_and_preserves_defensive() {
        let mut auras = AuraSubsystem::default();
        let bit = |s: u8| 1_u32 << (s - 1);
        let def = bit(AURA_STATE_DEFENSIVE);
        let h75 = bit(AURA_STATE_HEALTHY_75_PERCENT);
        let w25 = bit(AURA_STATE_WOUNDED_25_PERCENT);
        let w35 = bit(AURA_STATE_WOUNDED_35_PERCENT) | bit(AURA_STATE_WOUND_HEALTH_35_80);
        let all = HEALTH_THRESHOLD_AURA_STATE_MASK_ALL_LIKE_CPP;
        assert!(auras.start_reactive_timer_like_cpp(R::Defense));
        for (hp, max_hp, alive, want) in [
            (100, 100, true, 0x00D0_0000),
            (76, 100, true, h75),
            (50, 100, true, 0),
            (34, 100, true, w35),
            (24, 100, true, w25 | w35),
            (19, 100, true, all & !h75),
            (19, 100, false, 0),
        ] {
            let mask = health_threshold_aura_state_mask_like_cpp(hp, max_hp, alive);
            assert_eq!(mask, want);
            assert!(auras.sync_health_threshold_aura_states_like_cpp(hp, max_hp, alive));
            assert_eq!(auras.aura_state_mask, want | def);
            assert!(!auras.sync_health_threshold_aura_states_like_cpp(hp, max_hp, alive));
        }
    }
}
