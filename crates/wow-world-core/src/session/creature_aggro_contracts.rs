// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared creature aggro configuration and spell-runtime admission contracts.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::creature_ai_spell_difficulty_chain_like_cpp;

/// Outcome of evaluating C++ `SpellInfo::CheckShapeshift` (`SpellInfo.cpp:1921-1967`)
/// for a creature spell cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureSpellShapeshiftDecisionLikeCpp {
    Allowed,
    Rejected,
    Unrepresented,
}

/// Outcome of evaluating C++ `Spell::CheckCast` caster aura restrictions
/// (`Spell.cpp:5774-5788`) for a creature spell cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureSpellAuraRestrictionDecisionLikeCpp {
    Allowed,
    Rejected,
    Unrepresented,
}

/// Outcome of evaluating C++ `SpellInfo::CheckTargetCreatureType` and
/// `SpellTargetRestrictions::Targets` (`SpellInfo.cpp:2269-2275, 2416-2434`)
/// for a creature spell cast.
/// C++ `SpellCastTargetFlags` (`SpellDefines.h:274-303`) that the live
/// creature-spell runtime evaluates directly against a canonical living
/// hostile player target (`SpellInfo::CheckExplicitTarget`, `SpellInfo.cpp:2330-2364`;
/// `Spell::InitExplicitTargets`, `Spell.cpp:644-680`).
///
/// Covers `UNIT` (`0x2`), `UNIT_RAID` (`0x4`), `UNIT_PARTY` (`0x8`), `ITEM` (`0x10`),
/// `UNIT_ENEMY` (`0x80`), `UNIT_ALLY` (`0x100`), `CORPSE_ENEMY` (`0x200`),
/// `UNIT_DEAD` (`0x400`), `GAMEOBJECT` (`0x800`), `TRADE_ITEM` (`0x1000`),
/// `GAMEOBJECT_ITEM` (`0x4000`), `CORPSE_ALLY` (`0x8000`), `UNIT_MINIPET` (`0x10000`),
/// and `UNIT_PASSENGER` (`0x100000`). Location/string/glyph/extra-target wire flags
/// remain fail-closed (`Unrepresented`).
pub const CREATURE_SPELL_LIVE_EVALUABLE_TARGET_FLAGS_LIKE_CPP: u32 = 0x0000_0002
    | 0x0000_0004
    | 0x0000_0008
    | 0x0000_0010
    | 0x0000_0080
    | 0x0000_0100
    | 0x0000_0200
    | 0x0000_0400
    | 0x0000_0800
    | 0x0000_1000
    | 0x0000_4000
    | 0x0000_8000
    | 0x0001_0000
    | 0x0010_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureSpellTargetRestrictionDecisionLikeCpp {
    Allowed,
    Rejected,
    Unrepresented,
}

/// Outcome of evaluating C++ `SpellInfo::CheckLocation` (`RequiredAreasID`)
/// and `Spell::CheckCast` (`RequiresSpellFocus` / `FacingCasterFlags`)
/// (`SpellInfo.cpp:1970-1988`, `Spell.cpp:5928-5959`) for a creature spell cast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureSpellLocationRequirementDecisionLikeCpp {
    Allowed,
    Rejected,
    Unrepresented,
}
use wow_data::character_progression::ChrRacesStore;
use wow_data::progression_rewards::{FactionStore, FactionTemplateStore};
use wow_data::{
    ConditionEntriesByTypeStore, DifficultyStore, DisableMgrLikeCpp, MapStore,
    SpellAuraRestrictionsStore, SpellCategoryStore, SpellChainStoreLikeCpp,
    SpellCustomAttributeStoreLikeCpp, SpellDurationStore, SpellLinkedStoreLikeCpp,
    SpellLinkedTypeLikeCpp, SpellMiscStore, SpellRangeStore, SpellStore,
    SpellTargetRestrictionsStore,
};

pub const DEFAULT_VISIBILITY_BGARENAS_LIKE_CPP: f32 = 533.0;

