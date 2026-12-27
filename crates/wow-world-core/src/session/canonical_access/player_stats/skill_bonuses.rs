// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure C++ `AuraEffect::HandleAuraModSkill` (`SpellAuraEffects.cpp:2544-2560`) and
//! `Player::ModifySkillBonus` (`Player.cpp:5570-5585`) skill bonus projection over
//! [`PlayerStatAuraView`].

use std::collections::{HashMap, HashSet};

use wow_data::SkillLineStore;
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_SKILL, SPELL_AURA_MOD_SKILL_2, SPELL_AURA_MOD_SKILL_TALENT,
};

use super::PlayerStatAuraView;

/// C++ `SKILL_DEFENSE` (`SharedDefines.h`): explicitly skipped by `HandleAuraModSkill`
/// (`SpellAuraEffects.cpp:2556-2557`).
const SKILL_DEFENSE_LIKE_CPP: u32 = 95;

fn accumulate_skill_bonus_recursive_like_cpp(
    target: &mut HashMap<u16, i16>,
    skill_id: u32,
    amount: i32,
    skill_lines: Option<&SkillLineStore>,
    visited: &mut HashSet<u32>,
) {
    if skill_id == 0 || !visited.insert(skill_id) {
        return;
    }
    if let Ok(skill_u16) = u16::try_from(skill_id) {
        let entry = target.entry(skill_u16).or_insert(0);
        let sum = i32::from(*entry).saturating_add(amount);
        *entry = sum.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    }
    if let Some(store) = skill_lines {
        for child_id in store.child_skill_line_ids_like_cpp(skill_id) {
            accumulate_skill_bonus_recursive_like_cpp(
                target,
                child_id,
                amount,
                Some(store),
                visited,
            );
        }
    }
}

