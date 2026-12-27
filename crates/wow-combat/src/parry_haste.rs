// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure WotLK 3.4.3 Parry Haste and Creature Rear-Attack Daze arithmetic
//! (`Unit::DealMeleeDamage`, `Unit.cpp:1475-1533`, Wave P2.205 / `#48`).

/// Which melee attack timer slot receives a parry-haste reduction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParryHasteSlotLikeCpp {
    MainHand,
    OffHand,
}

/// Deterministic swing-timer reduction produced by a parried melee swing (`Unit.cpp:1475-1506`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParryHasteTimerUpdateLikeCpp {
    pub slot: ParryHasteSlotLikeCpp,
    pub new_timer_ms: u32,
}

/// C++ `Unit::DealMeleeDamage` Parry Haste formula (`Unit.cpp:1475-1506`):
///
/// - If defender has an offhand weapon and `off_timer_ms < base_timer_ms`, hastes `OFF_ATTACK`;
///   otherwise hastes `BASE_ATTACK`.
/// - `percent20 = base_attack_time * 0.20f`, `percent60 = 3.0f * percent20`.
/// - If `timer > percent20 && timer <= percent60`, clamps to `uint32(percent20)`.
/// - Else if `timer > percent60`, reduces by `2.0f * percent20` (`-40%`).
/// - If `timer <= percent20` (already at or below 20% floor), returns `None` (no change).
#[must_use]
pub fn compute_parry_haste_like_cpp(
    has_offhand_weapon: bool,
    base_timer_ms: u32,
    base_attack_time_ms: u32,
    off_timer_ms: u32,
    off_attack_time_ms: u32,
) -> Option<ParryHasteTimerUpdateLikeCpp> {
    let (slot, current_ms, base_time_ms) = if has_offhand_weapon && off_timer_ms < base_timer_ms {
        (
            ParryHasteSlotLikeCpp::OffHand,
            off_timer_ms as f32,
            off_attack_time_ms as f32,
        )
    } else {
        (
            ParryHasteSlotLikeCpp::MainHand,
            base_timer_ms as f32,
            base_attack_time_ms as f32,
        )
    };
    if base_time_ms <= 0.0 {
        return None;
    }
    let percent20 = base_time_ms * 0.20_f32;
    let percent60 = 3.0_f32 * percent20;
    if current_ms > percent20 && current_ms <= percent60 {
        Some(ParryHasteTimerUpdateLikeCpp {
            slot,
            new_timer_ms: percent20.max(0.0) as u32,
        })
    } else if current_ms > percent60 {
        let reduced = (current_ms - 2.0_f32 * percent20).max(0.0);
        Some(ParryHasteTimerUpdateLikeCpp {
            slot,
            new_timer_ms: reduced as u32,
        })
    } else {
        None
    }
}

/// C++ `Unit::DealMeleeDamage` rear-attack creature Daze probability (`Unit.cpp:1517-1530`),
/// returned as a percentage in `0.0..=40.0`.
#[must_use]
pub fn compute_creature_rear_daze_chance_like_cpp(
    attacker_melee_skill: u32,
    victim_defense_skill: u32,
    victim_level: u8,
) -> f32 {
    if victim_defense_skill == 0 {
        return 0.0;
    }
    let mut chance = if victim_level < 30 {
        0.65_f32 * f32::from(victim_level) + 0.5_f32
    } else {
        20.0_f32
    };
    chance *= (attacker_melee_skill as f32) / (victim_defense_skill as f32) * 0.16_f32;
    chance.clamp(0.0, 40.0)
}

/// Pure 2D facing check mirroring C++ `Position::HasInArc(M_PI, attacker)` (`Position.cpp`):
/// returns `true` when `attacker` lies in the victim's frontal 180-degree hemisphere (`|delta| <= PI/2`),
/// or `false` when the attack came from behind (`!victim->HasInArc(M_PI, this)`).
#[must_use]
pub fn victim_faces_attacker_in_pi_arc_like_cpp(
    victim_x: f32,
    victim_y: f32,
    victim_orientation: f32,
    attacker_x: f32,
    attacker_y: f32,
) -> bool {
    let dx = attacker_x - victim_x;
    let dy = attacker_y - victim_y;
    if dx.abs() < 1e-6 && dy.abs() < 1e-6 {
        return true;
    }
    let angle_to_attacker = dy.atan2(dx);
    let mut delta = (angle_to_attacker - victim_orientation) % std::f32::consts::TAU;
    if delta < 0.0 {
        delta += std::f32::consts::TAU;
    }
    if delta > std::f32::consts::PI {
        delta = std::f32::consts::TAU - delta;
    }
    delta <= std::f32::consts::FRAC_PI_2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parry_haste_matches_cpp_40pct_reduction_and_20pct_floor() {
        // Above 60% of 2000ms (1200ms): 1800ms -> 1800 - 800 = 1000ms.
        let hi = compute_parry_haste_like_cpp(false, 1800, 2000, 0, 0).unwrap();
        assert_eq!(hi.slot, ParryHasteSlotLikeCpp::MainHand);
        assert_eq!(hi.new_timer_ms, 1000);

        // Between 20% (400ms) and 60% (1200ms): clamps to 400ms.
        let mid = compute_parry_haste_like_cpp(false, 900, 2000, 0, 0).unwrap();
        assert_eq!(mid.new_timer_ms, 400);

        // At or below 20% (400ms): untouched.
        assert_eq!(compute_parry_haste_like_cpp(false, 400, 2000, 0, 0), None);
        assert_eq!(compute_parry_haste_like_cpp(false, 250, 2000, 0, 0), None);

        // Dual wield prefers offhand strictly when offtime < basetime.
        let oh = compute_parry_haste_like_cpp(true, 1800, 2000, 1500, 2000).unwrap();
        assert_eq!(oh.slot, ParryHasteSlotLikeCpp::OffHand);
        assert_eq!(oh.new_timer_ms, 700);

        // Dual wield prefers mainhand when basetime <= offtime.
        let mh = compute_parry_haste_like_cpp(true, 1500, 2000, 1800, 2000).unwrap();
        assert_eq!(mh.slot, ParryHasteSlotLikeCpp::MainHand);
        assert_eq!(mh.new_timer_ms, 700);
    }

    #[test]
    fn creature_rear_daze_chance_and_arc_match_cpp() {
        // Level 10 newbie curve: (0.65 * 10 + 0.5) * 1.0 * 0.16 = 7.0 * 0.16 = 1.12%.
        let lvl10 = compute_creature_rear_daze_chance_like_cpp(50, 50, 10);
        assert!((lvl10 - 1.12).abs() < 0.001);

        // Level 80 equal skill: 20.0 * 1.0 * 0.16 = 3.2%.
        let lvl80 = compute_creature_rear_daze_chance_like_cpp(400, 400, 80);
        assert!((lvl80 - 3.2).abs() < 0.001);

        // Clamped to 40.0% ceiling when attacker far out-skills victim.
        assert_eq!(
            compute_creature_rear_daze_chance_like_cpp(5000, 5, 80),
            40.0
        );

        // Facing +X (orientation 0): attacker at +X is in front, attacker at -X is behind.
        assert!(victim_faces_attacker_in_pi_arc_like_cpp(
            0.0, 0.0, 0.0, 5.0, 0.0
        ));
        assert!(!victim_faces_attacker_in_pi_arc_like_cpp(
            0.0, 0.0, 0.0, -5.0, 0.0
        ));
    }
}
