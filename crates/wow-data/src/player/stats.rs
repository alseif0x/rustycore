// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! C++ `ObjectMgr::LoadPlayerInfo` player stat data.
//!
//! Primary stats come from `player_classlevelstats` plus the signed
//! `player_racestats` modifiers. Base mana comes from the client
//! `gt/BaseMp.txt` GameTable through `ObjectMgr::GetPlayerClassLevelInfo`.
//! C++ does not consume the legacy C# `player_levelstats.basehp/basemana`
//! projection.

use super::stats_store::PlayerLevelStats;
use super::wotlk_tables::{
    wotlk_base_health_like_cpp, wotlk_dodge_from_agility_like_cpp,
    wotlk_melee_crit_from_agility_like_cpp, wotlk_spell_crit_from_intellect_like_cpp,
};

/// The `Unit::UpdateDamagePctDoneMods` phase represented by one calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerDamagePctOperation {
    /// Recalculate mainhand and ranged while retaining the canonical offhand
    /// TOTAL_PCT. Ordinary stat projections do not run the offhand operation.
    PreserveOffhand,
    /// C++ `Unit::UpdateAllDamagePctDoneMods`.
    AllAttacks,
    /// C++ `Unit::UpdateDamagePctDoneMods(OFF_ATTACK)` only.
    Offhand,
}

/// C++ `Player::UpdateSpellDamageAndHealingBonus` inputs
/// (`StatSystem.cpp:171-197`) built from `Unit::SpellBaseDamageBonusDone` and
/// `Unit::SpellBaseHealingBonusDone` (`Unit.cpp:6860-6890`, `7282-7315`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerSpellBonusInputLikeCpp {
    /// C++ `Player::GetBaseSpellPowerBonus()`: the item/enchant spell power
    /// `Player::ApplySpellPowerBonus` (`StatSystem.cpp:153-168`) accumulates.
    pub base_spell_power: i32,
    /// `GetTotalAuraModifierByMiscMask(SPELL_AURA_MOD_DAMAGE_DONE, 1 << school)`
    /// per school; index 0 is never published by C++.
    pub damage_done_flat: [i32; 7],
    /// Negative `SPELL_AURA_MOD_DAMAGE_DONE` sums per school
    /// (`ActivePlayerData::ModDamageDoneNeg`).
    pub damage_done_neg: [i32; 7],
    /// `SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT` sums per school and stat
    /// (the effect `MiscValue` is the school mask, `MiscValueB` the stat).
    pub damage_of_stat_percent: [[i32; 5]; 7],
    /// `GetTotalAuraModifier(SPELL_AURA_MOD_HEALING_DONE, SPELL_SCHOOL_MASK_ALL)`.
    pub healing_done_flat: i32,
    /// `SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT` sums per stat index (the
    /// effect `MiscValue` is the stat).
    pub healing_of_stat_percent: [i32; 5],
    /// `ActivePlayerData::OverrideSpellPowerByAPPercent`; `> 0` replaces both
    /// bonuses with `CalculatePct(GetTotalAttackPowerValue(BASE_ATTACK), pct)`.
    pub override_spell_power_by_ap_pct: f32,
    /// `ActivePlayerData::ModDamageDonePercent[7]` from
    /// `AuraEffect::HandleModDamagePercentDone`
    /// (`SpellAuraEffects.cpp:4525-4548`): the product of
    /// `1 + amount/100` over the active `SPELL_AURA_MOD_DAMAGE_PERCENT_DONE`
    /// (79) effects intersecting each school, `1.0` when none does.
    pub damage_done_percent: [f32; 7],
    /// `ActivePlayerData::ModHealingDonePercent` from
    /// `Player::UpdateHealingDonePercentMod` (`StatSystem.cpp:588-599`): the
    /// product of `1 + amount/100` over the active
    /// `SPELL_AURA_MOD_HEALING_DONE_PERCENT` (136) effects, `1.0` when none.
    pub healing_done_percent: f32,
    /// `SPELL_AURA_MOD_VERSATILITY` (471) sum, published as
    /// `ActivePlayerData::VersatilityBonus`.
    pub versatility_bonus_aura: i32,
    /// `Unit::UpdateDamagePctDoneMods` (`Unit.cpp:9033-9072`) per attack:
    /// base factor (mainhand/ranged 1.0, offhand 0.5) times the
    /// `SPELL_AURA_MOD_DAMAGE_PERCENT_DONE` (79) physical multiplier.
    pub weapon_damage_pct: [f32; 3],
    /// `Player::UpdateDamageDoneMods` (`Player.cpp:4965-5015`) per attack: the
    /// `SPELL_AURA_MOD_DAMAGE_DONE` (13) physical sum plus the weapon
    /// enchantment damage, published as the `UNIT_MOD_DAMAGE_*` `TOTAL_VALUE`.
    pub weapon_damage_flat: [f32; 3],
    /// `SPELL_AURA_MOD_TARGET_RESISTANCE` (123) sums covering the full
    /// `SPELL_SCHOOL_MASK_SPELL`, published as `ModTargetResistance`.
    pub target_resistance_aura: i32,
    /// C++ `Player::m_spellPenetrationItemMod` from item/enchant
    /// `ITEM_MOD_SPELL_PENETRATION`; `ApplySpellPenetrationBonus`
    /// (`StatSystem.cpp:231-235`) writes `-amount` into `ModTargetResistance`.
    pub item_spell_penetration: i32,
    /// `SPELL_AURA_MOD_TARGET_RESISTANCE` (123) sums covering
    /// `SPELL_SCHOOL_MASK_NORMAL`, published as `ModTargetPhysicalResistance`.
    pub target_physical_resistance_aura: i32,
}

