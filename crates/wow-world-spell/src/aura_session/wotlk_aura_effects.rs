// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.12 WotLK 3.4.3 aura effect synchronization (`SpellAuraEffects.cpp`, L4 / #48):
//! - `SPELL_AURA_WATER_WALK` (`104`, `HandleAuraWaterWalk`, `SpellAuraEffects.cpp:2691-2706`)
//! - `SPELL_AURA_FEATHER_FALL` (`105`, `HandleAuraFeatherFall`, `SpellAuraEffects.cpp:2708-2727`)
//! - `SPELL_AURA_HOVER` (`106`, `HandleAuraHover`, `SpellAuraEffects.cpp:2729-2744`)
//! - `SPELL_AURA_MOD_DISARM` (`67`, `HandleAuraModDisarm`, `SpellAuraEffects.cpp:2288-2310`)
//! - `SPELL_AURA_MOD_DISARM_OFFHAND` (`254`, `SpellAuraEffects.cpp:2311-2318`)
//! - `SPELL_AURA_MOD_DISARM_RANGED` (`278`, `SpellAuraEffects.cpp:2319-2326`)
//! - `SPELL_AURA_FEIGN_DEATH` (`66`, `HandleFeignDeath`, `SpellAuraEffects.cpp:2189-2256`)
//! - `SPELL_AURA_MOD_UNATTACKABLE` (`93`, `HandleModUnattackable`, `SpellAuraEffects.cpp:2258-2286`)
//! - `SPELL_AURA_ARENA_PREPARATION` (`215`, `HandleArenaPreparation`, `SpellAuraEffects.cpp:4608-4626`)
//! - `SPELL_AURA_SET_FFA_PVP` (`169`, `HandleSetFFAPvP`, `SpellAuraEffects.cpp:6196-6206`)
//! - `SPELL_AURA_CLONE_CASTER` (`247`, `HandleAuraCloneCaster`, `SpellAuraEffects.cpp:2160-2183`)
//! - `SPELL_AURA_MOD_SCALE` (`61`) & `SPELL_AURA_MOD_SCALE_2` (`239`, `HandleAuraModScale`, `SpellAuraEffects.cpp:2152-2158`)

use std::collections::HashMap;

use wow_constants::{
    PowerType, ServerOpcodes, UnitFlags, UnitFlags2, UnitFlags3, UnitPvpFlags,
    movement::MovementFlag,
};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellPowerCostLikeCpp, SpellStore};
use wow_entities::AuraApplicationLikeCpp;
use wow_packet::packets::movement::MoveSetFlag;
use wow_world_core::session::HubRef;

use crate::SpellExecutionHostLikeCpp;

const AURA_EXTENDED_UNIT_FLAGS_MASK: UnitFlags = UnitFlags::DISARMED
    .union(UnitFlags::NON_ATTACKABLE_2)
    .union(UnitFlags::PREPARATION)
    .union(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT);

const AURA_EXTENDED_UNIT_FLAGS2_MASK: UnitFlags2 = UnitFlags2::FEIGN_DEATH
    .union(UnitFlags2::MIRROR_IMAGE)
    .union(UnitFlags2::DISARM_OFFHAND)
    .union(UnitFlags2::DISARM_RANGED);

const AURA_EXTENDED_UNIT_FLAGS3_MASK: UnitFlags3 = UnitFlags3::FAKE_DEAD;

