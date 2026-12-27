// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.135 integration tests (`L7` / `L15`):
//! 1. SmartAI temporary-summon lifecycle callbacks (`SMART_EVENT_SUMMONED_UNIT_DIES = 82`,
//!    `SMART_EVENT_SUMMON_DESPAWNED = 35` for both timer expiry and corpse decay) and
//!    `BossAI::SummonedCreatureDespawn` (`SummonList` pruning outside `MapManager`).
//! 2. Final two 3.4.3 `Map::ScriptsProcess` commands:
//!    - `SCRIPT_COMMAND_QUEST_EXPLORED` (`7`, pass + range fail + dead-creature timed fail)
//!    - `SCRIPT_COMMAND_CREATE_ITEM` (`17`, stack create, stack merge, and failure packet)

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::item::{InventoryType, ItemBondingType, ItemClass};
use wow_constants::object::TempSummonType;
use wow_constants::{DeathState, InventoryResult, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::item::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_data::{EventScriptStepLikeCpp, EventScriptStoreLikeCpp, ScriptCommandLikeCpp};
use wow_entities::{Creature, MapObjectRecord, Player, PlayerQuestStatusRecord};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::clear_scheduled_event_scripts_for_tests_like_cpp;
use wow_world::session::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, BossEncounterPostLifecycleConfigLikeCpp,
    CreatureExecutionAdmissionLikeCpp, CreatureExecutionOwnerLikeCpp, CreatureTextCatalogsLikeCpp,
    SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    deliver_admitted_creature_lifecycle_talks_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    SmartScriptTriggeredGameEventLikeCpp, summon_temporary_creature_with_type_like_cpp,
};
use wow_world_instances::{
    NPC_PATCHWERK_LIKE_CPP, RaidDifficultyLikeCpp, engage_active_boss_encounter_like_cpp,
    evade_active_boss_encounter_like_cpp, global_active_boss_encounter_registry_like_cpp,
    register_active_boss_encounter_summon_like_cpp,
};

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let op = u16::from_le_bytes([bytes[0], bytes[1]]);
            out.push((op, bytes));
        }
    }
    out
}

fn spawn_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
    quests: &[(u32, u8, i64)],
) -> (flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        p.unit_mut().world_mut().relocate(pos);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(5_000);
        p.unit_mut().set_health(5_000);
        p.set_inventory_slot_count(16);
        for (slot_idx, &(quest_id, status, end_time_secs)) in quests.iter().enumerate() {
            let slot = slot_idx as u8;
            p.gameplay_state_mut().quests.insert_status_like_cpp(
                quest_id,
                PlayerQuestStatusRecord {
                    quest_id,
                    status,
                    explored: false,
                    accept_time_secs: 0,
                    end_time_secs,
                    objective_counts: Vec::new(),
                    slot,
                },
            );
            let _ = p.set_quest_slot_like_cpp(slot, quest_id);
        }
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        guid.counter() as u32,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    (send_rx, realm_rx)
}

fn empty_phases() -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
    AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: Vec::new(),
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: Vec::new(),
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    }
}

fn spawn_creature(
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    entry: u32,
    map_id: u16,
    instance_id: u32,
    pos: Position,
    alive: bool,
) {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_max_health(5_000);
    c.set_ai_identity_runtime(entry, 14, 0, 0);
    if alive {
        c.unit_mut().set_health(5_000);
        c.unit_mut().set_death_state(DeathState::Alive);
    } else {
        c.unit_mut().set_health(0);
        c.unit_mut().set_death_state(DeathState::Dead);
    }
    let mut mgr = manager.lock().unwrap();
    let map = mgr.create_world_map(u32::from(map_id), instance_id);
    map.map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
}

fn make_quest_template(id: u32, limit_time_secs: i64) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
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
        limit_time_secs,
        expansion: 2,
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
        log_title: format!("Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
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
    }
}