impl Default for PlayerSpellBonusInputLikeCpp {
    fn default() -> Self {
        Self {
            base_spell_power: 0,
            damage_done_flat: [0; 7],
            damage_done_neg: [0; 7],
            damage_of_stat_percent: [[0; 5]; 7],
            healing_done_flat: 0,
            healing_of_stat_percent: [0; 5],
            override_spell_power_by_ap_pct: 0.0,
            damage_done_percent: [1.0; 7],
            healing_done_percent: 1.0,
            weapon_damage_pct: [1.0, 0.5, 1.0],
            weapon_damage_flat: [0.0; 3],
            versatility_bonus_aura: 0,
            target_resistance_aura: 0,
            item_spell_penetration: 0,
            target_physical_resistance_aura: 0,
        }
    }
}

/// Inputs currently represented by Rust for C++ `Player::UpdateAllStats`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerStatSystemInputLikeCpp {
    pub base: PlayerLevelStats,
    pub class: u8,
    pub level: u8,
    pub attack_power_per_strength: u8,
    pub attack_power_per_agility: u8,
    pub ranged_attack_power_per_agility: u8,
    /// C++ UnitMods `BASE_PCT` after represented `SPELL_AURA_MOD_PERCENT_STAT`
    /// effects, one factor per stat.
    pub stat_base_multipliers: [f32; 5],
    /// C++ UnitMods `TOTAL_PCT` after represented
    /// `SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE` effects, one factor per stat.
    pub stat_total_multipliers: [f32; 5],
    /// C++ `Unit::UpdateStatBuffMod` factor for the client-visible positive
    /// and negative flat-stat buff fields.
    pub stat_buff_total_multipliers: [f32; 5],
    /// C++ UnitMods `BASE_PCT_EXCLUDE_CREATE` (`Unit.cpp:341, 5078-5080, 9085`) from
    /// `SPELL_AURA_MOD_STAT_BONUS_PCT` (`467`): starts at `100.0` and scales `gear_stats` only.
    pub stat_bonus_pct: [f32; 5],
    /// C++ positive `SPELL_AURA_MOD_STAT` (`29`) flat aura sums per stat (`TOTAL_VALUE`).
    pub stat_aura_pos: [i32; 5],
    /// C++ negative `SPELL_AURA_MOD_STAT` (`29`) flat aura sums per stat (`TOTAL_VALUE`).
    pub stat_aura_neg: [i32; 5],
    pub gear_stats: [i32; 5],
    pub gear_health: i32,
    pub gear_mana: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_HEALTH, BASE_PCT)` from
    /// `SPELL_AURA_MOD_BASE_HEALTH_PCT` (`282`). Scales `BASE_VALUE + GetCreateHealth()`
    /// (`gear_health + 0`), not flat aura or stamina bonus (`StatSystem.cpp:302-304`).
    pub health_base_pct: f32,
    /// C++ `GetFlatModifierValue(UNIT_MOD_HEALTH, TOTAL_VALUE)` from
    /// `SPELL_AURA_MOD_INCREASE_HEALTH` (`34`), `SPELL_AURA_MOD_MAX_HEALTH` (`230`),
    /// and `SPELL_AURA_MOD_INCREASE_HEALTH_2` (`250`) (`SpellAuraEffects.cpp:105,301,321,3875-3890`,
    /// `StatSystem.cpp:304`). Added after `health_base_pct` and scaled by `health_total_pct`.
    pub health_flat_aura: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_HEALTH, TOTAL_PCT)` from
    /// `SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT` (`133`) *
    /// `SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2` (`145`) (`SpellAuraEffects.cpp:3977-3978`,
    /// `StatSystem.cpp:305`). Scales `(base * health_base_pct) + health_flat_aura + stamina_bonus`.
    pub health_total_pct: f32,
    /// C++ `GetPctModifierValue(UNIT_MOD_MANA, BASE_PCT)` from
    /// `SPELL_AURA_MOD_BASE_MANA_PCT` (`419`). Scales `BASE_VALUE + GetCreatePowerValue(POWER_MANA)`
    /// (`gear_mana + base_mana`), not flat aura or intellect bonus (`StatSystem.cpp:325-327`).
    pub mana_base_pct: f32,
    /// C++ `GetFlatModifierValue(UNIT_MOD_MANA, TOTAL_VALUE)` from
    /// `SPELL_AURA_MOD_INCREASE_ENERGY` (`35`) and `SPELL_AURA_MOD_MAX_POWER` (`418`)
    /// with `MiscValue == POWER_MANA` (`0`) (`SpellAuraEffects.cpp:3810-3820, 3911-3919`,
    /// `StatSystem.cpp:327`). Added after `mana_base_pct` and scaled by `mana_total_pct`.
    pub mana_flat_aura: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_MANA, TOTAL_PCT)` from
    /// `SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT` (`132`) *
    /// `SPELL_AURA_MOD_MAX_POWER_PCT` (`178`) with `MiscValue == POWER_MANA` (`0`)
    /// (`SpellAuraEffects.cpp:3922-3956, 4085-4121`, `StatSystem.cpp:328`).
    /// Scales `(base * mana_base_pct) + mana_flat_aura + intellect_bonus`.
    pub mana_total_pct: f32,
    pub gear_armor: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_ARMOR, BASE_PCT)` from
    /// `SPELL_AURA_MOD_BASE_RESISTANCE_PCT` effects carrying the normal school
    /// mask.
    pub armor_base_pct: f32,
    /// C++ `GetFlatModifierValue(UNIT_MOD_ARMOR, TOTAL_VALUE)` from
    /// `SPELL_AURA_MOD_RESISTANCE`/`SPELL_AURA_MOD_BASE_RESISTANCE` effects
    /// carrying the normal school mask.
    pub armor_flat_aura: i32,
    /// `SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT` amounts carrying the normal
    /// school mask, aggregated per `MiscValueB` stat index (`CalculatePct`).
    pub armor_of_stat_percent: [i32; 5],
    /// C++ `GetPctModifierValue(UNIT_MOD_ARMOR, TOTAL_PCT)` from
    /// `SPELL_AURA_MOD_RESISTANCE_PCT` effects carrying the normal school mask.
    pub armor_total_pct: f32,
    /// C++ `GetTotalAuraMultiplier(SPELL_AURA_MOD_BONUS_ARMOR_PCT)`.
    pub armor_bonus_pct: f32,
    /// C++ `GetTotalAuraModifier(SPELL_AURA_MOD_DODGE_PERCENT)`.
    pub spell_dodge_pct: f32,
    /// C++ `GetTotalAuraModifier(SPELL_AURA_MOD_PARRY_PERCENT)`.
    pub spell_parry_pct: f32,
    /// C++ `GetTotalAuraModifier(SPELL_AURA_MOD_BLOCK_PERCENT)`.
    pub spell_block_pct: f32,
    /// C++ `GetBaseModValue(CRIT_PERCENTAGE, FLAT_MOD)` from
    /// `UpdateWeaponDependentCritAuras(BASE_ATTACK)`.
    pub crit_mainhand_aura_pct: f32,
    /// C++ `GetBaseModValue(OFFHAND_CRIT_PERCENTAGE, FLAT_MOD)`.
    pub crit_offhand_aura_pct: f32,
    /// C++ `GetBaseModValue(RANGED_CRIT_PERCENTAGE, FLAT_MOD)`.
    pub crit_ranged_aura_pct: f32,
    /// C++ `GetTotalAuraModifier(SPELL_AURA_MOD_SPELL_CRIT_CHANCE)` plus
    /// `GetTotalAuraModifier(SPELL_AURA_MOD_CRIT_PCT)`.
    pub spell_crit_aura_pct: f32,
    pub gear_attack_power: i32,
    pub gear_ranged_attack_power: i32,
    /// C++ `GetFlatModifierValue(UNIT_MOD_ATTACK_POWER, TOTAL_VALUE)` from
    /// `SPELL_AURA_MOD_ATTACK_POWER` (99).
    pub attack_power_flat_aura: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_ATTACK_POWER, TOTAL_PCT)` from
    /// `SPELL_AURA_MOD_ATTACK_POWER_PCT` (166).
    pub attack_power_total_pct: f32,
    /// C++ `GetFlatModifierValue(UNIT_MOD_ATTACK_POWER_RANGED, TOTAL_VALUE)`
    /// from `SPELL_AURA_MOD_RANGED_ATTACK_POWER` (124).
    pub ranged_attack_power_flat_aura: i32,
    /// C++ `GetPctModifierValue(UNIT_MOD_ATTACK_POWER_RANGED, TOTAL_PCT)` from
    /// `SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT` (167).
    pub ranged_attack_power_total_pct: f32,
    /// C++ `Player::UpdateAttackPowerAndDamage` (`StatSystem.cpp:341-379`):
    /// `Some(ActivePlayerData::OverrideAPBySpellPowerPercent)` while
    /// `SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT` is active. Both attack mods
    /// then read `CalculatePct(min(ModHealingDonePos, ModDamageDonePos[HOLY..MAX]),
    /// percent)`; `None` keeps the strength/agility/level base.
    pub attack_power_override_by_spell_power_pct: Option<f32>,
    /// C++ `Player::UpdateSpellDamageAndHealingBonus` producers.
    pub spell_bonus: PlayerSpellBonusInputLikeCpp,
    pub rating_bonuses: [f32; 32],
    pub can_parry: bool,
    pub can_block: bool,
}

