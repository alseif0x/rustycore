// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `WorldObject::SpellHitResult` (`Object.cpp:2527-2670`,
//! `Unit.cpp:2500-2637`) profile construction and single-roll evaluation
//! for creature spells.

use crate::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;

/// C++ `Unit::GetUnitMissChance`: the constant 5.0% victim miss chance of the
/// legacy melee-spell path, in per-ten-thousand units.
pub fn creature_melee_spell_miss_threshold_3_3_5_like_cpp() -> u32 {
    500
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureSpellHitProfileLikeCpp {
    NoAttackMissAfterRequiredRoll,
    BaseMeleeMiss {
        miss_threshold_per_ten_thousand: u32,
    },
    /// Deterministic C++ `WorldObject::SpellHitResult` outcome that returns
    /// before consuming an RNG draw (`Immune`, `Evade`, self-cast, `ALWAYS_HIT`,
    /// `NO_AVOIDANCE`, or `SPELL_DAMAGE_CLASS_NONE`).
    Immediate(CreatureSpellTargetHitResultLikeCpp),
    /// Full C++ 3.4.3 `WorldObject::SpellHitResult` (`Object.cpp:2527-2670`,
    /// `Unit.cpp:2500-2637`) bucket table evaluated from one `0..9999` roll.
    WorldObjectSpellHit {
        reflect_chance_bp: u32,
        reflect_only_defends: bool,
        miss_bp: u32,
        deflect_bp: u32,
        dodge_bp: u32,
        parry_bp: u32,
        block_bp: u32,
    },
}

/// Live canonical caster/victim snapshot for C++ `WorldObject::SpellHitResult`.
#[derive(Debug, Clone, Copy)]
pub struct CreatureSpellHitInputLikeCpp<'a> {
    pub metadata: &'a wow_data::spell::SpellHitMetadataLikeCpp,
    pub active_effect_indices: &'a [u32],
    pub attributes: [u32; 15],
    pub has_only_damage_effects: bool,
    pub self_cast: bool,
    pub caster_level: i32,
    pub victim_level: i32,
    pub victim_is_player: bool,
    pub victim_is_alive: bool,
    pub victim_in_front: bool,
    pub victim_is_casting: bool,
    pub victim_is_controlled: bool,
    pub victim_ignore_hit_direction: bool,
    pub victim_school_immunity_mask: u32,
    pub victim_damage_immunity_mask: u32,
    pub victim_reflect_chance_pct: i32,
    pub victim_deflect_spells_pct: i32,
    pub victim_dodge_pct: f32,
    pub victim_parry_pct: f32,
    pub victim_block_pct: f32,
}

impl CreatureSpellHitProfileLikeCpp {
    #[must_use]
    pub const fn requires_roll_like_cpp(self) -> bool {
        !matches!(self, Self::Immediate(_))
    }

    #[must_use]
    pub const fn reflected_by_aura_like_cpp(self) -> bool {
        matches!(
            self,
            Self::WorldObjectSpellHit {
                reflect_chance_bp,
                ..
            } if reflect_chance_bp > 0
        )
    }
}

