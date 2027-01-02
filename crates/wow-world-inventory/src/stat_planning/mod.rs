// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure projection of the existing Player-owned item accumulator and a
//! borrowed canonical Player stat view.

mod equipment;
mod projection;
mod spell_bonus;

use wow_world_core::session::state::hub_support::RepresentedPlayerGearStatsLikeCpp;
use wow_world_core::session::{
    PlayerStatCatalogs, PlayerStatComputation, PlayerStatComputationRequest, PlayerStatFacts,
};

/// Calculate the gear, `UpdateAllStats` projection, and derived combat snapshot
/// from one borrowed Player view and selected immutable catalogs.
pub fn plan_player_stats(
    facts: &PlayerStatFacts<'_>,
    catalogs: &PlayerStatCatalogs<'_>,
    request: &PlayerStatComputationRequest<'_>,
) -> Option<PlayerStatComputation> {
    let (race, class, level) = match request.projection_identity() {
        Some(identity) => identity,
        None => {
            let identity = (facts.race(), facts.class(), facts.level());
            if identity.0 == 0 || identity.1 == 0 || identity.2 == 0 {
                return None;
            }
            identity
        }
    };

    let gear = request
        .gear_override()
        .cloned()
        .unwrap_or_else(|| gear_from_bonuses(facts.item_bonuses()));
    let effective_combat_ratings = facts
        .aura_view()
        .effective_combat_ratings_like_cpp(&gear.combat_ratings);
    let projection = projection::project(
        facts,
        catalogs,
        &gear,
        &effective_combat_ratings,
        race,
        class,
        level,
        request.damage_pct_operation(),
    )?;
    let effective = equipment::effective_stats(
        facts,
        catalogs,
        &gear,
        &effective_combat_ratings,
        projection,
        level,
    );
    Some(PlayerStatComputation {
        gear,
        projection,
        effective,
    })
}