/// Prove that one spell cannot enter any process-wide C++ runtime hook that
/// this bounded Rust spell path does not execute.
///
/// Every source is optional because both sessions and the global Creature
/// runtime can be constructed before startup authority is installed. Missing
/// or indeterminate authority must therefore reject the spell rather than
/// treating an empty runtime registry as proof that no DB hook exists.
#[allow(clippy::too_many_arguments)]
pub fn spell_has_no_unrepresented_runtime_hooks_from_authority_like_cpp(
    spell_id: u32,
    exact_spell_ids: Option<&BTreeSet<u32>>,
    all_rank_root_spell_ids: Option<&BTreeSet<u32>>,
    legacy_spell_ids: Option<&BTreeSet<u32>>,
    rejected_linked_trigger_spell_ids: Option<&BTreeSet<u32>>,
    chains: Option<&SpellChainStoreLikeCpp>,
    linked: Option<&SpellLinkedStoreLikeCpp>,
) -> bool {
    let (
        Some(exact_spell_ids),
        Some(all_rank_root_spell_ids),
        Some(legacy_spell_ids),
        Some(rejected_linked_trigger_spell_ids),
        Some(chains),
        Some(linked),
    ) = (
        exact_spell_ids,
        all_rank_root_spell_ids,
        legacy_spell_ids,
        rejected_linked_trigger_spell_ids,
        chains,
        linked,
    )
    else {
        return false;
    };
    if chains
        .indeterminate_diagnostics_for_spell_like_cpp(spell_id)
        .is_some()
    {
        return false;
    }
    let first_rank = chains.first_spell_in_chain_like_cpp(spell_id);
    if exact_spell_ids.contains(&spell_id)
        || all_rank_root_spell_ids.contains(&first_rank)
        || legacy_spell_ids.contains(&spell_id)
        || rejected_linked_trigger_spell_ids.contains(&spell_id)
    {
        return false;
    }

    [
        SpellLinkedTypeLikeCpp::Cast,
        SpellLinkedTypeLikeCpp::Hit,
        SpellLinkedTypeLikeCpp::Aura,
        SpellLinkedTypeLikeCpp::Remove,
    ]
    .into_iter()
    .all(|kind| linked.get_spell_linked_like_cpp(kind, spell_id).is_none())
}

