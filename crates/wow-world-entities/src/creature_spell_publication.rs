// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature spell publication over the entity spell plans.
//!
//! Session-independent: moved out of `wow-world` under #1263 F5.

use wow_constants::{Class, PowerType};
use wow_core::{ObjectGuid, Position};
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};

use crate::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;
use crate::creature_spell_planning::CreatureSpellCastPlanLikeCpp;
use crate::creature_spell_planning::creature_ai_spell_has_unrepresented_nonzero_power_cost_like_cpp;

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
    // C++ `Unit::MeleeSpellHitResult` draws `urand(0, 9999)` before applying
    // NO_ATTACK_MISS to the miss-chance bucket. Both currently represented
    // profiles therefore require exactly one authoritative draw.
    let roll = roll.filter(|roll| *roll <= 9_999)?;
    match profile {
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
    }
}

pub fn append_committed_creature_spell_packets_like_cpp(
    plan: &mut RuntimePlan,
    command: &CreatureSpellCastPlanLikeCpp,
    cast_id: ObjectGuid,
    hit_result: CreatureSpellTargetHitResultLikeCpp,
    source_position: Position,
    visibility_range: f32,
    full_log_data: &wow_packet::packets::spell::SpellCastLogData,
) {
    use wow_packet::ServerPacket;
    use wow_packet::packets::spell::{
        SpellCastVisual, SpellGoPkt, SpellMissReason, SpellMissTarget, SpellStartPkt,
        SpellTargetData,
    };

    let visual = SpellCastVisual {
        spell_visual_id: command.spell_x_spell_visual_id,
        script_visual_id: 0,
    };
    let target = SpellTargetData {
        flags: 0x2,
        unit: command.target_guid,
        item: ObjectGuid::EMPTY,
        ..Default::default()
    };
    let start = SpellStartPkt {
        cast_data: Default::default(),
        caster: command.caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: command.spell_id,
        visual: visual.clone(),
        cast_flags: 0x0000_0002,
        cast_flags_ex: 0,
        cast_time_ms: command.cast_time_ms,
        target: target.clone(),
    };
    let (hit_targets, miss_targets) = match hit_result {
        CreatureSpellTargetHitResultLikeCpp::Hit => (vec![command.target_guid], Vec::new()),
        CreatureSpellTargetHitResultLikeCpp::Miss => (
            Vec::new(),
            vec![SpellMissTarget::new(
                command.target_guid,
                SpellMissReason::Miss,
            )],
        ),
    };
    let go = SpellGoPkt {
        cast_data: Default::default(),
        caster: command.caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: command.spell_id,
        visual,
        cast_flags: command.spell_go_cast_flags,
        cast_flags_ex: 0,
        cast_time_ms: wow_world_core::session::game_time_ms_like_cpp(),
        target,
        hit_targets,
        miss_targets,
    };
    plan.events.push(RuntimeEvent {
        source_guid: command.caster_guid,
        recipients: RecipientRule::NearbyVisibleDurableSpellCast {
            source_guid: command.caster_guid,
            map_id: command.map_id,
            instance_id: command.instance_id,
            source_position,
            range: visibility_range,
            required_3d: false,
            basic_go_packet_bytes: go.to_bytes(),
            full_go_packet_bytes: go.to_full_log_bytes_like_cpp(full_log_data),
        },
        packet_bytes: start.to_bytes(),
    });
}