fn smart_row(
    entry: i64,
    id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    action_type: SmartActionType,
    action_params: [u32; 7],
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: entry,
        source_type: SmartScriptType::Creature,
        event_id: id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params,
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params,
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

#[test]
fn smartai_summon_dies_and_despawned_callbacks_and_boss_summon_list_cleanup() {
    let map_id = 533u16;
    let instance_id = 135_001u32;
    let summoner_entry = 40_050u32;
    let add_entry = 40_100u32;
    let pos = Position::new(100.0, 200.0, 10.0, 0.0);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    let summoner_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, map_id, 0, summoner_entry, 5001);
    let boss_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        map_id,
        0,
        NPC_PATCHWERK_LIKE_CPP,
        5002,
    );
    spawn_creature(
        &manager,
        summoner_guid,
        summoner_entry,
        map_id,
        instance_id,
        pos,
        true,
    );
    spawn_creature(
        &manager,
        boss_guid,
        NPC_PATCHWERK_LIKE_CPP,
        map_id,
        instance_id,
        pos,
        true,
    );

    // Engage boss and summon 2 adds: one timed (`500ms`) and one long-lived (`60_000ms`).
    let boss_reg = global_active_boss_encounter_registry_like_cpp();
    let _ = engage_active_boss_encounter_like_cpp(
        boss_reg,
        map_id,
        instance_id,
        boss_guid,
        NPC_PATCHWERK_LIKE_CPP,
        RaidDifficultyLikeCpp::Normal10,
    );

    let smart_store = Arc::new(SmartScriptStore::from_rows(vec![
        smart_row(
            i64::from(summoner_entry),
            0,
            SmartEventType::SummonedUnitDies,
            [add_entry, 0, 0, 0, 0],
            SmartActionType::SetFaction,
            [35, 0, 0, 0, 0, 0, 0],
        ),
        smart_row(
            i64::from(summoner_entry),
            1,
            SmartEventType::SummonDespawned,
            [add_entry, 0, 0, 0, 0],
            SmartActionType::SetFaction,
            [14, 0, 0, 0, 0, 0, 0],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(smart_store)
        .with_post_lifecycle_hook_like_cpp(boss_encounter_post_lifecycle_hook_like_cpp(
            BossEncounterPostLifecycleConfigLikeCpp::default(),
        ));

    let (add_dead_guid, add_timed_guid, boss_add_short, boss_add_long) = {
        let mut mgr = manager.lock().unwrap();
        let g1 = summon_temporary_creature_with_type_like_cpp(
            &mut mgr,
            map_id,
            instance_id,
            summoner_guid,
            add_entry,
            Some(pos),
            TempSummonType::ManualDespawn,
            0,
            false,
            None,
            None,
        )
        .expect("summon 1");
        let g2 = summon_temporary_creature_with_type_like_cpp(
            &mut mgr,
            map_id,
            instance_id,
            summoner_guid,
            add_entry,
            Some(pos),
            TempSummonType::TimedDespawn,
            500,
            false,
            None,
            None,
        )
        .expect("summon 2");
        let b1 = summon_temporary_creature_with_type_like_cpp(
            &mut mgr,
            map_id,
            instance_id,
            boss_guid,
            add_entry,
            Some(pos),
            TempSummonType::TimedDespawn,
            500,
            false,
            None,
            None,
        )
        .expect("boss summon short");
        let b2 = summon_temporary_creature_with_type_like_cpp(
            &mut mgr,
            map_id,
            instance_id,
            boss_guid,
            add_entry,
            Some(pos),
            TempSummonType::TimedDespawn,
            60_000,
            false,
            None,
            None,
        )
        .expect("boss summon long");
        (g1, g2, b1, b2)
    };
    assert!(register_active_boss_encounter_summon_like_cpp(
        boss_reg,
        map_id,
        instance_id,
        boss_guid,
        boss_add_short,
    ));
    assert!(register_active_boss_encounter_summon_like_cpp(
        boss_reg,
        map_id,
        instance_id,
        boss_guid,
        boss_add_long,
    ));

    // 1. Kill `add_dead_guid` -> summoner fires `SMART_EVENT_SUMMONED_UNIT_DIES` (`faction = 35`).
    let mut phases_die = empty_phases();
    phases_die
        .lifecycle
        .died_guids_like_cpp
        .push((map_id, instance_id, add_dead_guid));
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &phases_die,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    {
        let mgr = manager.lock().unwrap();
        let summoner = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_creature(summoner_guid)
            .unwrap();
        assert_eq!(
            summoner.unit().data().faction_template,
            35,
            "SummonedUnitDies must fire SetFaction(35) on summoner"
        );
    }

    // 2. Advance 600ms -> `add_timed_guid` and `boss_add_short` expire; summoner fires
    // `SMART_EVENT_SUMMON_DESPAWNED` (`faction = 14`), and boss `SummonList` prunes `boss_add_short`
    // while retaining `boss_add_long`.
    let mut phases_tick = empty_phases();
    phases_tick.admitted_diff_ms = 600;
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &phases_tick,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(map_id), instance_id).unwrap().map();
        assert!(map.get_typed_creature(add_timed_guid).is_none());
        assert!(map.get_typed_creature(boss_add_short).is_none());
        assert!(map.get_typed_creature(boss_add_long).is_some());
        assert_eq!(
            map.get_typed_creature(summoner_guid)
                .unwrap()
                .unit()
                .data()
                .faction_template,
            14,
            "SummonDespawned must fire SetFaction(14) on summoner"
        );
    }

    // Evade boss and confirm ONLY `boss_add_long` remains in `SummonList` (proving `boss_add_short`
    // was pruned via `BossAI::SummonedCreatureDespawn`).
    let evade_summary =
        evade_active_boss_encounter_like_cpp(boss_reg, map_id, instance_id, boss_guid)
            .expect("boss was active");
    assert_eq!(evade_summary.summons_to_despawn, vec![boss_add_long]);

    // 3. Corpse-decay unsummon path (`phases.lifecycle.despawned_temp_summons_like_cpp`) also
    // fires `SMART_EVENT_SUMMON_DESPAWNED` (`faction = 14` after resetting to `1`).
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr
            .find_map_mut(u32::from(map_id), instance_id)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(summoner_guid, |c| c.unit_mut().set_faction(1));
    }
    let mut phases_corpse = empty_phases();
    phases_corpse
        .lifecycle
        .despawned_temp_summons_like_cpp
        .push((map_id, instance_id, add_dead_guid, add_entry, summoner_guid));
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &phases_corpse,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    {
        let mgr = manager.lock().unwrap();
        assert_eq!(
            mgr.find_map(u32::from(map_id), instance_id)
                .unwrap()
                .map()
                .get_typed_creature(summoner_guid)
                .unwrap()
                .unit()
                .data()
                .faction_template,
            14,
            "Corpse-decay unsummon must also fire SMART_EVENT_SUMMON_DESPAWNED"
        );
    }
}