/// Map-owned creature aggro fidelity switches derived from C++ world configs.
///
/// C++ anchor: `Creature::CheckNoGrayAggroConfig` reads
/// `CONFIG_NO_GRAY_AGGRO_ABOVE` and `CONFIG_NO_GRAY_AGGRO_BELOW` after
/// `Trinity::XP::GetColorCode(playerLevel, creatureLevel) == XP_GRAY`.
#[derive(Clone)]
pub struct CreatureAggroConfigLikeCpp {
    pub no_gray_aggro_above: u32,
    pub no_gray_aggro_below: u32,
    pub creature_aggro_rate: f32,
    pub max_player_level_config: u32,
    pub faction_template_store: Option<Arc<FactionTemplateStore>>,
    pub faction_store: Option<Arc<FactionStore>>,
    pub map_store: Option<Arc<MapStore>>,
    pub disable_mgr: Option<Arc<DisableMgrLikeCpp>>,
    pub spell_misc_store: Option<Arc<SpellMiscStore>>,
    pub spell_range_store: Option<Arc<SpellRangeStore>>,
    pub spell_radius_store: Option<Arc<wow_data::SpellRadiusStore>>,
    pub spell_duration_store: Option<Arc<SpellDurationStore>>,
    pub spell_cooldowns_store: Option<Arc<wow_data::SpellCooldownsStore>>,
    pub spell_category_store: Option<Arc<SpellCategoryStore>>,
    pub spell_x_spell_visual_store: Option<Arc<wow_data::SpellXSpellVisualStore>>,
    pub spell_target_restrictions_store: Option<Arc<SpellTargetRestrictionsStore>>,
    pub spell_casting_requirements_store: Option<Arc<wow_data::SpellCastingRequirementsStore>>,
    pub spell_aura_restrictions_store: Option<Arc<SpellAuraRestrictionsStore>>,
    pub spell_store: Option<Arc<SpellStore>>,
    pub spell_threat_store: Option<Arc<wow_data::SpellThreatStoreLikeCpp>>,
    pub spell_chain_store: Option<Arc<SpellChainStoreLikeCpp>>,
    pub spell_linked_store: Option<Arc<SpellLinkedStoreLikeCpp>>,
    pub spell_condition_store: Option<Arc<ConditionEntriesByTypeStore>>,
    pub spell_script_names_store: Option<Arc<wow_data::SpellScriptNamesStoreLikeCpp>>,
    pub spell_script_exact_spell_ids_like_cpp: Option<Arc<BTreeSet<u32>>>,
    pub spell_script_all_rank_root_spell_ids_like_cpp: Option<Arc<BTreeSet<u32>>>,
    pub legacy_spell_script_spell_ids_like_cpp: Option<Arc<BTreeSet<u32>>>,
    pub spell_linked_rejected_trigger_spell_ids_like_cpp: Option<Arc<BTreeSet<u32>>>,
    pub spell_custom_attribute_store: Option<Arc<SpellCustomAttributeStoreLikeCpp>>,
    pub difficulty_store: Option<Arc<DifficultyStore>>,
    /// C++ `sDB2Manager`'s `ExpectedStat` table (`Player::GetBlockPercent`).
    pub expected_stat_store: Option<Arc<wow_data::ExpectedStatStore>>,
    /// C++ `sObjectMgr->GetCreatureTemplate` subset the map-owned runtime needs
    /// to resolve a victim's `GetCreatureTypeMask` for `MeleeDamageBonusDone`.
    pub creature_template_lifecycle_store:
        Option<Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>>,
    /// C++ `sChrRacesStore` source for a player victim's `GetCreatureTypeMask`
    /// in the creature-attacker melee and spell-target paths.
    pub chr_races_store: Option<Arc<ChrRacesStore>>,
    /// C++ `sAreaTableStore` + `AreaGroupMember` source for `SpellInfo::CheckLocation`
    /// (`RequiredAreasID`, `SpellInfo.cpp:1973-1988`).
    pub area_table_store: Option<Arc<wow_data::AreaTableStore>>,
    /// C++ `sSpellShapeshiftFormStore` source for shifted player `Unit::GetCreatureType`
    /// (`Unit.cpp:8782-8785`).
    pub spell_shapeshift_form_store: Option<Arc<wow_data::SpellShapeshiftFormStore>>,
    /// C++ `sDB2Manager.GetPowerTypeEntry` (`PowerType.db2`) source for non-mana/non-health
    /// `SpellInfo::CalcPowerCost` percentage costs (`SpellInfo.cpp:4051-4054`).
    pub power_type_store: Option<Arc<wow_data::character_progression::PowerTypeStore>>,
    /// C++ `sSpellLevelsStore` (`SpellLevels.db2`) source for `SpellInfo::SpellLevel`
    /// in `SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL` mana cost scaling (`SpellInfo.cpp:4158-4167`).
    pub spell_levels_store: Option<Arc<wow_data::SpellLevelsStore>>,
    /// C++ `sSpellClassOptionsStore` (`SpellClassOptions.db2`) source for
    /// `AuraEffect::IsAffectingSpell` (`SPELL_AURA_MOD_ADDITIONAL_POWER_COST` `63`, `SpellInfo.cpp:4067-4072`).
    pub spell_class_options_store: Option<Arc<wow_data::SpellClassOptionsStore>>,
    /// C++ `sItemStore` (`Item.db2`) source for creature `Spell::GetSpellCastDataAmmo`
    /// (`Spell.cpp:4920-4968`) inspecting `virtual_items`.
    pub item_store: Option<Arc<wow_data::ItemStore>>,
    /// C++ `sItemModifiedAppearanceStore` (`ItemModifiedAppearance.db2`) source for
    /// creature thrown-weapon ammo display ID resolution (`Spell.cpp:4920-4968`).
    pub item_modified_appearance_store: Option<Arc<wow_data::ItemModifiedAppearanceStore>>,
    /// C++ `sItemAppearanceStore` (`ItemAppearance.db2`) source for creature
    /// thrown-weapon ammo display ID resolution (`Spell.cpp:4920-4968`).
    pub item_appearance_store: Option<Arc<wow_data::ItemAppearanceStore>>,
    pub visibility_distance_continents: f32,
    pub visibility_distance_instances: f32,
    pub visibility_distance_battlegrounds: f32,
    pub visibility_distance_arenas: f32,
    pub family_assistance_radius: f32,
    pub family_assistance_delay_ms: u32,
    /// C++ `RATE_POWER_RAGE_INCOME` (`Rate.Rage.Gain`, `World.cpp:617`).
    pub rate_power_rage_income: f32,
}

