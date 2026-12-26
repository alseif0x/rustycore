// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 `ConditionMgr::IsUnitMeetingCondition` (`ConditionMgr.cpp:3608-3921`,
//! `DBCEnums.h:2259-2375`, `SpellInfo.cpp:4454-4455`, Wave P2.229 / `#48`).

use std::collections::HashSet;

use wow_data::{
    MAX_UNIT_CONDITION_VALUES_LIKE_CPP, UnitConditionEntryLikeCpp, UnitConditionOpLikeCpp,
};

/// C++ `SPELL_AURA_PERIODIC_DAMAGE` (`3`) for `HasHarmfulAuraWithPeriodicDamage`.
const SPELL_AURA_PERIODIC_DAMAGE_LIKE_CPP: i32 = 3;

/// Compact snapshot of one active aura on a unit for `GetUnitConditionVariable`.
#[derive(Debug, Clone, Default)]
pub struct UnitConditionAuraSnapshotLikeCpp {
    pub spell_id: i32,
    pub is_negative: bool,
    pub dispel_type: i32,
    pub mechanic_mask: u64,
    pub school_mask: u32,
    pub effect_auras: Vec<i32>,
    pub canceled_by_damage: bool,
}

/// Compact snapshot of a nearby attacker or target used for melee/ranged reach checks
/// (`ConditionMgr.cpp:3706-3724, 3755-3781`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UnitConditionPeerReachLikeCpp {
    pub position: [f32; 3],
    pub combat_reach: f32,
    pub is_player_controlled: bool,
}

/// Read-only unit state snapshot for `ConditionMgr::IsUnitMeetingCondition`.
/// GUID fields are raw 128-bit values (`0` = empty).
#[derive(Debug, Clone, Default)]
pub struct UnitConditionSnapshotLikeCpp {
    pub guid: u128,
    pub entry: u32,
    pub is_player: bool,
    pub is_creature: bool,
    pub is_player_controlled: bool,
    pub race: u8,
    pub class_id: u8,
    pub sex: u8,
    pub level: u8,
    pub creature_type: i32,
    pub health: u64,
    pub max_health: u64,
    pub mana_pct: i32,
    pub rage_pct: i32,
    pub energy_pct: i32,
    pub combo_points: i32,
    pub charmer_guid: u128,
    pub creator_guid: u128,
    pub owner_guid: u128,
    pub target_guid: u128,
    pub charmed_guid: u128,
    pub minion_guid: u128,
    pub critter_guid: u128,
    pub has_weapon: bool,
    pub in_combat: bool,
    pub is_moving: bool,
    pub is_casting: bool,
    pub is_channeling: bool,
    pub is_mounted: bool,
    pub is_flying: bool,
    pub is_hovering: bool,
    pub position: [f32; 3],
    pub combat_reach: f32,
    pub threat_list_size: i32,
    pub attackers: Vec<UnitConditionPeerReachLikeCpp>,
    pub target_reach: Option<UnitConditionPeerReachLikeCpp>,
    pub totem_slots_occupied: [bool; 4],
    pub auras: Vec<UnitConditionAuraSnapshotLikeCpp>,
    pub known_spells: HashSet<i32>,
    pub spec_melee: bool,
    pub spec_tank: bool,
    pub spec_ranged: bool,
    pub spec_healer: bool,
    /// Precomputed relation predicates relative to `other_unit` (when provided).
    pub can_assist_other: bool,
    pub can_attack_other: bool,
    pub is_enemy_of_other: bool,
}

impl UnitConditionSnapshotLikeCpp {
    #[must_use]
    pub fn charmer_or_owner_guid(&self) -> u128 {
        if self.charmer_guid != 0 {
            self.charmer_guid
        } else {
            self.owner_guid
        }
    }

    #[must_use]
    pub fn health_pct_like_cpp(&self) -> i32 {
        if self.max_health == 0 {
            0
        } else {
            ((self.health as f64 / self.max_health as f64) * 100.0) as i32
        }
    }
}

fn is_within_melee_range_like_cpp(
    a_pos: [f32; 3],
    a_reach: f32,
    a_player_ctrl: bool,
    b: UnitConditionPeerReachLikeCpp,
) -> bool {
    let mut distance = (a_reach + b.combat_reach + 1.333_333_4_f32).max(5.0);
    if a_player_ctrl || b.is_player_controlled {
        distance += 1.0;
    }
    let dx = a_pos[0] - b.position[0];
    let dy = a_pos[1] - b.position[1];
    let dz = a_pos[2] - b.position[2];
    (dx * dx + dy * dy + dz * dz) < distance * distance
}