/// Aggregated state computed from a unit's active WotLK 3.4.3 aura effects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WotlkAuraEffectSummaryLikeCpp {
    pub unit_flags: UnitFlags,
    pub unit_flags2: UnitFlags2,
    pub unit_flags3: UnitFlags3,
    pub water_walk: bool,
    pub water_breathing: bool,
    pub feather_fall: bool,
    pub hover: bool,
    pub ffa_pvp: bool,
    pub stealthed: bool,
    pub invisible: bool,
    pub prevents_fleeing: bool,
    pub resistance_pct_bonus: i32,
    pub power_regen_pct_bonus: i32,
    pub max_power_pct_bonus: i32,
    pub max_health_pct_bonus: i32,
    pub parry_pct_bonus: i32,
    pub dodge_pct_bonus: i32,
    pub block_pct_bonus: i32,
    pub weapon_crit_pct_bonus: i32,
    pub spell_hit_pct_bonus: i32,
    pub spell_crit_pct_bonus: i32,
    pub attack_power_bonus: i32,
    pub offhand_damage_pct_bonus: i32,
    pub damage_done_pct_bonus: i32,
    pub health_regen_pct_bonus: i32,
    pub ranged_attack_power_bonus: i32,
    pub healing_done_bonus: i32,
    pub healing_done_pct_bonus: i32,
    pub melee_haste_pct_bonus: i32,
    pub ranged_haste_pct_bonus: i32,
    pub attack_power_pct_bonus: i32,
    pub attack_speed_pct_bonus: i32,
    pub resistance_flat_bonus: i32,
    pub stat_flat_bonus: i32,
    pub melee_hit_pct_bonus: i32,
    pub stat_pct_bonus: i32,
    pub health_regen_flat_bonus: i32,
    pub power_regen_flat_bonus: i32,
    pub combat_regen_pct_bonus: i32,
    pub casting_speed_pct_bonus: i32,
    pub base_resistance_flat_bonus: i32,
    pub target_resistance_mod: i32,
    pub mana_regen_interrupt_pct: i32,
    pub base_resistance_pct_bonus: i32,
    pub crit_damage_pct_bonus: i32,
    pub melee_ranged_haste_pct_bonus: i32,
    pub spell_haste_pct_bonus: i32,
    pub threat_pct_bonus: i32,
    pub damage_done_flat_bonus: i32,
    pub crit_healing_flat_bonus: i32,
    pub power_cost_pct_mod: i32,
    pub power_cost_flat_mod: i32,
    pub total_stat_pct_bonus: i32,
    pub reputation_gain_pct_bonus: i32,
    pub ranged_attack_power_pct_bonus: i32,
    pub mechanic_resistance_pct_bonus: i32,
    pub melee_damage_taken_flat_mod: i32,
    pub melee_damage_taken_pct_mod: i32,
    pub pushback_reduction_pct: i32,
    pub health_regen_in_combat_flat_bonus: i32,
    pub spell_damage_of_stat_pct_bonus: i32,
    pub spell_healing_of_stat_pct_bonus: i32,
    pub xp_gain_pct_bonus: i32,
    pub stealth_detect_bonus: i32,
    pub resistance_of_stat_pct_bonus: i32,
    pub attacker_melee_hit_pct_mod: i32,
    pub attacker_melee_crit_pct_mod: i32,
    pub mana_regen_from_stat_pct_bonus: i32,
    pub expertise_bonus: i32,
    pub prevent_durability_loss: bool,
    pub all_crit_pct_bonus: i32,
    pub attacker_all_crit_pct_mod: i32,
    pub detaunt_pct: i32,
    pub enemy_dodge_pct_mod: i32,
    pub prevent_power_regen: bool,
    pub autoattack_crit_pct_bonus: i32,
    pub durability_loss_pct_mod: i32,
    pub money_gain_pct_bonus: i32,
    pub mana_regen_pct_bonus: i32,
    pub max_health_flat_bonus: i32,
    pub detect_range_mod: i32,
    pub detected_range_mod: i32,
    pub no_pvp_credit: bool,
    pub melee_slow_pct_mod: i32,
    pub prevent_resurrection: bool,
    pub cast_while_walking_all: bool,
    pub ignore_dual_wield_hit_penalty: bool,
    pub ranged_damage_taken_flat_mod: i32,
    pub safe_fall_bonus: i32,
    pub autoattack_range_mod: i32,
    pub attacker_ranged_hit_pct_mod: i32,
    pub rage_from_damage_dealt_pct_bonus: i32,
    pub block_crit_pct_bonus: i32,
    pub ignore_hit_direction: bool,
    pub vendor_items_price_pct_mod: i32,
    pub has_scale_aura: bool,
    pub scale_multiplier: f32,
}

