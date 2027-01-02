// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Represented melee outcome arithmetic; no packet presentation or mutation.

use crate::RepresentedMeleeOutcomeLikeCpp;

/// C++ `Unit::GetBlockPercent`'s base implementation (`Unit.h:947`): the flat
/// 30% every non-player victim blocks. `Player::GetBlockPercent`
/// (`Player.cpp:25288`) resolves shield block instead; callers select the
/// appropriate value for the victim.
pub const CREATURE_BLOCK_PERCENT_LIKE_CPP: f32 = 30.0;

/// C++ `Unit::CalculateMeleeDamage`'s outcome switch (`Unit.cpp:1343-1440`) for
/// the represented swing, as the `(Damage, Blocked, OriginalDamage)` triple C++
/// publishes.
///
/// C++ assigns `OriginalDamage` inside each arm, not once before the switch:
/// the avoided arms, the glancing reduction and the block all keep the
/// pre-outcome value (`Unit.cpp:1345-1355`, `1415-1427`), while the critical arm
/// assigns it *after* doubling and the
/// `SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` multiplier (`Unit.cpp:1362-1375`), so a
/// critical swing publishes the doubled value as its original too.
///
/// The crushing branch is retained with the target's source expression. It is
/// normally unreachable because `Unit.cpp:2371` produces a negative band for
/// ordinary levels; this is a fidelity boundary, not a Rust-side correction.
pub fn melee_outcome_damage_like_cpp(
    outcome: RepresentedMeleeOutcomeLikeCpp,
    damage: u32,
    attacker_level: u8,
    victim_level: u8,
    crit_damage_multiplier: f32,
    // C++ `victim->GetBlockPercent(attackerLevel)`: percentage in `0.0..=100.0`
    // (`30.0` creature base from `Unit.h:947`, or a player's shield block percentage
    // up to `85.0` from `player_block_percent_like_cpp`). `CalculatePct(damage, pct)`
    // divides by 100.
    block_percent_like_cpp: f32,
) -> (u32, u32, u32) {
    melee_outcome_damage_with_block_crit_like_cpp(
        outcome,
        damage,
        attacker_level,
        victim_level,
        crit_damage_multiplier,
        block_percent_like_cpp,
        false,
    )
}

/// C++ `Unit::CalculateMeleeDamage`'s outcome switch (`Unit.cpp:1343-1440`) including
/// `Unit::IsBlockCritical()` (`Unit.cpp:1402-1403, 2454-2459`, `SPELL_AURA_MOD_BLOCK_CRIT_CHANCE`
/// `253`): when `block_critical` is true on a `Block`, doubles `blocked` (capped at `damage`).
pub fn melee_outcome_damage_with_block_crit_like_cpp(
    outcome: RepresentedMeleeOutcomeLikeCpp,
    damage: u32,
    attacker_level: u8,
    victim_level: u8,
    crit_damage_multiplier: f32,
    block_percent_like_cpp: f32,
    block_critical: bool,
) -> (u32, u32, u32) {
    match outcome {
        RepresentedMeleeOutcomeLikeCpp::Immune
        | RepresentedMeleeOutcomeLikeCpp::Evade
        | RepresentedMeleeOutcomeLikeCpp::Miss
        | RepresentedMeleeOutcomeLikeCpp::Dodge
        | RepresentedMeleeOutcomeLikeCpp::Parry => (0, 0, damage),
        RepresentedMeleeOutcomeLikeCpp::Glancing => {
            let mut level_difference = i32::from(victim_level) - i32::from(attacker_level);
            if level_difference > 3 {
                level_difference = 3;
            }
            let reduce_percent = 1.0 - level_difference as f32 * 0.1;
            let reduced = (reduce_percent * damage as f32) as u32;
            (reduced, 0, damage)
        }
        RepresentedMeleeOutcomeLikeCpp::Block => {
            let mut blocked = (damage as f32 * block_percent_like_cpp / 100.0) as u32;
            if block_critical {
                blocked = blocked.saturating_mul(2).min(damage);
            }
            (damage.saturating_sub(blocked), blocked, damage)
        }
        RepresentedMeleeOutcomeLikeCpp::Crit => {
            // C++ doubles the damage and then applies
            // `SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` (`Unit.cpp:1362-1375`).
            let doubled = (damage as f32 * 2.0 * crit_damage_multiplier).max(0.0) as u32;
            (doubled, 0, doubled)
        }
        RepresentedMeleeOutcomeLikeCpp::Crushing => {
            // C++ `Unit::cpp:1423-1429`: 150% normal damage, with the
            // post-multiplier value published as `OriginalDamage`.
            let crushing = damage.saturating_add(damage / 2);
            (crushing, 0, crushing)
        }
        RepresentedMeleeOutcomeLikeCpp::Hit => (damage, 0, damage),
    }
}