impl Default for CreatureAggroConfigLikeCpp {
    fn default() -> Self {
        Self {
            no_gray_aggro_above: 0,
            no_gray_aggro_below: 0,
            creature_aggro_rate: 1.0,
            max_player_level_config: 80,
            faction_template_store: None,
            faction_store: None,
            map_store: None,
            disable_mgr: Some(Arc::new(DisableMgrLikeCpp::default())),
            spell_misc_store: None,
            spell_range_store: None,
            spell_radius_store: None,
            spell_duration_store: None,
            spell_cooldowns_store: None,
            spell_category_store: None,
            spell_x_spell_visual_store: None,
            spell_target_restrictions_store: None,
            spell_casting_requirements_store: None,
            spell_aura_restrictions_store: None,
            spell_store: None,
            spell_threat_store: None,
            spell_chain_store: None,
            spell_linked_store: None,
            spell_condition_store: None,
            spell_script_names_store: None,
            spell_script_exact_spell_ids_like_cpp: None,
            spell_script_all_rank_root_spell_ids_like_cpp: None,
            legacy_spell_script_spell_ids_like_cpp: None,
            spell_linked_rejected_trigger_spell_ids_like_cpp: None,
            spell_custom_attribute_store: None,
            difficulty_store: None,
            expected_stat_store: None,
            creature_template_lifecycle_store: None,
            chr_races_store: None,
            area_table_store: None,
            spell_shapeshift_form_store: None,
            power_type_store: None,
            spell_levels_store: None,
            spell_class_options_store: None,
            item_store: None,
            item_modified_appearance_store: None,
            item_appearance_store: None,
            visibility_distance_continents: wow_entities::DEFAULT_VISIBILITY_DISTANCE,
            visibility_distance_instances: wow_entities::DEFAULT_VISIBILITY_INSTANCE,
            visibility_distance_battlegrounds: DEFAULT_VISIBILITY_BGARENAS_LIKE_CPP,
            visibility_distance_arenas: DEFAULT_VISIBILITY_BGARENAS_LIKE_CPP,
            family_assistance_radius: 10.0,
            family_assistance_delay_ms: 1_500,
            rate_power_rage_income: 1.0,
        }
    }
}