#[test]
fn script_command_quest_explored_completes_within_range_and_fails_on_distance_or_dead_creature() {
    clear_scheduled_event_scripts_for_tests_like_cpp();
    let map_id = 571u16;
    let instance_id = 135_002u32;
    let p_guid = ObjectGuid::create_player(1, 135_201);
    let alive_near =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, map_id, 0, 40_201, 6001);
    let alive_far =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, map_id, 0, 40_202, 6002);
    let dead_near =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, map_id, 0, 40_203, 6003);

    let q_pass = 90_101u32;
    let q_far = 90_102u32;
    let q_dead_timed = 90_103u32;

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    let (_inst_rx, realm_rx) = spawn_player(
        &manager,
        &registry,
        p_guid,
        "Explorer",
        map_id,
        instance_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        &[(q_pass, 3, 0), (q_far, 3, 0), (q_dead_timed, 3, 999_999)],
    );
    spawn_creature(
        &manager,
        alive_near,
        40_201,
        map_id,
        instance_id,
        Position::new(10.0, 0.0, 0.0, 0.0),
        true,
    );
    spawn_creature(
        &manager,
        alive_far,
        40_202,
        map_id,
        instance_id,
        Position::new(50.0, 0.0, 0.0, 0.0),
        true,
    );
    spawn_creature(
        &manager,
        dead_near,
        40_203,
        map_id,
        instance_id,
        Position::new(2.0, 0.0, 0.0, 0.0),
        false,
    );

    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![
        make_quest_template(q_pass, 0),
        make_quest_template(q_far, 0),
        make_quest_template(q_dead_timed, 300),
    ]));
    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        vec![
            EventScriptStepLikeCpp {
                event_id: 135_101,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::QuestExplored,
                datalong: q_pass,
                datalong2: 30,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            EventScriptStepLikeCpp {
                event_id: 135_102,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::QuestExplored,
                datalong: q_far,
                datalong2: 10,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            EventScriptStepLikeCpp {
                event_id: 135_103,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::QuestExplored,
                datalong: q_dead_timed,
                datalong2: 30,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ],
        Vec::new(),
    ));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_quest_store_like_cpp(quest_store)
        .with_event_scripts_like_cpp(event_scripts);

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary.triggered_game_events.extend([
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_101,
            source_guid: Some(alive_near),
            target_guid: Some(p_guid),
        },
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_102,
            source_guid: Some(alive_far),
            target_guid: Some(p_guid),
        },
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_103,
            source_guid: Some(dead_near),
            target_guid: Some(p_guid),
        },
    ]);
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&summary),
        &mut dirty,
    );
    let _ = wow_world_creature::deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_player(p_guid)
            .unwrap();
        let st_pass = p.gameplay_state().quests.status_like_cpp(q_pass).unwrap();
        assert!(st_pass.explored);
        assert_eq!(st_pass.status, 1, "q_pass must transition to COMPLETE");
        let st_far = p.gameplay_state().quests.status_like_cpp(q_far).unwrap();
        assert_eq!(st_far.status, 5, "q_far must transition to FAILED");
        let st_dead = p
            .gameplay_state()
            .quests
            .status_like_cpp(q_dead_timed)
            .unwrap();
        assert_eq!(st_dead.status, 5, "q_dead_timed must transition to FAILED");
        assert_eq!(
            st_dead.end_time_secs, 0,
            "timed fail must clear end_time_secs"
        );
    }

    let realm_pkts = drain_packets(&realm_rx);
    let (_, complete_bytes) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::QuestUpdateComplete as u16)
        .expect("SMSG_QUEST_UPDATE_COMPLETE on realm");
    assert_eq!(
        WorldPacket::from_bytes(&complete_bytes[2..])
            .read_uint32()
            .unwrap(),
        q_pass
    );
    let (_, fail_bytes) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::QuestGiverQuestFailed as u16)
        .expect("SMSG_QUEST_GIVER_QUEST_FAILED on realm");
    let mut fpkt = WorldPacket::from_bytes(&fail_bytes[2..]);
    assert_eq!(fpkt.read_uint32().unwrap(), q_far);
    assert_eq!(fpkt.read_uint32().unwrap(), InventoryResult::Ok as u32);
    let (_, timer_bytes) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::QuestUpdateFailedTimer as u16)
        .expect("SMSG_QUEST_UPDATE_FAILED_TIMER on realm");
    assert_eq!(
        WorldPacket::from_bytes(&timer_bytes[2..])
            .read_uint32()
            .unwrap(),
        q_dead_timed
    );
}