/// C++ `Unit::RewardRage` (`Unit.cpp:12324-12334`): scales `base_rage` by
/// `SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT` (`213`) and `RATE_POWER_RAGE_INCOME`,
/// returning internal `POWER_RAGE` units (`addRage * 10`, where `1000` = 100 rage).
#[must_use]
pub fn reward_rage_from_damage_dealt_like_cpp(
    base_rage: u32,
    rage_from_damage_dealt_pct: i32,
    rate_power_rage_income: f32,
) -> u32 {
    if base_rage == 0 || rate_power_rage_income <= 0.0 {
        return 0;
    }
    let mut add_rage = base_rage as f32;
    add_rage *= (1.0 + rage_from_damage_dealt_pct as f32 / 100.0).max(0.0);
    add_rage *= rate_power_rage_income;
    (add_rage * 10.0).clamp(0.0, u32::MAX as f32) as u32
}

/// C++ `Player::GetBlockPercent(attackerLevel)` (`Player.cpp:25288-25298`),
/// normalized to percentage points (`0.0..=85.0`, matching
/// `CREATURE_BLOCK_PERCENT_LIKE_CPP = 30.0`) so callers passing it into
/// `CalculatePct(damage, pct)` (`melee_outcome_damage_with_block_crit_like_cpp`)
/// block up to `85%` instead of being divided by 100 twice (`0.85%`).
///
/// The caller resolves the armor constant from its catalog (including any
/// empty-store fallback); this arithmetic neither loads data nor owns state.
pub fn player_block_percent_like_cpp(shield_block: i32, armor_constant: f32) -> f32 {
    let block_armor = shield_block.max(0) as f32;
    if block_armor + armor_constant == 0.0 {
        return 0.0;
    }
    (block_armor / (block_armor + armor_constant)).min(0.85) * 100.0
}

/// C++ WotLK `Unit::CalculateSpellDamageTaken` / `Unit::CalculateMeleeDamage`
/// (`azerothcore-wotlk-reference/Unit.cpp:1568-1579`, `Unit.h:947`) blocked-damage
/// reduction for a physical melee/ranged special attack.
///
/// Returns `(remaining_damage, blocked_amount)`:
/// - For a player victim with a positive flat `shield_block_value` (WotLK
///   `Player::GetShieldBlockValue()`), blocks `shield_block_value` (doubled on
///   critical block, capped at `damage`).
/// - For a creature victim (or player without flat shield block value), blocks
///   `CREATURE_BLOCK_PERCENT_LIKE_CPP` (`30%`, doubled on critical block, capped
///   at `damage`).
#[must_use]
pub fn melee_special_block_damage_like_cpp(
    damage: u32,
    victim_is_player: bool,
    player_shield_block_value: i32,
    block_critical: bool,
) -> (u32, u32) {
    if damage == 0 {
        return (0, 0);
    }
    let mut blocked = if victim_is_player && player_shield_block_value > 0 {
        player_shield_block_value as u32
    } else {
        (damage as f32 * CREATURE_BLOCK_PERCENT_LIKE_CPP / 100.0) as u32
    };
    if block_critical {
        blocked = blocked.saturating_mul(2);
    }
    blocked = blocked.min(damage);
    (damage.saturating_sub(blocked), blocked)
}