impl CreatureAggroConfigLikeCpp {
    pub fn spell_has_no_unrepresented_runtime_hooks_like_cpp(&self, spell_id: u32) -> bool {
        let Some(conditions) = self.spell_condition_store.as_deref() else {
            return false;
        };
        let Ok(signed_spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        if conditions
            .conditions_for_like_cpp(
                wow_constants::ConditionSourceType::Spell,
                wow_data::conditions::ConditionId::new(0, signed_spell_id, 0),
            )
            .is_some()
        {
            // C++ Spell::CheckCast evaluates SourceType 17 before explicit
            // target validation. M2.6 cannot evaluate those predicates.
            return false;
        }
        spell_has_no_unrepresented_runtime_hooks_from_authority_like_cpp(
            spell_id,
            self.spell_script_exact_spell_ids_like_cpp.as_deref(),
            self.spell_script_all_rank_root_spell_ids_like_cpp
                .as_deref(),
            self.legacy_spell_script_spell_ids_like_cpp.as_deref(),
            self.spell_linked_rejected_trigger_spell_ids_like_cpp
                .as_deref(),
            self.spell_chain_store.as_deref(),
            self.spell_linked_store.as_deref(),
        )
    }

    /// Prove that C++ `Spell::CheckCast` has no caster-facing requirement
    /// that this bounded creature publication path would otherwise skip.
    ///
    /// Startup installs the effective DB2 + SQL + hotfix authority. Missing
    /// authority and spell IDs outside DB2's signed key domain fail closed;
    /// an absent effective row means the spell has no such requirement.
    pub fn spell_has_no_unrepresented_casting_requirements_like_cpp(&self, spell_id: u32) -> bool {
        let Some(store) = self.spell_casting_requirements_store.as_deref() else {
            return false;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        match store.entry_for_spell_id_like_cpp(spell_id) {
            Some(requirement) => {
                requirement.facing_caster_flags == 0
                    && requirement.required_areas_id == 0
                    && requirement.requires_spell_focus == 0
            }
            None => true,
        }
    }

    /// Whether the creature spell cast path can evaluate `SpellCastingRequirements`
    /// completely at runtime: absent/neutral rows and `SPELL_FACING_FLAG_INFRONT`
    /// (`1`, enforced at cast time via `WorldObject::has_in_arc`) are supported;
    /// `required_areas_id` and `requires_spell_focus` remain fail-closed.
    pub fn creature_spell_casting_requirements_supported_like_cpp(&self, spell_id: u32) -> bool {
        let Some(store) = self.spell_casting_requirements_store.as_deref() else {
            return false;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        match store.entry_for_spell_id_like_cpp(spell_id) {
            Some(requirement) => {
                (requirement.facing_caster_flags == 0
                    || requirement.facing_caster_flags
                        == wow_data::spell::cast_prerequisites::SPELL_FACING_FLAG_INFRONT)
                    && requirement.required_areas_id == 0
                    && requirement.requires_spell_focus == 0
            }
            None => true,
        }
    }

    /// Returns `true` if `SpellCastingRequirements.FacingCasterFlags` requires the
    /// target to be in front of the caster (`SPELL_FACING_FLAG_INFRONT = 1`).
    pub fn creature_spell_requires_target_in_front_like_cpp(&self, spell_id: u32) -> bool {
        let Some(store) = self.spell_casting_requirements_store.as_deref() else {
            return false;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        store
            .entry_for_spell_id_like_cpp(spell_id)
            .is_some_and(|req| {
                req.facing_caster_flags
                    & wow_data::spell::cast_prerequisites::SPELL_FACING_FLAG_INFRONT
                    != 0
            })
    }

    /// Live C++ `SpellInfo::CheckLocation` (`RequiredAreasID`, `SpellInfo.cpp:1973-1988`)
    /// and `Spell::CheckCast` (`RequiresSpellFocus` via `SPELL_AURA_PROVIDE_SPELL_FOCUS`
    /// or nearby spawned same-phase `SpellFocus` / `UILink` GameObject, `Spell.cpp:2308-2315,
    /// 5951-5959`) for a canonical creature caster.
    ///
    /// Fails closed as `Unrepresented` only when required DB2 stores, unsupported facing
    /// flags, or the creature's canonical `area_id` are absent.
    pub fn evaluate_creature_casting_requirements_like_cpp(
        &self,
        spell_id: u32,
        caster_area_id: u32,
        has_spell_focus: impl Fn(u16) -> bool,
    ) -> CreatureSpellLocationRequirementDecisionLikeCpp {
        let Some(store) = self.spell_casting_requirements_store.as_deref() else {
            return CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented;
        };
        let Some(requirement) = store.entry_for_spell_id_like_cpp(spell_id) else {
            return CreatureSpellLocationRequirementDecisionLikeCpp::Allowed;
        };
        if requirement.facing_caster_flags != 0
            && requirement.facing_caster_flags
                != wow_data::spell::cast_prerequisites::SPELL_FACING_FLAG_INFRONT
        {
            return CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented;
        }
        if requirement.required_areas_id > 0 {
            let Some(area_store) = self.area_table_store.as_deref() else {
                return CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented;
            };
            if caster_area_id == 0 {
                return CreatureSpellLocationRequirementDecisionLikeCpp::Unrepresented;
            }
            if !area_store.is_in_area_group_like_cpp(requirement.required_areas_id, caster_area_id)
            {
                return CreatureSpellLocationRequirementDecisionLikeCpp::Rejected;
            }
        }
        if requirement.requires_spell_focus > 0
            && !has_spell_focus(requirement.requires_spell_focus)
        {
            return CreatureSpellLocationRequirementDecisionLikeCpp::Rejected;
        }
        CreatureSpellLocationRequirementDecisionLikeCpp::Allowed
    }

    /// Live C++ `SpellInfo::CheckTargetCreatureType` (`SpellInfo.cpp:2416-2434`)
    /// and `SpellInfo::CheckExplicitTarget` (`SpellInfo.cpp:2330-2364`) validation
    /// against a living hostile canonical player target (not a passenger of caster).
    pub fn evaluate_creature_target_restrictions_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
        target_race: u8,
        target_shapeshift_form: u8,
        target_ignores_creature_type: bool,
    ) -> CreatureSpellTargetRestrictionDecisionLikeCpp {
        self.evaluate_creature_target_restrictions_with_context_like_cpp(
            spell_id,
            difficulty_id,
            target_race,
            target_shapeshift_form,
            target_ignores_creature_type,
            false,
        )
    }

    /// Live C++ `SpellInfo::CheckTargetCreatureType` (`SpellInfo.cpp:2416-2434`)
    /// and `SpellInfo::CheckExplicitTarget` (`SpellInfo.cpp:2330-2364`) validation
    /// against a living hostile canonical player target with explicit vehicle-passenger
    /// context (`TARGET_FLAG_UNIT_PASSENGER`).
    pub fn evaluate_creature_target_restrictions_with_context_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
        target_race: u8,
        target_shapeshift_form: u8,
        target_ignores_creature_type: bool,
        target_is_passenger_of_caster: bool,
    ) -> CreatureSpellTargetRestrictionDecisionLikeCpp {
        const TARGET_FLAG_UNIT: u32 = 0x0000_0002;
        const TARGET_FLAG_UNIT_RAID: u32 = 0x0000_0004;
        const TARGET_FLAG_UNIT_PARTY: u32 = 0x0000_0008;
        const TARGET_FLAG_UNIT_ENEMY: u32 = 0x0000_0080;
        const TARGET_FLAG_UNIT_ALLY: u32 = 0x0000_0100;
        const TARGET_FLAG_UNIT_DEAD: u32 = 0x0000_0400;
        const TARGET_FLAG_UNIT_MINIPET: u32 = 0x0001_0000;
        const TARGET_FLAG_UNIT_PASSENGER: u32 = 0x0010_0000;
        const UNIT_RELATION_TARGETS_LIKE_CPP: u32 = TARGET_FLAG_UNIT_ENEMY
            | TARGET_FLAG_UNIT_ALLY
            | TARGET_FLAG_UNIT_RAID
            | TARGET_FLAG_UNIT_PARTY
            | TARGET_FLAG_UNIT_MINIPET
            | TARGET_FLAG_UNIT_PASSENGER;

        let Some(store) = self.spell_target_restrictions_store.as_deref() else {
            return CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented;
        };
        let Some(restriction) = store.resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, self)
                .into_iter()
                .map(u32::from),
        ) else {
            return CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed;
        };

        let targets = restriction.targets as u32;
        if targets & !CREATURE_SPELL_LIVE_EVALUABLE_TARGET_FLAGS_LIKE_CPP != 0 {
            return CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented;
        }
        if targets != 0 {
            if targets & UNIT_RELATION_TARGETS_LIKE_CPP != 0 {
                // C++ `SpellInfo::CheckExplicitTarget` (`SpellInfo.cpp:2343-2361`):
                // unit-relation flags form an OR-disjunction. On a valid living
                // hostile enemy player, `IsValidAttackTarget` is true (`UNIT_ENEMY`),
                // `IsValidAssistTarget` / party / raid / critter are false, and
                // `UNIT_PASSENGER` holds iff the target is riding on this caster.
                let matched = (targets & TARGET_FLAG_UNIT_ENEMY != 0)
                    || (targets & TARGET_FLAG_UNIT_PASSENGER != 0
                        && target_is_passenger_of_caster);
                if !matched {
                    return CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected;
                }
            } else if targets & (TARGET_FLAG_UNIT | TARGET_FLAG_UNIT_DEAD) == 0 {
                // Only corpse / gameobject / item flags remained without any living
                // unit target acceptance -> rejected on a living hostile unit.
                return CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected;
            }
        }

        let required_mask = restriction.target_creature_type_mask_like_cpp();
        if required_mask == 0 || target_ignores_creature_type {
            return CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed;
        }

        // C++ `Unit::GetCreatureType()` (`Unit.cpp:8778-8794`): check shapeshift
        // form override first, then fall back to `sChrRacesStore`.
        let mut creature_type: Option<u32> = None;
        if target_shapeshift_form > 0 {
            let Some(form_store) = self.spell_shapeshift_form_store.as_deref() else {
                return CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented;
            };
            if let Some(entry) = form_store.get(u32::from(target_shapeshift_form))
                && entry.creature_type > 0
            {
                creature_type = u32::try_from(entry.creature_type).ok();
            }
        }
        let creature_type = match creature_type {
            Some(ct) => ct,
            None => {
                let Some(races) = self.chr_races_store.as_deref() else {
                    return CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented;
                };
                let Some(race_entry) = races.get(u32::from(target_race)) else {
                    return CreatureSpellTargetRestrictionDecisionLikeCpp::Unrepresented;
                };
                u32::try_from(race_entry.creature_type).unwrap_or(0)
            }
        };
        let target_mask = creature_type
            .checked_sub(1)
            .and_then(|shift| 1_u32.checked_shl(shift))
            .unwrap_or(0);
        if target_mask == 0 || (target_mask & required_mask) != 0 {
            CreatureSpellTargetRestrictionDecisionLikeCpp::Allowed
        } else {
            CreatureSpellTargetRestrictionDecisionLikeCpp::Rejected
        }
    }