/// Emit `SMSG_SPELL_START` alone when a non-instant (`cast_time_ms > 0`)
/// creature spell enters `SPELL_STATE_PREPARING` (`Spell::prepare`, `Spell.cpp:3562`).
pub fn append_creature_spell_start_packet_like_cpp(
    plan: &mut RuntimePlan,
    command: &CreatureSpellCastPlanLikeCpp,
    cast_id: ObjectGuid,
    source_position: Position,
    visibility_range: f32,
) {
    use wow_packet::ServerPacket;
    use wow_packet::packets::spell::{SpellCastVisual, SpellStartPkt, SpellTargetData};

    let start = SpellStartPkt {
        cast_data: Default::default(),
        caster: command.caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id: command.spell_id,
        visual: SpellCastVisual {
            spell_visual_id: command.spell_x_spell_visual_id,
            script_visual_id: 0,
        },
        cast_flags: 0x0000_0002,
        cast_flags_ex: 0,
        cast_time_ms: command.cast_time_ms,
        target: SpellTargetData {
            flags: 0x2,
            unit: command.target_guid,
            item: ObjectGuid::EMPTY,
            ..Default::default()
        },
    };
    plan.events.push(RuntimeEvent {
        source_guid: command.caster_guid,
        recipients: RecipientRule::NearbyVisibleDurable {
            source_guid: command.caster_guid,
            map_id: command.map_id,
            instance_id: command.instance_id,
            source_position,
            range: visibility_range,
            required_3d: false,
        },
        packet_bytes: start.to_bytes(),
    });
}

/// Emit `SMSG_SPELL_GO` when a non-instant creature cast completes (`Spell::cast`, `Spell.cpp:3843`)
/// using the exact `cast_id` previously emitted in `SMSG_SPELL_START`.
#[allow(clippy::too_many_arguments)]
pub fn append_creature_spell_go_packet_like_cpp(
    plan: &mut RuntimePlan,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    spell_id: i32,
    spell_x_spell_visual_id: u32,
    spell_go_cast_flags: u32,
    cast_id: ObjectGuid,
    hit_result: CreatureSpellTargetHitResultLikeCpp,
    source_position: Position,
    visibility_range: f32,
) {
    use wow_packet::ServerPacket;
    use wow_packet::packets::spell::{
        SpellCastVisual, SpellGoPkt, SpellMissReason, SpellMissTarget, SpellTargetData,
    };

    let (hit_targets, miss_targets) = match hit_result {
        CreatureSpellTargetHitResultLikeCpp::Hit => (vec![target_guid], Vec::new()),
        CreatureSpellTargetHitResultLikeCpp::Miss => (
            Vec::new(),
            vec![SpellMissTarget::new(target_guid, SpellMissReason::Miss)],
        ),
    };
    let go = SpellGoPkt {
        cast_data: Default::default(),
        caster: caster_guid,
        cast_id,
        original_cast_id: ObjectGuid::EMPTY,
        spell_id,
        visual: SpellCastVisual {
            spell_visual_id: spell_x_spell_visual_id,
            script_visual_id: 0,
        },
        cast_flags: spell_go_cast_flags,
        cast_flags_ex: 0,
        cast_time_ms: wow_world_core::session::game_time_ms_like_cpp(),
        target: SpellTargetData {
            flags: 0x2,
            unit: target_guid,
            item: ObjectGuid::EMPTY,
            ..Default::default()
        },
        hit_targets,
        miss_targets,
    };
    plan.events.push(RuntimeEvent {
        source_guid: caster_guid,
        recipients: RecipientRule::NearbyVisibleDurable {
            source_guid: caster_guid,
            map_id,
            instance_id,
            source_position,
            range: visibility_range,
            required_3d: false,
        },
        packet_bytes: go.to_bytes(),
    });
}

/// Emit `SMSG_SPELL_FAILURE` + `SMSG_SPELL_FAILED_OTHER` (`Spell::SendInterrupted`,
/// `Spell.cpp:5166-5183`) when a non-instant creature cast is interrupted,
/// cancelled by death/evade, or fails cast-completion validation.
#[allow(clippy::too_many_arguments)]
pub fn append_creature_spell_interrupted_packets_like_cpp(
    plan: &mut RuntimePlan,
    caster_guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    spell_id: i32,
    spell_x_spell_visual_id: u32,
    cast_id: ObjectGuid,
    reason: u8,
    source_position: Position,
    visibility_range: f32,
) {
    use wow_packet::ServerPacket;
    use wow_packet::packets::spell::{SpellCastVisual, SpellFailedOtherPkt, SpellFailurePkt};

    let visual = SpellCastVisual {
        spell_visual_id: spell_x_spell_visual_id,
        script_visual_id: 0,
    };
    let failure = SpellFailurePkt {
        caster: caster_guid,
        cast_id,
        spell_id,
        visual: visual.clone(),
        reason: u16::from(reason),
    };
    let failed_other = SpellFailedOtherPkt {
        caster: caster_guid,
        cast_id,
        spell_id: spell_id.max(0) as u32,
        visual,
        reason,
    };
    let recipients = RecipientRule::NearbyVisibleDurable {
        source_guid: caster_guid,
        map_id,
        instance_id,
        source_position,
        range: visibility_range,
        required_3d: false,
    };
    plan.events.push(RuntimeEvent {
        source_guid: caster_guid,
        recipients: recipients.clone(),
        packet_bytes: failure.to_bytes(),
    });
    plan.events.push(RuntimeEvent {
        source_guid: caster_guid,
        recipients,
        packet_bytes: failed_other.to_bytes(),
    });
}