impl Default for WotlkAuraEffectSummaryLikeCpp {
    fn default() -> Self {
        Self {
            unit_flags: UnitFlags::empty(),
            unit_flags2: UnitFlags2::empty(),
            unit_flags3: UnitFlags3::empty(),
            water_walk: false,
            water_breathing: false,
            feather_fall: false,
            hover: false,
            ffa_pvp: false,
            stealthed: false,
            invisible: false,
            prevents_fleeing: false,
            resistance_pct_bonus: 0,
            power_regen_pct_bonus: 0,
            max_power_pct_bonus: 0,
            max_health_pct_bonus: 0,
            parry_pct_bonus: 0,
            dodge_pct_bonus: 0,
            block_pct_bonus: 0,
            weapon_crit_pct_bonus: 0,
            spell_hit_pct_bonus: 0,
            spell_crit_pct_bonus: 0,
            attack_power_bonus: 0,
            offhand_damage_pct_bonus: 0,
            damage_done_pct_bonus: 0,
            health_regen_pct_bonus: 0,
            ranged_attack_power_bonus: 0,
            healing_done_bonus: 0,
            healing_done_pct_bonus: 0,
            melee_haste_pct_bonus: 0,
            ranged_haste_pct_bonus: 0,
            attack_power_pct_bonus: 0,
            attack_speed_pct_bonus: 0,
            resistance_flat_bonus: 0,
            stat_flat_bonus: 0,
            melee_hit_pct_bonus: 0,
            stat_pct_bonus: 0,
            health_regen_flat_bonus: 0,
            power_regen_flat_bonus: 0,
            combat_regen_pct_bonus: 0,
            casting_speed_pct_bonus: 0,
            base_resistance_flat_bonus: 0,
            target_resistance_mod: 0,
            mana_regen_interrupt_pct: 0,
            base_resistance_pct_bonus: 0,
            crit_damage_pct_bonus: 0,
            melee_ranged_haste_pct_bonus: 0,
            spell_haste_pct_bonus: 0,
            threat_pct_bonus: 0,
            damage_done_flat_bonus: 0,
            crit_healing_flat_bonus: 0,
            power_cost_pct_mod: 0,
            power_cost_flat_mod: 0,
            total_stat_pct_bonus: 0,
            reputation_gain_pct_bonus: 0,
            ranged_attack_power_pct_bonus: 0,
            mechanic_resistance_pct_bonus: 0,
            melee_damage_taken_flat_mod: 0,
            melee_damage_taken_pct_mod: 0,
            pushback_reduction_pct: 0,
            health_regen_in_combat_flat_bonus: 0,
            spell_damage_of_stat_pct_bonus: 0,
            spell_healing_of_stat_pct_bonus: 0,
            xp_gain_pct_bonus: 0,
            stealth_detect_bonus: 0,
            resistance_of_stat_pct_bonus: 0,
            attacker_melee_hit_pct_mod: 0,
            attacker_melee_crit_pct_mod: 0,
            mana_regen_from_stat_pct_bonus: 0,
            expertise_bonus: 0,
            prevent_durability_loss: false,
            all_crit_pct_bonus: 0,
            attacker_all_crit_pct_mod: 0,
            detaunt_pct: 0,
            enemy_dodge_pct_mod: 0,
            prevent_power_regen: false,
            autoattack_crit_pct_bonus: 0,
            durability_loss_pct_mod: 0,
            money_gain_pct_bonus: 0,
            mana_regen_pct_bonus: 0,
            max_health_flat_bonus: 0,
            detect_range_mod: 0,
            detected_range_mod: 0,
            no_pvp_credit: false,
            melee_slow_pct_mod: 0,
            prevent_resurrection: false,
            cast_while_walking_all: false,
            ignore_dual_wield_hit_penalty: false,
            ranged_damage_taken_flat_mod: 0,
            safe_fall_bonus: 0,
            autoattack_range_mod: 0,
            attacker_ranged_hit_pct_mod: 0,
            rage_from_damage_dealt_pct_bonus: 0,
            block_crit_pct_bonus: 0,
            ignore_hit_direction: false,
            vendor_items_price_pct_mod: 0,
            has_scale_aura: false,
            scale_multiplier: 1.0,
        }
    }
}