    /// This bounded creature-cast slice does not yet own the complete
    /// shapeshift-form authority needed by `SpellInfo::CheckShapeshift`.
    /// A neutral mask is provably safe; every non-neutral mask fails closed.
    pub fn spell_has_no_unrepresented_shapeshift_requirements_like_cpp(
        &self,
        spell_id: u32,
    ) -> bool {
        let Some(store) = self.spell_store.as_deref() else {
            return false;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return false;
        };
        let (stances, stances_not) = store.shapeshift_masks_like_cpp(spell_id);
        stances == 0 && stances_not == 0
    }

    /// Live C++ `SpellInfo::CheckShapeshift` (`SpellInfo.cpp:1921-1967`) for a
    /// creature whose canonical `UnitData::shapeshift_form` is known.
    pub fn evaluate_creature_shapeshift_like_cpp(
        &self,
        creature_form: u8,
        spell_id: u32,
        difficulty_id: u8,
    ) -> CreatureSpellShapeshiftDecisionLikeCpp {
        let Some(store) = self.spell_store.as_deref() else {
            return CreatureSpellShapeshiftDecisionLikeCpp::Unrepresented;
        };
        let Ok(spell_id) = i32::try_from(spell_id) else {
            return CreatureSpellShapeshiftDecisionLikeCpp::Unrepresented;
        };
        let (stances, stances_not) = store.shapeshift_masks_like_cpp(spell_id);
        let stance_mask = u32::from(creature_form)
            .checked_sub(1)
            .and_then(|shift| 1u64.checked_shl(shift))
            .unwrap_or(0);

        if stance_mask & stances_not != 0 {
            return CreatureSpellShapeshiftDecisionLikeCpp::Rejected;
        }
        if stance_mask & stances != 0 {
            return CreatureSpellShapeshiftDecisionLikeCpp::Allowed;
        }

        let attrs = store
            .misc_attributes_for_difficulty_like_cpp(
                spell_id,
                difficulty_id,
                self.difficulty_store.as_deref(),
            )
            .unwrap_or([0; 15]);
        if creature_form > 0 {
            if attrs[0] & wow_data::spell::attributes::SPELL_ATTR0_NOT_SHAPESHIFTED != 0
                || stances != 0
            {
                return CreatureSpellShapeshiftDecisionLikeCpp::Rejected;
            }
        } else if attrs[2]
            & wow_data::spell::attributes::SPELL_ATTR2_ALLOW_WHILE_NOT_SHAPESHIFTED_CASTER_FORM
            == 0
            && stances != 0
        {
            return CreatureSpellShapeshiftDecisionLikeCpp::Rejected;
        }
        CreatureSpellShapeshiftDecisionLikeCpp::Allowed
    }

