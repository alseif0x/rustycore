// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `SMART_ACTION_CREATE_CONVERSATION` (`143`),
//! `SMART_ACTION_BECOME_PERSONAL_CLONE_FOR_PLAYER` (`149`), and
//! `Equip` / `LoadEquipment` `ClosestCreature` target resolution (`L7` / `#48`).

use std::sync::Arc;

use wow_ai::{
    SmartActionOutput, SmartActionType, SmartEventContext, SmartEventType, SmartScriptHolder,
    SmartScriptStore, SmartScriptType, SmartTargetSpec, SmartTargetType,
};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP, ConversationActorRowLikeCpp,
    ConversationDataStoreLikeCpp, ConversationLineEntryLikeCpp, ConversationLineTemplateLikeCpp,
    ConversationTemplateRowLikeCpp, CreatureEquipmentInfoLikeCpp, CreatureEquipmentItemLikeCpp,
    CreatureEquipmentStoreLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapManager;

use super::{
    apply_smart_become_personal_clone_for_player_like_cpp,
    apply_smart_create_conversation_like_cpp, reconcile_removed_personal_clones_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
};
use crate::smart_script_world_effects::{
    apply_smart_equip_like_cpp, apply_smart_load_equipment_like_cpp,
};

fn spawn_creature(mgr: &mut MapManager, entry: u32, low: i64, pos: Position) -> ObjectGuid {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, low);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_max_health(1_000);
    c.unit_mut().set_health(1_000);
    mgr.create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn spawn_player(mgr: &mut MapManager, low: i64, pos: Position) -> ObjectGuid {
    let guid = ObjectGuid::create_player(1, low);
    let mut p = Player::new(Some(1), false);
    p.unit_mut().world_mut().object_mut().create(guid);
    p.unit_mut().world_mut().set_map(0, 0).unwrap();
    p.unit_mut().world_mut().relocate(pos);
    p.unit_mut().world_mut().set_active(true);
    mgr.create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
        .unwrap();
    guid
}

#[test]
fn p2_98_create_conversation_enforces_actors_privacy_and_locale_durations() {
    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9801, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let p1 = spawn_player(&mut mgr, 101, Position::new(5.0, 6.0, 0.0, 1.0));
    let store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        [
            ConversationLineEntryLikeCpp {
                id: 1,
                additional_duration_ms: 1_200,
                next_conversation_line_id: 2,
                ..Default::default()
            },
            ConversationLineEntryLikeCpp {
                id: 2,
                additional_duration_ms: 800,
                next_conversation_line_id: 0,
                ..Default::default()
            },
        ],
        [
            ConversationLineTemplateLikeCpp {
                id: 1,
                ui_camera_id: 10,
                actor_idx: 0,
                flags: 0,
                chat_type: 0,
            },
            ConversationLineTemplateLikeCpp {
                id: 2,
                ui_camera_id: 11,
                actor_idx: 1,
                flags: 1,
                chat_type: 0,
            },
        ],
        [
            ConversationActorRowLikeCpp {
                conversation_id: 10,
                conversation_actor_id: 1,
                idx: 0,
                active_player_object: 1,
                ..Default::default()
            },
            ConversationActorRowLikeCpp {
                conversation_id: 10,
                conversation_actor_id: 2,
                idx: 1,
                creature_id: 500,
                ..Default::default()
            },
            ConversationActorRowLikeCpp {
                conversation_id: 11,
                conversation_actor_id: 1,
                idx: 0,
                active_player_object: 1,
                ..Default::default()
            },
        ],
        [
            ConversationTemplateRowLikeCpp {
                id: 10,
                first_line_id: 1,
                texture_kit_id: 77,
                flags: 0,
                script_name: String::new(),
            },
            // Missing actor idx 1 without AllowWithoutSpawnedActor -> rejected.
            ConversationTemplateRowLikeCpp {
                id: 11,
                first_line_id: 1,
                texture_kit_id: 0,
                flags: 0,
                script_name: String::new(),
            },
            // Missing actors with AllowWithoutSpawnedActor -> accepted.
            ConversationTemplateRowLikeCpp {
                id: 12,
                first_line_id: 1,
                texture_kit_id: 0,
                flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
                script_name: String::new(),
            },
        ],
        |id| id == 500,
        |_| false,
        |_| true,
    ));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_conversations_like_cpp(store);
    let target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: vec![p1],
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        11,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 0);

    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        10,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        12,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 2);
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);

    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guids = map
        .nearby_cell_guids_like_cpp(5.0, 6.0, 10.0)
        .grid
        .conversations;
    assert_eq!(conv_guids.len(), 2);
    for g in conv_guids {
        map.with_conversation_like_cpp(g, |c| {
            assert_eq!(c.private_object_owner(), p1);
            assert_eq!(c.duration_ms(), 12_000);
            assert_eq!(c.last_line_end_time(0), Some(2_000));
            assert_eq!(c.line_start_time(0, 2), Some(1_200));
        })
        .unwrap();
    }
}

