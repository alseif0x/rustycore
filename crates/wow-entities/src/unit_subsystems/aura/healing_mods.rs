// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Incoming healing-taken aura modifiers (`Unit::SpellHealingBonusTaken`,
//! `Unit.cpp:7229-7280`), split from `queries_and_diminishing.rs` (`L4` / `#48`).

use super::*;

impl AuraSubsystem {
    /// C++ `Unit::SpellHealingBonusTaken` (`Unit.cpp:7229-7280`) percentage multiplier:
    /// - `SPELL_AURA_MOD_HEALING_PCT` (`118`, most-negative + most-positive `AddPct`)
    /// - `SPELL_AURA_MOD_HOT_PCT` (`259`, most-negative + most-positive `AddPct`, only when `is_dot`)
    /// - `SPELL_AURA_MOD_HEALING_RECEIVED` (`283`, multiplicative)
    /// - `SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER` (`504`, multiplicative for `aura.caster_guid == caster_guid`)
    ///
    /// Clamped `>= 0.0`.
    #[must_use]
    pub fn healing_taken_multiplier_for_type_like_cpp(
        &self,
        is_dot: bool,
        caster_guid: Option<ObjectGuid>,
    ) -> f32 {
        const SPELL_AURA_MOD_HEALING_PCT: i32 = 118;
        const SPELL_AURA_MOD_HOT_PCT: i32 = 259;
        const SPELL_AURA_MOD_HEALING_RECEIVED: i32 = 283;
        const SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER: i32 = 504;

        let apply_min_max = |mult: &mut f32, aura_type: i32| {
            let mut min_neg = 0i32;
            let mut max_pos = 0i32;
            for aura in self
                .applied_aura_types
                .get(&aura_type)
                .into_iter()
                .flatten()
            {
                let amt = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
                min_neg = min_neg.min(amt);
                max_pos = max_pos.max(amt);
            }
            if min_neg != 0 {
                *mult *= 1.0 + min_neg as f32 / 100.0;
            }
            if max_pos != 0 {
                *mult *= 1.0 + max_pos as f32 / 100.0;
            }
        };

        let mut mult = 1.0_f32;
        apply_min_max(&mut mult, SPELL_AURA_MOD_HEALING_PCT);
        if is_dot {
            apply_min_max(&mut mult, SPELL_AURA_MOD_HOT_PCT);
        }
        mult *= self.total_aura_multiplier_like_cpp(SPELL_AURA_MOD_HEALING_RECEIVED);
        if let Some(caster) = caster_guid.filter(|g| !g.is_empty()) {
            for aura in self
                .applied_aura_types
                .get(&SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER)
                .into_iter()
                .flatten()
            {
                if aura.caster_guid == caster {
                    let amt = self.applied_aura_amounts.get(aura).copied().unwrap_or(0);
                    mult *= (1.0 + amt as f32 / 100.0).max(0.0);
                }
            }
        }
        mult.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn healing_taken_multiplier_for_type_applies_hot_pct_only_on_dot_and_filters_caster() {
        let mut auras = AuraSubsystem::default();
        let caster_a = ObjectGuid::create_player(1, 501);
        let caster_b = ObjectGuid::create_player(1, 502);

        // Mortal Strike (-50% on 118) + +20% on 118 => 0.5 * 1.2 = 0.60
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1001, caster_a, 0, 1), 118, -50, 0);
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1002, caster_a, 1, 1), 118, 20, 0);
        // HoT modifiers (259): -25% and +40% (must only apply when is_dot == true)
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1003, caster_a, 2, 1), 259, -25, 0);
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1004, caster_a, 3, 1), 259, 40, 0);
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1005, caster_a, 4, 1), 259, 10, 0);
        // Caster-specific modifier (504): +50% only for caster_a, +100% only for caster_b
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1006, caster_a, 5, 1), 504, 50, 0);
        auras.register_applied_aura_effect_like_cpp(AppliedAuraRef::new(1007, caster_b, 6, 1), 504, 100, 0);

        // Direct heal from caster_a: 0.60 * 1.50 = 0.90 (259 ignored, caster_b's 504 ignored)
        let direct_a = auras.healing_taken_multiplier_for_type_like_cpp(false, Some(caster_a));
        assert!((direct_a - 0.90).abs() < 1e-5, "got {direct_a}");

        // Periodic HoT from caster_a: 0.60 * 0.75 * 1.40 * 1.50 = 0.945
        let dot_a = auras.healing_taken_multiplier_for_type_like_cpp(true, Some(caster_a));
        assert!((dot_a - 0.945).abs() < 1e-5, "got {dot_a}");

        // Periodic HoT from caster_b: 0.60 * 0.75 * 1.40 * 2.00 = 1.26
        let dot_b = auras.healing_taken_multiplier_for_type_like_cpp(true, Some(caster_b));
        assert!((dot_b - 1.26).abs() < 1e-5, "got {dot_b}");
    }
}