impl WotlkAuraEffectSummaryLikeCpp {
    /// Accumulate a single active aura effect (`effect_aura`, `base_points`) matching C++ 3.4.3.
    pub fn observe_effect_like_cpp(&mut self, effect_aura: i32, base_points: i32) {
        match effect_aura {
            aura_types::SPELL_AURA_WATER_WALK => self.water_walk = true,
            aura_types::SPELL_AURA_FEATHER_FALL => self.feather_fall = true,
            aura_types::SPELL_AURA_HOVER => self.hover = true,
            aura_types::SPELL_AURA_MOD_DISARM => self.unit_flags |= UnitFlags::DISARMED,
            aura_types::SPELL_AURA_MOD_DISARM_OFFHAND => {
                self.unit_flags2 |= UnitFlags2::DISARM_OFFHAND;
            }
            aura_types::SPELL_AURA_MOD_DISARM_RANGED => {
                self.unit_flags2 |= UnitFlags2::DISARM_RANGED;
            }
            aura_types::SPELL_AURA_FEIGN_DEATH => {
                self.unit_flags |= UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT;
                self.unit_flags2 |= UnitFlags2::FEIGN_DEATH;
                self.unit_flags3 |= UnitFlags3::FAKE_DEAD;
            }
            aura_types::SPELL_AURA_MOD_UNATTACKABLE => {
                self.unit_flags |= UnitFlags::NON_ATTACKABLE_2;
            }
            aura_types::SPELL_AURA_ARENA_PREPARATION => {
                self.unit_flags |= UnitFlags::PREPARATION;
            }
            aura_types::SPELL_AURA_SET_FFA_PVP => self.ffa_pvp = true,
            aura_types::SPELL_AURA_CLONE_CASTER => {
                self.unit_flags2 |= UnitFlags2::MIRROR_IMAGE;
            }
            aura_types::SPELL_AURA_MOD_SCALE | aura_types::SPELL_AURA_MOD_SCALE_2 => {
                self.has_scale_aura = true;
                let factor = (1.0 + (base_points as f32) / 100.0).max(0.01);
                self.scale_multiplier = (self.scale_multiplier * factor).clamp(0.1, 10.0);
            }
            aura_types::SPELL_AURA_MOD_STEALTH => self.stealthed = true,
            aura_types::SPELL_AURA_MOD_INVISIBILITY => self.invisible = true,
            aura_types::SPELL_AURA_WATER_BREATHING => self.water_breathing = true,
            aura_types::SPELL_AURA_PREVENTS_FLEEING => self.prevents_fleeing = true,
            aura_types::SPELL_AURA_MOD_RESISTANCE_PCT => {
                self.resistance_pct_bonus = self.resistance_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_POWER_REGEN_PERCENT => {
                self.power_regen_pct_bonus = self.power_regen_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT => {
                self.max_power_pct_bonus = self.max_power_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT => {
                self.max_health_pct_bonus = self.max_health_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_PARRY_PERCENT => {
                self.parry_pct_bonus = self.parry_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DODGE_PERCENT => {
                self.dodge_pct_bonus = self.dodge_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BLOCK_PERCENT => {
                self.block_pct_bonus = self.block_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_WEAPON_CRIT_PERCENT => {
                self.weapon_crit_pct_bonus = self.weapon_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_HIT_CHANCE => {
                self.spell_hit_pct_bonus = self.spell_hit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_CRIT_CHANCE => {
                self.spell_crit_pct_bonus = self.spell_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACK_POWER => {
                self.attack_power_bonus = self.attack_power_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT => {
                self.offhand_damage_pct_bonus =
                    self.offhand_damage_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE => {
                self.damage_done_pct_bonus = self.damage_done_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_HEALTH_REGEN_PERCENT => {
                self.health_regen_pct_bonus =
                    self.health_regen_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER => {
                self.ranged_attack_power_bonus =
                    self.ranged_attack_power_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_HEALING_DONE => {
                self.healing_done_bonus = self.healing_done_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_HEALING_DONE_PERCENT => {
                self.healing_done_pct_bonus =
                    self.healing_done_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MELEE_HASTE => {
                self.melee_haste_pct_bonus = self.melee_haste_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RANGED_HASTE => {
                self.ranged_haste_pct_bonus =
                    self.ranged_haste_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACK_POWER_PCT => {
                self.attack_power_pct_bonus =
                    self.attack_power_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKSPEED => {
                self.attack_speed_pct_bonus =
                    self.attack_speed_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RESISTANCE => {
                self.resistance_flat_bonus = self.resistance_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_STAT => {
                self.stat_flat_bonus = self.stat_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_HIT_CHANCE => {
                self.melee_hit_pct_bonus = self.melee_hit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_PERCENT_STAT => {
                self.stat_pct_bonus = self.stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_REGEN => {
                self.health_regen_flat_bonus =
                    self.health_regen_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_POWER_REGEN => {
                self.power_regen_flat_bonus =
                    self.power_regen_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_REGEN_DURING_COMBAT => {
                self.combat_regen_pct_bonus =
                    self.combat_regen_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK => {
                self.casting_speed_pct_bonus =
                    self.casting_speed_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BASE_RESISTANCE => {
                self.base_resistance_flat_bonus =
                    self.base_resistance_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_TARGET_RESISTANCE => {
                self.target_resistance_mod =
                    self.target_resistance_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT => {
                self.mana_regen_interrupt_pct =
                    self.mana_regen_interrupt_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BASE_RESISTANCE_PCT => {
                self.base_resistance_pct_bonus =
                    self.base_resistance_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS => {
                self.crit_damage_pct_bonus =
                    self.crit_damage_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE => {
                self.melee_ranged_haste_pct_bonus =
                    self.melee_ranged_haste_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_HASTE_SPELLS => {
                self.spell_haste_pct_bonus =
                    self.spell_haste_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_THREAT => {
                self.threat_pct_bonus = self.threat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DAMAGE_DONE => {
                self.damage_done_flat_bonus =
                    self.damage_done_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT => {
                self.crit_healing_flat_bonus =
                    self.crit_healing_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT => {
                self.power_cost_pct_mod = self.power_cost_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL => {
                self.power_cost_flat_mod = self.power_cost_flat_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE => {
                self.total_stat_pct_bonus = self.total_stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_REPUTATION_GAIN => {
                self.reputation_gain_pct_bonus =
                    self.reputation_gain_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT => {
                self.ranged_attack_power_pct_bonus =
                    self.ranged_attack_power_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MECHANIC_RESISTANCE => {
                self.mechanic_resistance_pct_bonus =
                    self.mechanic_resistance_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN => {
                self.melee_damage_taken_flat_mod =
                    self.melee_damage_taken_flat_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT => {
                self.melee_damage_taken_pct_mod =
                    self.melee_damage_taken_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_REDUCE_PUSHBACK => {
                self.pushback_reduction_pct =
                    self.pushback_reduction_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT => {
                self.health_regen_in_combat_flat_bonus =
                    self.health_regen_in_combat_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT => {
                self.spell_damage_of_stat_pct_bonus =
                    self.spell_damage_of_stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT => {
                self.spell_healing_of_stat_pct_bonus =
                    self.spell_healing_of_stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_XP_PCT => {
                self.xp_gain_pct_bonus = self.xp_gain_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_STEALTH_DETECT => {
                self.stealth_detect_bonus = self.stealth_detect_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT => {
                self.resistance_of_stat_pct_bonus =
                    self.resistance_of_stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE => {
                self.attacker_melee_hit_pct_mod =
                    self.attacker_melee_hit_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE => {
                self.attacker_melee_crit_pct_mod =
                    self.attacker_melee_crit_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MANA_REGEN_FROM_STAT => {
                self.mana_regen_from_stat_pct_bonus =
                    self.mana_regen_from_stat_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_EXPERTISE => {
                self.expertise_bonus = self.expertise_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS => {
                self.prevent_durability_loss = true;
            }
            aura_types::SPELL_AURA_MOD_CRIT_PCT => {
                self.all_crit_pct_bonus = self.all_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE => {
                self.attacker_all_crit_pct_mod =
                    self.attacker_all_crit_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DETAUNT => {
                self.detaunt_pct = self.detaunt_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ENEMY_DODGE => {
                self.enemy_dodge_pct_mod = self.enemy_dodge_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_PREVENT_REGENERATE_POWER => {
                self.prevent_power_regen = true;
            }
            aura_types::SPELL_AURA_MOD_AUTOATTACK_CRIT_CHANCE => {
                self.autoattack_crit_pct_bonus =
                    self.autoattack_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DURABILITY_LOSS => {
                self.durability_loss_pct_mod =
                    self.durability_loss_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MONEY_GAIN => {
                self.money_gain_pct_bonus = self.money_gain_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MANA_REGEN_PCT => {
                self.mana_regen_pct_bonus = self.mana_regen_pct_bonus.saturating_add(base_points);
            }
            // Batch 12 (P2.74): MiscValue-free active C++ 3.4.3 auras.
            aura_types::SPELL_AURA_MOD_INCREASE_HEALTH => {
                self.max_health_flat_bonus = self.max_health_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DETECT_RANGE => {
                self.detect_range_mod = self.detect_range_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_DETECTED_RANGE => {
                self.detected_range_mod = self.detected_range_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_NO_PVP_CREDIT => {
                self.no_pvp_credit = true;
            }
            aura_types::SPELL_AURA_MELEE_SLOW => {
                self.melee_slow_pct_mod = self.melee_slow_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_PREVENT_RESURRECTION => {
                self.prevent_resurrection = true;
            }
            aura_types::SPELL_AURA_CAST_WHILE_WALKING_ALL => {
                self.cast_while_walking_all = true;
            }
            aura_types::SPELL_AURA_IGNORE_DUAL_WIELD_HIT_PENALTY => {
                self.ignore_dual_wield_hit_penalty = true;
            }
            // Batch 13 (P2.76): MiscValue-free active C++ 3.4.3 auras.
            aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN => {
                self.ranged_damage_taken_flat_mod = self.ranged_damage_taken_flat_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_SAFE_FALL => {
                self.safe_fall_bonus = self.safe_fall_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_AUTOATTACK_RANGE => {
                self.autoattack_range_mod = self.autoattack_range_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE => {
                self.attacker_ranged_hit_pct_mod = self.attacker_ranged_hit_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT => {
                self.rage_from_damage_dealt_pct_bonus = self.rage_from_damage_dealt_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BLOCK_CRIT_CHANCE => {
                self.block_crit_pct_bonus = self.block_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_IGNORE_HIT_DIRECTION => {
                self.ignore_hit_direction = true;
            }
            aura_types::SPELL_AURA_MOD_VENDOR_ITEMS_PRICES => {
                self.vendor_items_price_pct_mod = self.vendor_items_price_pct_mod.saturating_add(base_points);
            }
            _ => {}
        }
    }

    /// Compute the aggregated summary across the active visible auras of a canonical player hub.
    #[must_use]
    pub fn compute_for_hub_like_cpp(hub: HubRef<'_>) -> Option<Self> {
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let store = hub.catalogs.spell_store()?;
        let auras = hub.resolved_player_visible_auras_like_cpp()?;
        let mut acc = Self::default();
        for aura in auras.values() {
            if let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                store,
                aura.spell_id,
                aura.difficulty_id,
                difficulties,
            ) {
                for eff in effects {
                    if 1u32
                        .checked_shl(eff.effect_index)
                        .is_none_or(|bit| aura.effect_mask & bit == 0)
                    {
                        continue;
                    }
                    acc.observe_effect_like_cpp(eff.effect_aura, eff.effect_base_points);
                }
            }
        }
        Some(acc)
    }

    /// Compute the aggregated summary across the active visible auras of the canonical player.
    #[must_use]
    pub fn compute_for_player_host_like_cpp<H: SpellExecutionHostLikeCpp>(
        host: &H,
    ) -> Option<Self> {
        Self::compute_for_hub_like_cpp(host.hub_ref())
    }

    /// Apply unfiltered additive `SPELL_AURA_MOD_XP_PCT` to kill XP (`KillRewarder.cpp:161`).
    /// Live kill XP uses multiplicative `PlayerStatAuraView::kill_xp_multiplier` in `creature_kill_xp`.
    #[must_use]
    pub fn effective_xp_gain_like_cpp(&self, base_xp: u32) -> u32 {
        let factor = (100_i64 + i64::from(self.xp_gain_pct_bonus)).max(0);
        let scaled = (u128::from(base_xp) * (factor as u128)) / 100;
        u32::try_from(scaled).unwrap_or(u32::MAX)
    }

    /// Apply unfiltered `SPELL_AURA_MOD_MONEY_GAIN` (`348`) to `base_copper`, clamped `>= 0`.
    /// Live loot money uses `PlayerStatAuraView::loot_money_percent` (filtered to `misc == 1`).
    #[must_use]
    pub fn effective_money_gain_like_cpp(&self, base_copper: u64) -> u64 {
        let factor = (100_i64 + i64::from(self.money_gain_pct_bonus)).max(0);
        let scaled = (u128::from(base_copper) * (factor as u128)) / 100;
        u64::try_from(scaled).unwrap_or(u64::MAX)
    }

    /// Apply unfiltered flat then percentage power-cost modifiers, clamped `>= 0`.
    /// Live cast power checks/debits use [`adjust_spell_power_costs_for_player_auras_like_cpp`],
    /// which filters by school mask and power-type bitmask per `SpellInfo.cpp:4094-4122`.
    #[must_use]
    pub fn effective_power_cost_like_cpp(&self, base_cost: i32) -> i32 {
        let flat = i64::from(base_cost) + i64::from(self.power_cost_flat_mod);
        if flat <= 0 {
            return 0;
        }
        let factor = (100_i64 + i64::from(self.power_cost_pct_mod)).max(0);
        i32::try_from((flat * factor) / 100).unwrap_or(i32::MAX)
    }

    /// Reduce spell pushback delay by `SPELL_AURA_REDUCE_PUSHBACK` (`0..=100`%).
    #[must_use]
    pub fn effective_pushback_ms_like_cpp(&self, base_pushback_ms: u32) -> u32 {
        let keep_pct = (100_i32 - self.pushback_reduction_pct).clamp(0, 100) as u64;
        ((u64::from(base_pushback_ms) * keep_pct) / 100) as u32
    }

    /// Apply unfiltered flat then percentage melee-damage-taken modifiers, clamped `>= 0`.
    /// Live melee combat uses `melee_rules::melee_damage_taken_flat_pct_like_cpp`.
    #[must_use]
    pub fn effective_melee_damage_taken_like_cpp(&self, base_damage: i32) -> i32 {
        let flat = i64::from(base_damage) + i64::from(self.melee_damage_taken_flat_mod);
        if flat <= 0 {
            return 0;
        }
        let factor = (100_i64 + i64::from(self.melee_damage_taken_pct_mod)).max(0);
        i32::try_from((flat * factor) / 100).unwrap_or(i32::MAX)
    }
}

/// Adjust computed [`SpellPowerCostLikeCpp`] entries by active `SPELL_AURA_MOD_POWER_COST_SCHOOL`
/// (`73`, flat) and `SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT` (`72`, sequential `CalculatePct`)
/// effects matching C++ 3.4.3 `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:4094-4122, 4166-4168`).
///
/// Skips `PowerType::Health`, requires both `(misc1 & school_mask) != 0` and
/// `(misc2 & (1 << power_type)) != 0`, sorts matching effects by `(slot, effect_index)` for
/// deterministic sequential rounding, and clamps to `0` if the sign flips from the initial cost.
pub(crate) fn adjust_spell_power_costs_for_player_auras_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    school_mask: i32,
    costs: &mut [SpellPowerCostLikeCpp],
) {
    if auras.is_empty() || costs.is_empty() || school_mask == 0 {
        return;
    }
    let mut flat_mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut pct_mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    for (&slot, aura) in auras {
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL
                && eff.effect_aura != aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT
            {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if eff.effect_misc_value_1 & school_mask == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            let entry = (slot, eff.effect_index, eff.effect_misc_value_2, amount);
            if eff.effect_aura == aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL {
                flat_mods.push(entry);
            } else {
                pct_mods.push(entry);
            }
        }
    }
    if flat_mods.is_empty() && pct_mods.is_empty() {
        return;
    }
    flat_mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    pct_mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));

    for cost in costs.iter_mut() {
        if cost.power_type == PowerType::Health as i8 {
            continue;
        }
        let Ok(pt_u32) = u32::try_from(cost.power_type) else {
            continue;
        };
        let Some(power_bit) = 1_i32.checked_shl(pt_u32) else {
            continue;
        };
        let initially_negative = cost.amount < 0;
        let mut amount = i64::from(cost.amount);
        for &(_, _, power_mask, delta) in &flat_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add(i64::from(delta));
            }
        }
        for &(_, _, power_mask, pct) in &pct_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add((amount.saturating_mul(i64::from(pct))) / 100);
            }
        }
        if initially_negative != (amount < 0) {
            amount = 0;
        }
        cost.amount = amount.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    }
}

fn resolve_spell_effects_for_wotlk_aura<'a>(
    store: &'a wow_data::SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    difficulties: Option<&wow_data::DifficultyStore>,
) -> Option<&'a [wow_data::SpellEffectInfo]> {
    store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        .filter(|effects| !effects.is_empty())
        .or_else(|| store.get(spell_id).map(|info| info.effects()))
}

/// Synchronize extended WotLK 3.4.3 aura effects (`WaterWalk`, `FeatherFall`,
/// `Hover`, `Disarm*`, `FeignDeath`, `Unattackable`, `ArenaPreparation`,
/// `SetFFAPvP`, `CloneCaster`, `ModScale*`) on the canonical Player.
pub fn sync_player_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(host: &mut H) {
    let Some(summary) = WotlkAuraEffectSummaryLikeCpp::compute_for_player_host_like_cpp(host)
    else {
        return;
    };

    let Some((mover_guid, flag_packets)) = host.core().mutate_canonical_player_like_cpp(|player| {
        let mover_guid = player.guid();
        let unit = player.unit_mut();

        let f1 = unit.unit_flags_like_cpp();
        unit.set_unit_flags_like_cpp((f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags);

        let f2 = unit.unit_flags2_like_cpp();
        unit.set_unit_flags2_like_cpp(
            (f2 & !AURA_EXTENDED_UNIT_FLAGS2_MASK) | summary.unit_flags2,
        );

        let f3 = unit.unit_flags3_like_cpp();
        unit.set_unit_flags3_like_cpp(
            (f3 & !AURA_EXTENDED_UNIT_FLAGS3_MASK) | summary.unit_flags3,
        );

        if summary.ffa_pvp {
            unit.set_pvp_flag_like_cpp(UnitPvpFlags::FFA_PVP);
        }

        if summary.has_scale_aura {
            unit.world_mut()
                .object_mut()
                .set_scale(summary.scale_multiplier);
        }

        let prev_mov = unit.movement_flags_like_cpp();
        let mut next_mov = prev_mov;
        let mut packets: Vec<(ServerOpcodes, u32)> = Vec::new();

        let transitions = [
            (
                MovementFlag::WATER_WALK,
                summary.water_walk,
                ServerOpcodes::MoveSetWaterWalk,
                ServerOpcodes::MoveSetLandWalk,
            ),
            (
                MovementFlag::FALLING_SLOW,
                summary.feather_fall,
                ServerOpcodes::MoveSetFeatherFall,
                ServerOpcodes::MoveSetNormalFall,
            ),
            (
                MovementFlag::HOVER,
                summary.hover,
                ServerOpcodes::MoveSetHovering,
                ServerOpcodes::MoveUnsetHovering,
            ),
        ];

        for (flag, desired, enable_op, disable_op) in transitions {
            let had = prev_mov.contains(flag);
            if had != desired {
                if desired {
                    next_mov.insert(flag);
                } else {
                    next_mov.remove(flag);
                }
                let seq = unit.next_movement_counter_like_cpp();
                packets.push((if desired { enable_op } else { disable_op }, seq));
            }
        }
        if next_mov != prev_mov {
            unit.set_movement_flags_like_cpp(next_mov);
        }
        (mover_guid, packets)
    }) else {
        return;
    };

    for (opcode, sequence_index) in flag_packets {
        let bytes = MoveSetFlag {
            opcode,
            mover_guid,
            sequence_index,
        }
        .to_bytes();
        host.core().send_raw_packet(&bytes);
    }
}

/// Synchronize extended WotLK 3.4.3 aura effects (`Disarm*`, `FeignDeath`,
/// `Unattackable`, `CloneCaster`, `WaterWalk`, `FeatherFall`, `Hover`,
/// `ModScale*`) on a canonical creature.
pub fn sync_creature_wotlk_aura_effects_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_guid: ObjectGuid,
) {
    if !creature_guid.is_creature() {
        return;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let _ = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(creature_guid, |creature| {
            let mut summary = WotlkAuraEffectSummaryLikeCpp::default();
            for applied in &creature.unit().subsystems().auras.applied_auras {
                let spell_id = applied.spell_id as i32;
                if let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                    &spell_store,
                    spell_id,
                    difficulty_id,
                    difficulty_store.as_deref(),
                ) {
                    for eff in effects {
                        if applied.effect_mask & (1u32 << eff.effect_index) == 0 {
                            continue;
                        }
                        summary.observe_effect_like_cpp(eff.effect_aura, eff.effect_base_points);
                    }
                }
            }
            let unit = creature.unit_mut();
            let f1 = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp(
                (f1 & !AURA_EXTENDED_UNIT_FLAGS_MASK) | summary.unit_flags,
            );
            let f2 = unit.unit_flags2_like_cpp();
            unit.set_unit_flags2_like_cpp(
                (f2 & !AURA_EXTENDED_UNIT_FLAGS2_MASK) | summary.unit_flags2,
            );
            let f3 = unit.unit_flags3_like_cpp();
            unit.set_unit_flags3_like_cpp(
                (f3 & !AURA_EXTENDED_UNIT_FLAGS3_MASK) | summary.unit_flags3,
            );
            let mut mov = unit.movement_flags_like_cpp();
            mov.set(MovementFlag::WATER_WALK, summary.water_walk);
            mov.set(MovementFlag::FALLING_SLOW, summary.feather_fall);
            mov.set(MovementFlag::HOVER, summary.hover);
            unit.set_movement_flags_like_cpp(mov);
            if summary.has_scale_aura {
                unit.world_mut()
                    .object_mut()
                    .set_scale(summary.scale_multiplier);
            }
        });
}

#[cfg(test)]
#[path = "../../unit_tests/aura_session/wotlk_aura_effects.rs"]
mod tests;
