use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::session::player_presentation::{
    LIQUID_MAP_IN_WATER_LIKE_CPP, LIQUID_MAP_UNDER_WATER_LIKE_CPP,
};
use crate::session::state::{SessionCore, hub_support};
use wow_conditions::{
    ConditionAuraEffectSnapshot, ConditionBattlePetCountSnapshot, ConditionItemCountSnapshot,
    ConditionPlayerProgressionSnapshot, ConditionPlayerQuestSnapshot, ConditionPlayerSnapshot,
    ConditionQuestObjectiveProgressSnapshot, ConditionQuestStatusSnapshot,
    ConditionReputationSnapshot, ConditionSkillSnapshot, ConditionSourceInfo,
    ConditionUnitSnapshot,
};
use wow_constants::conditions::{ConditionSourceType, ConditionType};
use wow_core::ObjectGuid;
use wow_data::progression_rewards::FactionStore;
use wow_data::quest::QuestStore;
use wow_data::reputation::reputation_rank_from_standing_like_cpp;
use wow_data::{
    AreaTableStore, ConditionEntriesByTypeStore, ConditionId, PlayerConditionAuraLikeCpp,
    PlayerConditionContextLikeCpp, PlayerConditionCountLikeCpp, PlayerConditionReputationLikeCpp,
    PlayerConditionSkillLikeCpp, PlayerConditionStore,
};
use wow_entities::{
    EQUIPMENT_SLOT_END, ItemSearchCallbackResult, ItemSearchLocation, Player, WorldObject,
};

fn resolve_condition_store<'a>(
    condition_store: Option<&'a ConditionEntriesByTypeStore>,
    global_slot: &'a mut Option<Arc<ConditionEntriesByTypeStore>>,
) -> Option<&'a ConditionEntriesByTypeStore> {
    if let Some(store) = condition_store {
        return Some(store);
    }
    *global_slot = wow_conditions::condition_mgr_store_like_cpp();
    global_slot.as_deref()
}

fn evaluate_conversation_line_conditions_like_cpp<'a>(
    store: &'a ConditionEntriesByTypeStore,
    area_table_store: Option<&AreaTableStore>,
    line_id: u32,
    source_info: &mut ConditionSourceInfo<'a>,
) -> bool {
    wow_conditions::is_object_meeting_not_grouped_conditions_like_cpp(
        store,
        ConditionSourceType::ConversationLine,
        line_id,
        source_info,
        |condition, info| {
            wow_conditions::condition_meets_basic_like_cpp(
                condition,
                info,
                |area_id, required_area_id| {
                    area_table_store
                        .is_some_and(|areas| areas.is_in_area_like_cpp(area_id, required_area_id))
                },
            )
            .value()
            .unwrap_or(false)
        },
    )
}

/// Evaluate `CONDITION_SOURCE_TYPE_CONVERSATION_LINE` (`29`, `Conversation.cpp:182-185`)
/// against `creator` using `condition_store` or the global `CONDITION_MGR_STORE_LIKE_CPP`.
/// Boundary: evaluates via `condition_meets_basic_like_cpp` (`WorldObject` target 0 only).
#[must_use]
pub fn is_conversation_line_condition_met_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    area_table_store: Option<&AreaTableStore>,
    line_id: u32,
    creator: &WorldObject,
) -> bool {
    let mut global_store = None;
    let Some(store) = resolve_condition_store(condition_store, &mut global_store) else {
        return true;
    };
    let mut source_info = ConditionSourceInfo::from_targets(Some(creator), None, None);
    evaluate_conversation_line_conditions_like_cpp(
        store,
        area_table_store,
        line_id,
        &mut source_info,
    )
}

/// Extra non-`Player` authorities supplied to
/// [`is_conversation_line_condition_met_for_player_with_extras_like_cpp`] (`Conversation.cpp:182-185`,
/// `ConditionMgr.cpp:318-326, 632-663`, `ReputationMgr.cpp:127-134, 183-205`).
#[derive(Clone, Copy, Default)]
pub struct ConversationLineConditionExtrasLikeCpp<'a> {
    /// C++ `WorldSession::HasPermission(RBAC_PERM_COMMAND_GM)` (`security > 0`).
    pub can_be_game_master: bool,
    /// Account active expansion (`WorldSession::GetExpansion`).
    pub active_expansion: u8,
    /// Server configured expansion (`CONFIG_EXPANSION`).
    pub server_expansion: u8,
    /// Non-removed `(species_id, count)` battle pet snapshot from `BattlePetAccountRegistry`.
    pub battle_pet_counts: &'a [(u32, u32)],
    /// `Faction.db2` store used to fill base standings for factions not yet materialized on `Player`.
    pub faction_store: Option<&'a FactionStore>,
    /// `PlayerCondition.db2` store used lazily when a line has `ConditionType::PlayerCondition`.
    pub player_condition_store: Option<&'a PlayerConditionStore>,
}

