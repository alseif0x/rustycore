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

use wow_constants::{
    ServerOpcodes, UnitFlags, UnitFlags2, UnitFlags3, UnitPvpFlags, movement::MovementFlag,
};
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_packet::packets::movement::MoveSetFlag;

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
            _ => {}
        }
    }

    /// Compute the aggregated summary across the active visible auras of the canonical player.
    #[must_use]
    pub fn compute_for_player_host_like_cpp<H: SpellExecutionHostLikeCpp>(
        host: &H,
    ) -> Option<Self> {
        let hub = host.hub_ref();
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
                    if aura.effect_mask & (1u32 << eff.effect_index) == 0 {
                        continue;
                    }
                    acc.observe_effect_like_cpp(eff.effect_aura, eff.effect_base_points);
                }
            }
        }
        Some(acc)
    }

    /// Apply `SPELL_AURA_MOD_XP_PCT` to `base_xp` (`Unit::GetTotalAuraModifier`, `AddPct`).
    #[must_use]
    pub fn effective_xp_gain_like_cpp(&self, base_xp: u32) -> u32 {
        let factor = (100_i64 + i64::from(self.xp_gain_pct_bonus)).max(0);
        let scaled = (u128::from(base_xp) * (factor as u128)) / 100;
        u32::try_from(scaled).unwrap_or(u32::MAX)
    }

    /// Apply flat then percentage power-cost modifiers (`Spell::CalcPowerCost`), clamped `>= 0`.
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

    /// Apply flat then percentage melee-damage-taken modifiers, clamped `>= 0`.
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
mod tests {
    use super::*;