pub(super) fn gear_from_bonuses(
    bonuses: &wow_entities::PlayerItemBonusStateLikeCpp,
) -> RepresentedPlayerGearStatsLikeCpp {
    let mut gear = RepresentedPlayerGearStatsLikeCpp::default();
    for (target, amount) in gear.stats.iter_mut().zip(bonuses.stats_base) {
        *target = target.saturating_add(amount);
    }
    gear.attack_power = gear.attack_power.saturating_add(bonuses.attack_power_total);
    gear.ranged_attack_power = gear
        .ranged_attack_power
        .saturating_add(bonuses.ranged_attack_power_total);
    gear.health = gear.health.saturating_add(bonuses.health_base);
    gear.mana = gear.mana.saturating_add(bonuses.mana_base);
    for (target, amount) in gear.combat_ratings.iter_mut().zip(bonuses.combat_ratings) {
        *target = target.saturating_add(amount);
    }
    gear.spell_power = gear.spell_power.saturating_add(bonuses.spell_power_bonus);
    gear.armor = gear
        .armor
        .saturating_add(bonuses.armor_base)
        .saturating_add(bonuses.armor_total)
        .saturating_add(bonuses.resistances_base[0]);
    for (target, amount) in gear.resistances.iter_mut().zip(bonuses.resistances_base) {
        *target = target.saturating_add(amount);
    }
    gear.mana_regen_bonus = bonuses.mana_regen_bonus;
    gear.health_regen_bonus = bonuses.health_regen_bonus;
    gear.spell_penetration_bonus = bonuses.spell_penetration_bonus;
    gear.shield_block_base_mod = bonuses.shield_block_base_mod;
    gear.shield_block_value = bonuses.shield_block_value;
    gear.weapon_damage = bonuses.weapon_damage;
    gear.base_attack_time = bonuses.base_attack_time;
    gear
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use wow_core::ObjectGuid;
    use wow_data::character_progression::{ChrClassesEntry, ChrClassesStore};
    use wow_data::spell::aura_types::{
        SPELL_AURA_MOD_BASE_RESISTANCE_PCT, SPELL_AURA_MOD_BONUS_ARMOR,
        SPELL_AURA_MOD_BONUS_ARMOR_PCT, SPELL_AURA_MOD_RATING, SPELL_AURA_MOD_RATING_PCT,
        SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT, SPELL_AURA_MOD_STAT, SPELL_AURA_MOD_STAT_BONUS_PCT,
    };
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    use wow_data::{
        CombatRatingsEntryLikeCpp, CombatRatingsGameTableLikeCpp, PlayerLevelStats,
        PlayerStatsStore, SpellEffectInfo, SpellInfo, SpellStore, StatsLimitsLikeCpp,
    };
    use wow_entities::{AuraApplicationLikeCpp, Player, RepresentedAuraEffectAmountLikeCpp};
    use wow_world_core::session::PlayerStatAuraCatalogs;

    #[test]
    fn plan_player_stats_applies_rating_auras_and_mod_bonus_armor_like_cpp() {
        let mut player = Player::new(Some(1), false);
        let guid = ObjectGuid::create_player(1, 115_001);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(1);

        let mk_spell = |spell_id: i32, aura_type: i32, misc1: i32, bp: i32| SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_APPLY_AURA,
            effect_base_points: bp,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(aura_type),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA,
                effect_aura: aura_type,
                effect_misc_value_1: misc1,
                effect_base_points: bp,
                ..Default::default()
            }],
        };
        let mk_aura = |slot: u8, spell_id: i32, bp: i32| AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: guid,
            slot,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: bp,
            represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
                effect_index: 0,
                amount: bp,
            }],
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        };

        let mut spells = SpellStore::new();
        // +50 flat Hit Melee (CR 5), +20% Hit Melee (CR 5).
        spells.insert(701, mk_spell(701, SPELL_AURA_MOD_RATING, 1 << 5, 50));
        spells.insert(702, mk_spell(702, SPELL_AURA_MOD_RATING_PCT, 1 << 5, 20));
        // +200 MOD_BONUS_ARMOR (BASE_VALUE), +50% BASE_RESISTANCE_PCT (normal school 1), +10% BONUS_ARMOR_PCT.
        spells.insert(703, mk_spell(703, SPELL_AURA_MOD_BONUS_ARMOR, 0, 200));
        spells.insert(
            704,
            mk_spell(704, SPELL_AURA_MOD_BASE_RESISTANCE_PCT, 1, 50),
        );
        spells.insert(705, mk_spell(705, SPELL_AURA_MOD_BONUS_ARMOR_PCT, 0, 10));
        // +20% MOD_STAT_BONUS_PCT on Strength (misc=0), invalid misc=9 ignored, +25 MOD_STAT on Strength, -5 MOD_STAT all (-1).
        spells.insert(706, mk_spell(706, SPELL_AURA_MOD_STAT_BONUS_PCT, 0, 20));
        spells.insert(707, mk_spell(707, SPELL_AURA_MOD_STAT_BONUS_PCT, 9, 500));
        spells.insert(708, mk_spell(708, SPELL_AURA_MOD_STAT, 0, 25));
        spells.insert(709, mk_spell(709, SPELL_AURA_MOD_STAT, -1, -5));
        // +30% and +10% multiplicative SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT (150) -> 1.43x.
        spells.insert(
            710,
            mk_spell(710, SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT, 0, 30),
        );
        spells.insert(
            711,
            mk_spell(711, SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT, 0, 10),
        );

        player.insert_player_visible_aura_like_cpp(mk_aura(0, 701, 50));
        player.insert_player_visible_aura_like_cpp(mk_aura(1, 702, 20));
        player.insert_player_visible_aura_like_cpp(mk_aura(2, 703, 200));
        player.insert_player_visible_aura_like_cpp(mk_aura(3, 704, 50));
        player.insert_player_visible_aura_like_cpp(mk_aura(4, 705, 10));
        player.insert_player_visible_aura_like_cpp(mk_aura(5, 706, 20));
        player.insert_player_visible_aura_like_cpp(mk_aura(6, 707, 500));
        player.insert_player_visible_aura_like_cpp(mk_aura(7, 708, 25));
        player.insert_player_visible_aura_like_cpp(mk_aura(8, 709, -5));
        player.insert_player_visible_aura_like_cpp(mk_aura(9, 710, 30));
        player.insert_player_visible_aura_like_cpp(mk_aura(10, 711, 10));

        let stats_store = PlayerStatsStore::from_entries([(
            (1, 1, 1),
            PlayerLevelStats {
                strength: 100,
                agility: 50,
                stamina: 100,
                intellect: 30,
                spirit: 30,
                base_mana: 0,
            },
        )]);
        let classes = ChrClassesStore::from_entries([ChrClassesEntry {
            id: 1,
            name: String::new(),
            filename: String::new(),
            name_male: String::new(),
            name_female: String::new(),
            pet_name_token: String::new(),
            create_screen_file_data_id: 0,
            select_screen_file_data_id: 0,
            icon_file_data_id: 0,
            low_res_screen_file_data_id: 0,
            flags: 0,
            starting_level: 1,
            armor_type_mask: 0,
            cinematic_sequence_id: 0,
            default_spec: 0,
            has_strength_attack_bonus: 1,
            primary_stat_priority: 0,
            display_power: 1,
            ranged_attack_power_per_agility: 1,
            attack_power_per_agility: 0,
            attack_power_per_strength: 2,
            spell_class_set: 0,
            roles_mask: 0,
            damage_bonus_stat: 0,
            has_relic_slot: 0,
        }]);
        let mut cr_cols = [1.0_f32; CombatRatingsGameTableLikeCpp::VALUE_COLUMN_COUNT];
        cr_cols[CombatRatingsEntryLikeCpp::HIT_MELEE] = 10.0; // 10 rating = 1% melee hit
        let cr_table =
            CombatRatingsGameTableLikeCpp::from_rows([CombatRatingsEntryLikeCpp::from_columns(
                cr_cols,
            )]);

        let races = wow_data::character_progression::ChrRacesStore::from_entries([]);
        let aura_catalogs =
            PlayerStatAuraCatalogs::new(&spells, None, Some(&races), None, None, None);
        let facts = PlayerStatFacts::from_player(&player, aura_catalogs).expect("facts");
        let catalogs = PlayerStatCatalogs::from_refs(
            Some(&stats_store),
            Some(&classes),
            Some(&cr_table),
            None,
            Some(aura_catalogs),
            None,
            None,
            None,
            None,
            None,
            StatsLimitsLikeCpp::default(),
        );
        let mut gear = RepresentedPlayerGearStatsLikeCpp::default();
        gear.stats[0] = 50; // Strength: 50 * 120% = 60 + create(100) + aura(25 - 5) = 180; pos_buff = 85, neg_buff = -5
        gear.combat_ratings[5] = 100; // (100 + 50) * 1.2 = 180 rating -> 18.0% hit (WotLK 0% base)
        gear.armor = 100; // BASE_VALUE = 100 + 200 = 300; * 1.5 = 450; + agi(50 - 5 = 45)*2 = 540; * 1.1 = 594.
        gear.shield_block_value = 200;
        gear.shield_block_base_mod = 50; // (200 + 50) * 1.3 * 1.1 = 357.5 -> 357.
        let req = PlayerStatComputationRequest::new(None, Some(&gear));
        let computed = plan_player_stats(&facts, &catalogs, &req).expect("computed stats");

        assert_eq!(computed.projection.stats[0], 180);
        assert_eq!(computed.projection.stat_pos_buff[0], 85);
        assert_eq!(computed.projection.stat_neg_buff[0], -5);
        assert_eq!(computed.projection.stats[1], 45);
        assert_eq!(computed.effective.combat_ratings[5], 180);
        assert!(
            (computed.effective.melee_hit_chance_pct - 18.0_f32).abs() < 1e-4,
            "got {}",
            computed.effective.melee_hit_chance_pct
        );
        // BASE_VALUE = (100 + 200) * 1.5 = 450; + agi(45)*2 = 540; * 1.1 = 594.
        assert_eq!(computed.projection.armor, 594);
        assert_eq!(computed.effective.armor, 594);
        assert_eq!(computed.effective.shield_block, 357);
    }

    #[test]
    fn offhand_weapon_damage_pct_matches_wotlk_multiplier_not_zero_or_2500_pct() {
        use wow_data::player::PlayerDamagePctOperation;
        use wow_data::spell::aura_types::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT;

        let mut player = Player::new(Some(1), false);
        let guid = ObjectGuid::create_player(1, 115_002);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);

        let mut spells = SpellStore::new();
        spells.insert(
            23_588,
            SpellInfo {
                spell_id: 23_588,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_APPLY_AURA,
                effect_base_points: 25,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT,
                    effect_misc_value_1: 0,
                    effect_base_points: 25,
                    ..Default::default()
                }],
            },
        );
        let stats_store = PlayerStatsStore::from_entries([(
            (1, 1, 80),
            PlayerLevelStats {
                strength: 174,
                agility: 113,
                stamina: 159,
                intellect: 36,
                spirit: 59,
                base_mana: 0,
            },
        )]);
        let classes = ChrClassesStore::from_entries([ChrClassesEntry {
            id: 1,
            name: String::new(),
            filename: String::new(),
            name_male: String::new(),
            name_female: String::new(),
            pet_name_token: String::new(),
            create_screen_file_data_id: 0,
            select_screen_file_data_id: 0,
            icon_file_data_id: 0,
            low_res_screen_file_data_id: 0,
            flags: 0,
            starting_level: 1,
            armor_type_mask: 0,
            cinematic_sequence_id: 0,
            default_spec: 0,
            has_strength_attack_bonus: 1,
            primary_stat_priority: 0,
            display_power: 1,
            ranged_attack_power_per_agility: 1,
            attack_power_per_agility: 0,
            attack_power_per_strength: 2,
            spell_class_set: 0,
            roles_mask: 0,
            damage_bonus_stat: 0,
            has_relic_slot: 0,
        }]);
        let races = wow_data::character_progression::ChrRacesStore::from_entries([]);
        let aura_catalogs =
            PlayerStatAuraCatalogs::new(&spells, None, Some(&races), None, None, None);
        let catalogs = PlayerStatCatalogs::from_refs(
            Some(&stats_store),
            Some(&classes),
            None,
            None,
            Some(aura_catalogs),
            None,
            None,
            None,
            None,
            None,
            StatsLimitsLikeCpp::default(),
        );
        let gear = RepresentedPlayerGearStatsLikeCpp::default();
        let req = PlayerStatComputationRequest::new(None, Some(&gear))
            .with_damage_pct_operation(PlayerDamagePctOperation::AllAttacks);

        // Without Dual Wield Specialization, off-hand factor is base 0.5 (not 0.0!).
        let facts_no_talent = PlayerStatFacts::from_player(&player, aura_catalogs).expect("facts");
        let no_talent = plan_player_stats(&facts_no_talent, &catalogs, &req).expect("stats");
        assert!((no_talent.effective.weapon_damage_pct[0] - 1.0).abs() < 1e-5);
        assert!((no_talent.effective.weapon_damage_pct[1] - 0.5).abs() < 1e-5);

        // With +25% Dual Wield Specialization, off-hand factor is 0.5 * 1.25 = 0.625 (not 12.5!).
        player.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id: 23_588,
            difficulty_id: 0,
            caster_guid: guid,
            slot: 0,
            duration_total: -1,
            duration_remaining: -1,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 25,
            represented_effect_amounts: vec![RepresentedAuraEffectAmountLikeCpp {
                effect_index: 0,
                amount: 25,
            }],
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        let facts_talent = PlayerStatFacts::from_player(&player, aura_catalogs).expect("facts");
        let with_talent = plan_player_stats(&facts_talent, &catalogs, &req).expect("stats");
        assert!((with_talent.effective.weapon_damage_pct[1] - 0.625).abs() < 1e-5);
    }
}