/// Evaluate `CONDITION_SOURCE_TYPE_CONVERSATION_LINE` (`29`, `Conversation.cpp:182-185`)
/// against a canonical `Player` with target-0 `Unit`, `UnitAura`, `Player`, quest, and
/// progression snapshots (fast-pathing to `true` without allocating when no rows exist for
/// `line_id`).
#[must_use]
pub fn is_conversation_line_condition_met_for_player_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    area_table_store: Option<&AreaTableStore>,
    quest_store: Option<&QuestStore>,
    line_id: u32,
    creator: &Player,
    pet_type: Option<u32>,
) -> bool {
    is_conversation_line_condition_met_for_player_with_extras_like_cpp(
        condition_store,
        area_table_store,
        quest_store,
        line_id,
        creator,
        pet_type,
        ConversationLineConditionExtrasLikeCpp::default(),
    )
}

/// Full C++ `CONDITION_SOURCE_TYPE_CONVERSATION_LINE` (`29`) evaluator supporting uninitialized
/// `Faction.db2` base standings, `can_be_game_master`, `battle_pet_counts`, and lazy
/// `PlayerCondition.db2` (`ConditionType::PlayerCondition`) context evaluation.
#[must_use]
pub fn is_conversation_line_condition_met_for_player_with_extras_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    area_table_store: Option<&AreaTableStore>,
    quest_store: Option<&QuestStore>,
    line_id: u32,
    creator: &Player,
    pet_type: Option<u32>,
    extras: ConversationLineConditionExtrasLikeCpp<'_>,
) -> bool {
    let mut global_store = None;
    let Some(store) = resolve_condition_store(condition_store, &mut global_store) else {
        return true;
    };
    let Some(conditions) = store.conditions_for_like_cpp(
        ConditionSourceType::ConversationLine,
        ConditionId::new(0, line_id as i32, 0),
    ) else {
        return true;
    };
    let needs_player_condition = extras.player_condition_store.is_some()
        && conditions
            .iter()
            .any(|c| c.condition_type == ConditionType::PlayerCondition);

    let unit = creator.unit();
    let udata = unit.data();
    let gs = creator.gameplay_state();

    let mut auras = Vec::new();
    let mut push_aura_mask = |spell_id: u32, effect_mask: u32| {
        if spell_id == 0 {
            return;
        }
        let mut mask = effect_mask;
        while mask != 0 {
            let bit = mask.trailing_zeros();
            auras.push(ConditionAuraEffectSnapshot {
                spell_id,
                effect_index: bit,
            });
            mask &= mask - 1;
        }
    };
    for aura in unit
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
    {
        if let Ok(spell_id) = u32::try_from(aura.spell_id) {
            push_aura_mask(spell_id, aura.effect_mask);
        }
    }
    for aura in &unit.subsystems().auras.applied_auras {
        push_aura_mask(aura.spell_id, aura.effect_mask);
    }

    let statuses: Vec<ConditionQuestStatusSnapshot> = gs
        .quests
        .statuses_like_cpp()
        .iter()
        .map(|(&quest_id, rec)| ConditionQuestStatusSnapshot {
            quest_id,
            status: rec.status,
        })
        .collect();
    let rewarded: Vec<u32> = gs
        .quests
        .rewarded_quest_ids_like_cpp()
        .iter()
        .copied()
        .collect();
    let daily: Vec<u32> = gs
        .quests
        .daily_quest_ids_like_cpp()
        .iter()
        .copied()
        .collect();
    let objective_progress: Vec<ConditionQuestObjectiveProgressSnapshot> = quest_store
        .map(|qstore| {
            gs.quests
                .statuses_like_cpp()
                .iter()
                .filter_map(|(&quest_id, row)| Some((quest_id, row, qstore.get(quest_id)?)))
                .flat_map(|(quest_id, row, quest)| {
                    quest.objectives.iter().filter_map(move |objective| {
                        let storage_index = usize::try_from(objective.storage_index).ok()?;
                        Some(ConditionQuestObjectiveProgressSnapshot {
                            quest_id,
                            objective_id: objective.id,
                            counter: row
                                .objective_counts
                                .get(storage_index)
                                .copied()
                                .unwrap_or(0),
                        })
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let mut equipped_set: BTreeSet<u32> = BTreeSet::new();
    let inv = creator.inventory_runtime_like_cpp();
    let _ = creator.for_each_item_guid(ItemSearchLocation::EQUIPMENT, |item_guid| {
        if let Some(item) = inv.item_objects().get(&item_guid) {
            let entry = item.object().entry();
            if entry != 0 {
                equipped_set.insert(entry);
            }
            for gem in &item.data().gems {
                if let Ok(gem_id) = u32::try_from(gem.item_id)
                    && gem_id > 0
                {
                    equipped_set.insert(gem_id);
                }
            }
        }
        ItemSearchCallbackResult::Continue
    });
    for (&slot, record) in inv.inventory_items() {
        if slot < EQUIPMENT_SLOT_END && record.entry_id != 0 {
            equipped_set.insert(record.entry_id);
        }
    }
    let equipped_item_or_gem_ids: Vec<u32> = equipped_set.into_iter().collect();
    let spells: Vec<u32> = creator
        .spell_runtime_like_cpp()
        .known_spells_like_cpp()
        .iter()
        .filter_map(|&id| u32::try_from(id).ok())
        .collect();
    let achievements: Vec<u32> = gs.achievements.iter().map(|a| a.achievement_id).collect();
    let titles: Vec<u32> = gs.known_title_ids.iter().copied().collect();
    let active_scene_ids: Vec<u32> = gs.scenes.active_scene_ids_like_cpp().collect();
    let skills: Vec<ConditionSkillSnapshot> = creator
        .skill_records_like_cpp()
        .iter()
        .map(|s| ConditionSkillSnapshot {
            skill_id: s.skill_line_id,
            base_value: u32::from(s.current_value),
        })
        .collect();
    let mut item_map: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    if let Some(bag_counts) = creator.item_counts_for_location_like_cpp(ItemSearchLocation::DEFAULT)
    {
        for (item_id, count) in bag_counts {
            item_map.entry(item_id).or_default().0 = count;
        }
    }
    if let Some(bank_counts) = creator.item_counts_for_location_like_cpp(
        ItemSearchLocation::BANK | ItemSearchLocation::REAGENT_BANK,
    ) {
        for (item_id, bank_count) in bank_counts {
            item_map.entry(item_id).or_default().1 = bank_count;
        }
    }
    let items: Vec<ConditionItemCountSnapshot> = item_map
        .into_iter()
        .map(
            |(item_id, (count, bank_count))| ConditionItemCountSnapshot {
                item_id,
                count,
                bank_count,
            },
        )
        .collect();
    let rep_state = creator.reputation_like_cpp();
    let mut rep_map: BTreeMap<u32, u32> = BTreeMap::new();
    for faction in rep_state.factions_like_cpp() {
        let rank = rep_state
            .forced_reaction_like_cpp(faction.faction_id)
            .unwrap_or_else(|| reputation_rank_from_standing_like_cpp(faction.standing));
        rep_map.insert(faction.faction_id, rank as u32);
    }
    for (faction_id, forced_rank) in rep_state.forced_reactions_like_cpp() {
        rep_map.insert(faction_id, forced_rank as u32);
    }
    // C++ `ReputationMgr::GetRank(FactionEntry const*)` (`ReputationMgr.cpp:183-205`): fall back
    // to `Faction.db2` base reputation for factions referenced by conditions but not yet stored
    // on `Player::reputation`.
    if let Some(faction_store) = extras.faction_store {
        let mut candidate_factions: BTreeSet<u32> = BTreeSet::new();
        for cond in conditions.iter() {
            if cond.condition_type == ConditionType::ReputationRank && cond.condition_value1 != 0 {
                candidate_factions.insert(cond.condition_value1);
            }
            if cond.condition_type == ConditionType::PlayerCondition
                && let Some(pc) = extras
                    .player_condition_store
                    .and_then(|pcs| pcs.get(cond.condition_value1))
            {
                for &fid in &pc.min_faction_id {
                    if fid != 0 {
                        candidate_factions.insert(fid);
                    }
                }
                if pc.max_faction_id != 0 {
                    candidate_factions.insert(u32::from(pc.max_faction_id));
                }
            }
        }
        for fid in candidate_factions {
            if rep_map.contains_key(&fid) {
                continue;
            }
            if let Some(entry) = faction_store.get(fid) {
                let base_standing = wow_progression::faction_base_reputation_like_cpp(
                    entry,
                    udata.race,
                    udata.class_id,
                );
                let base_rank = reputation_rank_from_standing_like_cpp(base_standing);
                rep_map.insert(fid, base_rank as u32);
            }
        }
    }
    let reputations: Vec<ConditionReputationSnapshot> = rep_map
        .iter()
        .map(|(&faction_id, &rank)| ConditionReputationSnapshot { faction_id, rank })
        .collect();
    let battle_pet_counts: Vec<ConditionBattlePetCountSnapshot> = extras
        .battle_pet_counts
        .iter()
        .map(|&(species_id, count)| ConditionBattlePetCountSnapshot { species_id, count })
        .collect();
    let in_water =
        gs.liquid_status & (LIQUID_MAP_IN_WATER_LIKE_CPP | LIQUID_MAP_UNDER_WATER_LIKE_CPP) != 0;

    let mut source_info = ConditionSourceInfo::from_targets(Some(unit.world()), None, None);
    source_info.unit_targets[0] = Some(ConditionUnitSnapshot {
        level: u32::from(creator.level_like_cpp()),
        health: udata.health,
        max_health: udata.max_health,
        class_mask: hub_support::player_class_mask(udata.class_id),
        race: udata.race,
        creature_type: None,
        is_alive: unit.is_alive(),
        is_charmed: unit.subsystems().control.is_charmed(),
        in_water,
        unit_state: unit.unit_state(),
        stand_state: unit.stand_state_like_cpp() as u32,
    });
    source_info.unit_aura_targets[0] = Some(&auras);
    source_info.player_targets[0] = Some(ConditionPlayerSnapshot {
        team: hub_support::player_team_for_race_cpp(udata.race) as u32,
        native_gender: u32::from(creator.data().native_sex),
        drunken_state: u32::from(Player::drunken_state_by_value_like_cpp(
            creator.inebriation_like_cpp(),
        )),
        can_be_game_master: extras.can_be_game_master,
        is_game_master: creator.is_game_master_like_cpp(),
        pet_type,
        is_in_flight: creator.taxi_state_like_cpp().is_in_flight_like_cpp(),
    });
    source_info.player_quest_targets[0] = Some(ConditionPlayerQuestSnapshot {
        statuses: &statuses,
        objective_progress: &objective_progress,
        rewarded_quest_ids: &rewarded,
        daily_quest_ids: &daily,
    });
    source_info.player_progression_targets[0] = Some(ConditionPlayerProgressionSnapshot {
        items: &items,
        equipped_item_or_gem_ids: &equipped_item_or_gem_ids,
        skills: &skills,
        spell_ids: &spells,
        achievement_ids: &achievements,
        reputations: &reputations,
        title_ids: &titles,
        battle_pet_counts: &battle_pet_counts,
        active_scene_ids: &active_scene_ids,
    });
    if needs_player_condition && let Some(pc_store) = extras.player_condition_store {
        let pc_skills: Vec<PlayerConditionSkillLikeCpp> = skills
            .iter()
            .filter_map(|s| {
                Some(PlayerConditionSkillLikeCpp {
                    id: u16::try_from(s.skill_id).ok()?,
                    value: u16::try_from(s.base_value).ok()?,
                })
            })
            .collect();
        let pc_reps: Vec<PlayerConditionReputationLikeCpp> = rep_map
            .iter()
            .map(|(&faction_id, &rank)| PlayerConditionReputationLikeCpp {
                faction_id,
                rank: rank.min(u32::from(u8::MAX)) as u8,
            })
            .collect();
        let mut pc_current_quests = Vec::new();
        let mut pc_complete_quests = Vec::new();
        for s in &statuses {
            if s.status == 1 {
                pc_complete_quests.push(s.quest_id);
            } else if s.status == 3 {
                pc_current_quests.push(s.quest_id);
            }
        }
        let pc_items: Vec<PlayerConditionCountLikeCpp> = items
            .iter()
            .map(|i| PlayerConditionCountLikeCpp {
                id: i.item_id,
                count: i.count.saturating_add(i.bank_count),
            })
            .collect();
        let pc_currencies: Vec<PlayerConditionCountLikeCpp> = gs
            .currencies
            .iter()
            .map(|(&id, row)| PlayerConditionCountLikeCpp {
                id,
                count: row.quantity,
            })
            .collect();
        let mut pc_auras = Vec::new();
        for aura in unit
            .subsystems()
            .auras
            .runtime_applications_like_cpp()
            .values()
        {
            if let Ok(spell_id) = u32::try_from(aura.spell_id) {
                pc_auras.push(PlayerConditionAuraLikeCpp {
                    spell_id,
                    stacks: aura.stack_count,
                });
            }
        }
        let pc_achievements: Vec<u16> = achievements
            .iter()
            .filter_map(|&id| u16::try_from(id).ok())
            .collect();
        let mut pc_parent_areas = Vec::new();
        let area_id = gs.world_local.area_id_like_cpp();
        if let Some(areas) = area_table_store {
            let mut cur = area_id;
            for _ in 0..16 {
                let Some(parent) = areas
                    .get(cur)
                    .map(|e| u32::from(e.parent_area_id))
                    .filter(|&p| p != 0)
                else {
                    break;
                };
                pc_parent_areas.push(parent);
                cur = parent;
            }
        }
        let primary_power =
            <wow_constants::PowerType as num_traits::FromPrimitive>::from_u8(udata.display_power)
                .unwrap_or(wow_constants::PowerType::Mana);
        let pc_ctx = PlayerConditionContextLikeCpp {
            race: udata.race,
            class_mask: hub_support::player_class_mask(udata.class_id),
            gender: udata.sex,
            native_gender: creator.data().native_sex,
            power_type: udata.display_power as i8,
            power: unit.get_power(primary_power),
            max_power: unit.get_max_power(primary_power),
            skills: &pc_skills,
            reputations: &pc_reps,
            completed_quests: &rewarded,
            current_quests: &pc_current_quests,
            complete_quests: &pc_complete_quests,
            spells: &spells,
            items: &pc_items,
            currencies: &pc_currencies,
            auras: &pc_auras,
            achievements: &pc_achievements,
            area_id,
            parent_area_ids: &pc_parent_areas,
            expansion: extras.active_expansion as i8,
            server_expansion: extras.server_expansion as i8,
            is_game_master: creator.is_game_master_like_cpp(),
            phase_satisfied: true,
            ..PlayerConditionContextLikeCpp::default()
        };
        source_info.set_player_condition_store(pc_store);
        source_info.set_player_condition_context(0, pc_ctx);
        return evaluate_conversation_line_conditions_like_cpp(
            store,
            area_table_store,
            line_id,
            &mut source_info,
        );
    }
    evaluate_conversation_line_conditions_like_cpp(
        store,
        area_table_store,
        line_id,
        &mut source_info,
    )
}

impl crate::session::state::SessionCatalogs {
    pub fn object_id_visibility_conditions_met_like_cpp(
        &self,
        target: &WorldObject,
        seer: &WorldObject,
    ) -> bool {
        let Some(condition_store) = self.condition_store.as_ref() else {
            return true;
        };

        let area_table_store = self.area_table_store.as_ref().map(Arc::clone);
        wow_conditions::is_object_meeting_visibility_by_object_id_conditions_like_cpp(
            condition_store,
            target.object().type_id() as u32,
            target.object().entry(),
            Some(seer),
            |condition, source_info| {
                wow_conditions::condition_meets_basic_like_cpp(
                    condition,
                    source_info,
                    |area_id, required_area_id| {
                        area_table_store.as_ref().is_some_and(|store| {
                            store.is_in_area_like_cpp(area_id, required_area_id)
                        })
                    },
                )
                .value()
                .unwrap_or(false)
            },
        )
    }
}

impl SessionCore {
    pub fn current_canonical_player_farsight_object_value_like_cpp(&self) -> Option<ObjectGuid> {
        let guid = self.player_guid()?;
        let key = self.current_canonical_player_map_key_like_cpp()?;
        let manager = self.canonical_map_manager.as_ref()?;
        let manager = manager.lock().ok()?;
        Some(
            manager
                .find_map(key.map_id, key.instance_id)?
                .map()
                .get_typed_player(guid)?
                .active_data()
                .farsight_object,
        )
    }
}