#[test]
fn p2_98_personal_clone_replaces_for_owner_resumes_action_list_and_cleans_up() {
    let mut mgr = MapManager::new(300_000, 10);
    let orig = spawn_creature(&mut mgr, 9802, 1, Position::new(10.0, 0.0, 0.0, 0.0));
    let p1 = spawn_player(&mut mgr, 201, Position::new(11.0, 0.0, 0.0, 0.0));
    let p2 = spawn_player(&mut mgr, 202, Position::new(12.0, 0.0, 0.0, 0.0));

    let al1 = SmartScriptHolder {
        entry_or_guid: 9802,
        source_type: SmartScriptType::TimedActionList,
        event_id: 1,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::Update as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::SetFaction as u8,
        action_params: [35, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let store = Arc::new(SmartScriptStore::from_rows(vec![al1]));
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store.clone());
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    state.start_clone_timed_action_list_like_cpp((0, 0, orig), 9802, 9802, 1, 2, Some(p1), &store);
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let pos_target = SmartTargetSpec {
        target_type: SmartTargetType::Position,
        params: [0; 4],
        position: Position::new(20.0, 3.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };

    // Invalid summon_type rejected.
    apply_smart_become_personal_clone_for_player_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        orig,
        0,
        10_000,
        9802,
        0,
        &pos_target,
        Position::new(20.0, 3.0, 0.0, 0.0),
        Some(p1),
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 0);

    apply_smart_become_personal_clone_for_player_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        orig,
        1,
        10_000,
        9802,
        0,
        &pos_target,
        Position::new(20.0, 3.0, 0.0, 0.0),
        Some(p1),
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);
    let ((_, _, clone_guid), (tracked_orig, tracked_owner)) = state.personal_clone_entries()[0];
    assert_eq!((tracked_orig, tracked_owner), (orig, p1));

    {
        let map = mgr.find_map(0, 0).unwrap().map();
        let o = map.get_typed_creature(orig).unwrap();
        let c = map.get_typed_creature(clone_guid).unwrap();
        assert_eq!(c.position().x, 20.0);
        assert!(
            o.unit()
                .world()
                .smooth_phasing_like_cpp()
                .unwrap()
                .is_being_replaced_for_seer_like_cpp(p1)
        );
        assert!(
            !o.unit()
                .world()
                .smooth_phasing_like_cpp()
                .unwrap()
                .is_being_replaced_for_seer_like_cpp(p2)
        );
        assert!(
            c.unit()
                .world()
                .smooth_phasing_like_cpp()
                .unwrap()
                .is_replacing_like_cpp(orig)
        );
    }
    let resumed = state.get_mut(0, 0, clone_guid).unwrap().on_update(
        1,
        &SmartEventContext::default(),
        Some(&store),
    );
    assert!(matches!(
        resumed.as_slice(),
        [SmartActionOutput::SetFaction { faction_id: 35, .. }]
    ));

    // Removing the clone clears smooth-phasing replacement on the original.
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .remove_from_map_like_cpp(clone_guid, true)
        .unwrap();
    summary.visibility_dirty_maps.clear();
    reconcile_removed_personal_clones_like_cpp(&mut mgr, &mut state, &mut summary);
    assert!(state.personal_clones_is_empty());
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);
    let o = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(orig)
        .unwrap();
    assert!(
        !o.unit()
            .world()
            .smooth_phasing_like_cpp()
            .unwrap()
            .is_being_replaced_for_seer_like_cpp(p1)
    );
}

