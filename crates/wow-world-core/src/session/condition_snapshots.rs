// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared live `ConditionMgr` snapshot builders and consumer evaluators
//! (`MiscHandler.cpp:506`, `SpellAuras.cpp:1866`, `SmartScript.cpp:258, 2546`,
//! `Player.cpp:21296`, `CombatAI.cpp:269`, Wave P2.229 / `#48`).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use wow_ai::{
    SmartEventConditionEvaluatorLikeCpp, SmartEventConditionFilterLikeCpp, SmartScriptHolder,
};
use wow_conditions::{
    ConditionAuraEffectSnapshot, ConditionBattlePetCountSnapshot, ConditionItemCountSnapshot,
    ConditionMapStateSnapshot, ConditionMeetResult, ConditionPlayerProgressionSnapshot,
    ConditionPlayerQuestSnapshot, ConditionPlayerSnapshot, ConditionQuestObjectiveProgressSnapshot,
    ConditionQuestStatusSnapshot, ConditionReputationSnapshot, ConditionSkillSnapshot,
    ConditionSourceInfo, ConditionUnitSnapshot, condition_meets_basic_like_cpp,
    condition_mgr_store_like_cpp, is_object_meet_to_conditions_like_cpp,
};
use wow_constants::{ConditionSourceType, ConditionType, PowerType};
use wow_core::ObjectGuid;
use wow_data::progression_rewards::FactionStore;
use wow_data::quest::QuestStore;
use wow_data::reputation::reputation_rank_from_standing_like_cpp;
use wow_data::{
    AreaTableStore, Condition, ConditionEntriesByTypeStore, ConditionId,
    PlayerConditionAuraLikeCpp, PlayerConditionContextLikeCpp, PlayerConditionCountLikeCpp,
    PlayerConditionReputationLikeCpp, PlayerConditionSkillLikeCpp, PlayerConditionStore,
};
use wow_entities::{
    Creature, EQUIPMENT_SLOT_END, ItemSearchCallbackResult, ItemSearchLocation, Player, Unit,
    WorldObject,
};
use wow_map::ManagedMapInnerLikeCpp;

use crate::session::state::hub_support;
use crate::session::{LIQUID_MAP_IN_WATER_LIKE_CPP, LIQUID_MAP_UNDER_WATER_LIKE_CPP};

/// Read the active process-wide `ConditionEntriesByTypeStore` without forcing callers to
/// take a direct `wow-conditions` crate edge.
#[must_use]
pub fn global_condition_mgr_store_like_cpp() -> Option<Arc<ConditionEntriesByTypeStore>> {
    condition_mgr_store_like_cpp()
}

/// Optional read-only catalog extras for full `ConditionMgr` evaluation on a [`Player`].
#[derive(Clone, Copy, Default)]
pub struct FullPlayerConditionContextLikeCpp<'a> {
    pub area_table_store: Option<&'a AreaTableStore>,
    pub quest_store: Option<&'a QuestStore>,
    pub faction_store: Option<&'a FactionStore>,
    pub player_condition_store: Option<&'a PlayerConditionStore>,
    pub active_event_ids: &'a [u32],
    pub can_be_game_master: bool,
    pub pet_type: Option<u32>,
    pub active_expansion: u8,
    pub server_expansion: u8,
    pub battle_pet_counts: &'a [(u32, u32)],
}

/// Build a `(ConditionUnitSnapshot, Vec<ConditionAuraEffectSnapshot>)` for a [`Creature`].
#[must_use]
pub fn build_condition_unit_snapshot_for_creature_like_cpp(
    creature: &Creature,
) -> (ConditionUnitSnapshot, Vec<ConditionAuraEffectSnapshot>) {
    let unit = creature.unit();
    let udata = unit.data();
    let mut auras = Vec::new();
    collect_condition_aura_effects(unit, &mut auras);
    let snap = ConditionUnitSnapshot {
        level: udata.level.max(0) as u32,
        health: udata.health,
        max_health: udata.max_health,
        class_mask: hub_support::player_class_mask(udata.class_id),
        race: udata.race,
        creature_type: Some(creature.lifecycle_metadata().creature_type),
        is_alive: creature.is_alive(),
        is_charmed: unit.subsystems().control.is_charmed(),
        in_water: false,
        unit_state: unit.unit_state(),
        stand_state: unit.stand_state_like_cpp() as u32,
    };
    (snap, auras)
}