impl PlayerStatAuraView<'_> {
    /// C++ `AuraEffect::HandleAuraModSkill` (`SpellAuraEffects.cpp:2544-2560`) +
    /// `Player::ModifySkillBonus` (`Player.cpp:5570-5585`):
    /// returns `(perm_bonuses, temp_bonuses)` keyed by `SkillLine.ID`, where:
    /// - `SPELL_AURA_MOD_SKILL_TALENT` (`98`) populates `perm_bonuses`;
    /// - `SPELL_AURA_MOD_SKILL` (`30`) and `SPELL_AURA_MOD_SKILL_2` (`400`) populate `temp_bonuses`;
    /// - `SKILL_DEFENSE` (`95`) is ignored verbatim;
    /// - bonuses propagate recursively to child skill lines when `skill_lines` is supplied.
    #[must_use]
    pub fn skill_aura_bonuses_like_cpp(
        &self,
        skill_lines: Option<&SkillLineStore>,
    ) -> (HashMap<u16, i16>, HashMap<u16, i16>) {
        let mut perm_bonuses = HashMap::new();
        let mut temp_bonuses = HashMap::new();
        for (aura_type, is_talent) in [
            (SPELL_AURA_MOD_SKILL_TALENT, true),
            (SPELL_AURA_MOD_SKILL, false),
            (SPELL_AURA_MOD_SKILL_2, false),
        ] {
            for (misc, amount) in self.effects_by_aura_type(aura_type) {
                if amount == 0 || misc <= 0 {
                    continue;
                }
                let skill_id = misc as u32;
                if skill_id == SKILL_DEFENSE_LIKE_CPP {
                    continue;
                }
                let dest = if is_talent {
                    &mut perm_bonuses
                } else {
                    &mut temp_bonuses
                };
                let mut visited = HashSet::new();
                accumulate_skill_bonus_recursive_like_cpp(
                    dest,
                    skill_id,
                    amount,
                    skill_lines,
                    &mut visited,
                );
            }
        }
        (perm_bonuses, temp_bonuses)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::time::Instant;

    use wow_core::ObjectGuid;
    use wow_data::character_progression::ChrRacesStore;
    use wow_data::spell::aura_types::{
        SPELL_AURA_MOD_SKILL, SPELL_AURA_MOD_SKILL_2, SPELL_AURA_MOD_SKILL_TALENT,
    };
    use wow_data::{
        SkillLineEntry, SkillLineStore, SpellChainStoreLikeCpp, SpellEffectInfo,
        SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellInfo, SpellStore,
    };
    use wow_entities::AuraApplicationLikeCpp;

    use crate::session::{PlayerStatAuraCatalogs, PlayerStatAuraView};

    fn mk_skill_aura_spell(spell_id: i32, aura_type: i32, skill_id: i32, amount: i32) -> SpellInfo {
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 6,
            effect_base_points: amount,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(aura_type),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: 6,
                effect_aura: aura_type,
                effect_base_points: amount,
                effect_misc_value_1: skill_id,
                ..Default::default()
            }],
        }
    }

    fn mk_app(spell_id: i32, slot: u8, amount: i32, misc: i32) -> AuraApplicationLikeCpp {
        AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: ObjectGuid::create_player(1, 1),
            slot,
            duration_total: -1,
            duration_remaining: -1,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: amount,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: Some(misc),
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        }
    }

    #[test]
    fn skill_aura_bonuses_split_perm_and_temp_skip_defense_and_propagate_to_children() {
        let mut spells = SpellStore::new();
        spells.insert(
            1001,
            mk_skill_aura_spell(1001, SPELL_AURA_MOD_SKILL_TALENT, 202, 15),
        );
        spells.insert(
            1002,
            mk_skill_aura_spell(1002, SPELL_AURA_MOD_SKILL, 202, 5),
        );
        spells.insert(
            1003,
            mk_skill_aura_spell(1003, SPELL_AURA_MOD_SKILL_2, 164, 10),
        );
        spells.insert(
            1004,
            mk_skill_aura_spell(1004, SPELL_AURA_MOD_SKILL_TALENT, 95, 25),
        );

        let mut auras = HashMap::new();
        auras.insert(0, mk_app(1001, 0, 15, 202));
        auras.insert(1, mk_app(1002, 1, 5, 202));
        auras.insert(2, mk_app(1003, 2, 10, 164));
        auras.insert(3, mk_app(1004, 3, 25, 95));

        let skill_lines = SkillLineStore::from_entries([
            SkillLineEntry {
                id: 202,
                display_name: "Engineering".into(),
                alternate_verb: String::new(),
                description: String::new(),
                horde_display_name: String::new(),
                override_source_info_display_name: String::new(),
                category_id: 11,
                flags: 0,
                can_link: 0,
                parent_skill_line_id: 0,
                parent_tier_index: 0,
                spell_icon_file_id: 0,
                spell_book_spell_id: 0,
            },
            SkillLineEntry {
                id: 2504,
                display_name: "Northrend Engineering".into(),
                alternate_verb: String::new(),
                description: String::new(),
                horde_display_name: String::new(),
                override_source_info_display_name: String::new(),
                category_id: 11,
                flags: 0,
                can_link: 0,
                parent_skill_line_id: 202,
                parent_tier_index: 5,
                spell_icon_file_id: 0,
                spell_book_spell_id: 0,
            },
        ]);

        let races = ChrRacesStore::from_entries([]);
        let groups = SpellGroupStoreLikeCpp::default();
        let chains = SpellChainStoreLikeCpp::default();
        let stack_rules = SpellGroupStackRuleStoreLikeCpp::default();
        let cats = PlayerStatAuraCatalogs::new(
            &spells,
            None,
            Some(&races),
            Some(&groups),
            Some(&chains),
            Some(&stack_rules),
        );
        let view = PlayerStatAuraView::new(&auras, cats).unwrap();
        let (perm, temp) = view.skill_aura_bonuses_like_cpp(Some(&skill_lines));

        assert_eq!(perm.get(&202), Some(&15));
        assert_eq!(perm.get(&2504), Some(&15));
        assert_eq!(perm.get(&95), None);
        assert_eq!(temp.get(&202), Some(&5));
        assert_eq!(temp.get(&2504), Some(&5));
        assert_eq!(temp.get(&164), Some(&10));
    }
}