fn unit_distance_3d(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// C++ `GetUnitConditionVariable` (`ConditionMgr.cpp:3608-3876`).
#[must_use]
pub fn get_unit_condition_variable_like_cpp(
    unit: &UnitConditionSnapshotLikeCpp,
    other: Option<&UnitConditionSnapshotLikeCpp>,
    variable: u8,
    value: i32,
) -> i32 {
    match variable {
        1 => i32::from(unit.race),                                      // Race
        2 => i32::from(unit.class_id),                                  // Class
        3 => i32::from(unit.level),                                     // Level
        4 => i32::from(other.is_some_and(|o| o.guid == unit.guid)),     // IsSelf
        5 => i32::from(other.is_some_and(|o| {
            o.guid != 0 && unit.charmer_or_owner_guid() == o.guid
        })),                                                            // IsMyPet
        6 => i32::from(other.is_some_and(|o| {
            unit.guid != 0 && o.charmer_or_owner_guid() == unit.guid
        })),                                                            // IsMaster
        7 => i32::from(other.is_some_and(|o| {
            unit.guid != 0 && o.target_guid == unit.guid
        })),                                                            // IsTarget
        8 => i32::from(other.is_some() && unit.can_assist_other),       // CanAssist
        9 => i32::from(other.is_some() && unit.can_attack_other),       // CanAttack
        10 => i32::from(unit.charmed_guid != 0 || unit.minion_guid != 0), // HasPet
        11 => i32::from(unit.has_weapon),                               // HasWeapon
        12 => unit.health_pct_like_cpp(),                               // HealthPct
        13 => unit.mana_pct,                                            // ManaPct
        14 => unit.rage_pct,                                            // RagePct
        15 => unit.energy_pct,                                          // EnergyPct
        16 => unit.combo_points,                                        // ComboPoints
        17 => {
            // HasHelpfulAuraSpell
            if unit.auras.iter().any(|a| !a.is_negative && a.spell_id == value) {
                value
            } else {
                0
            }
        }
        18 => {
            // HasHelpfulAuraDispelType
            if unit
                .auras
                .iter()
                .any(|a| !a.is_negative && a.dispel_type == value)
            {
                value
            } else {
                0
            }
        }
        19 => {
            // HasHelpfulAuraMechanic
            let bit = u32::try_from(value)
                .ok()
                .filter(|&v| v < 64)
                .map_or(0u64, |v| 1u64 << v);
            if bit != 0
                && unit
                    .auras
                    .iter()
                    .any(|a| !a.is_negative && (a.mechanic_mask & bit) != 0)
            {
                value
            } else {
                0
            }
        }
        20 => {
            // HasHarmfulAuraSpell
            if unit.auras.iter().any(|a| a.is_negative && a.spell_id == value) {
                value
            } else {
                0
            }
        }
        21 => {
            // HasHarmfulAuraDispelType
            if unit
                .auras
                .iter()
                .any(|a| a.is_negative && a.dispel_type == value)
            {
                value
            } else {
                0
            }
        }
        22 => {
            // HasHarmfulAuraMechanic
            let bit = u32::try_from(value)
                .ok()
                .filter(|&v| v < 64)
                .map_or(0u64, |v| 1u64 << v);
            if bit != 0
                && unit
                    .auras
                    .iter()
                    .any(|a| a.is_negative && (a.mechanic_mask & bit) != 0)
            {
                value
            } else {
                0
            }
        }
        23 => {
            // HasHarmfulAuraSchool
            let bit = u32::try_from(value)
                .ok()
                .filter(|&v| v < 32)
                .map_or(0u32, |v| 1u32 << v);
            if bit != 0
                && unit
                    .auras
                    .iter()
                    .any(|a| a.is_negative && (a.school_mask & bit) != 0)
            {
                value
            } else {
                0
            }
        }
        31 => i32::from(unit.in_combat),                                // InCombat
        32 => i32::from(unit.is_moving),                                // IsMoving
        33 | 34 => i32::from(unit.is_casting),                          // IsCasting / IsCastingSpell
        35 | 36 => i32::from(unit.is_channeling),                       // IsChanneling / IsChannelingSpell
        37 => unit
            .attackers
            .iter()
            .filter(|&&att| {
                is_within_melee_range_like_cpp(
                    unit.position,
                    unit.combat_reach,
                    unit.is_player_controlled,
                    att,
                )
            })
            .count() as i32,                                            // NumberOfMeleeAttackers
        38 => i32::from(other.is_some_and(|o| {
            o.guid != 0 && unit.target_guid == o.guid
        })),                                                            // IsAttackingMe
        39 => other.map_or(0, |o| unit_distance_3d(unit.position, o.position) as i32), // Range
        40 => i32::from(other.is_some_and(|o| {
            is_within_melee_range_like_cpp(
                unit.position,
                unit.combat_reach,
                unit.is_player_controlled,
                UnitConditionPeerReachLikeCpp {
                    position: o.position,
                    combat_reach: o.combat_reach,
                    is_player_controlled: o.is_player_controlled,
                },
            )
        })),                                                            // InMeleeRange
        42 => i32::from(unit.auras.iter().any(|a| a.is_negative && a.canceled_by_damage)), // HasHarmfulAuraCanceledByDamage
        43 => i32::from(
            unit.auras
                .iter()
                .any(|a| a.effect_auras.contains(&SPELL_AURA_PERIODIC_DAMAGE_LIKE_CPP)),
        ),                                                              // HasHarmfulAuraWithPeriodicDamage
        44 => unit.threat_list_size,                                    // NumberOfEnemies
        54 => unit.attackers.len() as i32,                              // NumberOfAttackers
        55 => unit
            .attackers
            .iter()
            .filter(|&&att| {
                !is_within_melee_range_like_cpp(
                    unit.position,
                    unit.combat_reach,
                    unit.is_player_controlled,
                    att,
                )
            })
            .count() as i32,                                            // NumberOfRangedAttackers
        56 => unit.creature_type,                                       // CreatureType
        57 => i32::from(unit.target_reach.is_some_and(|t| {
            is_within_melee_range_like_cpp(
                unit.position,
                unit.combat_reach,
                unit.is_player_controlled,
                t,
            )
        })),                                                            // IsMeleeAttacking
        58 => i32::from(unit.target_reach.is_some_and(|t| {
            !is_within_melee_range_like_cpp(
                unit.position,
                unit.combat_reach,
                unit.is_player_controlled,
                t,
            )
        })),                                                            // IsRangedAttacking
        59 => unit.health.min(i32::MAX as u64) as i32,                  // Health
        60 => if unit.known_spells.contains(&value) { value } else { 0 }, // SpellKnown
        61 => i32::from(
            value >= 0
                && unit
                    .auras
                    .iter()
                    .any(|a| a.is_negative && a.effect_auras.contains(&value)),
        ),                                                              // HasHarmfulAuraEffect
        63 => i32::from(unit.is_player),                                // IsPlayer
        68 => i32::from(unit.critter_guid != 0),                        // HasCritter
        69 => i32::from(unit.totem_slots_occupied[0]),                  // HasTotemInSlot1
        70 => i32::from(unit.totem_slots_occupied[1]),                  // HasTotemInSlot2
        71 => i32::from(unit.totem_slots_occupied[2]),                  // HasTotemInSlot3
        72 => i32::from(unit.totem_slots_occupied[3]),                  // HasTotemInSlot4
        74 => unit.entry as i32,                                        // Creature
        76 => if unit.auras.iter().any(|a| a.spell_id == value) { value } else { 0 }, // HasAura
        77 => i32::from(other.is_some() && unit.is_enemy_of_other),     // IsEnemy
        78 => i32::from(unit.is_player && unit.spec_melee),             // IsSpecMelee
        79 => i32::from(unit.is_player && unit.spec_tank),              // IsSpecTank
        80 => i32::from(unit.is_player && unit.spec_ranged),            // IsSpecRanged
        81 => i32::from(unit.is_player && unit.spec_healer),            // IsSpecHealer
        82 => i32::from(unit.is_creature && unit.is_player_controlled), // IsPlayerControlledNPC
        83 => i32::from(unit.health == 0),                              // IsDying
        85 => i32::from(unit.is_mounted),                               // IsMounted
        87 => i32::from(other.is_some_and(|o| {
            unit.guid != 0 && (o.charmer_guid == unit.guid || o.creator_guid == unit.guid)
        })),                                                            // IsMySummon
        88 => i32::from(other.is_some_and(|o| {
            o.guid != 0 && (unit.charmer_guid == o.guid || unit.creator_guid == o.guid)
        })),                                                            // IsSummoner
        89 => i32::from(other.is_some_and(|o| {
            o.guid != 0 && unit.target_guid == o.guid
        })),                                                            // IsMyTarget
        90 => i32::from(unit.sex),                                      // Sex
        93 => i32::from(unit.is_flying),                                // IsFlying
        94 => i32::from(unit.is_hovering),                              // IsHovering
        95 => i32::from(
            value >= 0
                && unit
                    .auras
                    .iter()
                    .any(|a| !a.is_negative && a.effect_auras.contains(&value)),
        ),                                                              // HasHelpfulAuraEffect
        96 => {
            // HasHelpfulAuraSchool
            let bit = u32::try_from(value)
                .ok()
                .filter(|&v| v < 32)
                .map_or(0u32, |v| 1u32 << v);
            if bit != 0
                && unit
                    .auras
                    .iter()
                    .any(|a| !a.is_negative && (a.school_mask & bit) != 0)
            {
                value
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// C++ `ConditionMgr::IsUnitMeetingCondition` (`ConditionMgr.cpp:3878-3921`).
#[must_use]
pub fn is_unit_meeting_condition_like_cpp(
    unit: &UnitConditionSnapshotLikeCpp,
    other_unit: Option<&UnitConditionSnapshotLikeCpp>,
    condition: &UnitConditionEntryLikeCpp,
) -> bool {
    let logic_or = condition.is_logic_or();
    for i in 0..MAX_UNIT_CONDITION_VALUES_LIKE_CPP {
        if condition.variable[i] == 0 {
            break;
        }
        let unit_value = get_unit_condition_variable_like_cpp(
            unit,
            other_unit,
            condition.variable[i],
            condition.value[i],
        );
        let meets = match UnitConditionOpLikeCpp::from_raw(condition.op[i]) {
            Some(UnitConditionOpLikeCpp::EqualTo) => unit_value == condition.value[i],
            Some(UnitConditionOpLikeCpp::NotEqualTo) => unit_value != condition.value[i],
            Some(UnitConditionOpLikeCpp::LessThan) => unit_value < condition.value[i],
            Some(UnitConditionOpLikeCpp::LessThanOrEqualTo) => unit_value <= condition.value[i],
            Some(UnitConditionOpLikeCpp::GreaterThan) => unit_value > condition.value[i],
            Some(UnitConditionOpLikeCpp::GreaterThanOrEqualTo) => unit_value >= condition.value[i],
            None => false,
        };
        if logic_or {
            if meets {
                return true;
            }
        } else if !meets {
            return false;
        }
    }
    !logic_or
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_data::UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP;

    #[test]
    fn unit_condition_and_or_logic_and_core_variables_match_cpp() {
        let mut snap = UnitConditionSnapshotLikeCpp {
            guid: 0x0800_0000_0000_0001_0000_0000_0000_000A,
            is_player: true,
            race: 1,
            class_id: 8,
            level: 80,
            health: 2_500,
            max_health: 5_000,
            in_combat: true,
            is_mounted: true,
            ..Default::default()
        };
        snap.auras.push(UnitConditionAuraSnapshotLikeCpp {
            spell_id: 1459,
            is_negative: false,
            dispel_type: 1,
            mechanic_mask: 1u64 << 12,
            school_mask: 1u32 << 6,
            effect_auras: vec![29],
            canceled_by_damage: false,
        });
        snap.known_spells.insert(133);

        // AND: Class == 8 && HealthPct <= 50 && HasHelpfulAuraSpell == 1459
        let and_entry = UnitConditionEntryLikeCpp {
            id: 1,
            flags: 0,
            variable: [2, 12, 17, 0, 0, 0, 0, 0],
            op: [1, 4, 1, 0, 0, 0, 0, 0],
            value: [8, 50, 1459, 0, 0, 0, 0, 0],
        };
        assert!(is_unit_meeting_condition_like_cpp(&snap, None, &and_entry));

        snap.health = 4_000; // 80% > 50% -> fails AND
        assert!(!is_unit_meeting_condition_like_cpp(&snap, None, &and_entry));

        // OR: HealthPct < 20 || SpellKnown == 133
        let or_entry = UnitConditionEntryLikeCpp {
            id: 2,
            flags: UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP,
            variable: [12, 60, 0, 0, 0, 0, 0, 0],
            op: [3, 1, 0, 0, 0, 0, 0, 0],
            value: [20, 133, 0, 0, 0, 0, 0, 0],
        };
        assert!(is_unit_meeting_condition_like_cpp(&snap, None, &or_entry));
    }
}