/// Evaluate C++ 3.4.3 `WorldObject::SpellHitResult` (`Object.cpp:2527-2670`,
/// `Unit.cpp:2500-2637`) across Magic, Melee (front + behind), Ranged, and None
/// spells, school/damage immunities, `SpellReflect`, `DeflectSpells`, `ALWAYS_HIT`,
/// and `NO_AVOIDANCE`.
pub fn evaluate_creature_spell_hit_profile_like_cpp(
    input: &CreatureSpellHitInputLikeCpp<'_>,
) -> Option<CreatureSpellHitProfileLikeCpp> {
    const SPELL_DAMAGE_CLASS_NONE: i8 = 0;
    const SPELL_DAMAGE_CLASS_MAGIC: i8 = 1;
    const SPELL_DAMAGE_CLASS_MELEE: i8 = 2;
    const SPELL_DAMAGE_CLASS_RANGED: i8 = 3;

    const SPELL_ATTR0_NO_ACTIVE_DEFENSE: u32 = 0x0020_0000;
    const SPELL_ATTR0_NO_IMMUNITIES: u32 = 0x2000_0000;
    const SPELL_ATTR1_NO_REFLECTION: u32 = 0x0000_0080;
    const SPELL_ATTR2_NO_SCHOOL_IMMUNITIES: u32 = 0x0400_0000;
    const SPELL_ATTR3_NO_AVOIDANCE: u32 = 0x0000_0040;
    const SPELL_ATTR3_ALWAYS_HIT: u32 = 0x0004_0000;
    const SPELL_ATTR7_ALLOW_SPELL_REFLECTION: u32 = 0x0000_0001;
    const SPELL_ATTR7_NO_ATTACK_DODGE: u32 = 0x0080_0000;
    const SPELL_ATTR7_NO_ATTACK_PARRY: u32 = 0x0100_0000;
    const SPELL_ATTR7_NO_ATTACK_MISS: u32 = 0x0200_0000;
    const SPELL_ATTR7_REFLECTION_ONLY_DEFENDS: u32 = 0x2000_0000;
    const SPELL_ATTR8_NO_ATTACK_BLOCK: u32 = 0x0000_0001;

    if input.active_effect_indices.is_empty()
        || input
            .active_effect_indices
            .iter()
            .any(|idx| !input.metadata.effect_mechanics.contains_key(idx))
    {
        return None;
    }

    let school_mask = u32::from(input.metadata.school_mask.max(1));
    let ignores_all_immunities = input.attributes[0] & SPELL_ATTR0_NO_IMMUNITIES != 0;
    let ignores_school_immunities = input.attributes[2] & SPELL_ATTR2_NO_SCHOOL_IMMUNITIES != 0;

    // 1. C++ `WorldObject::SpellHitResult` (`Object.cpp:2626-2632`): school & damage immunity.
    if !ignores_all_immunities {
        if !ignores_school_immunities && (input.victim_school_immunity_mask & school_mask) != 0 {
            return Some(CreatureSpellHitProfileLikeCpp::Immediate(
                CreatureSpellTargetHitResultLikeCpp::Immune,
            ));
        }
        if input.has_only_damage_effects && (input.victim_damage_immunity_mask & school_mask) != 0 {
            return Some(CreatureSpellHitProfileLikeCpp::Immediate(
                CreatureSpellTargetHitResultLikeCpp::Immune,
            ));
        }
    }

    // 2. Self-cast (`Object.cpp:2639-2640`).
    if input.self_cast {
        return Some(CreatureSpellHitProfileLikeCpp::Immediate(
            CreatureSpellTargetHitResultLikeCpp::Hit,
        ));
    }

    // 3. Spell reflection eligibility (`Object.cpp:2647-2654`, `Spell.cpp:2870-2885`).
    let can_reflect = (input.metadata.defense_type == SPELL_DAMAGE_CLASS_MAGIC
        || input.attributes[7] & SPELL_ATTR7_ALLOW_SPELL_REFLECTION != 0)
        && (input.attributes[1] & SPELL_ATTR1_NO_REFLECTION == 0);
    let reflect_chance_bp = if can_reflect && input.victim_reflect_chance_pct > 0 {
        (input.victim_reflect_chance_pct.clamp(0, 100) as u32).saturating_mul(100)
    } else {
        0
    };
    let reflect_only_defends = input.attributes[7] & SPELL_ATTR7_REFLECTION_ONLY_DEFENDS != 0;

    // 4. `SPELL_ATTR3_ALWAYS_HIT` (`Object.cpp:2656-2657`) runs AFTER reflection check.
    if input.attributes[3] & SPELL_ATTR3_ALWAYS_HIT != 0 {
        if reflect_chance_bp == 0 {
            return Some(CreatureSpellHitProfileLikeCpp::Immediate(
                CreatureSpellTargetHitResultLikeCpp::Hit,
            ));
        }
        return Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
            reflect_chance_bp,
            reflect_only_defends,
            miss_bp: 0,
            deflect_bp: 0,
            dodge_bp: 0,
            parry_bp: 0,
            block_bp: 0,
        });
    }

    match input.metadata.defense_type {
        SPELL_DAMAGE_CLASS_NONE => {
            if reflect_chance_bp == 0 {
                Some(CreatureSpellHitProfileLikeCpp::Immediate(
                    CreatureSpellTargetHitResultLikeCpp::Hit,
                ))
            } else {
                Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                    reflect_chance_bp,
                    reflect_only_defends,
                    miss_bp: 0,
                    deflect_bp: 0,
                    dodge_bp: 0,
                    parry_bp: 0,
                    block_bp: 0,
                })
            }
        }
        SPELL_DAMAGE_CLASS_MAGIC => {
            if (!input.victim_is_alive && !input.victim_is_player)
                || (input.attributes[3] & SPELL_ATTR3_NO_AVOIDANCE != 0)
            {
                if reflect_chance_bp == 0 {
                    return Some(CreatureSpellHitProfileLikeCpp::Immediate(
                        CreatureSpellTargetHitResultLikeCpp::Hit,
                    ));
                }
                return Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                    reflect_chance_bp,
                    reflect_only_defends,
                    miss_bp: 0,
                    deflect_bp: 0,
                    dodge_bp: 0,
                    parry_bp: 0,
                    block_bp: 0,
                });
            }
            // C++ `WorldObject::MagicSpellHitResult` (`Object.cpp:2536-2595`).
            let miss_bp = if input.attributes[7] & SPELL_ATTR7_NO_ATTACK_MISS != 0 {
                0
            } else {
                let lchance = if input.victim_is_player { 7 } else { 11 };
                let level_diff = input.victim_level - input.caster_level;
                let mut diff = level_diff;
                let mut mod_hit = if diff >= 0 {
                    let base = if !input.victim_is_player {
                        let v = 94 - 3 * diff.min(3);
                        diff -= 3;
                        v
                    } else {
                        let v = 96 - diff.min(2);
                        diff -= 2;
                        v
                    };
                    if diff > 0 {
                        base - lchance * diff.min(7)
                    } else {
                        base
                    }
                } else {
                    97 - diff
                };
                mod_hit = mod_hit.clamp(0, 100);
                ((100 - mod_hit) as u32).saturating_mul(100)
            };
            let deflect_bp = if !input.victim_is_controlled
                && (input.victim_in_front || input.victim_ignore_hit_direction)
                && input.victim_deflect_spells_pct > 0
            {
                (input.victim_deflect_spells_pct.clamp(0, 100) as u32).saturating_mul(100)
            } else {
                0
            };
            Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                reflect_chance_bp,
                reflect_only_defends,
                miss_bp,
                deflect_bp,
                dodge_bp: 0,
                parry_bp: 0,
                block_bp: 0,
            })
        }
        SPELL_DAMAGE_CLASS_MELEE | SPELL_DAMAGE_CLASS_RANGED => {
            if input.attributes[3] & SPELL_ATTR3_NO_AVOIDANCE != 0 {
                if reflect_chance_bp == 0 {
                    return Some(CreatureSpellHitProfileLikeCpp::Immediate(
                        CreatureSpellTargetHitResultLikeCpp::Hit,
                    ));
                }
                return Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                    reflect_chance_bp,
                    reflect_only_defends,
                    miss_bp: 0,
                    deflect_bp: 0,
                    dodge_bp: 0,
                    parry_bp: 0,
                    block_bp: 0,
                });
            }
            let is_ranged = input.metadata.defense_type == SPELL_DAMAGE_CLASS_RANGED;
            let miss_bp = if input.attributes[7] & SPELL_ATTR7_NO_ATTACK_MISS != 0 {
                0
            } else {
                creature_melee_spell_miss_threshold_3_3_5_like_cpp()
            };
            if input.attributes[0] & SPELL_ATTR0_NO_ACTIVE_DEFENSE != 0 {
                return Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                    reflect_chance_bp,
                    reflect_only_defends,
                    miss_bp,
                    deflect_bp: 0,
                    dodge_bp: 0,
                    parry_bp: 0,
                    block_bp: 0,
                });
            }
            let mut can_dodge =
                !is_ranged && input.attributes[7] & SPELL_ATTR7_NO_ATTACK_DODGE == 0;
            let mut can_parry =
                !is_ranged && input.attributes[7] & SPELL_ATTR7_NO_ATTACK_PARRY == 0;
            let mut can_block = input.attributes[8] & SPELL_ATTR8_NO_ATTACK_BLOCK == 0;
            if input.victim_is_casting || input.victim_is_controlled {
                can_dodge = false;
                can_parry = false;
                can_block = false;
            }
            if !input.victim_in_front && !input.victim_ignore_hit_direction {
                if input.victim_is_player {
                    can_dodge = false;
                }
                can_parry = false;
                can_block = false;
            }
            let deflect_bp = if is_ranged
                && !input.victim_is_controlled
                && (input.victim_in_front || input.victim_ignore_hit_direction)
                && input.victim_deflect_spells_pct > 0
            {
                (input.victim_deflect_spells_pct.clamp(0, 100) as u32).saturating_mul(100)
            } else {
                0
            };
            let to_bp = |pct: f32| -> u32 {
                if !pct.is_finite() || pct <= 0.0 {
                    0
                } else {
                    (pct.min(100.0) * 100.0) as u32
                }
            };
            Some(CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
                reflect_chance_bp,
                reflect_only_defends,
                miss_bp,
                deflect_bp,
                dodge_bp: if can_dodge {
                    to_bp(input.victim_dodge_pct)
                } else {
                    0
                },
                parry_bp: if can_parry {
                    to_bp(input.victim_parry_pct)
                } else {
                    0
                },
                block_bp: if can_block {
                    to_bp(input.victim_block_pct)
                } else {
                    0
                },
            })
        }
        _ => None,
    }
}