#[test]
fn p2_98_equip_and_load_equipment_resolve_closest_creature() {
    let mut mgr = MapManager::new(300_000, 10);
    let src = spawn_creature(&mut mgr, 9810, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let near = spawn_creature(&mut mgr, 9811, 2, Position::new(3.0, 0.0, 0.0, 0.0));
    let target = SmartTargetSpec {
        target_type: SmartTargetType::ClosestCreature,
        params: [9811, 20, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_equip_like_cpp(
        &mut mgr,
        0,
        0,
        src,
        0,
        0b001,
        [12345, 0, 0],
        &target,
        None,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(near)
            .unwrap()
            .unit()
            .data()
            .virtual_items[0]
            .item_id,
        12345
    );

    let eq_store = CreatureEquipmentStoreLikeCpp::from_entries([(
        9811,
        2,
        CreatureEquipmentInfoLikeCpp {
            items: [
                CreatureEquipmentItemLikeCpp {
                    item_id: 54321,
                    appearance_mod_id: 0,
                    item_visual: 0,
                },
                CreatureEquipmentItemLikeCpp::default(),
                CreatureEquipmentItemLikeCpp::default(),
            ],
        },
    )]);
    apply_smart_load_equipment_like_cpp(
        &mut mgr,
        0,
        0,
        src,
        2,
        true,
        &target,
        Some(&eq_store),
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 2);
    assert_eq!(
        mgr.find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(near)
            .unwrap()
            .unit()
            .data()
            .virtual_items[0]
            .item_id,
        54321
    );
}

#[test]
fn p2_101_conversation_line_conditions_filter_lines_before_accumulating_durations() {
    use wow_constants::conditions::{ConditionSourceType, ConditionType};
    use wow_data::{Condition, ConditionEntriesByTypeStore};

    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9820, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let p1 = spawn_player(&mut mgr, 301, Position::new(2.0, 2.0, 0.0, 0.0));
    let store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        [
            ConversationLineEntryLikeCpp {
                id: 101,
                additional_duration_ms: 1_000,
                next_conversation_line_id: 102,
                ..Default::default()
            },
            ConversationLineEntryLikeCpp {
                id: 102,
                additional_duration_ms: 700,
                next_conversation_line_id: 103,
                ..Default::default()
            },
            ConversationLineEntryLikeCpp {
                id: 103,
                additional_duration_ms: 500,
                next_conversation_line_id: 0,
                ..Default::default()
            },
        ],
        [
            ConversationLineTemplateLikeCpp {
                id: 101,
                ui_camera_id: 1,
                actor_idx: 0,
                flags: 0,
                chat_type: 0,
            },
            ConversationLineTemplateLikeCpp {
                id: 102,
                ui_camera_id: 2,
                actor_idx: 0,
                flags: 0,
                chat_type: 0,
            },
            ConversationLineTemplateLikeCpp {
                id: 103,
                ui_camera_id: 3,
                actor_idx: 0,
                flags: 0,
                chat_type: 0,
            },
        ],
        [],
        [ConversationTemplateRowLikeCpp {
            id: 20,
            first_line_id: 101,
            texture_kit_id: 0,
            flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
            script_name: String::new(),
        }],
        |_| false,
        |_| false,
        |_| true,
    ));
    let mut conds = ConditionEntriesByTypeStore::default();
    // Line 101 requires map 1 (unmet on map 0) -> skipped, must not advance `last_end`.
    conds.add_condition_like_cpp(Condition {
        source_type: ConditionSourceType::ConversationLine,
        source_entry: 101,
        condition_type: ConditionType::MapId,
        condition_value1: 1,
        ..Condition::default()
    });
    // Line 102: ElseGroup 0 fails (map 1), ElseGroup 1 passes (map 0) -> included at t = 0.
    conds.add_condition_like_cpp(Condition {
        source_type: ConditionSourceType::ConversationLine,
        source_entry: 102,
        else_group: 0,
        condition_type: ConditionType::MapId,
        condition_value1: 1,
        ..Condition::default()
    });
    conds.add_condition_like_cpp(Condition {
        source_type: ConditionSourceType::ConversationLine,
        source_entry: 102,
        else_group: 1,
        condition_type: ConditionType::MapId,
        condition_value1: 0,
        ..Condition::default()
    });
    // Line 103: no condition -> included at t = 700.
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_conversations_like_cpp(store)
        .with_condition_store_like_cpp(Arc::new(conds));
    let target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: vec![p1],
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        20,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);

    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guids = map
        .nearby_cell_guids_like_cpp(2.0, 2.0, 10.0)
        .grid
        .conversations;
    assert_eq!(conv_guids.len(), 1);
    let conv_guid = *conv_guids.iter().next().unwrap();
    map.with_conversation_like_cpp(conv_guid, |c| {
        let ids_and_times: Vec<_> = c
            .data()
            .lines
            .iter()
            .map(|l| (l.conversation_line_id, l.start_time))
            .collect();
        assert_eq!(ids_and_times, vec![(102, 0), (103, 700)]);
        assert_eq!(c.last_line_end_time(0), Some(1_200));
        assert_eq!(c.line_start_time(0, 101), None);
    })
    .unwrap();
}

