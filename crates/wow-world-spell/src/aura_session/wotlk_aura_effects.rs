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
use wow_world_core::session::HubRef;

use crate::SpellExecutionHostLikeCpp;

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
    pub versatility_pct_bonus: i32,
    pub rested_xp_consumption_pct_mod: i32,
    pub cooldown_flat_ms_mod: i32,
    pub speed_always_multiplier: f32,
    pub mounted_speed_always_multiplier: f32,
    pub mounted_flight_speed_always_multiplier: f32,
    pub vehicle_speed_always_multiplier: f32,
    pub flight_speed_pct_bonus: i32,
    pub increase_speed_max_positive_pct: i32,
    pub increase_mounted_speed_max_positive_pct: i32,
    pub decrease_speed_max_negative_pct: i32,
    pub increase_swim_speed_max_positive_pct: i32,
    pub speed_not_stack_max_positive_pct: i32,
    pub mounted_speed_not_stack_max_positive_pct: i32,
    pub increase_mounted_flight_speed_max_positive_pct: i32,
    pub flight_speed_not_stack_max_positive_pct: i32,
    pub vehicle_flight_speed_max_positive_pct: i32,
    pub vehicle_flight_speed_pct_bonus: i32,
    pub can_fly: bool,
    pub is_ghost_aura: bool,
    pub pacified: bool,
    pub silenced: bool,
    pub confused: bool,
    pub feared: bool,
    pub charmed: bool,
    pub taunted: bool,
    pub fixated: bool,
    pub stunned: bool,
    pub rooted: bool,
    pub disable_gravity_aura: bool,
    // Batch 24 (P2.109): active C++ 3.4.3 possess, stalked, threat, combat-speed, and AP/SP override auras.
    pub possessed: bool,
    pub possessed_pet: bool,
    pub aoe_charmed: bool,
    pub stalked: bool,
    pub total_threat_mod: i32,
    pub combat_speed_pct_mod: i32,
    pub override_spell_power_by_ap_pct: i32,
    pub override_attack_power_by_sp_pct: i32,
    // Batch 25 (P2.112): active MiscValue-free sight, teleport return, empathy, language, reagent, pet-spec, and cosmetic mount auras.
    pub bind_sight: bool,
    pub store_teleport_return_point: bool,
    pub empathy: bool,
    pub comprehend_language: bool,
    pub no_reagent_use: bool,
    pub override_pet_specs: bool,
    pub cosmetic_mounted: bool,
    pub alternative_default_language: bool,
    // Batch 26 (P2.115): active C++ invisibility-detect, effect/state immunity,
    // creature tracking, stealth-level, combat-rating, and faction-override auras.
    pub invisibility_detect_bonus: i32,
    pub has_effect_immunity: bool,
    pub has_state_immunity: bool,
    pub tracks_creatures: bool,
    pub stealth_level_bonus: i32,
    pub rating_flat_bonus: i32,
    pub overrides_faction: bool,
    pub rating_pct_multiplier: f32,
    // Batch 27 (P2.118): active C++ skill, stat-bonus-pct, armor-pct-from-stat,
    // mana-cost-pct, and mount-restriction / capability auras.
    pub skill_flat_bonus: i32,
    pub skill_talent_flat_bonus: i32,
    pub armor_pct_from_stat_bonus: i32,
    pub has_mount_restrictions: bool,
    pub mana_cost_pct_mod: i32,
    pub stat_bonus_pct_mod: i32,
    pub has_required_mount_capability_flags: bool,
    // Batch 28 (P2.121): active C++ force-reaction, amore detect, power-display override,
    // learn-spell, force-weather, zone-PvP override, and trigger-spell-on-expire auras.
    pub forces_reaction: bool,
    pub detects_amore: bool,
    pub overrides_power_display: bool,
    pub learns_spell_on_apply: bool,
    pub forces_weather: bool,
    pub overrides_zone_pvp_type: bool,
    pub triggers_spell_on_expire: bool,
    // Batch 29 (P2.124): active C++ channel-death-item, phase/phase-group, linked/linked-2,
    // override-spells, set-vehicle-id, and trigger-spell-on-power-pct auras.
    pub grants_channel_death_item: bool,
    pub modifies_phase: bool,
    pub has_linked_aura: bool,
    pub overrides_spells: bool,
    pub sets_vehicle_id: bool,
    pub triggers_spell_on_power_pct: bool,
    // Batch 30 (P2.127): final 9 active C++ `AuraEffect::Handle*` handlers (197/197 = 100%).
    pub enables_alt_power: bool,
    pub shows_confirmation_prompt: bool,
    pub creates_area_trigger: bool,
    pub triggers_spell_on_power_amount: bool,
    pub tracks_battleground_player_position: bool,
    pub links_summon: bool,
    pub triggers_spell_on_health_pct: bool,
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
            versatility_pct_bonus: 0,
            rested_xp_consumption_pct_mod: 0,
            cooldown_flat_ms_mod: 0,
            speed_always_multiplier: 1.0,
            mounted_speed_always_multiplier: 1.0,
            mounted_flight_speed_always_multiplier: 1.0,
            vehicle_speed_always_multiplier: 1.0,
            flight_speed_pct_bonus: 0,
            increase_speed_max_positive_pct: 0,
            increase_mounted_speed_max_positive_pct: 0,
            decrease_speed_max_negative_pct: 0,
            increase_swim_speed_max_positive_pct: 0,
            speed_not_stack_max_positive_pct: 0,
            mounted_speed_not_stack_max_positive_pct: 0,
            increase_mounted_flight_speed_max_positive_pct: 0,
            flight_speed_not_stack_max_positive_pct: 0,
            vehicle_flight_speed_max_positive_pct: 0,
            vehicle_flight_speed_pct_bonus: 0,
            can_fly: false,
            is_ghost_aura: false,
            pacified: false,
            silenced: false,
            confused: false,
            feared: false,
            charmed: false,
            taunted: false,
            fixated: false,
            stunned: false,
            rooted: false,
            disable_gravity_aura: false,
            possessed: false,
            possessed_pet: false,
            aoe_charmed: false,
            stalked: false,
            total_threat_mod: 0,
            combat_speed_pct_mod: 0,
            override_spell_power_by_ap_pct: 0,
            override_attack_power_by_sp_pct: 0,
            bind_sight: false,
            store_teleport_return_point: false,
            empathy: false,
            comprehend_language: false,
            no_reagent_use: false,
            override_pet_specs: false,
            cosmetic_mounted: false,
            alternative_default_language: false,
            invisibility_detect_bonus: 0,
            has_effect_immunity: false,
            has_state_immunity: false,
            tracks_creatures: false,
            stealth_level_bonus: 0,
            rating_flat_bonus: 0,
            overrides_faction: false,
            rating_pct_multiplier: 1.0,
            skill_flat_bonus: 0,
            skill_talent_flat_bonus: 0,
            armor_pct_from_stat_bonus: 0,
            has_mount_restrictions: false,
            mana_cost_pct_mod: 0,
            stat_bonus_pct_mod: 0,
            has_required_mount_capability_flags: false,
            forces_reaction: false,
            detects_amore: false,
            overrides_power_display: false,
            learns_spell_on_apply: false,
            forces_weather: false,
            overrides_zone_pvp_type: false,
            triggers_spell_on_expire: false,
            grants_channel_death_item: false,
            modifies_phase: false,
            has_linked_aura: false,
            overrides_spells: false,
            sets_vehicle_id: false,
            triggers_spell_on_power_pct: false,
            enables_alt_power: false,
            shows_confirmation_prompt: false,
            creates_area_trigger: false,
            triggers_spell_on_power_amount: false,
            tracks_battleground_player_position: false,
            links_summon: false,
            triggers_spell_on_health_pct: false,
            has_scale_aura: false,
            scale_multiplier: 1.0,
        }
    }
}

impl WotlkAuraEffectSummaryLikeCpp {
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
