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

use wow_constants::{UnitFlags, UnitFlags2, UnitFlags3};
use wow_data::spell::aura_types;
use wow_world_core::session::HubRef;

use crate::SpellExecutionHostLikeCpp;

/// Sequential `f32` `AddPct` matching C++ `Unit::GetTotalAuraMultiplier` (`Unit.cpp:4845-4870`).
fn apply_aura_pct_multiplier_like_cpp(multiplier: &mut f32, pct: i32) {
    *multiplier = (*multiplier + *multiplier * (pct as f32 / 100.0_f32)).max(0.0_f32);
}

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
    pub untrackable: bool,
    pub remove_barber_shop_cost: bool,
    pub can_turn_while_falling: bool,
    pub ignore_movement_forces: bool,
    pub bonus_armor_flat_bonus: i32,
    pub prevent_durability_loss_from_combat: bool,
    pub allow_using_gameobjects_while_mounted: bool,
    pub disable_inertia: bool,
    pub ignore_spell_creature_type_requirements: bool,
    pub allow_mount_in_combat: bool,
    pub ranged_damage_taken_multiplier: f32,
    pub shield_block_value_multiplier: f32,
    pub fall_damage_multiplier: f32,
    pub water_breathing_multiplier: f32,
    pub honor_gain_max_positive_pct: i32,
    pub remove_transmog_cost: bool,
    pub base_health_multiplier: f32,
    pub base_mana_multiplier: f32,
    pub environmental_damage_taken_multiplier: f32,
    pub bonus_armor_multiplier: f32,
    pub movement_force_magnitude_multiplier: f32,
    pub reflect_spells_pct: i32,
    pub max_health_pct2_multiplier: f32,
    pub deflect_spells_pct: i32,
    pub open_stable: bool,
    pub fake_inebriate_pct: i32,
    pub mastery_pct: i32,
    pub battle_pet_xp_multiplier: f32,
    pub charge_recovery_affected_by_haste: bool,
    pub track_stealthed: bool,
    pub allow_talent_swapping: bool,
    pub force_breath_bar: bool,
    pub spirit_of_redemption: bool,
    pub phase_always_visible: bool,
    pub healing_taken_pct_pos_max: i32,
    pub healing_taken_pct_neg_max: i32,
    pub ranged_attack_power_attacker_bonus: i32,
    pub melee_attack_power_attacker_bonus: i32,
    pub normal_movement_speed_max_positive: i32,
    pub hot_taken_pct_pos_max: i32,
    pub hot_taken_pct_neg_max: i32,
    pub minimum_speed_pct_max_positive: i32,
    pub minimum_speed_rate_max_positive: i32,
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
            untrackable: false,
            remove_barber_shop_cost: false,
            can_turn_while_falling: false,
            ignore_movement_forces: false,
            bonus_armor_flat_bonus: 0,
            prevent_durability_loss_from_combat: false,
            allow_using_gameobjects_while_mounted: false,
            disable_inertia: false,
            ignore_spell_creature_type_requirements: false,
            allow_mount_in_combat: false,
            ranged_damage_taken_multiplier: 1.0,
            shield_block_value_multiplier: 1.0,
            fall_damage_multiplier: 1.0,
            water_breathing_multiplier: 1.0,
            honor_gain_max_positive_pct: 0,
            remove_transmog_cost: false,
            base_health_multiplier: 1.0,
            base_mana_multiplier: 1.0,
            environmental_damage_taken_multiplier: 1.0,
            bonus_armor_multiplier: 1.0,
            movement_force_magnitude_multiplier: 1.0,
            reflect_spells_pct: 0,
            max_health_pct2_multiplier: 1.0,
            deflect_spells_pct: 0,
            open_stable: false,
            fake_inebriate_pct: 0,
            mastery_pct: 0,
            battle_pet_xp_multiplier: 1.0,
            charge_recovery_affected_by_haste: false,
            track_stealthed: false,
            allow_talent_swapping: false,
            force_breath_bar: false,
            spirit_of_redemption: false,
            phase_always_visible: false,
            healing_taken_pct_pos_max: 0,
            healing_taken_pct_neg_max: 0,
            ranged_attack_power_attacker_bonus: 0,
            melee_attack_power_attacker_bonus: 0,
            normal_movement_speed_max_positive: 0,
            hot_taken_pct_pos_max: 0,
            hot_taken_pct_neg_max: 0,
            minimum_speed_pct_max_positive: 0,
            minimum_speed_rate_max_positive: 0,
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
            // Batch 12 (P2.74) + Batch 14 (P2.80): `34`, `230`, and `250` all share
            // `AuraEffect::HandleAuraModIncreaseHealth` (`SpellAuraEffects.cpp:3875-3890`).
            aura_types::SPELL_AURA_MOD_INCREASE_HEALTH
            | aura_types::SPELL_AURA_MOD_MAX_HEALTH
            | aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_2 => {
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
            // Batch 14 (P2.80): MiscValue-free active C++ 3.4.3 bool & flat-additive auras
            // (`230` & `250` are merged above into `HandleAuraModIncreaseHealth`).
            aura_types::SPELL_AURA_UNTRACKABLE => self.untrackable = true,
            aura_types::SPELL_AURA_REMOVE_BARBER_SHOP_COST => self.remove_barber_shop_cost = true,
            aura_types::SPELL_AURA_CAN_TURN_WHILE_FALLING => self.can_turn_while_falling = true,
            aura_types::SPELL_AURA_IGNORE_MOVEMENT_FORCES => self.ignore_movement_forces = true,
            aura_types::SPELL_AURA_MOD_BONUS_ARMOR => {
                self.bonus_armor_flat_bonus = self.bonus_armor_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT => {
                self.prevent_durability_loss_from_combat = true;
            }
            // Batch 15 (P2.82): MiscValue-free active C++ 3.4.3 flag/bool and exact multiplicative auras.
            aura_types::SPELL_AURA_MOD_NO_ACTIONS => self.unit_flags2 |= UnitFlags2::NO_ACTIONS,
            aura_types::SPELL_AURA_ALLOW_USING_GAMEOBJECTS_WHILE_MOUNTED => {
                self.allow_using_gameobjects_while_mounted = true;
            }
            aura_types::SPELL_AURA_DISABLE_INERTIA => self.disable_inertia = true,
            aura_types::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS => {
                self.ignore_spell_creature_type_requirements = true;
            }
            aura_types::SPELL_AURA_ALLOW_MOUNT_IN_COMBAT => self.allow_mount_in_combat = true,
            aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.ranged_damage_taken_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.shield_block_value_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MODIFY_FALL_DAMAGE_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.fall_damage_multiplier, base_points);
            }
            // Batch 16 (P2.85): MiscValue-free active C++ 3.4.3 multiplier, max-positive, and bool auras.
            aura_types::SPELL_AURA_MOD_WATER_BREATHING => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.water_breathing_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MOD_HONOR_GAIN_PCT => {
                self.honor_gain_max_positive_pct =
                    self.honor_gain_max_positive_pct.max(base_points);
            }
            aura_types::SPELL_AURA_REMOVE_TRANSMOG_COST => self.remove_transmog_cost = true,
            aura_types::SPELL_AURA_MOD_BASE_HEALTH_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.base_health_multiplier, base_points);
            }
            aura_types::SPELL_AURA_MOD_BASE_MANA_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.base_mana_multiplier, base_points);
            }
            aura_types::SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.environmental_damage_taken_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MOD_BONUS_ARMOR_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.bonus_armor_multiplier, base_points);
            }
            aura_types::SPELL_AURA_MOD_MOVEMENT_FORCE_MAGNITUDE => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.movement_force_magnitude_multiplier,
                    base_points,
                );
            }
            // Batch 17 (P2.88): MiscValue-free active C++ 3.4.3 auras.
            aura_types::SPELL_AURA_REFLECT_SPELLS => {
                self.reflect_spells_pct = self.reflect_spells_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2 => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.max_health_pct2_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_DEFLECT_SPELLS => {
                self.deflect_spells_pct = self.deflect_spells_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_OPEN_STABLE => self.open_stable = true,
            aura_types::SPELL_AURA_MOD_FAKE_INEBRIATE => {
                self.fake_inebriate_pct = self.fake_inebriate_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MASTERY => {
                self.mastery_pct = self.mastery_pct.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BATTLE_PET_XP_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.battle_pet_xp_multiplier, base_points);
            }
            aura_types::SPELL_AURA_CHARGE_RECOVERY_AFFECTED_BY_HASTE => {
                self.charge_recovery_affected_by_haste = true;
            }
            // Batch 18 (P2.91): MiscValue-free active C++ 3.4.3 auras.
            aura_types::SPELL_AURA_TRACK_STEALTHED => self.track_stealthed = true,
            aura_types::SPELL_AURA_ALLOW_TALENT_SWAPPING => self.allow_talent_swapping = true,
            aura_types::SPELL_AURA_FORCE_BREATH_BAR => self.force_breath_bar = true,
            aura_types::SPELL_AURA_SPIRIT_OF_REDEMPTION => self.spirit_of_redemption = true,
            aura_types::SPELL_AURA_FORCE_MOVE_FORWARD => {
                self.unit_flags2 |= UnitFlags2::FORCE_MOVEMENT;
            }
            // C++ `Player.cpp:25558-25559`: additive `GetTotalAuraModifier` into melee haste pct.
            aura_types::SPELL_AURA_MOD_MELEE_HASTE_2
            | aura_types::SPELL_AURA_MOD_MELEE_HASTE_3 => {
                self.melee_haste_pct_bonus = self.melee_haste_pct_bonus.saturating_add(base_points);
            }
            // Records active aura presence (`Player.cpp:2072` `HasAuraType(SPELL_AURA_PHASE_ALWAYS_VISIBLE)`).
            aura_types::SPELL_AURA_PHASE_ALWAYS_VISIBLE => self.phase_always_visible = true,
            // Batch 19 (P2.94): MiscValue-free active C++ 3.4.3 auras.
            // `Unit::SpellHealingBonusTaken` (`Unit.cpp:7234-7240`): max positive + max negative.
            aura_types::SPELL_AURA_MOD_HEALING_PCT => {
                self.healing_taken_pct_pos_max = self.healing_taken_pct_pos_max.max(base_points);
                self.healing_taken_pct_neg_max = self.healing_taken_pct_neg_max.min(base_points);
            }
            // `Unit.cpp:7579, 7586`: victim-side additive `GetTotalAuraModifier`.
            aura_types::SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS => {
                self.ranged_attack_power_attacker_bonus = self
                    .ranged_attack_power_attacker_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS => {
                self.melee_attack_power_attacker_bonus = self
                    .melee_attack_power_attacker_bonus
                    .saturating_add(base_points);
            }
            // `Unit.cpp:8382`: `GetMaxPositiveAuraModifier`.
            aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED => {
                self.normal_movement_speed_max_positive =
                    self.normal_movement_speed_max_positive.max(base_points);
            }
            // `Unit::SpellHealingBonusTaken` (`Unit.cpp:7254-7260`): max positive + max negative.
            aura_types::SPELL_AURA_MOD_HOT_PCT => {
                self.hot_taken_pct_pos_max = self.hot_taken_pct_pos_max.max(base_points);
                self.hot_taken_pct_neg_max = self.hot_taken_pct_neg_max.min(base_points);
            }
            // `Unit.cpp:8436`: `GetMaxPositiveAuraModifier`.
            aura_types::SPELL_AURA_MOD_MINIMUM_SPEED => {
                self.minimum_speed_pct_max_positive =
                    self.minimum_speed_pct_max_positive.max(base_points);
            }
            // `SpellAuraEffects.cpp:413, 4317-4328`: shares `HandleModMeleeRangedSpeedPct` with `192`.
            aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE_2 => {
                self.melee_ranged_haste_pct_bonus =
                    self.melee_ranged_haste_pct_bonus.saturating_add(base_points);
            }
            // `Unit.cpp:8400`: `GetMaxPositiveAuraModifier`.
            aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE => {
                self.minimum_speed_rate_max_positive =
                    self.minimum_speed_rate_max_positive.max(base_points);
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
    /// Live cast power checks/debits use [`super::adjust_spell_power_costs_for_player_auras_like_cpp`],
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

pub(super) fn resolve_spell_effects_for_wotlk_aura<'a>(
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

#[cfg(test)]
#[path = "../../unit_tests/aura_session/wotlk_aura_effects.rs"]
mod tests;