pub fn represented_creature_spell_hit_profile_like_cpp(
    metadata: &wow_data::spell::SpellHitMetadataLikeCpp,
    active_effect_indices: &[u32],
    attributes: [u32; 15],
) -> Option<CreatureSpellHitProfileLikeCpp> {
    const SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP: i8 = 2;
    const SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP: u8 = 0x01;
    const SPELL_ATTR0_IS_ABILITY_LIKE_CPP: u32 = 0x0000_0010;
    const SPELL_ATTR3_NO_AVOIDANCE_LIKE_CPP: u32 = 0x0000_0040;
    const SPELL_ATTR3_ALWAYS_HIT_LIKE_CPP: u32 = 0x0004_0000;
    const SPELL_ATTR7_ALLOW_SPELL_REFLECTION_LIKE_CPP: u32 = 0x0000_0001;
    const SPELL_ATTR7_NO_ATTACK_MISS_LIKE_CPP: u32 = 0x0200_0000;

    if metadata.defense_type != SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP
        || metadata.school_mask != SPELL_SCHOOL_MASK_NORMAL_LIKE_CPP
        || metadata.spell_mechanic != 0
        || active_effect_indices.is_empty()
        || active_effect_indices
            .iter()
            .any(|effect_index| metadata.effect_mechanics.get(effect_index).copied() != Some(0))
        || attributes[0] & SPELL_ATTR0_IS_ABILITY_LIKE_CPP == 0
        || attributes[3] & (SPELL_ATTR3_NO_AVOIDANCE_LIKE_CPP | SPELL_ATTR3_ALWAYS_HIT_LIKE_CPP)
            != 0
        || attributes[7] & SPELL_ATTR7_ALLOW_SPELL_REFLECTION_LIKE_CPP != 0
    {
        return None;
    }

    Some(
        if attributes[7] & SPELL_ATTR7_NO_ATTACK_MISS_LIKE_CPP != 0 {
            CreatureSpellHitProfileLikeCpp::NoAttackMissAfterRequiredRoll
        } else {
            CreatureSpellHitProfileLikeCpp::BaseMeleeMiss {
                miss_threshold_per_ten_thousand: creature_melee_spell_miss_threshold_3_3_5_like_cpp(
                ),
            }
        },
    )
}