/// C++ `CONFIG_STATS_LIMITS_*` (`World.cpp:1664-1668`, defaults `false`/`95.0`):
/// `Player::UpdateBlockPercentage`, `UpdateDodgePercentage`,
/// `UpdateParryPercentage` and `UpdateCritPercentage` cap their published
/// percentage when the limit is enabled.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatsLimitsLikeCpp {
    pub enabled: bool,
    pub dodge: f32,
    pub parry: f32,
    pub block: f32,
    pub crit: f32,
}

impl Default for StatsLimitsLikeCpp {
    fn default() -> Self {
        Self {
            enabled: false,
            dodge: 95.0,
            parry: 95.0,
            block: 95.0,
            crit: 95.0,
        }
    }
}

impl StatsLimitsLikeCpp {
    /// C++ `value = value > limit ? limit : value` for the dodge limit.
    pub fn clamp_dodge_like_cpp(&self, value: f32) -> f32 {
        self.clamp(value, self.dodge)
    }

    /// Same cap for the parry limit.
    pub fn clamp_parry_like_cpp(&self, value: f32) -> f32 {
        self.clamp(value, self.parry)
    }

    /// Same cap for the block limit.
    pub fn clamp_block_like_cpp(&self, value: f32) -> f32 {
        self.clamp(value, self.block)
    }