fn sparse_entry(stackable: i32, max_count: i32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable,
        max_count,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: ItemBondingType::None as u8,
        container_slots: 0,
        inventory_type: InventoryType::NonEquip as i8,
    }
}

fn item_rec(id: u32) -> ItemRecord {
    ItemRecord {
        id,
        class_id: ItemClass::Miscellaneous as u8,
        subclass_id: 0,
        material: 0,
        inventory_type: InventoryType::NonEquip as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

#[test]
fn script_command_create_item_stores_merges_and_emits_push_or_failure_on_realm() {
    clear_scheduled_event_scripts_for_tests_like_cpp();
    let map_id = 571u16;
    let instance_id = 135_003u32;
    let p_guid = ObjectGuid::create_player(1, 135_301);
    let item_stack = 50_100u32;
    let item_unique = 50_101u32;

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    let (_inst_rx, realm_rx) = spawn_player(
        &manager,
        &registry,
        p_guid,
        "ItemReceiver",
        map_id,
        instance_id,
        Position::new(10.0, 10.0, 0.0, 0.0),
        &[],
    );

    let item_store = Arc::new(ItemStore::from_records([
        item_rec(item_stack),
        item_rec(item_unique),
    ]));
    let item_stats_store = Arc::new(ItemStatsStore::from_sparse_templates([
        (item_stack, sparse_entry(5, 0)),
        (item_unique, sparse_entry(1, 1)),
    ]));
    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        vec![
            EventScriptStepLikeCpp {
                event_id: 135_201,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CreateItem,
                datalong: item_stack,
                datalong2: 3,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            EventScriptStepLikeCpp {
                event_id: 135_202,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CreateItem,
                datalong: item_stack,
                datalong2: 2,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            EventScriptStepLikeCpp {
                event_id: 135_203,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::CreateItem,
                datalong: item_unique,
                datalong2: 2,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ],
        Vec::new(),
    ));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_item_stores_like_cpp(item_store, item_stats_store)
        .with_event_scripts_like_cpp(event_scripts);

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary.triggered_game_events.extend([
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_201,
            source_guid: None,
            target_guid: Some(p_guid),
        },
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_202,
            source_guid: None,
            target_guid: Some(p_guid),
        },
        SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id: 135_203,
            source_guid: None,
            target_guid: Some(p_guid),
        },
    ]);
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&summary),
        &mut dirty,
    );
    let _ = wow_world_creature::deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(u32::from(map_id), instance_id)
            .unwrap()
            .map()
            .get_typed_player(p_guid)
            .unwrap();
        let counts = p.inventory_item_counts_like_cpp();
        assert_eq!(counts.get(&item_stack).copied(), Some(5));
        assert_eq!(counts.get(&item_unique).copied(), None);
        // Merged into a single stack object of 5.
        assert_eq!(p.inventory_runtime_like_cpp().item_objects().len(), 1);
    }

    let realm_pkts = drain_packets(&realm_rx);
    let push_count = realm_pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
        .count();
    assert_eq!(
        push_count, 2,
        "two successful CreateItem grants emit SMSG_ITEM_PUSH_RESULT on realm"
    );
    let (_, fail_bytes) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::InventoryChangeFailure as u16)
        .expect("max_count violation must emit SMSG_INVENTORY_CHANGE_FAILURE on realm");
    let bag_result = WorldPacket::from_bytes(&fail_bytes[2..])
        .read_int32()
        .unwrap();
    assert_eq!(bag_result, InventoryResult::ItemMaxCount as i32);
}