    #[test]
    fn wotlk_aura_summary_maps_movement_combat_and_scale_effects_like_cpp() {
        let mut s = WotlkAuraEffectSummaryLikeCpp::default();
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_WATER_WALK, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_FEATHER_FALL, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_HOVER, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM_OFFHAND, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM_RANGED, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_FEIGN_DEATH, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_UNATTACKABLE, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_ARENA_PREPARATION, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_SET_FFA_PVP, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_CLONE_CASTER, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SCALE, 50);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SCALE_2, -20);

        assert!(s.water_walk && s.feather_fall && s.hover && s.ffa_pvp);
        assert!(s.unit_flags.contains(UnitFlags::DISARMED));
        assert!(s.unit_flags.contains(UnitFlags::NON_ATTACKABLE_2));
        assert!(s.unit_flags.contains(UnitFlags::PREPARATION));
        assert!(s.unit_flags.contains(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT));
        assert!(s.unit_flags2.contains(UnitFlags2::FEIGN_DEATH));
        assert!(s.unit_flags2.contains(UnitFlags2::MIRROR_IMAGE));
        assert!(s.unit_flags2.contains(UnitFlags2::DISARM_OFFHAND));
        assert!(s.unit_flags2.contains(UnitFlags2::DISARM_RANGED));
        assert!(s.unit_flags3.contains(UnitFlags3::FAKE_DEAD));
        assert!(s.has_scale_aura);
        assert!((s.scale_multiplier - 1.2).abs() < 1e-5);

        // Batch 3 WotLK auras: stealth, invisibility, water breathing, prevents fleeing, stat/regen pcts.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INVISIBILITY, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_WATER_BREATHING, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENTS_FLEEING, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE_PCT, 15);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_REGEN_PERCENT, 25);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, 20);
        assert!(s.stealthed && s.invisible && s.water_breathing && s.prevents_fleeing);
        assert_eq!(s.resistance_pct_bonus, 15);
        assert_eq!(s.power_regen_pct_bonus, 25);
        assert_eq!(s.max_power_pct_bonus, 10);
        assert_eq!(s.max_health_pct_bonus, 20);

        // Batch 4 WotLK combat stat auras: parry/dodge/block/crit/hit/AP/offhand dmg.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_PARRY_PERCENT, 5);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DODGE_PERCENT, 4);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BLOCK_PERCENT, 8);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_WEAPON_CRIT_PERCENT, 3);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_HIT_CHANCE, 6);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_CRIT_CHANCE, 7);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACK_POWER, 550);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT, 50);
        assert_eq!(s.parry_pct_bonus, 5);
        assert_eq!(s.dodge_pct_bonus, 4);
        assert_eq!(s.block_pct_bonus, 8);
        assert_eq!(s.weapon_crit_pct_bonus, 3);
        assert_eq!(s.spell_hit_pct_bonus, 6);
        assert_eq!(s.spell_crit_pct_bonus, 7);
        assert_eq!(s.attack_power_bonus, 550);
        assert_eq!(s.offhand_damage_pct_bonus, 50);

        // Batch 5 WotLK combat/healing/haste auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE, 12);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALTH_REGEN_PERCENT, 30);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER, 300);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALING_DONE, 220);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALING_DONE_PERCENT, 15);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_HASTE, 20);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_HASTE, 18);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACK_POWER_PCT, 10);
        assert_eq!(s.damage_done_pct_bonus, 12);
        assert_eq!(s.health_regen_pct_bonus, 30);
        assert_eq!(s.ranged_attack_power_bonus, 300);
        assert_eq!(s.healing_done_bonus, 220);
        assert_eq!(s.healing_done_pct_bonus, 15);
        assert_eq!(s.melee_haste_pct_bonus, 20);
        assert_eq!(s.ranged_haste_pct_bonus, 18);
        assert_eq!(s.attack_power_pct_bonus, 10);

        // Batch 6 WotLK combat/mitigation/regen auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKSPEED, 15);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE, 130);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STAT, 45);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HIT_CHANCE, 3);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_PERCENT_STAT, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REGEN, 50);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_REGEN, 90);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REGEN_DURING_COMBAT, 50);
        assert_eq!(s.attack_speed_pct_bonus, 15);
        assert_eq!(s.resistance_flat_bonus, 130);
        assert_eq!(s.stat_flat_bonus, 45);
        assert_eq!(s.melee_hit_pct_bonus, 3);
        assert_eq!(s.stat_pct_bonus, 10);
        assert_eq!(s.health_regen_flat_bonus, 50);
        assert_eq!(s.power_regen_flat_bonus, 90);
        assert_eq!(s.combat_regen_pct_bonus, 50);

        // Batch 7 WotLK haste/crit/resistance/mana-regen auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK, 20);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_RESISTANCE, 240);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TARGET_RESISTANCE, -35);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT, 15);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_RESISTANCE_PCT, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS, 50);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE, 12);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_HASTE_SPELLS, 5);
        assert_eq!(s.casting_speed_pct_bonus, 20);
        assert_eq!(s.base_resistance_flat_bonus, 240);
        assert_eq!(s.target_resistance_mod, -35);
        assert_eq!(s.mana_regen_interrupt_pct, 15);
        assert_eq!(s.base_resistance_pct_bonus, 10);
        assert_eq!(s.crit_damage_pct_bonus, 50);
        assert_eq!(s.melee_ranged_haste_pct_bonus, 12);
        assert_eq!(s.spell_haste_pct_bonus, 5);

        // Batch 8 WotLK threat/damage/cost/stat-pct/reputation auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_THREAT, 45);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DAMAGE_DONE, 120);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT, 75);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT, -10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL, -25);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REPUTATION_GAIN, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT, 15);
        assert_eq!(s.threat_pct_bonus, 45);
        assert_eq!(s.damage_done_flat_bonus, 120);
        assert_eq!(s.crit_healing_flat_bonus, 75);
        assert_eq!(s.power_cost_pct_mod, -10);
        assert_eq!(s.power_cost_flat_mod, -25);
        assert_eq!(s.total_stat_pct_bonus, 10);
        assert_eq!(s.reputation_gain_pct_bonus, 10);
        assert_eq!(s.ranged_attack_power_pct_bonus, 15);

        // Batch 9 WotLK mitigation/pushback/combat-regen/stat-conversion/xp auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MECHANIC_RESISTANCE, 30);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN, -40);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT, -10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_REDUCE_PUSHBACK, 70);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT, 35);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT, 12);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT, 18);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_XP_PCT, 10);
        assert_eq!(s.mechanic_resistance_pct_bonus, 30);
        assert_eq!(s.melee_damage_taken_flat_mod, -40);
        assert_eq!(s.melee_damage_taken_pct_mod, -10);
        assert_eq!(s.pushback_reduction_pct, 70);
        assert_eq!(s.health_regen_in_combat_flat_bonus, 35);
        assert_eq!(s.spell_damage_of_stat_pct_bonus, 12);
        assert_eq!(s.spell_healing_of_stat_pct_bonus, 18);
        assert_eq!(s.xp_gain_pct_bonus, 10);

        // Batch 10 WotLK stealth-detect/stat-resist/attacker-hit-crit/expertise/durability/crit auras.
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH_DETECT, 15);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT, 25);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE, -3);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE, -6);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_REGEN_FROM_STAT, 20);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_EXPERTISE, 10);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS, 0);
        s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRIT_PCT, 5);
        assert_eq!(s.stealth_detect_bonus, 15);
        assert_eq!(s.resistance_of_stat_pct_bonus, 25);
        assert_eq!(s.attacker_melee_hit_pct_mod, -3);
        assert_eq!(s.attacker_melee_crit_pct_mod, -6);
        assert_eq!(s.mana_regen_from_stat_pct_bonus, 20);
        assert_eq!(s.expertise_bonus, 10);
        assert!(s.prevent_durability_loss);
        assert_eq!(s.all_crit_pct_bonus, 5);

        // Derived consumer calculations (XP, power cost, pushback, melee damage taken).
        assert_eq!(s.effective_xp_gain_like_cpp(1_000), 1_100);
        // base 225 - 25 flat = 200; -10% = 180.
        assert_eq!(s.effective_power_cost_like_cpp(225), 180);
        assert_eq!(s.effective_power_cost_like_cpp(10), 0);
        // 500ms reduced by 70% = 150ms.
        assert_eq!(s.effective_pushback_ms_like_cpp(500), 150);
        // base 140 - 40 flat = 100; -10% = 90.
        assert_eq!(s.effective_melee_damage_taken_like_cpp(140), 90);
        assert_eq!(s.effective_melee_damage_taken_like_cpp(20), 0);
    }
}