    /// Same cap for the crit limit; C++ applies it to the main-hand, off-hand
    /// and ranged crit percentages through one `applyCritLimit` lambda.
    pub fn clamp_crit_like_cpp(&self, value: f32) -> f32 {
        self.clamp(value, self.crit)
    }

    fn clamp(&self, value: f32, limit: f32) -> f32 {
        if self.enabled && value > limit {
            limit
        } else {
            value
        }
    }
}

/// C++-shaped result of the represented `Player::UpdateAllStats` inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerStatSystemProjectionLikeCpp {
    pub stats: [i32; 5],
    pub stat_pos_buff: [i32; 5],
    pub stat_neg_buff: [i32; 5],
    pub create_health: i32,
    pub base_mana: i32,
    pub max_health: i64,
    pub max_mana: i64,
    pub armor: i32,
    pub attack_power: i32,
    pub attack_power_mod_pos: i32,
    /// C++ `UnitData::AttackPowerMultiplier` (`TOTAL_PCT - 1.0`).
    pub attack_power_multiplier: f32,
    pub ranged_attack_power: i32,
    pub ranged_attack_power_mod_pos: i32,
    /// C++ `UnitData::RangedAttackPowerMultiplier` (`TOTAL_PCT - 1.0`).
    pub ranged_attack_power_multiplier: f32,
    pub total_attack_power: i32,
    pub total_ranged_attack_power: i32,
    pub block_pct: f32,
    pub dodge_pct: f32,
    pub dodge_from_attr: f32,
    pub parry_pct: f32,
    pub parry_from_attr: f32,
    pub crit_pct: f32,
    pub ranged_crit_pct: f32,
    pub offhand_crit_pct: f32,
    pub spell_crit_pct: [f32; 7],
    /// C++ `ActivePlayerData::ModDamageDonePos[7]`; index 0 stays unwritten and
    /// each magic school is `max(SpellBaseDamageBonusDone(1 << school) - Neg, 0)`.
    pub mod_damage_done_pos: [i32; 7],
    /// C++ `ActivePlayerData::ModDamageDoneNeg[7]`.
    pub mod_damage_done_neg: [i32; 7],
    /// C++ `ActivePlayerData::ModHealingDonePos`.
    pub mod_healing_done_pos: i32,
    /// C++ `ActivePlayerData::ModDamageDonePercent[7]`
    /// (`SpellAuraEffects.cpp:4525-4548`).
    pub mod_damage_done_percent: [f32; 7],
    /// C++ `ActivePlayerData::ModHealingDonePercent`
    /// (`StatSystem.cpp:588-599`).
    pub mod_healing_done_percent: f32,
    /// C++ `ActivePlayerData::ModTargetResistance` (`StatSystem.cpp:231-235`,
    /// `SpellAuraEffects.cpp:3507-3530`).
    pub mod_target_resistance: i32,
    /// C++ `ActivePlayerData::ModTargetPhysicalResistance`.
    pub mod_target_physical_resistance: i32,
    /// C++ `ActivePlayerData::VersatilityBonus` (bit 56), clamped at zero by
    /// `SetUpdateFieldStatValue`.
    pub versatility_bonus: f32,
    /// C++ `ActivePlayerData::OverrideSpellPowerByAPPercent` (bit 65): the
    /// accumulated `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT` amount, `0.0`
    /// when no such effect is active.
    pub override_spell_power_by_ap_percent: f32,
    /// C++ `ActivePlayerData::OverrideAPBySpellPowerPercent` (bit 66): the
    /// accumulated `SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT` amount, `0.0`
    /// when no such effect is active.
    pub override_ap_by_spell_power_percent: f32,
    /// C++ `UNIT_MOD_DAMAGE_*` `TOTAL_PCT` per attack.
    pub weapon_damage_pct: [f32; 3],
    /// C++ `UNIT_MOD_DAMAGE_*` `TOTAL_VALUE` per attack.
    pub weapon_damage_flat: [f32; 3],
}