    /// C++ applies the effective `SpellAuraRestrictions` row during
    /// `Spell::CheckCast`/`SpellInfo::CheckExplicitTarget`. This bounded path
    /// does not yet evaluate aura states or required/excluded aura spells, so
    /// only an absent or entirely neutral effective row is safe to publish.
    pub fn spell_has_no_unrepresented_aura_restrictions_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
    ) -> bool {
        let Some(store) = self.spell_aura_restrictions_store.as_deref() else {
            return false;
        };
        let Some(restriction) = store.resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, self)
                .into_iter()
                .map(u32::from),
        ) else {
            return true;
        };

        restriction.caster_aura_state == 0
            && restriction.target_aura_state == 0
            && restriction.exclude_caster_aura_state == 0
            && restriction.exclude_target_aura_state == 0
            && restriction.caster_aura_spell == 0
            && restriction.target_aura_spell == 0
            && restriction.exclude_caster_aura_spell == 0
            && restriction.exclude_target_aura_spell == 0
    }

    /// Live C++ `Spell::CheckCast` caster aura restriction check (`Spell.cpp:5774-5783`).
    ///
    /// Evaluates `caster_aura_state`, `exclude_caster_aura_state`, `caster_aura_spell`,
    /// and `exclude_caster_aura_spell` against the canonical creature's aura subsystem.
    /// Target-side restrictions are evaluated against the live canonical target in
    /// [`Self::evaluate_creature_target_aura_restrictions_like_cpp`].
    pub fn evaluate_creature_caster_aura_restrictions_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
        has_caster_aura_spell: impl Fn(u32) -> bool,
        has_caster_aura_state: impl Fn(u8) -> bool,
    ) -> CreatureSpellAuraRestrictionDecisionLikeCpp {
        let Some(store) = self.spell_aura_restrictions_store.as_deref() else {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Unrepresented;
        };
        let Some(restriction) = store.resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, self)
                .into_iter()
                .map(u32::from),
        ) else {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed;
        };

        if restriction.caster_aura_state != 0
            && !has_caster_aura_state(restriction.caster_aura_state)
        {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
        }
        if restriction.exclude_caster_aura_state != 0
            && has_caster_aura_state(restriction.exclude_caster_aura_state)
        {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
        }
        if restriction.caster_aura_spell != 0 {
            let Ok(req_spell) = u32::try_from(restriction.caster_aura_spell) else {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            };
            if !has_caster_aura_spell(req_spell) {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            }
        }
        if restriction.exclude_caster_aura_spell != 0
            && let Ok(excl_spell) = u32::try_from(restriction.exclude_caster_aura_spell)
            && has_caster_aura_spell(excl_spell)
        {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
        }

        CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
    }

    /// Live C++ `SpellInfo::CheckTarget` target aura restriction check (`SpellInfo.cpp:2298-2315`).
    ///
    /// Evaluates `target_aura_state`, `exclude_target_aura_state` (skipped when the
    /// caster is a vehicle or the target is the caster's charmer/owner, matching C++),
    /// `target_aura_spell`, and `exclude_target_aura_spell` against the canonical target.
    pub fn evaluate_creature_target_aura_restrictions_like_cpp(
        &self,
        spell_id: u32,
        difficulty_id: u8,
        caster_is_vehicle_or_target_is_charmer_or_owner: bool,
        has_target_aura_spell: impl Fn(u32) -> bool,
        has_target_aura_state: impl Fn(u8) -> bool,
    ) -> CreatureSpellAuraRestrictionDecisionLikeCpp {
        let Some(store) = self.spell_aura_restrictions_store.as_deref() else {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Unrepresented;
        };
        let Some(restriction) = store.resolved_for_difficulty_chain_like_cpp(
            spell_id,
            creature_ai_spell_difficulty_chain_like_cpp(difficulty_id, self)
                .into_iter()
                .map(u32::from),
        ) else {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed;
        };

        if !caster_is_vehicle_or_target_is_charmer_or_owner {
            if restriction.target_aura_state != 0
                && !has_target_aura_state(restriction.target_aura_state)
            {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            }
            if restriction.exclude_target_aura_state != 0
                && has_target_aura_state(restriction.exclude_target_aura_state)
            {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            }
        }
        if restriction.target_aura_spell != 0 {
            let Ok(req_spell) = u32::try_from(restriction.target_aura_spell) else {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            };
            if !has_target_aura_spell(req_spell) {
                return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
            }
        }
        if restriction.exclude_target_aura_spell != 0
            && let Ok(excl_spell) = u32::try_from(restriction.exclude_target_aura_spell)
            && has_target_aura_spell(excl_spell)
        {
            return CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected;
        }

        CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
    }

    pub fn creature_faction_template_is_neutral_to_all_like_cpp(
        &self,
        faction_template_id: u32,
    ) -> bool {
        let Some(faction_template_store) = self.faction_template_store.as_ref() else {
            return faction_template_id == 35;
        };
        let Some(faction_template) = faction_template_store.get(faction_template_id) else {
            return false;
        };

        if faction_template.faction == 0 {
            return true;
        }

        if let Some(faction_store) = self.faction_store.as_ref()
            && let Some(raw_faction) = faction_store.get(u32::from(faction_template.faction))
            && raw_faction.can_have_reputation_like_cpp()
        {
            return false;
        }

        faction_template.is_neutral_to_all_like_cpp()
    }

    pub fn map_is_dungeon_like_cpp(&self, map_id: u16) -> bool {
        self.map_store
            .as_ref()
            .and_then(|store| store.get(u32::from(map_id)))
            .is_some_and(|entry| entry.is_dungeon())
    }

    pub fn map_visibility_range_like_cpp(&self, map_id: u16) -> f32 {
        let Some(entry) = self
            .map_store
            .as_ref()
            .and_then(|store| store.get(u32::from(map_id)))
        else {
            return self.visibility_distance_continents;
        };

        match entry.instance_type {
            wow_data::map::MAP_ARENA => self.visibility_distance_arenas,
            wow_data::map::MAP_BATTLEGROUND => self.visibility_distance_battlegrounds,
            wow_data::map::MAP_INSTANCE | wow_data::map::MAP_RAID | wow_data::map::MAP_SCENARIO
                if !entry.is_garrison() =>
            {
                self.visibility_distance_instances
            }
            _ => self.visibility_distance_continents,
        }
    }
}