pub fn resolve_creature_spell_hit_profile_like_cpp(
    profile: CreatureSpellHitProfileLikeCpp,
    roll: Option<u32>,
) -> Option<CreatureSpellTargetHitResultLikeCpp> {
    if let CreatureSpellHitProfileLikeCpp::Immediate(result) = profile {
        return Some(result);
    }
    let roll = roll.filter(|roll| *roll <= 9_999)?;
    match profile {
        CreatureSpellHitProfileLikeCpp::Immediate(result) => Some(result),
        CreatureSpellHitProfileLikeCpp::NoAttackMissAfterRequiredRoll => {
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        }
        CreatureSpellHitProfileLikeCpp::BaseMeleeMiss {
            miss_threshold_per_ten_thousand,
        } => Some(if roll < miss_threshold_per_ten_thousand {
            CreatureSpellTargetHitResultLikeCpp::Miss
        } else {
            CreatureSpellTargetHitResultLikeCpp::Hit
        }),
        CreatureSpellHitProfileLikeCpp::WorldObjectSpellHit {
            reflect_chance_bp,
            reflect_only_defends,
            miss_bp,
            deflect_bp,
            dodge_bp,
            parry_bp,
            block_bp,
        } => {
            // 1. Reflection (`Object.cpp:2647-2654`) takes precedence before hit-table rolls.
            if reflect_chance_bp > 0 && roll < reflect_chance_bp {
                return Some(if reflect_only_defends {
                    CreatureSpellTargetHitResultLikeCpp::Deflect
                } else {
                    CreatureSpellTargetHitResultLikeCpp::Reflect
                });
            }
            // 2. Cumulative hit-table roll (`Object.cpp:2593-2612`, `Unit.cpp:2512-2636`).
            let mut acc = miss_bp;
            if miss_bp > 0 && roll < acc {
                return Some(CreatureSpellTargetHitResultLikeCpp::Miss);
            }
            if deflect_bp > 0 {
                acc = acc.saturating_add(deflect_bp);
                if roll < acc {
                    return Some(CreatureSpellTargetHitResultLikeCpp::Deflect);
                }
            }
            if dodge_bp > 0 {
                acc = acc.saturating_add(dodge_bp);
                if roll < acc {
                    return Some(CreatureSpellTargetHitResultLikeCpp::Dodge);
                }
            }
            if parry_bp > 0 {
                acc = acc.saturating_add(parry_bp);
                if roll < acc {
                    return Some(CreatureSpellTargetHitResultLikeCpp::Parry);
                }
            }
            if block_bp > 0 {
                acc = acc.saturating_add(block_bp);
                if roll < acc {
                    return Some(CreatureSpellTargetHitResultLikeCpp::Block);
                }
            }
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn meta(defense_type: i8, school_mask: u8) -> wow_data::spell::SpellHitMetadataLikeCpp {
        wow_data::spell::SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type,
            spell_mechanic: 0,
            school_mask,
            effect_mechanics: BTreeMap::from([(0, 0)]),
        }
    }

    fn base_input<'a>(
        metadata: &'a wow_data::spell::SpellHitMetadataLikeCpp,
    ) -> CreatureSpellHitInputLikeCpp<'a> {
        CreatureSpellHitInputLikeCpp {
            metadata,
            active_effect_indices: &[0],
            attributes: [0; 15],
            has_only_damage_effects: true,
            self_cast: false,
            caster_level: 80,
            victim_level: 80,
            victim_is_player: true,
            victim_is_alive: true,
            victim_in_front: true,
            victim_is_casting: false,
            victim_is_controlled: false,
            victim_ignore_hit_direction: false,
            victim_school_immunity_mask: 0,
            victim_damage_immunity_mask: 0,
            victim_reflect_chance_pct: 0,
            victim_deflect_spells_pct: 0,
            victim_dodge_pct: 0.0,
            victim_parry_pct: 0.0,
            victim_block_pct: 0.0,
        }
    }

    #[test]
    fn magic_spell_hit_table_reflect_deflect_and_immunity_match_cpp() {
        let m = meta(1, 0x04); // Fire Magic
        let mut input = base_input(&m);
        // Same-level player victim: mod_hit = 96 -> 4% miss (400 bp).
        let profile = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile, Some(399)),
            Some(CreatureSpellTargetHitResultLikeCpp::Miss)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile, Some(400)),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );

        // Victim +3 levels above caster: base 96 - 2 = 94, diff=1 -> 94 - 7 = 87 -> 13% miss (1300 bp).
        input.victim_level = 83;
        let profile_hi = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile_hi, Some(1299)),
            Some(CreatureSpellTargetHitResultLikeCpp::Miss)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile_hi, Some(1300)),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );

        // Spell Reflect 100% -> Reflect (and Deflect when REFLECTION_ONLY_DEFENDS is set).
        input.victim_level = 80;
        input.victim_reflect_chance_pct = 100;
        let profile_ref = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert!(profile_ref.reflected_by_aura_like_cpp());
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile_ref, Some(0)),
            Some(CreatureSpellTargetHitResultLikeCpp::Reflect)
        );
        input.attributes[7] |= 0x2000_0000;
        let profile_def = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile_def, Some(0)),
            Some(CreatureSpellTargetHitResultLikeCpp::Deflect)
        );

        // School immunity returns Immediate(Immune) with no roll required.
        input.victim_school_immunity_mask = 0x04;
        let profile_imm = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert!(!profile_imm.requires_roll_like_cpp());
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(profile_imm, None),
            Some(CreatureSpellTargetHitResultLikeCpp::Immune)
        );
    }

    #[test]
    fn melee_front_arc_avoidance_suppressed_by_casting_or_behind() {
        let m = meta(2, 0x01); // Physical Melee
        let mut input = base_input(&m);
        input.victim_dodge_pct = 10.0;
        input.victim_parry_pct = 5.0;
        input.victim_block_pct = 15.0;

        // Front arc: Miss [0..500), Dodge [500..1500), Parry [1500..2000), Block [2000..3500), Hit [3500..10000).
        let front = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(front, Some(499)),
            Some(CreatureSpellTargetHitResultLikeCpp::Miss)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(front, Some(500)),
            Some(CreatureSpellTargetHitResultLikeCpp::Dodge)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(front, Some(1500)),
            Some(CreatureSpellTargetHitResultLikeCpp::Parry)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(front, Some(2000)),
            Some(CreatureSpellTargetHitResultLikeCpp::Block)
        );
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(front, Some(3500)),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );

        // Behind player or while casting: no dodge/parry/block; roll 500 hits.
        let mut behind_input = input;
        behind_input.victim_in_front = false;
        let behind = evaluate_creature_spell_hit_profile_like_cpp(&behind_input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(behind, Some(500)),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );

        let mut casting_input = input;
        casting_input.victim_is_casting = true;
        let casting = evaluate_creature_spell_hit_profile_like_cpp(&casting_input).unwrap();
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(casting, Some(500)),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );
    }

    #[test]
    fn none_damage_class_and_always_hit_skip_roll_unless_reflect_present() {
        let m = meta(0, 0x01); // None
        let mut input = base_input(&m);
        let imm = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert!(!imm.requires_roll_like_cpp());
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(imm, None),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );

        let magic = meta(1, 0x10);
        input.metadata = &magic;
        input.attributes[3] |= 0x0004_0000; // SPELL_ATTR3_ALWAYS_HIT
        let always = evaluate_creature_spell_hit_profile_like_cpp(&input).unwrap();
        assert!(!always.requires_roll_like_cpp());
        assert_eq!(
            resolve_creature_spell_hit_profile_like_cpp(always, None),
            Some(CreatureSpellTargetHitResultLikeCpp::Hit)
        );
    }
}