/// C++ `Player::CalculateMinMaxDamage` (`StatSystem.cpp:428-478`) for the
/// represented player weapon ranges. Item ranges replace the base
/// MINDAMAGE/MAXDAMAGE values and the attack-power term uses the equipped
/// delay. Empty mainhand and ranged ranges retain the 1/2 `Unit` defaults;
/// empty offhand ranges retain their native 0/0 raw range. The two-second C++
/// default multiplier applies when no attack delay is represented.
///
/// The final range is clamped only at zero, matching C++ `Object::ModifyValue`
/// (`Object.h:329-332`); fractional positive damage remains visible.
///
/// `shapeshift_combat_round_time` is the active
/// `SpellShapeshiftFormEntry::CombatRoundTime` (`StatSystem.cpp:461-467`): a
/// feral form rescales the base weapon damage by
/// `CombatRoundTime / 1000 / GetAPMultiplier` before the attack-power term is
/// added back.
pub fn effective_weapon_damage_ranges_like_cpp(
    projection: PlayerStatSystemProjectionLikeCpp,
    weapon_damage: [[f32; 2]; 3],
    base_attack_time: [u32; 3],
    shapeshift_combat_round_time: Option<f32>,
) -> [[f32; 2]; 3] {
    let total_ap = projection.total_attack_power.max(0) as f32;
    let total_ranged_ap = projection.total_ranged_attack_power.max(0) as f32;
    std::array::from_fn(|index| {
        let attack =
            <wow_constants::WeaponAttackType as num_traits::FromPrimitive>::from_usize(index)
                .unwrap_or(wow_constants::WeaponAttackType::BaseAttack);
        let has_item_range = weapon_damage[index][0] > 0.0 && weapon_damage[index][1] > 0.0;
        let attack_power = if attack == wow_constants::WeaponAttackType::RangedAttack {
            total_ranged_ap
        } else {
            total_ap
        };
        let attack_power_multiplier = if base_attack_time[index] > 0 {
            // C++ clamps `GetAPMultiplier` to 0.25 in
            // `Player::CalculateMinMaxDamage`, even when a malformed/custom
            // weapon delay is shorter than 250 ms.
            (base_attack_time[index] as f32 / 1000.0).max(0.25)
        } else {
            2.0
        };
        let [weapon_min, weapon_max] = if has_item_range {
            weapon_damage[index]
        } else if attack == wow_constants::WeaponAttackType::OffAttack {
            // C++ `Unit::GetWeaponDamageRange(OFF_ATTACK)` returns the raw
            // 0/0 range without an item (`Unit.cpp:9183-9188`); mainhand and
            // ranged retain the `Unit.cpp:351-352` 1/2 base values.
            [0.0, 0.0]
        } else {
            [1.0, 2.0]
        };
        let [weapon_min, weapon_max] =
            match shapeshift_combat_round_time.filter(|round_time| *round_time > 0.0) {
                Some(round_time) => {
                    let scale = round_time / 1000.0 / attack_power_multiplier;
                    [weapon_min * scale, weapon_max * scale]
                }
                None => [weapon_min, weapon_max],
            };
        let ap_component = attack_power / 14.0 * attack_power_multiplier;
        // C++ `Unit::CalculateMinMaxDamage`: `((weapon + baseValue) * basePct +
        // totalValue) * totalPct`; the represented `totalPct` is the
        // `UpdateDamagePctDoneMods` factor (offhand 0.5, aura 79 multiplier).
        let total_pct = projection
            .weapon_damage_pct
            .get(index)
            .copied()
            .unwrap_or(1.0);
        let total_value = projection
            .weapon_damage_flat
            .get(index)
            .copied()
            .unwrap_or(0.0);
        [
            ((weapon_min + ap_component + total_value) * total_pct).max(0.0),
            ((weapon_max + ap_component + total_value) * total_pct).max(0.0),
        ]
    })
}

/// C++ WotLK `StatSystem.cpp:711-814` (`azerothcore-wotlk-reference`) DR constants.
const DIMINISHING_K_LIKE_CPP: [f32; 14] = [
    0.9560, 0.9560, 0.9880, 0.9880, 0.9830, 0.9560, 0.9880, 0.9830, 0.9830, 0.9830, 0.9720, 0.9830,
    0.9880, 1.0,
];
const PARRY_CAP_LIKE_CPP: [f32; 14] = [
    47.003525, 47.003525, 145.560408, 145.560408, 0.0, 47.003525, 145.560408, 0.0, 0.0, 90.6425,
    0.0, 65.631440, 0.0, 0.0,
];
const DODGE_CAP_LIKE_CPP: [f32; 14] = [
    88.129021, 88.129021, 145.560408, 145.560408, 150.375940, 88.129021, 145.560408, 150.375940,
    150.375940, 145.560408, 116.890707, 145.560408, 145.560408, 0.0,
];

fn diminishing_returns_like_cpp(
    cap: &[f32; 14],
    class: u8,
    non_diminishing: f32,
    diminishing: f32,
) -> f32 {
    if diminishing <= 0.0 {
        return non_diminishing;
    }
    let Some(index) = class.checked_sub(1).map(usize::from) else {
        return non_diminishing;
    };
    let Some((&cap, &k)) = cap.get(index).zip(DIMINISHING_K_LIKE_CPP.get(index)) else {
        return non_diminishing;
    };
    if cap == 0.0 {
        return non_diminishing;
    }
    cap * diminishing / (diminishing + cap * k) + non_diminishing
}

fn health_bonus_from_stamina_like_cpp(stamina: i32) -> i64 {
    let stamina = i64::from(stamina);
    stamina.min(20) + (stamina - 20).max(0) * 10
}

fn mana_bonus_from_intellect_like_cpp(intellect: i32) -> i64 {
    let intellect = i64::from(intellect);
    intellect.min(20) + (intellect - 20).max(0) * 15
}