#[test]
fn p2_105_conversation_line_conditions_evaluate_player_unit_aura_quest_and_achievement() {
    use std::collections::{BTreeMap, BTreeSet};
    use std::time::Instant;
    use wow_constants::conditions::{ComparisonType, ConditionSourceType, ConditionType};
    use wow_constants::quest::QUEST_STATUS_INCOMPLETE_LIKE_CPP;
    use wow_constants::{Gender, Team};
    use wow_data::{Condition, ConditionEntriesByTypeStore};
    use wow_entities::{
        AppliedAuraRef, AuraApplicationLikeCpp, PlayerAchievementRecord, PlayerQuestStatusRecord,
    };

    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9821, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let p1 = spawn_player(&mut mgr, 302, Position::new(2.0, 2.0, 0.0, 0.0));
    {
        let player = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p1)
            .unwrap();
        player.unit_mut().set_level(80);
        // Human (1, Alliance) Warrior (1), Female (1).
        player.set_race_class_gender(1, 1, Gender::Female);
        player
            .gameplay_state_mut()
            .quests
            .replace_rewarded_quest_ids_like_cpp(BTreeSet::from([5001]));
        player
            .gameplay_state_mut()
            .quests
            .replace_statuses_like_cpp(
                BTreeMap::from([(
                    5002,
                    PlayerQuestStatusRecord {
                        quest_id: 5002,
                        status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                        explored: false,
                        accept_time_secs: 0,
                        end_time_secs: 0,
                        objective_counts: Vec::new(),
                        slot: 0,
                    },
                )]),
                true,
            );
        // Completed achievements are stored with `completed_at: None` — must still match!
        player
            .gameplay_state_mut()
            .achievements
            .push(PlayerAchievementRecord {
                achievement_id: 4576,
                completed_at: None,
            });
        // Visible aura with effect index 2 set (`1 << 2 = 4`).
        player.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id: 60_001,
            difficulty_id: 0,
            caster_guid: p1,
            slot: 0,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1 << 2,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        // Hidden/applied aura with effect index 1 set (`1 << 1 = 2`).
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_applied(AppliedAuraRef {
                spell_id: 60_002,
                caster_guid: p1,
                slot: 1,
                effect_mask: 1 << 1,
            });
    }

    let line_ids: Vec<u32> = (201..=214).collect();
    let db2_lines: Vec<_> = line_ids
        .iter()
        .enumerate()
        .map(|(i, &id)| ConversationLineEntryLikeCpp {
            id,
            additional_duration_ms: 100,
            next_conversation_line_id: line_ids.get(i + 1).copied().unwrap_or(0) as u16,
            ..Default::default()
        })
        .collect();
    let tpl_lines: Vec<_> = line_ids
        .iter()
        .map(|&id| ConversationLineTemplateLikeCpp {
            id,
            ui_camera_id: 1,
            actor_idx: 0,
            flags: 0,
            chat_type: 0,
        })
        .collect();
    let store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        db2_lines,
        tpl_lines,
        [],
        [ConversationTemplateRowLikeCpp {
            id: 21,
            first_line_id: 201,
            texture_kit_id: 0,
            flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
            script_name: String::new(),
        }],
        |_| false,
        |_| false,
        |_| true,
    ));

    let mut conds = ConditionEntriesByTypeStore::default();
    let mut add = |entry: i32, ty: ConditionType, v1: u32, v2: u32| {
        conds.add_condition_like_cpp(Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: entry,
            condition_type: ty,
            condition_value1: v1,
            condition_value2: v2,
            ..Condition::default()
        });
    };
    // Passing lines (201..=210, plus 214 unconditional fast-path):
    add(201, ConditionType::Level, 80, ComparisonType::HighEq as u32);
    add(202, ConditionType::Race, 1 << 0, 0); // Human
    add(203, ConditionType::Class, 1 << 0, 0); // Warrior
    add(204, ConditionType::Team, Team::Alliance as u32, 0);
    add(205, ConditionType::Gender, Gender::Female as u32, 0);
    add(206, ConditionType::QuestRewarded, 5001, 0);
    add(207, ConditionType::QuestTaken, 5002, 0);
    add(208, ConditionType::Achievement, 4576, 0);
    add(209, ConditionType::Aura, 60_001, 2); // visible effect_index 2
    add(210, ConditionType::Aura, 60_002, 1); // applied effect_index 1
    // Failing lines (211..=213):
    add(211, ConditionType::Level, 81, ComparisonType::HighEq as u32);
    add(212, ConditionType::Gender, Gender::Male as u32, 0);
    add(213, ConditionType::Aura, 60_001, 0); // wrong effect_index

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_conversations_like_cpp(store)
        .with_condition_store_like_cpp(Arc::new(conds));
    let target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: vec![p1],
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        21,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);
    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guid = *map
        .nearby_cell_guids_like_cpp(2.0, 2.0, 10.0)
        .grid
        .conversations
        .iter()
        .next()
        .unwrap();
    map.with_conversation_like_cpp(conv_guid, |c| {
        let kept: Vec<i32> = c
            .data()
            .lines
            .iter()
            .map(|l| l.conversation_line_id)
            .collect();
        assert_eq!(
            kept,
            vec![201, 202, 203, 204, 205, 206, 207, 208, 209, 210, 214]
        );
        assert_eq!(c.last_line_end_time(0), Some(1_100));
    })
    .unwrap();
}

