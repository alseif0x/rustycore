// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Effect accumulation for [`WotlkAuraEffectSummaryLikeCpp`], split from
//! `wotlk_aura_effects.rs` (`L4` / `#48`).

use wow_constants::{UnitFlags, UnitFlags2, UnitFlags3};
use wow_data::spell::aura_types;

use super::wotlk_aura_effects::WotlkAuraEffectSummaryLikeCpp;

/// Sequential `f32` `AddPct` matching C++ `Unit::GetTotalAuraMultiplier` (`Unit.cpp:4845-4870`).
fn apply_aura_pct_multiplier_like_cpp(multiplier: &mut f32, pct: i32) {
    *multiplier = (*multiplier + *multiplier * (pct as f32 / 100.0_f32)).max(0.0_f32);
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
                self.target_resistance_mod = self.target_resistance_mod.saturating_add(base_points);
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
                self.crit_damage_pct_bonus = self.crit_damage_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE => {
                self.melee_ranged_haste_pct_bonus = self
                    .melee_ranged_haste_pct_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_HASTE_SPELLS => {
                self.spell_haste_pct_bonus = self.spell_haste_pct_bonus.saturating_add(base_points);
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
                self.ranged_attack_power_pct_bonus = self
                    .ranged_attack_power_pct_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_MECHANIC_RESISTANCE => {
                self.mechanic_resistance_pct_bonus = self
                    .mechanic_resistance_pct_bonus
                    .saturating_add(base_points);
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
                self.health_regen_in_combat_flat_bonus = self
                    .health_regen_in_combat_flat_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT => {
                self.spell_damage_of_stat_pct_bonus = self
                    .spell_damage_of_stat_pct_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT => {
                self.spell_healing_of_stat_pct_bonus = self
                    .spell_healing_of_stat_pct_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_XP_PCT => {
                self.xp_gain_pct_bonus = self.xp_gain_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_STEALTH_DETECT => {
                self.stealth_detect_bonus = self.stealth_detect_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT => {
                self.resistance_of_stat_pct_bonus = self
                    .resistance_of_stat_pct_bonus
                    .saturating_add(base_points);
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
                self.mana_regen_from_stat_pct_bonus = self
                    .mana_regen_from_stat_pct_bonus
                    .saturating_add(base_points);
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
                self.ranged_damage_taken_flat_mod = self
                    .ranged_damage_taken_flat_mod
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_SAFE_FALL => {
                self.safe_fall_bonus = self.safe_fall_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_AUTOATTACK_RANGE => {
                self.autoattack_range_mod = self.autoattack_range_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE => {
                self.attacker_ranged_hit_pct_mod =
                    self.attacker_ranged_hit_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT => {
                self.rage_from_damage_dealt_pct_bonus = self
                    .rage_from_damage_dealt_pct_bonus
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_BLOCK_CRIT_CHANCE => {
                self.block_crit_pct_bonus = self.block_crit_pct_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_IGNORE_HIT_DIRECTION => {
                self.ignore_hit_direction = true;
            }
            aura_types::SPELL_AURA_MOD_VENDOR_ITEMS_PRICES => {
                self.vendor_items_price_pct_mod =
                    self.vendor_items_price_pct_mod.saturating_add(base_points);
            }
            // Batch 14 (P2.80): MiscValue-free active C++ 3.4.3 bool & flat-additive auras
            // (`230` & `250` are merged above into `HandleAuraModIncreaseHealth`).
            aura_types::SPELL_AURA_UNTRACKABLE => self.untrackable = true,
            aura_types::SPELL_AURA_REMOVE_BARBER_SHOP_COST => self.remove_barber_shop_cost = true,
            aura_types::SPELL_AURA_CAN_TURN_WHILE_FALLING => self.can_turn_while_falling = true,
            aura_types::SPELL_AURA_IGNORE_MOVEMENT_FORCES => self.ignore_movement_forces = true,
            aura_types::SPELL_AURA_MOD_BONUS_ARMOR => {
                self.bonus_armor_flat_bonus =
                    self.bonus_armor_flat_bonus.saturating_add(base_points);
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
            aura_types::SPELL_AURA_MOD_MELEE_HASTE_2 | aura_types::SPELL_AURA_MOD_MELEE_HASTE_3 => {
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
                self.melee_ranged_haste_pct_bonus = self
                    .melee_ranged_haste_pct_bonus
                    .saturating_add(base_points);
            }
            // `Unit.cpp:8400`: `GetMaxPositiveAuraModifier`.
            aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE => {
                self.minimum_speed_rate_max_positive =
                    self.minimum_speed_rate_max_positive.max(base_points);
            }
            // Batch 20 (P2.97): MiscValue-free active C++ 3.4.3 auras.
            // `SpellAuraEffects.cpp:3804`: additive `GetTotalAuraModifier`.
            aura_types::SPELL_AURA_MOD_VERSATILITY => {
                self.versatility_pct_bonus = self.versatility_pct_bonus.saturating_add(base_points);
            }
            // `RestMgr.cpp:131`: additive `GetTotalAuraModifier`.
            aura_types::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION => {
                self.rested_xp_consumption_pct_mod = self
                    .rested_xp_consumption_pct_mod
                    .saturating_add(base_points);
            }
            // `SpellHistory.cpp:463`: additive `GetTotalAuraModifier` (ms, own non-category CDs).
            aura_types::SPELL_AURA_MOD_COOLDOWN => {
                self.cooldown_flat_ms_mod = self.cooldown_flat_ms_mod.saturating_add(base_points);
            }
            // `Unit.cpp:8320, 8314, 8348, 8335`: multiplicative `GetTotalAuraMultiplier`.
            aura_types::SPELL_AURA_MOD_SPEED_ALWAYS => {
                apply_aura_pct_multiplier_like_cpp(&mut self.speed_always_multiplier, base_points);
            }
            aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.mounted_speed_always_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.mounted_flight_speed_always_multiplier,
                    base_points,
                );
            }
            aura_types::SPELL_AURA_MOD_VEHICLE_SPEED_ALWAYS => {
                apply_aura_pct_multiplier_like_cpp(
                    &mut self.vehicle_speed_always_multiplier,
                    base_points,
                );
            }
            // `Unit.cpp:8351`: additive `GetTotalAuraModifier`.
            aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED => {
                self.flight_speed_pct_bonus =
                    self.flight_speed_pct_bonus.saturating_add(base_points);
            }
            // Batch 21 (P2.100): remaining MiscValue-free speed auras (`Unit.cpp:8313-8432`).
            aura_types::SPELL_AURA_MOD_INCREASE_SPEED => {
                self.increase_speed_max_positive_pct =
                    self.increase_speed_max_positive_pct.max(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED => {
                self.increase_mounted_speed_max_positive_pct = self
                    .increase_mounted_speed_max_positive_pct
                    .max(base_points);
            }
            aura_types::SPELL_AURA_MOD_DECREASE_SPEED => {
                self.decrease_speed_max_negative_pct =
                    self.decrease_speed_max_negative_pct.min(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED => {
                self.increase_swim_speed_max_positive_pct =
                    self.increase_swim_speed_max_positive_pct.max(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPEED_NOT_STACK => {
                self.speed_not_stack_max_positive_pct =
                    self.speed_not_stack_max_positive_pct.max(base_points);
            }
            aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK => {
                self.mounted_speed_not_stack_max_positive_pct = self
                    .mounted_speed_not_stack_max_positive_pct
                    .max(base_points);
            }
            aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED => {
                self.increase_mounted_flight_speed_max_positive_pct = self
                    .increase_mounted_flight_speed_max_positive_pct
                    .max(base_points);
            }
            aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK => {
                self.flight_speed_not_stack_max_positive_pct = self
                    .flight_speed_not_stack_max_positive_pct
                    .max(base_points);
            }
            // Batch 22 (P2.103): active MiscValue-free vehicle-flight, flight/ghost, and CC state auras.
            // `Unit.cpp:8334` uses max-positive for player-controlled vehicles; `Unit.cpp:8351` sums for non-mounted flight.
            aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED => {
                self.vehicle_flight_speed_max_positive_pct =
                    self.vehicle_flight_speed_max_positive_pct.max(base_points);
                self.vehicle_flight_speed_pct_bonus = self
                    .vehicle_flight_speed_pct_bonus
                    .saturating_add(base_points);
            }
            // `SpellMgr.cpp:754`, `SpellInfo.cpp:2183`: presence checks.
            aura_types::SPELL_AURA_FLY => self.can_fly = true,
            aura_types::SPELL_AURA_GHOST => self.is_ghost_aura = true,
            // `SpellAuraEffects.cpp:2367-2435`, `Unit.cpp:10825-10835`: summary booleans
            // (live `UNIT_FLAG_{PACIFIED,SILENCED}` remain owned by the CC/aura subsystem).
            aura_types::SPELL_AURA_MOD_PACIFY => self.pacified = true,
            aura_types::SPELL_AURA_MOD_SILENCE => self.silenced = true,
            aura_types::SPELL_AURA_MOD_PACIFY_SILENCE => {
                self.pacified = true;
                self.silenced = true;
            }
            aura_types::SPELL_AURA_MOD_CONFUSE => self.confused = true,
            aura_types::SPELL_AURA_MOD_FEAR => self.feared = true,
            // Batch 23 (P2.106): remaining active MiscValue-free CC and threat-control auras
            // (live `UNIT_STATE_*`, gravity, and threat lists remain owned by their subsystems).
            aura_types::SPELL_AURA_MOD_CHARM => self.charmed = true,
            aura_types::SPELL_AURA_MOD_TAUNT => self.taunted = true,
            aura_types::SPELL_AURA_MOD_FIXATE => self.fixated = true,
            aura_types::SPELL_AURA_MOD_STUN => self.stunned = true,
            aura_types::SPELL_AURA_MOD_ROOT | aura_types::SPELL_AURA_MOD_ROOT_2 => {
                self.rooted = true;
            }
            aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY => {
                self.rooted = true;
                self.disable_gravity_aura = true;
            }
            aura_types::SPELL_AURA_MOD_STUN_DISABLE_GRAVITY => {
                self.stunned = true;
                self.disable_gravity_aura = true;
            }
            // Batch 24 (P2.109): active MiscValue-free possess, stalked, threat, combat-speed,
            // and AP/SP override auras (`SpellAuraEffects.cpp:2500, 2839, 3010, 3032, 3090, 3770, 3783, 4330`).
            aura_types::SPELL_AURA_MOD_POSSESS => self.possessed = true,
            aura_types::SPELL_AURA_MOD_POSSESS_PET => self.possessed_pet = true,
            aura_types::SPELL_AURA_AOE_CHARM => {
                self.charmed = true;
                self.aoe_charmed = true;
            }
            aura_types::SPELL_AURA_MOD_STALKED => self.stalked = true,
            aura_types::SPELL_AURA_MOD_TOTAL_THREAT => {
                self.total_threat_mod = self.total_threat_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SPEED_SLOW_ALL => {
                self.combat_speed_pct_mod = self.combat_speed_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT => {
                self.override_spell_power_by_ap_pct = self
                    .override_spell_power_by_ap_pct
                    .saturating_add(base_points);
            }
            aura_types::SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT => {
                self.override_attack_power_by_sp_pct = self
                    .override_attack_power_by_sp_pct
                    .saturating_add(base_points);
            }
            // Batch 25 (P2.112): active MiscValue-free sight, teleport return, empathy,
            // language, reagent, pet-spec, and cosmetic mount auras
            // (`SpellAuraEffects.cpp:2491, 2599, 5297, 5421, 6341, 6358, 6812, 6951`).
            aura_types::SPELL_AURA_BIND_SIGHT => self.bind_sight = true,
            aura_types::SPELL_AURA_STORE_TELEPORT_RETURN_POINT => {
                self.store_teleport_return_point = true;
            }
            aura_types::SPELL_AURA_EMPATHY => self.empathy = true,
            aura_types::SPELL_AURA_COMPREHEND_LANGUAGE => {
                self.comprehend_language = true;
                self.unit_flags2.insert(UnitFlags2::COMPREHEND_LANG);
            }
            aura_types::SPELL_AURA_NO_REAGENT_USE => self.no_reagent_use = true,
            aura_types::SPELL_AURA_OVERRIDE_PET_SPECS => self.override_pet_specs = true,
            aura_types::SPELL_AURA_COSMETIC_MOUNTED => self.cosmetic_mounted = true,
            aura_types::SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE => {
                self.alternative_default_language = true;
                self.unit_flags3
                    .insert(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE);
            }
            // Batch 26 (P2.115): active C++ invisibility-detect, effect/state immunity,
            // creature tracking, stealth-level, combat-rating, and faction-override auras
            // (`SpellAuraEffects.cpp:2784, 3440, 3452, 3530, 3668, 3696, 5201, 5672`).
            aura_types::SPELL_AURA_MOD_INVISIBILITY_DETECT => {
                self.invisibility_detect_bonus =
                    self.invisibility_detect_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_EFFECT_IMMUNITY => self.has_effect_immunity = true,
            aura_types::SPELL_AURA_STATE_IMMUNITY => self.has_state_immunity = true,
            aura_types::SPELL_AURA_TRACK_CREATURES => self.tracks_creatures = true,
            aura_types::SPELL_AURA_MOD_STEALTH_LEVEL => {
                self.stealth_level_bonus = self.stealth_level_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_RATING => {
                self.rating_flat_bonus = self.rating_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_FACTION => self.overrides_faction = true,
            aura_types::SPELL_AURA_MOD_RATING_PCT => {
                apply_aura_pct_multiplier_like_cpp(&mut self.rating_pct_multiplier, base_points);
            }
            // Batch 27 (P2.118): active C++ skill, stat-bonus-pct, armor-pct-from-stat,
            // mana-cost-pct, and mount-restriction / capability auras
            // (`SpellAuraEffects.cpp:2544, 3714, 3743, 4021, 5690, 7252`).
            aura_types::SPELL_AURA_MOD_SKILL | aura_types::SPELL_AURA_MOD_SKILL_2 => {
                self.skill_flat_bonus = self.skill_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_SKILL_TALENT => {
                self.skill_talent_flat_bonus =
                    self.skill_talent_flat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_ARMOR_PCT_FROM_STAT => {
                self.armor_pct_from_stat_bonus =
                    self.armor_pct_from_stat_bonus.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOUNT_RESTRICTIONS => self.has_mount_restrictions = true,
            aura_types::SPELL_AURA_MOD_MANA_COST_PCT => {
                self.mana_cost_pct_mod = self.mana_cost_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_STAT_BONUS_PCT => {
                self.stat_bonus_pct_mod = self.stat_bonus_pct_mod.saturating_add(base_points);
            }
            aura_types::SPELL_AURA_MOD_REQUIRED_MOUNT_CAPABILITY_FLAGS => {
                self.has_required_mount_capability_flags = true;
            }
            // Batch 28 (P2.121): active C++ force-reaction, amore detect, power-display
            // override, spell-learning, force-weather, zone-PvP override, and expire-trigger
            // auras (`SpellAuraEffects.cpp:210, 241, 250, 266, 402, 473, 502, 566`).
            aura_types::SPELL_AURA_FORCE_REACTION => self.forces_reaction = true,
            aura_types::SPELL_AURA_DETECT_AMORE => self.detects_amore = true,
            aura_types::SPELL_AURA_MOD_POWER_DISPLAY
            | aura_types::SPELL_AURA_MOD_OVERRIDE_POWER_DISPLAY => {
                self.overrides_power_display = true;
            }
            aura_types::SPELL_AURA_LEARN_SPELL => self.learns_spell_on_apply = true,
            aura_types::SPELL_AURA_FORCE_WEATHER => self.forces_weather = true,
            aura_types::SPELL_AURA_MOD_OVERRIDE_ZONE_PVP_TYPE => {
                self.overrides_zone_pvp_type = true;
            }
            aura_types::SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE => {
                self.triggers_spell_on_expire = true;
            }
            // Batch 29 (P2.124): active C++ channel-death-item, phase/phase-group, linked/linked-2,
            // override-spells, set-vehicle-id, and trigger-spell-on-power-pct auras
            // (`SpellAuraEffects.cpp:1744, 1757, 4933, 5114, 5152, 5281, 5311`).
            aura_types::SPELL_AURA_CHANNEL_DEATH_ITEM => {
                self.grants_channel_death_item = true;
            }
            aura_types::SPELL_AURA_PHASE | aura_types::SPELL_AURA_PHASE_GROUP => {
                self.modifies_phase = true;
            }
            aura_types::SPELL_AURA_LINKED | aura_types::SPELL_AURA_LINKED_2 => {
                self.has_linked_aura = true;
            }
            aura_types::SPELL_AURA_OVERRIDE_SPELLS => {
                self.overrides_spells = true;
            }
            aura_types::SPELL_AURA_SET_VEHICLE_ID => {
                self.sets_vehicle_id = true;
            }
            aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT => {
                self.triggers_spell_on_power_pct = true;
            }
            // Batch 30 (P2.127): final 9 active C++ `AuraEffect::Handle*` handlers
            // (`SpellAuraEffects.cpp:4129, 5180, 6024, 6057, 6125, 6144, 6228`).
            aura_types::SPELL_AURA_ENABLE_ALT_POWER => self.enables_alt_power = true,
            aura_types::SPELL_AURA_SHOW_CONFIRMATION_PROMPT
            | aura_types::SPELL_AURA_SHOW_CONFIRMATION_PROMPT_WITH_DIFFICULTY => {
                self.shows_confirmation_prompt = true;
            }
            aura_types::SPELL_AURA_AREA_TRIGGER => self.creates_area_trigger = true,
            aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT => {
                self.triggers_spell_on_power_amount = true;
            }
            aura_types::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION_FACTIONAL
            | aura_types::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION => {
                self.tracks_battleground_player_position = true;
            }
            aura_types::SPELL_AURA_LINKED_SUMMON => self.links_summon = true,
            aura_types::SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT => {
                self.triggers_spell_on_health_pct = true;
            }
            _ => {}
        }
    }
}
