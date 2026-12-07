// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical per-aura proc runtime state owned by `Unit::AuraSubsystem`.
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Aura::m_procCharges`, `Aura::m_isUsingCharges` (`SpellAuras.h`)
//! - `Aura::m_procCooldown`, `Aura::m_lastProcAttemptTime`, `Aura::m_lastProcSuccessTime`
//!   (`SpellAuras.cpp:1745-1792`, `1997-2012`)

use std::time::{Duration, Instant};

/// Per-aura-slot proc runtime state (charges, internal cooldown, rPPM timestamps).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuraProcRuntimeStateLikeCpp {
    pub remain_charges: u8,
    pub using_charges: bool,
    pub proc_cooldown_until: Option<Instant>,
    pub last_proc_attempt: Instant,
    pub last_proc_success: Instant,
}

impl AuraProcRuntimeStateLikeCpp {
    pub fn new(charges: u8, now: Instant) -> Self {
        Self {
            remain_charges: charges,
            using_charges: charges > 0,
            proc_cooldown_until: None,
            last_proc_attempt: now,
            last_proc_success: now,
        }
    }

    pub fn is_on_cooldown(&self, now: Instant) -> bool {
        self.proc_cooldown_until.is_some_and(|until| now < until)
    }

    pub fn add_cooldown(&mut self, cooldown_ms: u32, now: Instant) {
        if cooldown_ms == 0 {
            return;
        }
        self.proc_cooldown_until = Some(now + Duration::from_millis(u64::from(cooldown_ms)));
    }

    pub fn record_attempt(&mut self, now: Instant) {
        self.last_proc_attempt = now;
    }

    pub fn record_success(&mut self, now: Instant) {
        self.last_proc_success = now;
    }

    /// C++ `Aura::PrepareProcChargeDrop` (`SpellAuras.cpp:1770-1778`):
    /// decrements one charge when `using_charges` is true and returns the new
    /// remaining count.
    pub fn drop_charge(&mut self) -> Option<u8> {
        if !self.using_charges {
            return None;
        }
        self.remain_charges = self.remain_charges.saturating_sub(1);
        Some(self.remain_charges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_state_tracks_cooldown_and_charges_like_cpp() {
        let t0 = Instant::now();
        let mut state = AuraProcRuntimeStateLikeCpp::new(2, t0);
        assert!(state.using_charges);
        assert_eq!(state.remain_charges, 2);
        assert!(!state.is_on_cooldown(t0));

        state.add_cooldown(1500, t0);
        assert!(state.is_on_cooldown(t0 + Duration::from_millis(1499)));
        assert!(!state.is_on_cooldown(t0 + Duration::from_millis(1500)));

        assert_eq!(state.drop_charge(), Some(1));
        assert_eq!(state.drop_charge(), Some(0));
        assert_eq!(state.remain_charges, 0);
    }
}