/// Represent the C++ `Player::UpdateAllStats` branches backed by the inputs
/// available in this runtime.
///
/// Item flat modifiers, combat ratings and the represented base/total-stat
/// percentage multipliers are included. The remaining aura modifiers stay
/// owned by the wider represented aura runtime.
pub fn calculate_player_stat_system_like_cpp(
    input: PlayerStatSystemInputLikeCpp,
) -> PlayerStatSystemProjectionLikeCpp {
    let base_stats = input.base.primary_stats_like_cpp().map(i32::from);
    let stats = std::array::from_fn(|index| {
        // C++ `Unit::GetTotalStatValue` (`Unit.cpp:9080-9092`):
        // ((CalculatePct(BASE_VALUE, max(BASE_PCT_EXCLUDE_CREATE, -100)) + GetCreateStat) * BASE_PCT + TOTAL_VALUE) * TOTAL_PCT
        let pct = input.stat_bonus_pct[index].max(-100.0);
        let scaled_gear = if pct == 100.0 {
            input.gear_stats[index] as f32
        } else {
            input.gear_stats[index] as f32 * pct / 100.0
        };
        let flat_aura =
            input.stat_aura_pos[index].saturating_add(input.stat_aura_neg[index]) as f32;
        let value = ((scaled_gear + base_stats[index] as f32) * input.stat_base_multipliers[index]
            + flat_aura)
            * input.stat_total_multipliers[index].max(0.0);
        // C++ `Player::UpdateStats` truncates `GetTotalStatValue()` to int32.
        value as i32
    });
    let stat_pos_buff = std::array::from_fn(|index| {
        // C++ `Unit::UpdateStatBuffMod` (`Unit.cpp:5063-5114`).
        let pct = input.stat_bonus_pct[index].max(-100.0);
        let base_pos = if pct == 100.0 {
            input.gear_stats[index].max(0) as f32
        } else {
            input.gear_stats[index].max(0) as f32 * pct / 100.0
        };
        let mod_pos = base_pos + input.stat_aura_pos[index] as f32;
        (mod_pos
            * input.stat_base_multipliers[index]
            * input.stat_buff_total_multipliers[index].max(0.0)) as i32
    });
    let stat_neg_buff = std::array::from_fn(|index| {
        let pct = input.stat_bonus_pct[index].max(-100.0);
        let base_neg = if pct == 100.0 {
            input.gear_stats[index].min(0) as f32
        } else {
            input.gear_stats[index].min(0) as f32 * pct / 100.0
        };
        let mod_neg = base_neg + input.stat_aura_neg[index] as f32;
        (mod_neg
            * input.stat_base_multipliers[index]
            * input.stat_buff_total_multipliers[index].max(0.0)) as i32
    });

    // C++ WotLK `Player::UpdateMaxHealth` (`azerothcore-wotlk-reference/StatSystem.cpp:313-324`):
    // `value = (BASE_VALUE + GetCreateHealth()) * BASE_PCT + TOTAL_VALUE + GetHealthBonusFromStamina()`,
    // then `value *= TOTAL_PCT`.
    let create_health = wotlk_base_health_like_cpp(input.class, input.level);
    let health_bonus = health_bonus_from_stamina_like_cpp(stats[2]);
    let max_health = if input.health_base_pct == 1.0
        && input.health_flat_aura == 0
        && input.health_total_pct == 1.0
    {
        i64::from(create_health)
            .saturating_add(i64::from(input.gear_health))
            .saturating_add(health_bonus)
    } else {
        let base_hp =
            (create_health as f32 + input.gear_health as f32) * input.health_base_pct.max(0.0);
        let total_hp = (base_hp + input.health_flat_aura as f32 + health_bonus as f32)
            * input.health_total_pct.max(0.0);
        i64::from(total_hp.max(0.0) as u32)
    };
    let base_mana = i32::try_from(input.base.base_mana).unwrap_or(i32::MAX);
    let mana_bonus = if base_mana > 0 {
        mana_bonus_from_intellect_like_cpp(stats[3])
    } else {
        0
    };
    let max_mana =
        if input.mana_base_pct == 1.0 && input.mana_flat_aura == 0 && input.mana_total_pct == 1.0 {
            i64::from(base_mana)
                .saturating_add(i64::from(input.gear_mana))
                .saturating_add(mana_bonus)
        } else {
            let scaled_base =
                (base_mana as f32 + input.gear_mana as f32) * input.mana_base_pct.max(0.0);
            let total_mana = (scaled_base + input.mana_flat_aura as f32 + mana_bonus as f32)
                * input.mana_total_pct.max(0.0);
            i64::from(total_mana.max(0.0).round() as i32)
        };

    let class_specific_attack_power = match input.class {
        1 | 2 | 6 => f32::from(input.level) * 3.0 - 20.0,
        3 | 4 | 7 | 11 => f32::from(input.level) * 2.0 - 20.0,
        _ => -20.0,
    };
    // C++ `Player::UpdateAllStats` (`StatSystem.cpp:199-222`) runs
    // `UpdateAttackPowerAndDamage` before `UpdateSpellDamageAndHealingBonus`, so
    // the attack-power override reads the spell fields of the previous pass.
    // `Unit::SpellBaseDamageBonusDone` (`Unit.cpp:6860-6890`) and
    // `SpellBaseHealingBonusDone` (`7282-7315`) add the base spell power, the
    // `SPELL_AURA_MOD_DAMAGE_DONE`/`MOD_HEALING_DONE` flat sums and the
    // stat-percent auras; `SetUpdateFieldStatValue` clamps the published fields
    // at zero.
    let stat_percent = |amount: i32, stat_index: i32| -> i32 {
        usize::try_from(stat_index)
            .ok()
            .and_then(|index| stats.get(index).copied())
            .map(|stat| (stat as f32 * amount as f32 / 100.0) as i32)
            .unwrap_or(0)
    };
    let damage_bonus = |school: usize| -> i32 {
        let mut benefit = input.spell_bonus.damage_done_flat[school]
            .saturating_add(input.spell_bonus.base_spell_power);
        for (stat_index, amount) in input.spell_bonus.damage_of_stat_percent[school]
            .iter()
            .enumerate()
        {
            benefit = benefit.saturating_add(stat_percent(*amount, stat_index as i32));
        }
        benefit
    };
    let healing_bonus = || -> i32 {
        let mut benefit = input
            .spell_bonus
            .healing_done_flat
            .saturating_add(input.spell_bonus.base_spell_power);
        if base_mana > 0 {
            // C++ `GetPowerIndex(POWER_MANA) != MAX_POWERS` adds the intellect
            // term; the class base-mana row represents that mana slot.
            benefit = benefit.saturating_add(stats[3].max(0));
        }
        for (stat_index, amount) in input.spell_bonus.healing_of_stat_percent.iter().enumerate() {
            benefit = benefit.saturating_add(stat_percent(*amount, stat_index as i32));
        }
        benefit
    };
    let mod_damage_done_neg = input.spell_bonus.damage_done_neg;
    let mut mod_damage_done_pos = [0i32; 7];
    for (school, positive) in mod_damage_done_pos.iter_mut().enumerate().skip(1) {
        *positive = (damage_bonus(school) - mod_damage_done_neg[school]).max(0);
    }
    let mut mod_healing_done_pos = healing_bonus().max(0);

    // C++ `Player::UpdateAttackPowerAndDamage` (`StatSystem.cpp:341-379`):
    // while `SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT` is active, both the
    // melee and the ranged unit mod replace the strength/agility/level base
    // with `CalculatePct(float(minSpellPower), percent)` truncated by the
    // `int32(base_attPower)` store.
    let (attack_power, ranged_attack_power) = match input.attack_power_override_by_spell_power_pct {
        Some(percent) => {
            let min_spell_power = mod_damage_done_pos
                .iter()
                .skip(1)
                .fold(mod_healing_done_pos, |min, value| min.min(*value));
            let overridden = (min_spell_power as f32 * percent / 100.0) as i32;
            (overridden, overridden)
        }
        None => (
            ((stats[0] as f32 * f32::from(input.attack_power_per_strength)).max(0.0)
                + (stats[1] as f32 * f32::from(input.attack_power_per_agility)).max(0.0)
                + class_specific_attack_power) as i32,
            ((f32::from(input.level) + (stats[1] as f32).max(0.0))
                * f32::from(input.ranged_attack_power_per_agility)
                - 10.0) as i32,
        ),
    };

    // C++ `Player::UpdateAttackPowerAndDamage` (`StatSystem.cpp:333-403`):
    // `SetAttackPower(BASE_VALUE)`, `SetAttackPowerModPos(TOTAL_VALUE)` with
    // gear plus the `MOD_ATTACK_POWER` auras, and
    // `SetAttackPowerMultiplier(TOTAL_PCT - 1.0)` from `MOD_ATTACK_POWER_PCT`.
    // `Unit::GetTotalAttackPowerValue` then clamps the base plus modifier at
    // zero before the multiplier.
    let attack_power_mod_pos = input
        .gear_attack_power
        .saturating_add(input.attack_power_flat_aura);
    let attack_power_multiplier = input.attack_power_total_pct - 1.0;
    let total_attack_power = (attack_power.saturating_add(attack_power_mod_pos)).max(0) as f32
        * input.attack_power_total_pct;
    let ranged_attack_power_mod_pos = input
        .gear_attack_power
        .saturating_add(input.gear_ranged_attack_power)
        .saturating_add(input.ranged_attack_power_flat_aura);
    let ranged_attack_power_multiplier = input.ranged_attack_power_total_pct - 1.0;
    let total_ranged_attack_power =
        (ranged_attack_power.saturating_add(ranged_attack_power_mod_pos)).max(0) as f32
            * input.ranged_attack_power_total_pct;

    // C++ `Unit::SpellBaseDamageBonusDone`/`SpellBaseHealingBonusDone` short
    // circuit to `int32(CalculatePct(GetTotalAttackPowerValue(BASE_ATTACK),
    // percent) + 0.5f)` while `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT` is
    // active (`StatSystem.cpp:154-168`, `417-418` re-runs this pass after the
    // attack-power update above).
    if input.spell_bonus.override_spell_power_by_ap_pct > 0.0 {
        let overridden = (total_attack_power * input.spell_bonus.override_spell_power_by_ap_pct
            / 100.0
            + 0.5) as i32;
        for (school, positive) in mod_damage_done_pos.iter_mut().enumerate().skip(1) {
            *positive = (overridden - mod_damage_done_neg[school]).max(0);
        }
        mod_healing_done_pos = overridden.max(0);
    }

    let rating = |index: usize| input.rating_bonuses.get(index).copied().unwrap_or(0.0);
    // C++ WotLK `Player::UpdateAllCritPercentages`/`UpdateCritPercentage`
    // (`azerothcore-wotlk-reference/StatSystem.cpp:658-709`, `Player.cpp:5252-5267`):
    // base melee/ranged crit comes from `GetMeleeCritFromAgility()`, plus weapon-dependent
    // aura flat mods and CR_CRIT_MELEE/RANGED rating bonus.
    let melee_crit_from_agi =
        wotlk_melee_crit_from_agility_like_cpp(input.class, input.level, stats[1]);
    let crit_pct = (melee_crit_from_agi + input.crit_mainhand_aura_pct + rating(8)).max(0.0);
    let offhand_crit_pct = (melee_crit_from_agi + input.crit_offhand_aura_pct + rating(8)).max(0.0);
    let ranged_crit_pct = (melee_crit_from_agi + input.crit_ranged_aura_pct + rating(9)).max(0.0);
    // C++ WotLK `Player::UpdateSpellCritChance`
    // (`azerothcore-wotlk-reference/StatSystem.cpp:840-863`, `Player.cpp:5322-5337`):
    // school 0 (`SPELL_SCHOOL_NORMAL`) stays `0.0`; magic schools `1..7` use
    // `GetSpellCritFromIntellect() + auras + CR_CRIT_SPELL`.
    let spell_crit_from_int =
        wotlk_spell_crit_from_intellect_like_cpp(input.class, input.level, stats[3]);
    let spell_crit = (spell_crit_from_int + input.spell_crit_aura_pct + rating(10)).max(0.0);
    let spell_crit_pct = [
        0.0, spell_crit, spell_crit, spell_crit, spell_crit, spell_crit, spell_crit,
    ];
    // C++ WotLK `CR_DEFENSE_SKILL` (index 1) contributes `int32(rating) * 0.04%` to
    // diminishing dodge, parry, and block (`azerothcore-wotlk-reference/StatSystem.cpp:642, 781, 820`).
    let defense_rating_pct = rating(1).max(0.0).trunc() * 0.04;
    let base_agility = base_stats[1] as f32 * input.stat_base_multipliers[1];
    let (agi_dodge_dim, agi_dodge_nondim) =
        wotlk_dodge_from_agility_like_cpp(input.class, input.level, base_agility, stats[1]);
    let dodge_diminishing = (agi_dodge_dim + defense_rating_pct + rating(2)).max(0.0);
    let dodge_nondiminishing = agi_dodge_nondim + input.spell_dodge_pct;
    let dodge_pct = diminishing_returns_like_cpp(
        &DODGE_CAP_LIKE_CPP,
        input.class,
        dodge_nondiminishing,
        dodge_diminishing,
    )
    .max(0.0);
    let dodge_from_attr = (agi_dodge_dim + agi_dodge_nondim).max(0.0);
    let parry_pct = if input.can_parry
        && PARRY_CAP_LIKE_CPP
            .get(usize::from(input.class.saturating_sub(1)))
            .is_some_and(|cap| *cap > 0.0)
    {
        diminishing_returns_like_cpp(
            &PARRY_CAP_LIKE_CPP,
            input.class,
            5.0 + input.spell_parry_pct,
            (rating(3) + defense_rating_pct).max(0.0),
        )
        .max(0.0)
    } else {
        0.0
    };
    let block_pct = if input.can_block {
        (5.0 + defense_rating_pct + input.spell_block_pct + rating(4)).max(0.0)
    } else {
        0.0
    };

    // C++ `Player::UpdateArmor` (`StatSystem.cpp:251-276`): the item
    // `BASE_VALUE` is scaled by the base-resistance percentage, the agility
    // term and the aura `TOTAL_VALUE`/`MOD_RESISTANCE_OF_STAT_PERCENT` terms
    // follow, and the `TOTAL_PCT`/`MOD_BONUS_ARMOR_PCT` multipliers apply last.
    // `SetArmor(int32(value), ...)` truncates toward zero.
    let mut armor = input.gear_armor as f32 * input.armor_base_pct;
    armor += stats[1] as f32 * 2.0;
    armor += input.armor_flat_aura as f32;
    for (stat_index, amount) in input.armor_of_stat_percent.iter().enumerate() {
        if *amount != 0 {
            armor += stats[stat_index] as f32 * *amount as f32 / 100.0;
        }
    }
    armor = armor * input.armor_total_pct * input.armor_bonus_pct;
    let armor = armor as i32;

    PlayerStatSystemProjectionLikeCpp {
        stats,
        stat_pos_buff,
        stat_neg_buff,
        create_health,
        base_mana,
        max_health,
        max_mana,
        armor,
        attack_power,
        attack_power_mod_pos,
        attack_power_multiplier,
        ranged_attack_power,
        ranged_attack_power_mod_pos,
        ranged_attack_power_multiplier,
        total_attack_power: total_attack_power as i32,
        total_ranged_attack_power: total_ranged_attack_power as i32,
        block_pct,
        dodge_pct,
        dodge_from_attr,
        parry_pct,
        parry_from_attr: 0.0,
        crit_pct,
        ranged_crit_pct,
        offhand_crit_pct,
        spell_crit_pct,
        mod_damage_done_pos,
        mod_damage_done_neg,
        mod_healing_done_pos,
        mod_damage_done_percent: input.spell_bonus.damage_done_percent,
        mod_healing_done_percent: input.spell_bonus.healing_done_percent,
        weapon_damage_pct: input.spell_bonus.weapon_damage_pct,
        weapon_damage_flat: input.spell_bonus.weapon_damage_flat,
        mod_target_resistance: input
            .spell_bonus
            .target_resistance_aura
            .saturating_sub(input.spell_bonus.item_spell_penetration),
        mod_target_physical_resistance: input.spell_bonus.target_physical_resistance_aura,
        versatility_bonus: (input.spell_bonus.versatility_bonus_aura as f32).max(0.0),
        override_spell_power_by_ap_percent: input.spell_bonus.override_spell_power_by_ap_pct,
        override_ap_by_spell_power_percent: input
            .attack_power_override_by_spell_power_pct
            .unwrap_or(0.0),
    }
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "stats_tests_2.rs"]
mod tests_2;