#[test]
fn p2_107_conversation_line_conditions_evaluate_water_drunk_scene_skill_rep_and_unit_state() {
    use wow_constants::conditions::{ConditionSourceType, ConditionType};
    use wow_constants::reputation::ReputationRankLikeCpp;
    use wow_data::{Condition, ConditionEntriesByTypeStore};
    use wow_entities::{PlayerFactionStateLikeCpp, PlayerSkillLoadState, PlayerSkillRecord};
    use wow_world_core::session::LIQUID_MAP_IN_WATER_LIKE_CPP;

    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9822, 1, Position::ZERO);
    let p1 = spawn_player(&mut mgr, 303, Position::new(2.0, 2.0, 0.0, 0.0));
    {
        let player = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p1)
            .unwrap();
        player.unit_mut().add_unit_state(0x0010);
        player.set_inebriation_like_cpp(100); // drunken_state == 3 (Smashed)
        let gs = player.gameplay_state_mut();
        gs.liquid_status = LIQUID_MAP_IN_WATER_LIKE_CPP;
        gs.scenes.allocate_like_cpp(77, 0);
        gs.skills.push(PlayerSkillRecord {
            skill_line_id: 171,
            current_value: 450,
            max_value: 450,
            step: 6,
            profession_slot: 0,
            state: PlayerSkillLoadState::Unchanged,
        });
        gs.reputation
            .insert_faction_like_cpp(PlayerFactionStateLikeCpp {
                reputation_list_id: 1,
                faction_id: 72,
                standing: 42_000, // Exalted (7)
                ..Default::default()
            });
        // Standing 0 (Neutral=3), overridden by forced reaction Hostile (1).
        gs.reputation
            .insert_faction_like_cpp(PlayerFactionStateLikeCpp {
                reputation_list_id: 2,
                faction_id: 930,
                standing: 0,
                ..Default::default()
            });
        gs.reputation
            .set_forced_reaction_like_cpp(930, Some(ReputationRankLikeCpp::Hostile));
        // Forced-only faction without faction entry.
        gs.reputation
            .set_forced_reaction_like_cpp(1090, Some(ReputationRankLikeCpp::Honored));
    }

    let line_ids: Vec<u32> = (301..=310).collect();
    let store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        line_ids
            .iter()
            .enumerate()
            .map(|(i, &id)| ConversationLineEntryLikeCpp {
                id,
                additional_duration_ms: 100,
                next_conversation_line_id: line_ids.get(i + 1).copied().unwrap_or(0) as u16,
                ..Default::default()
            }),
        line_ids.iter().map(|&id| ConversationLineTemplateLikeCpp {
            id,
            ui_camera_id: 1,
            actor_idx: 0,
            flags: 0,
            chat_type: 0,
        }),
        [],
        [ConversationTemplateRowLikeCpp {
            id: 22,
            first_line_id: 301,
            texture_kit_id: 0,
            flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
            script_name: String::new(),
        }],
        |_| false,
        |_| false,
        |_| true,
    ));
    let mut conds = ConditionEntriesByTypeStore::default();
    let mut add = |entry: i32, ty: ConditionType, v1: u32, v2: u32| {
        conds.add_condition_like_cpp(Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: entry,
            condition_type: ty,
            condition_value1: v1,
            condition_value2: v2,
            ..Condition::default()
        });
    };
    add(301, ConditionType::InWater, 0, 0);
    add(302, ConditionType::UnitState, 0x0010, 0);
    add(303, ConditionType::DrunkenState, 2, 0);
    add(304, ConditionType::SceneInProgress, 77, 0);
    add(305, ConditionType::Skill, 171, 450);
    add(
        306,
        ConditionType::ReputationRank,
        72,
        1 << (ReputationRankLikeCpp::Exalted as u32),
    );
    add(
        307,
        ConditionType::ReputationRank,
        930,
        1 << (ReputationRankLikeCpp::Hostile as u32),
    );
    add(
        308,
        ConditionType::ReputationRank,
        1090,
        1 << (ReputationRankLikeCpp::Honored as u32),
    );
    // Negatives:
    add(
        309,
        ConditionType::ReputationRank,
        930,
        1 << (ReputationRankLikeCpp::Neutral as u32),
    );
    add(310, ConditionType::Item, 6948, 1);

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_conversations_like_cpp(store)
        .with_condition_store_like_cpp(Arc::new(conds));
    let target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::ZERO,
        invoker: None,
        stored: vec![p1],
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        22,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guid = *map
        .nearby_cell_guids_like_cpp(2.0, 2.0, 10.0)
        .grid
        .conversations
        .iter()
        .next()
        .unwrap();
    map.with_conversation_like_cpp(conv_guid, |c| {
        let kept: Vec<i32> = c
            .data()
            .lines
            .iter()
            .map(|l| l.conversation_line_id)
            .collect();
        assert_eq!(kept, vec![301, 302, 303, 304, 305, 306, 307, 308]);
    })
    .unwrap();
}

