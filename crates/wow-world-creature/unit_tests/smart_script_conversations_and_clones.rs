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
    apply_smart_become_personal_clone_for_player_like_cpp, apply_smart_create_conversation_like_cpp,
    reconcile_removed_personal_clones_like_cpp,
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
            ConversationLineEntryLikeCpp { id: 1, additional_duration_ms: 1_200, next_conversation_line_id: 2, ..Default::default() },
            ConversationLineEntryLikeCpp { id: 2, additional_duration_ms: 800, next_conversation_line_id: 0, ..Default::default() },
        ],
        [
            ConversationLineTemplateLikeCpp { id: 1, ui_camera_id: 10, actor_idx: 0, flags: 0, chat_type: 0 },
            ConversationLineTemplateLikeCpp { id: 2, ui_camera_id: 11, actor_idx: 1, flags: 1, chat_type: 0 },
        ],
        [
            ConversationActorRowLikeCpp { conversation_id: 10, conversation_actor_id: 1, idx: 0, active_player_object: 1, ..Default::default() },
            ConversationActorRowLikeCpp { conversation_id: 10, conversation_actor_id: 2, idx: 1, creature_id: 500, ..Default::default() },
            ConversationActorRowLikeCpp { conversation_id: 11, conversation_actor_id: 1, idx: 0, active_player_object: 1, ..Default::default() },
        ],
        [
            ConversationTemplateRowLikeCpp { id: 10, first_line_id: 1, texture_kit_id: 77, flags: 0, script_name: String::new() },
            // Missing actor idx 1 without AllowWithoutSpawnedActor -> rejected.
            ConversationTemplateRowLikeCpp { id: 11, first_line_id: 1, texture_kit_id: 0, flags: 0, script_name: String::new() },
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
    apply_smart_create_conversation_like_cpp(&mut mgr, 0, 0, npc, 11, &target, &catalogs, &[], &mut summary);
    assert_eq!(summary.state_mutations, 0);

    apply_smart_create_conversation_like_cpp(&mut mgr, 0, 0, npc, 10, &target, &catalogs, &[], &mut summary);
    apply_smart_create_conversation_like_cpp(&mut mgr, 0, 0, npc, 12, &target, &catalogs, &[], &mut summary);
    assert_eq!(summary.state_mutations, 2);
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);

    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guids = map.nearby_cell_guids_like_cpp(5.0, 6.0, 10.0).grid.conversations;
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
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store.clone());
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
        &mut mgr, &mut state, 0, 0, orig, 0, 10_000, 9802, 0, &pos_target,
        Position::new(20.0, 3.0, 0.0, 0.0), Some(p1), &catalogs, &[], &mut summary,
    );
    assert_eq!(summary.state_mutations, 0);

    apply_smart_become_personal_clone_for_player_like_cpp(
        &mut mgr, &mut state, 0, 0, orig, 1, 10_000, 9802, 0, &pos_target,
        Position::new(20.0, 3.0, 0.0, 0.0), Some(p1), &catalogs, &[], &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);
    let ((_, _, clone_guid), (tracked_orig, tracked_owner)) = state.personal_clone_entries()[0];
    assert_eq!((tracked_orig, tracked_owner), (orig, p1));

    {
        let map = mgr.find_map(0, 0).unwrap().map();
        let o = map.get_typed_creature(orig).unwrap();
        let c = map.get_typed_creature(clone_guid).unwrap();
        assert_eq!(c.position().x, 20.0);
        assert!(o.unit().world().smooth_phasing_like_cpp().unwrap().is_being_replaced_for_seer_like_cpp(p1));
        assert!(!o.unit().world().smooth_phasing_like_cpp().unwrap().is_being_replaced_for_seer_like_cpp(p2));
        assert!(c.unit().world().smooth_phasing_like_cpp().unwrap().is_replacing_like_cpp(orig));
    }
    let resumed = state
        .get_mut(0, 0, clone_guid)
        .unwrap()
        .on_update(1, &SmartEventContext::default(), Some(&store));
    assert!(matches!(resumed.as_slice(), [SmartActionOutput::SetFaction { faction_id: 35, .. }]));

    // Removing the clone clears smooth-phasing replacement on the original.
    mgr.find_map_mut(0, 0).unwrap().map_mut().remove_from_map_like_cpp(clone_guid, true).unwrap();
    summary.visibility_dirty_maps.clear();
    reconcile_removed_personal_clones_like_cpp(&mut mgr, &mut state, &mut summary);
    assert!(state.personal_clones_is_empty());
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);
    let o = mgr.find_map(0, 0).unwrap().map().get_typed_creature(orig).unwrap();
    assert!(!o.unit().world().smooth_phasing_like_cpp().unwrap().is_being_replaced_for_seer_like_cpp(p1));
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
    apply_smart_equip_like_cpp(&mut mgr, 0, 0, src, 0, 0b001, [12345, 0, 0], &target, None, &[], &mut summary);
    assert_eq!(summary.state_mutations, 1);
    assert_eq!(
        mgr.find_map(0, 0).unwrap().map().get_typed_creature(near).unwrap().unit().data().virtual_items[0].item_id,
        12345
    );

    let eq_store = CreatureEquipmentStoreLikeCpp::from_entries([(
        9811,
        2,
        CreatureEquipmentInfoLikeCpp {
            items: [
                CreatureEquipmentItemLikeCpp { item_id: 54321, appearance_mod_id: 0, item_visual: 0 },
                CreatureEquipmentItemLikeCpp::default(),
                CreatureEquipmentItemLikeCpp::default(),
            ],
        },
    )]);
    apply_smart_load_equipment_like_cpp(&mut mgr, 0, 0, src, 2, true, &target, Some(&eq_store), &[], &mut summary);
    assert_eq!(summary.state_mutations, 2);
    assert_eq!(
        mgr.find_map(0, 0).unwrap().map().get_typed_creature(near).unwrap().unit().data().virtual_items[0].item_id,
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
            ConversationLineEntryLikeCpp { id: 101, additional_duration_ms: 1_000, next_conversation_line_id: 102, ..Default::default() },
            ConversationLineEntryLikeCpp { id: 102, additional_duration_ms: 700, next_conversation_line_id: 103, ..Default::default() },
            ConversationLineEntryLikeCpp { id: 103, additional_duration_ms: 500, next_conversation_line_id: 0, ..Default::default() },
        ],
        [
            ConversationLineTemplateLikeCpp { id: 101, ui_camera_id: 1, actor_idx: 0, flags: 0, chat_type: 0 },
            ConversationLineTemplateLikeCpp { id: 102, ui_camera_id: 2, actor_idx: 0, flags: 0, chat_type: 0 },
            ConversationLineTemplateLikeCpp { id: 103, ui_camera_id: 3, actor_idx: 0, flags: 0, chat_type: 0 },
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
    apply_smart_create_conversation_like_cpp(&mut mgr, 0, 0, npc, 20, &target, &catalogs, &[], &mut summary);
    assert_eq!(summary.state_mutations, 1);

    let map = mgr.find_map(0, 0).unwrap().map();
    let conv_guids = map.nearby_cell_guids_like_cpp(2.0, 2.0, 10.0).grid.conversations;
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