/// A canonical source unit that can populate C++ `SpellCastLogData`.
#[derive(Clone, Copy)]
pub(crate) enum CombatLogUnitSource<'a> {
    Player(&'a wow_entities::Player),
    Creature(&'a wow_entities::Creature),
}

#[derive(Clone, Copy)]
struct CombatLogUnitStats {
    health: i64,
    attack_power: i32,
    spell_power: i32,
    armor: i32,
    primary_power: PowerType,
    current_power: i32,
}

fn combat_log_unit_stats(source: CombatLogUnitSource<'_>) -> CombatLogUnitStats {
    let (unit, attack_power, spell_power, armor) = match source {
        CombatLogUnitSource::Player(player) => {
            let stats = player.effective_combat_stats_like_cpp();
            let attack_power = if player.class_like_cpp() == Class::Hunter as u8 {
                player.total_ranged_attack_power_like_cpp()
            } else {
                player.total_attack_power_like_cpp()
            };
            (
                player.unit(),
                attack_power as i32,
                stats.spell_power,
                stats.armor,
            )
        }
        CombatLogUnitSource::Creature(creature) => {
            let stats = creature.combat_log_stats_like_cpp();
            (
                creature.unit(),
                creature.combat_log_attack_power_like_cpp(),
                stats.spell_power,
                stats.armor,
            )
        }
    };
    let display_power = unit.data().display_power;
    let primary_power = if display_power < PowerType::Max as u8 {
        <PowerType as num_traits::FromPrimitive>::from_u8(display_power).unwrap_or(PowerType::Mana)
    } else {
        PowerType::Mana
    };

    CombatLogUnitStats {
        // C++'s uint64 health is assigned to the signed wire field; represented
        // Player and Creature health fit in that field.
        health: unit.data().health as i64,
        attack_power,
        spell_power,
        armor,
        primary_power,
        current_power: unit.get_power(primary_power),
    }
}

/// Snapshot the unit fields initialized by C++
/// `SpellCastLogData::Initialize(Unit const*)`
/// (`CombatLogPacketsCommon.cpp:30-37`).
///
/// Player values come from the current effective combat-stat snapshot; creature
/// values come from the creature's represented combat-log totals. The current
/// primary power is included even when it has no cost row, with zero cost.
pub(crate) fn combat_log_spell_cast_data_for_unit(
    source: CombatLogUnitSource<'_>,
) -> wow_packet::packets::spell::SpellCastLogData {
    let stats = combat_log_unit_stats(source);
    wow_packet::packets::spell::SpellCastLogData {
        health: stats.health,
        attack_power: stats.attack_power,
        spell_power: stats.spell_power,
        armor: stats.armor,
        power_data: vec![wow_packet::packets::spell::SpellLogPowerData {
            power_type: stats.primary_power as i32,
            amount: stats.current_power,
            cost: 0,
        }],
    }
}

/// Public C++ `SpellCastLogData::Initialize(Unit const*)` snapshot for a canonical `Player`
/// (`Unit::SendHealSpellLog`, `Unit.cpp:6553`, `CombatLogPacketsCommon.cpp:30-37`).
#[must_use]
pub fn unit_combat_log_data_for_player_like_cpp(
    player: &wow_entities::Player,
) -> wow_packet::packets::spell::SpellCastLogData {
    combat_log_spell_cast_data_for_unit(CombatLogUnitSource::Player(player))
}

/// Public C++ `SpellCastLogData::Initialize(Unit const*)` snapshot for a canonical `Creature`.
#[must_use]
pub fn unit_combat_log_data_for_creature_like_cpp(
    creature: &wow_entities::Creature,
) -> wow_packet::packets::spell::SpellCastLogData {
    combat_log_spell_cast_data_for_unit(CombatLogUnitSource::Creature(creature))
}

/// Unrestricted C++ `SpellCastLogData::Initialize(Unit const*, Spell const*)` snapshot for boss
/// and SmartAI creature casts across all map difficulties (`Spell.cpp:3843-3869`).
#[must_use]
pub fn creature_spell_cast_log_data_unrestricted_like_cpp(
    caster: &wow_entities::Creature,
    spell: Option<&wow_data::SpellInfo>,
) -> wow_packet::packets::spell::SpellCastLogData {
    use wow_packet::packets::spell::SpellLogPowerData;

    let mut power_data = Vec::new();
    if let Some(spell) = spell {
        for power in &spell.power_costs {
            let power_type = i32::from(power.power_type);
            if power_data
                .iter()
                .any(|known: &SpellLogPowerData| known.power_type == power_type)
            {
                continue;
            }
            let amount = <PowerType as num_traits::FromPrimitive>::from_i8(power.power_type)
                .map(|represented_power| caster.unit().get_power(represented_power))
                .unwrap_or(0);
            power_data.push(SpellLogPowerData {
                power_type,
                amount,
                cost: power.mana_cost.max(0),
            });
        }
    }
    let stats = combat_log_unit_stats(CombatLogUnitSource::Creature(caster));
    let primary_power_type = stats.primary_power as i32;
    if !power_data
        .iter()
        .any(|power| power.power_type == primary_power_type)
    {
        power_data.insert(
            0,
            SpellLogPowerData {
                power_type: primary_power_type,
                amount: stats.current_power,
                cost: 0,
            },
        );
    }
    wow_packet::packets::spell::SpellCastLogData {
        health: stats.health,
        attack_power: stats.attack_power,
        spell_power: stats.spell_power,
        armor: stats.armor,
        power_data,
    }
}

/// Build C++ `SpellCastLogData::Initialize(Spell const*)` (`CombatLogPacketsCommon.cpp:39-59`)
/// from the creature's post-`TakePower` state and computed `Spell::m_powerCost` rows.
pub fn creature_spell_cast_log_data_with_costs_like_cpp(
    caster: &wow_entities::Creature,
    costs: &[wow_data::SpellPowerCostLikeCpp],
    difficulty_id: u8,
) -> Option<wow_packet::packets::spell::SpellCastLogData> {
    use wow_packet::packets::spell::SpellLogPowerData;

    if difficulty_id != 0
        || !caster
            .unit()
            .subsystems()
            .auras
            .has_complete_spell_cast_log_aura_authority_like_cpp()
    {
        return None;
    }

    let mut power_data = Vec::new();
    for cost in costs {
        let power_type = i32::from(cost.power_type);
        if power_data
            .iter()
            .any(|known: &SpellLogPowerData| known.power_type == power_type)
        {
            continue;
        }
        let amount = <PowerType as num_traits::FromPrimitive>::from_i8(cost.power_type)
            .map(|represented_power| caster.unit().get_power(represented_power))
            .unwrap_or(0);
        power_data.push(SpellLogPowerData {
            power_type,
            amount,
            cost: cost.amount,
        });
    }

    let stats = combat_log_unit_stats(CombatLogUnitSource::Creature(caster));
    let primary_power = stats.primary_power;
    let primary_power_type = primary_power as i32;
    if !power_data
        .iter()
        .any(|power| power.power_type == primary_power_type)
    {
        power_data.insert(
            0,
            SpellLogPowerData {
                power_type: primary_power_type,
                amount: stats.current_power,
                cost: 0,
            },
        );
    }

    Some(wow_packet::packets::spell::SpellCastLogData {
        health: stats.health,
        attack_power: stats.attack_power,
        spell_power: stats.spell_power,
        armor: stats.armor,
        power_data,
    })
}

pub fn creature_spell_cast_log_data_like_cpp(
    caster: &wow_entities::Creature,
    spell: &wow_data::SpellInfo,
    difficulty_id: u8,
) -> Option<wow_packet::packets::spell::SpellCastLogData> {
    // Zero-cost / static convenience wrapper retained for unit tests without a
    // full `CreatureAggroConfigLikeCpp`; live creature validation computes real
    // costs via `creature_calc_spell_power_costs_like_cpp` and calls
    // `creature_spell_cast_log_data_with_costs_like_cpp` after `TakePower()`.
    if creature_ai_spell_has_unrepresented_nonzero_power_cost_like_cpp(spell)
        || spell
            .power_costs
            .iter()
            .any(|c| c.mana_cost != 0 || c.power_cost_pct != 0.0 || c.required_aura_spell_id != 0)
    {
        return None;
    }
    let zero_costs: Vec<wow_data::SpellPowerCostLikeCpp> = spell
        .power_costs
        .iter()
        .map(|power| wow_data::SpellPowerCostLikeCpp {
            power_type: power.power_type,
            amount: 0,
        })
        .collect();
    creature_spell_cast_log_data_with_costs_like_cpp(caster, &zero_costs, difficulty_id)
}

#[cfg(test)]
mod combat_log_tests {
    use super::*;

    #[test]
    fn player_snapshot_uses_effective_hunter_stats_and_zero_cost_primary_power() {
        let mut player = wow_entities::Player::new(None, false);
        player.unit_mut().set_class(Class::Hunter as u8);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(73);
        player.unit_mut().set_display_power(PowerType::Focus);
        player.unit_mut().set_power_index(PowerType::Focus, Some(0));
        player.unit_mut().set_max_power(PowerType::Focus, 100);
        player.unit_mut().set_power(PowerType::Focus, 41);
        player.replace_effective_combat_stats_like_cpp(
            wow_entities::PlayerEffectiveCombatStatsLikeCpp {
                attack_power: 10,
                attack_power_mod_pos: 2,
                attack_power_mod_neg: -1,
                attack_power_multiplier: 0.25,
                ranged_attack_power: 100,
                ranged_attack_power_mod_pos: 8,
                ranged_attack_power_mod_neg: -3,
                ranged_attack_power_multiplier: 0.5,
                spell_power: 333,
                armor: 987,
                ..Default::default()
            },
        );

        let log_data = combat_log_spell_cast_data_for_unit(CombatLogUnitSource::Player(&player));
        assert_eq!(log_data.health, 73);
        assert_eq!(log_data.attack_power, 157);
        assert_eq!(log_data.spell_power, 333);
        assert_eq!(log_data.armor, 987);
        assert_eq!(
            log_data.power_data,
            vec![wow_packet::packets::spell::SpellLogPowerData {
                power_type: PowerType::Focus as i32,
                amount: 41,
                cost: 0,
            }]
        );
    }

    #[test]
    fn creature_snapshot_uses_represented_stats_and_zero_cost_primary_power() {
        let mut creature = wow_entities::Creature::new(true);
        creature.unit_mut().set_class(Class::Warrior as u8);
        creature.unit_mut().set_max_health(200);
        creature.unit_mut().set_health(121);
        creature.set_power_type(PowerType::Energy);
        creature.unit_mut().set_max_power(PowerType::Energy, 100);
        creature.unit_mut().set_power(PowerType::Energy, 62);
        creature.set_combat_log_stats_like_cpp(wow_entities::CreatureCombatLogStatsLikeCpp {
            attack_power: 111,
            ranged_attack_power: 222,
            spell_power: 333,
            armor: 987,
        });

        let log_data =
            combat_log_spell_cast_data_for_unit(CombatLogUnitSource::Creature(&creature));
        assert_eq!(log_data.health, 121);
        assert_eq!(log_data.attack_power, 111);
        assert_eq!(log_data.spell_power, 333);
        assert_eq!(log_data.armor, 987);
        assert_eq!(
            log_data.power_data,
            vec![wow_packet::packets::spell::SpellLogPowerData {
                power_type: PowerType::Energy as i32,
                amount: 62,
                cost: 0,
            }]
        );
    }
}