fn collect_condition_aura_effects(unit: &Unit, out: &mut Vec<ConditionAuraEffectSnapshot>) {
    let mut push_mask = |spell_id: u32, mut mask: u32| {
        if spell_id == 0 {
            return;
        }
        if mask == 0 {
            out.push(ConditionAuraEffectSnapshot {
                spell_id,
                effect_index: 0,
            });
            return;
        }
        while mask != 0 {
            let bit = mask.trailing_zeros();
            out.push(ConditionAuraEffectSnapshot {
                spell_id,
                effect_index: bit,
            });
            mask &= mask - 1;
        }
    };
    for app in unit
        .subsystems()
        .auras
        .runtime_applications_like_cpp()
        .values()
    {
        if let Ok(spell_id) = u32::try_from(app.spell_id) {
            push_mask(spell_id, app.effect_mask);
        }
    }
    for applied in &unit.subsystems().auras.applied_auras {
        push_mask(applied.spell_id, applied.effect_mask);
    }
}

/// Evaluate a slice of C++ `Condition` rows against a canonical [`Player`] at target slot 0
/// and an optional secondary [`WorldObject`]/unit at target slot 1.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_condition_list_for_player_like_cpp(
    condition_store: &ConditionEntriesByTypeStore,
    conditions: &[Condition],
    player: &Player,
    other_world_obj: Option<&WorldObject>,
    other_unit: Option<&ConditionUnitSnapshot>,
    other_auras: Option<&[ConditionAuraEffectSnapshot]>,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    if conditions.is_empty() {
        return true;
    }

    let unit = player.unit();
    let udata = unit.data();
    let gs = player.gameplay_state();

    let mut auras = Vec::new();
    collect_condition_aura_effects(unit, &mut auras);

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
    let objective_progress: Vec<ConditionQuestObjectiveProgressSnapshot> = ctx
        .quest_store
        .map(|qstore| {
            gs.quests
                .statuses_like_cpp()
                .iter()
                .filter_map(|(&quest_id, row)| Some((quest_id, row, qstore.get(quest_id)?)))
                .flat_map(|(quest_id, row, quest)| {
                    quest.objectives.iter().filter_map(move |objective| {
                        let idx = usize::try_from(objective.storage_index).ok()?;
                        Some(ConditionQuestObjectiveProgressSnapshot {
                            quest_id,
                            objective_id: objective.id,
                            counter: row.objective_counts.get(idx).copied().unwrap_or(0),
                        })
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut equipped_set: BTreeSet<u32> = BTreeSet::new();
    let inv = player.inventory_runtime_like_cpp();
    let _ = player.for_each_item_guid(ItemSearchLocation::EQUIPMENT, |item_guid| {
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

    let spells: Vec<u32> = player
        .spell_runtime_like_cpp()
        .known_spells_like_cpp()
        .iter()
        .filter_map(|&id| u32::try_from(id).ok())
        .collect();
    let achievements: Vec<u32> = gs.achievements.iter().map(|a| a.achievement_id).collect();
    let titles: Vec<u32> = gs.known_title_ids.iter().copied().collect();
    let active_scene_ids: Vec<u32> = gs.scenes.active_scene_ids_like_cpp().collect();
    let skills: Vec<ConditionSkillSnapshot> = player
        .skill_records_like_cpp()
        .iter()
        .map(|s| ConditionSkillSnapshot {
            skill_id: s.skill_line_id,
            base_value: u32::from(s.current_value),
        })
        .collect();

    let mut item_map: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
    if let Some(bag_counts) = player.item_counts_for_location_like_cpp(ItemSearchLocation::DEFAULT)
    {
        for (item_id, count) in bag_counts {
            item_map.entry(item_id).or_default().0 = count;
        }
    }
    if let Some(bank_counts) = player.item_counts_for_location_like_cpp(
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

    let rep_state = player.reputation_like_cpp();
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
    if let Some(faction_store) = ctx.faction_store {
        let mut candidate_factions: BTreeSet<u32> = BTreeSet::new();
        for cond in conditions {
            if cond.condition_type == ConditionType::ReputationRank && cond.condition_value1 != 0 {
                candidate_factions.insert(cond.condition_value1);
            }
            if cond.condition_type == ConditionType::PlayerCondition
                && let Some(pc) = ctx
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
                rep_map.insert(
                    fid,
                    reputation_rank_from_standing_like_cpp(base_standing) as u32,
                );
            }
        }
    }
    let reputations: Vec<ConditionReputationSnapshot> = rep_map
        .iter()
        .map(|(&faction_id, &rank)| ConditionReputationSnapshot { faction_id, rank })
        .collect();
    let battle_pet_counts: Vec<ConditionBattlePetCountSnapshot> = ctx
        .battle_pet_counts
        .iter()
        .map(|&(species_id, count)| ConditionBattlePetCountSnapshot { species_id, count })
        .collect();
    let in_water =
        gs.liquid_status & (LIQUID_MAP_IN_WATER_LIKE_CPP | LIQUID_MAP_UNDER_WATER_LIKE_CPP) != 0;

    let live_active_event_ids: Vec<u32> = if ctx.active_event_ids.is_empty() {
        crate::game_event_runtime_bridge::global_game_event_control_port_like_cpp()
            .map(|port| port.active_event_ids_like_cpp())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let effective_active_event_ids: &[u32] = if !ctx.active_event_ids.is_empty() {
        ctx.active_event_ids
    } else {
        &live_active_event_ids
    };

    let mut source_info =
        ConditionSourceInfo::from_targets(Some(unit.world()), other_world_obj, None);
    if !effective_active_event_ids.is_empty() {
        source_info.map_state = Some(ConditionMapStateSnapshot {
            active_event_ids: effective_active_event_ids,
            world_states: &[],
            difficulty_id: 0,
            instance_data: &[],
            instance_data64: &[],
            boss_states: &[],
            scenario_step_id: None,
        });
    }
    source_info.unit_targets[0] = Some(ConditionUnitSnapshot {
        level: u32::from(player.level_like_cpp()),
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
    if let Some(ou) = other_unit {
        source_info.unit_targets[1] = Some(*ou);
    }
    if let Some(oa) = other_auras {
        source_info.unit_aura_targets[1] = Some(oa);
    }
    source_info.player_targets[0] = Some(ConditionPlayerSnapshot {
        team: hub_support::player_team_for_race_cpp(udata.race) as u32,
        native_gender: u32::from(player.data().native_sex),
        drunken_state: u32::from(Player::drunken_state_by_value_like_cpp(
            player.inebriation_like_cpp(),
        )),
        can_be_game_master: ctx.can_be_game_master,
        is_game_master: player.is_game_master_like_cpp(),
        pet_type: ctx.pet_type,
        is_in_flight: player.taxi_state_like_cpp().is_in_flight_like_cpp(),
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

    let needs_pc = ctx.player_condition_store.is_some()
        && conditions
            .iter()
            .any(|c| c.condition_type == ConditionType::PlayerCondition);
    let area_table_store = ctx.area_table_store;

    if needs_pc && let Some(pc_store) = ctx.player_condition_store {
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
        let primary_power = <PowerType as num_traits::FromPrimitive>::from_u8(udata.display_power)
            .unwrap_or(PowerType::Mana);
        let pc_ctx = PlayerConditionContextLikeCpp {
            race: udata.race,
            class_mask: hub_support::player_class_mask(udata.class_id),
            gender: udata.sex,
            native_gender: player.data().native_sex,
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
            expansion: ctx.active_expansion as i8,
            server_expansion: ctx.server_expansion as i8,
            is_game_master: player.is_game_master_like_cpp(),
            phase_satisfied: true,
            ..PlayerConditionContextLikeCpp::default()
        };
        source_info.set_player_condition_store(pc_store);
        source_info.set_player_condition_context(0, pc_ctx);
        return eval_condition_list_with_area_like_cpp(
            &mut source_info,
            conditions,
            condition_store,
            area_table_store,
        );
    }

    eval_condition_list_with_area_like_cpp(
        &mut source_info,
        conditions,
        condition_store,
        area_table_store,
    )
}

fn eval_condition_list_with_area_like_cpp<'a>(
    source_info: &mut ConditionSourceInfo<'a>,
    conditions: &'a [Condition],
    condition_store: &'a ConditionEntriesByTypeStore,
    area_table_store: Option<&AreaTableStore>,
) -> bool {
    is_object_meet_to_conditions_like_cpp(source_info, conditions, condition_store, |cond, si| {
        if cond.script_id != 0 {
            return false;
        }
        match condition_meets_basic_like_cpp(cond, si, |current_area, required_area| {
            area_table_store
                .is_some_and(|store| store.is_in_area_like_cpp(current_area, required_area))
        }) {
            ConditionMeetResult::Evaluated(v) => v,
            ConditionMeetResult::Unsupported => false,
        }
    })
}

/// C++ `CONDITION_SOURCE_TYPE_AREATRIGGER_CLIENT_TRIGGERED` (`MiscHandler.cpp:506`).
#[must_use]
pub fn is_area_trigger_client_conditions_met_for_player_like_cpp(
    condition_store: &ConditionEntriesByTypeStore,
    trigger_id: u32,
    player: &Player,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    let Some(conditions) = condition_store.conditions_for_like_cpp(
        ConditionSourceType::AreaTriggerClientTriggered,
        ConditionId::new(0, trigger_id as i32, 0),
    ) else {
        return true;
    };
    evaluate_condition_list_for_player_like_cpp(
        condition_store,
        conditions.as_slice(),
        player,
        None,
        None,
        None,
        ctx,
    )
}

/// C++ `ConditionMgr::IsObjectMeetingVehicleSpellConditions` (`Player.cpp:21296`).
#[must_use]
pub fn evaluate_vehicle_spell_conditions_for_player_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    vehicle_entry: u32,
    spell_id: u32,
    player: &Player,
    vehicle: &Creature,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    let global = condition_store
        .is_none()
        .then(condition_mgr_store_like_cpp)
        .flatten();
    let Some(store) = condition_store.or(global.as_deref()) else {
        return true;
    };
    let Some(conditions) = store.conditions_for_like_cpp(
        ConditionSourceType::VehicleSpell,
        ConditionId::new(vehicle_entry, spell_id as i32, 0),
    ) else {
        return true;
    };
    let (veh_unit, veh_auras) = build_condition_unit_snapshot_for_creature_like_cpp(vehicle);
    evaluate_condition_list_for_player_like_cpp(
        store,
        conditions.as_slice(),
        player,
        Some(vehicle.unit().world()),
        Some(&veh_unit),
        Some(&veh_auras),
        ctx,
    )
}

/// C++ `CONDITION_SOURCE_TYPE_CREATURE_TEMPLATE_VEHICLE` (`CombatAI.cpp:287`, `SmartAI.cpp:891`).
#[must_use]
pub fn evaluate_creature_template_vehicle_conditions_for_player_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    vehicle_entry: u32,
    player: &Player,
    vehicle: &Creature,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    let global = condition_store
        .is_none()
        .then(condition_mgr_store_like_cpp)
        .flatten();
    let Some(store) = condition_store.or(global.as_deref()) else {
        return true;
    };
    let Some(conditions) = store.conditions_for_like_cpp(
        ConditionSourceType::CreatureTemplateVehicle,
        ConditionId::new(0, vehicle_entry as i32, 0),
    ) else {
        return true;
    };
    let (veh_unit, veh_auras) = build_condition_unit_snapshot_for_creature_like_cpp(vehicle);
    evaluate_condition_list_for_player_like_cpp(
        store,
        conditions.as_slice(),
        player,
        Some(vehicle.unit().world()),
        Some(&veh_unit),
        Some(&veh_auras),
        ctx,
    )
}

/// C++ `CONDITION_SOURCE_TYPE_SPELL_PROC` (`SpellAuras.cpp:1866`): target 0 = actor,
/// target 1 = actionTarget. Fast-paths to `true` when no proc condition rows exist.
#[must_use]
pub fn evaluate_spell_proc_conditions_on_map_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    map: &ManagedMapInnerLikeCpp,
    aura_spell_id: u32,
    actor_guid: ObjectGuid,
    action_target_guid: ObjectGuid,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    let global = condition_store
        .is_none()
        .then(condition_mgr_store_like_cpp)
        .flatten();
    let Some(store) = condition_store.or(global.as_deref()) else {
        return true;
    };
    let Some(conditions) = store.conditions_for_like_cpp(
        ConditionSourceType::SpellProc,
        ConditionId::new(0, aura_spell_id as i32, 0),
    ) else {
        return true;
    };
    evaluate_two_unit_conditions_on_map_like_cpp(
        store,
        conditions.as_slice(),
        map,
        Some(actor_guid),
        (!action_target_guid.is_empty()).then_some(action_target_guid),
        ctx,
    )
}

fn evaluate_two_unit_conditions_on_map_like_cpp(
    store: &ConditionEntriesByTypeStore,
    conditions: &[Condition],
    map: &ManagedMapInnerLikeCpp,
    target0_guid: Option<ObjectGuid>,
    target1_guid: Option<ObjectGuid>,
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> bool {
    let t1_player = target1_guid
        .filter(ObjectGuid::is_player)
        .and_then(|g| map.get_typed_player(g));
    let t1_creature = target1_guid
        .filter(ObjectGuid::is_creature_or_vehicle)
        .and_then(|g| map.get_typed_creature(g));
    let t1_go = target1_guid
        .filter(ObjectGuid::is_game_object)
        .and_then(|g| map.get_typed_game_object(g));

    let t1_creature_snap = t1_creature.map(build_condition_unit_snapshot_for_creature_like_cpp);
    let mut t1_player_auras = Vec::new();
    let t1_player_unit = t1_player.map(|p| {
        let u = p.unit();
        let d = u.data();
        collect_condition_aura_effects(u, &mut t1_player_auras);
        ConditionUnitSnapshot {
            level: u32::from(p.level_like_cpp()),
            health: d.health,
            max_health: d.max_health,
            class_mask: hub_support::player_class_mask(d.class_id),
            race: d.race,
            creature_type: None,
            is_alive: u.is_alive(),
            is_charmed: u.subsystems().control.is_charmed(),
            in_water: false,
            unit_state: u.unit_state(),
            stand_state: u.stand_state_like_cpp() as u32,
        }
    });
    let t1_world: Option<&WorldObject> = t1_player
        .map(|p| p.unit().world())
        .or_else(|| t1_creature.map(|c| c.unit().world()))
        .or_else(|| t1_go.map(|go| go.world()));
    let (t1_unit_ref, t1_auras_ref) = if let Some((ref u, ref a)) = t1_creature_snap {
        (Some(u), Some(a.as_slice()))
    } else if let Some(ref u) = t1_player_unit {
        (Some(u), Some(t1_player_auras.as_slice()))
    } else {
        (None, None)
    };

    if let Some(t0_player) = target0_guid
        .filter(ObjectGuid::is_player)
        .and_then(|g| map.get_typed_player(g))
    {
        return evaluate_condition_list_for_player_like_cpp(
            store,
            conditions,
            t0_player,
            t1_world,
            t1_unit_ref,
            t1_auras_ref,
            ctx,
        );
    }

    let t0_creature = target0_guid
        .filter(ObjectGuid::is_creature_or_vehicle)
        .and_then(|g| map.get_typed_creature(g));
    let t0_creature_snap = t0_creature.map(build_condition_unit_snapshot_for_creature_like_cpp);
    let t0_world: Option<&WorldObject> = t0_creature.map(|c| c.unit().world());

    let live_active_event_ids: Vec<u32> = if ctx.active_event_ids.is_empty() {
        crate::game_event_runtime_bridge::global_game_event_control_port_like_cpp()
            .map(|port| port.active_event_ids_like_cpp())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let effective_active_event_ids: &[u32] = if !ctx.active_event_ids.is_empty() {
        ctx.active_event_ids
    } else {
        &live_active_event_ids
    };

    let mut source_info = ConditionSourceInfo::from_targets(t0_world, t1_world, None);
    if !effective_active_event_ids.is_empty() {
        source_info.map_state = Some(ConditionMapStateSnapshot {
            active_event_ids: effective_active_event_ids,
            world_states: &[],
            difficulty_id: 0,
            instance_data: &[],
            instance_data64: &[],
            boss_states: &[],
            scenario_step_id: None,
        });
    }
    if let Some((ref u, ref a)) = t0_creature_snap {
        source_info.unit_targets[0] = Some(*u);
        source_info.unit_aura_targets[0] = Some(a.as_slice());
    }
    if let Some(u) = t1_unit_ref {
        source_info.unit_targets[1] = Some(*u);
    }
    if let Some(a) = t1_auras_ref {
        source_info.unit_aura_targets[1] = Some(a);
    }
    let area_table_store = ctx.area_table_store;
    is_object_meet_to_conditions_like_cpp(&mut source_info, conditions, store, |cond, si| {
        if cond.script_id != 0 {
            return false;
        }
        match condition_meets_basic_like_cpp(cond, si, |current_area, required_area| {
            area_table_store.is_some_and(|s| s.is_in_area_like_cpp(current_area, required_area))
        }) {
            ConditionMeetResult::Evaluated(v) => v,
            ConditionMeetResult::Unsupported => false,
        }
    })
}

struct PrecomputedSmartEventConditionFilterLikeCpp {
    results: HashMap<(i64, u32, u32, Option<ObjectGuid>), bool>,
}

impl SmartEventConditionEvaluatorLikeCpp for PrecomputedSmartEventConditionFilterLikeCpp {
    fn meets_smart_event_condition(
        &self,
        entry_or_guid: i64,
        event_id: u32,
        source_type: u32,
        invoker: Option<ObjectGuid>,
    ) -> bool {
        self.results
            .get(&(entry_or_guid, event_id, source_type, invoker))
            .copied()
            .unwrap_or(true)
    }
}

/// Pre-evaluate `CONDITION_SOURCE_TYPE_SMART_EVENT` (`SmartScript.cpp:258, 2546`) for a
/// script's rows while holding an immutable [`ManagedMapInnerLikeCpp`] borrow.
///
/// Returns `None` (zero allocations) when no `SmartEvent` conditions exist for any row in
/// `holders`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn build_smart_event_condition_filter_on_map_like_cpp(
    condition_store: Option<&ConditionEntriesByTypeStore>,
    map: &ManagedMapInnerLikeCpp,
    holders: &[SmartScriptHolder],
    base_guid: ObjectGuid,
    candidate_invokers: &[Option<ObjectGuid>],
    ctx: &FullPlayerConditionContextLikeCpp<'_>,
) -> Option<SmartEventConditionFilterLikeCpp> {
    if holders.is_empty() {
        return None;
    }
    let global = condition_store
        .is_none()
        .then(condition_mgr_store_like_cpp)
        .flatten();
    let store = condition_store.or(global.as_deref())?;

    let mut results = HashMap::new();
    for holder in holders {
        let source_type = holder.source_type as u32;
        let cond_id = ConditionId::new(
            holder.event_id + 1,
            holder.entry_or_guid as i32,
            source_type,
        );
        let Some(conditions) =
            store.conditions_for_like_cpp(ConditionSourceType::SmartEvent, cond_id)
        else {
            continue;
        };
        for &invoker in candidate_invokers {
            let key = (holder.entry_or_guid, holder.event_id, source_type, invoker);
            results.entry(key).or_insert_with(|| {
                evaluate_two_unit_conditions_on_map_like_cpp(
                    store,
                    conditions.as_slice(),
                    map,
                    invoker,
                    Some(base_guid),
                    ctx,
                )
            });
        }
    }

    if results.is_empty() {
        None
    } else {
        Some(SmartEventConditionFilterLikeCpp(Arc::new(
            PrecomputedSmartEventConditionFilterLikeCpp { results },
        )))
    }
}