#[test]
fn p2_111_conversation_line_conditions_evaluate_equipped_items_gems_pet_type_and_quest_objectives()
{
    use wow_constants::conditions::{ConditionSourceType, ConditionType};
    use wow_core::guid::HighGuid;
    use wow_data::quest::{
        QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
        QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
        QuestObjective, QuestStore, QuestTemplate,
    };
    use wow_data::{Condition, ConditionEntriesByTypeStore};
    use wow_entities::{
        EQUIPMENT_SLOT_END, Item, Pet, PetType, PlayerInventoryItem, PlayerQuestStatusRecord,
        SocketedGem,
    };

    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9896, 200, Position::new(0.0, 0.0, 0.0, 0.0));
    let p1 = spawn_player(&mut mgr, 401, Position::new(2.0, 2.0, 0.0, 0.0));

    // Spawn a Hunter pet on the map and attach it to p1.
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 1500, 901);
    let mut pet = Pet::new(p1, PetType::Hunter);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(pet_guid);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(1500);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .set_map(0, 0)
        .unwrap();
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .relocate(Position::new(3.0, 2.0, 0.0, 0.0));
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
        .unwrap();

    // Equip an Item object with a socketed gem in slot 0, a lightweight equipment slot record in
    // slot 1, and a bag-slot record at EQUIPMENT_SLOT_END (must NOT match ItemEquipped).
    let eq_item_guid = ObjectGuid::create_item(1, 7001);
    let mut eq_item = Item::new(0);
    eq_item.object_mut().create(eq_item_guid);
    eq_item.object_mut().set_entry(40_100);
    eq_item.set_gems(vec![SocketedGem {
        item_id: 40_101,
        ..Default::default()
    }]);

    {
        let player = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p1)
            .unwrap();
        player.store_top_level_item(0, eq_item_guid).unwrap();
        let inv = player.inventory_runtime_mut_like_cpp();
        inv.store_item_object_like_cpp(eq_item);
        inv.inventory_items_mut().insert(
            1,
            PlayerInventoryItem {
                guid: ObjectGuid::create_item(1, 7002),
                entry_id: 40_102,
                db_guid: 7002,
                inventory_type: None,
            },
        );
        inv.inventory_items_mut().insert(
            EQUIPMENT_SLOT_END,
            PlayerInventoryItem {
                guid: ObjectGuid::create_item(1, 7003),
                entry_id: 40_103,
                db_guid: 7003,
                inventory_type: None,
            },
        );
        let gs = player.gameplay_state_mut();
        gs.pet_guid = Some(pet_guid);
        gs.quests.replace_statuses_like_cpp(
            std::collections::BTreeMap::from([(
                5001,
                PlayerQuestStatusRecord {
                    quest_id: 5001,
                    status: 3, // QUEST_STATUS_INCOMPLETE (in log)
                    explored: false,
                    accept_time_secs: 0,
                    end_time_secs: 0,
                    objective_counts: vec![4],
                    slot: 0,
                },
            )]),
            true,
        );
    }

    let quest_tpl = QuestTemplate {
        id: 5001,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 0,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 0,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: String::new(),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 0,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    };
    let mut quest_store = QuestStore::from_template_rows_like_cpp(vec![quest_tpl]);
    quest_store.apply_objective_rows_like_cpp(vec![QuestObjective {
        id: 88_001,
        quest_id: 5001,
        obj_type: 0,
        order: 0,
        storage_index: 0,
        object_id: 123,
        amount: 5,
        flags: 0,
        flags2: 0,
        progress_bar_weight: 0.0,
        description: String::new(),
        completion_effect: None,
    }]);

    let line_ids: Vec<u32> = (401..=408).collect();
    let store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        line_ids
            .iter()
            .enumerate()
            .map(|(i, &id)| ConversationLineEntryLikeCpp {
                id,
                additional_duration_ms: 100,
                next_conversation_line_id: line_ids.get(i + 1).copied().unwrap_or(0) as u16,
                ..Default::default()
            }),
        line_ids.iter().map(|&id| ConversationLineTemplateLikeCpp {
            id,
            ui_camera_id: 1,
            actor_idx: 0,
            flags: 0,
            chat_type: 0,
        }),
        [],
        [ConversationTemplateRowLikeCpp {
            id: 23,
            first_line_id: 401,
            texture_kit_id: 0,
            flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
            script_name: String::new(),
        }],
        |_| false,
        |_| false,
        |_| true,
    ));
    let mut conds = ConditionEntriesByTypeStore::default();
    let mut add = |entry: i32, ty: ConditionType, v1: u32, v3: u32| {
        conds.add_condition_like_cpp(Condition {
            source_type: ConditionSourceType::ConversationLine,
            source_entry: entry,
            condition_type: ty,
            condition_value1: v1,
            condition_value3: v3,
            ..Condition::default()
        });
    };
    add(401, ConditionType::ItemEquipped, 40_100, 0); // equipped Item object
    add(402, ConditionType::ItemEquipped, 40_101, 0); // socketed gem on equipped Item
    add(403, ConditionType::ItemEquipped, 40_102, 0); // lightweight equipment slot record
    add(
        404,
        ConditionType::PetType,
        1 << (PetType::Hunter as u32),
        0,
    ); // active Hunter pet
    add(405, ConditionType::QuestObjectiveProgress, 88_001, 4); // matching counter == 4
    // Negatives:
    add(406, ConditionType::ItemEquipped, 40_103, 0); // bag slot (not equipped)
    add(
        407,
        ConditionType::PetType,
        1 << (PetType::Summon as u32),
        0,
    ); // wrong pet type
    add(408, ConditionType::QuestObjectiveProgress, 88_001, 5); // mismatched counter

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_conversations_like_cpp(store)
        .with_condition_store_like_cpp(Arc::new(conds))
        .with_quest_store_like_cpp(Arc::new(quest_store));
    let target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        params: [0; 4],
        position: Position::ZERO,
        invoker: None,
        stored: vec![p1],
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_create_conversation_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        23,
        &target,
        &catalogs,
        &[],
        &mut summary,
    );
    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guid = *map
        .nearby_cell_guids_like_cpp(2.0, 2.0, 10.0)
        .grid
        .conversations
        .iter()
        .next()
        .unwrap();
    map.with_conversation_like_cpp(conv_guid, |c| {
        let kept: Vec<i32> = c
            .data()
            .lines
            .iter()
            .map(|l| l.conversation_line_id)
            .collect();
        assert_eq!(kept, vec![401, 402, 403, 404, 405]);
    })
    .unwrap();
}
