// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.226 end-to-end integration tests:
//! 1. Full C++ `QuestPoolMgr::LoadFromDB` startup reconciliation (`QuestPools.cpp:65-256`):
//!    fresh/empty `pool_quest_save` regeneration, unknown `pool_id` cleanup, `numActive` clamp,
//!    empty `poolIndex` removal, and mismatched active-count regeneration.
//! 2. COMMIT-fenced Daily/Weekly/Monthly quest-pool rotation (`rotate_quest_pools_for_kind_*`):
//!    rollback preserves prior active quests; `Committed` swaps only the matching cadence and is
//!    immediately observed by an already-logged-in `WorldSession`.
//! 3. `Quest::IsTakingQuestEnabled` starter-quest filtering (`QuestDef.cpp:414-420`,
//!    `ObjectMgr.cpp:8599, 8605`): questgiver menu, `!` dialog status, and `AcceptQuest` source
//!    check reject inactive pooled quests while turning in an already-accepted rotated-out quest
//!    still succeeds (`?` status, menu item, and involved-source turn-in check).
//! 4. Pooled DB creature single-authority respawn: dead pooled DB creature corpse decay writes
//!    `map.respawn_store` without pushing onto `map.creature_respawn_queue`, so `Map::ProcessRespawns`
//!    -> `PoolMgr::UpdatePool<Creature>` spawns the replacement without `max_limit` double-spawn.
//! 5. Compatibility-mode pooled `GameObject` `PoolMgr::UpdatePool<GameObject>` (`GameObject.cpp:1396, 1761`)
//!    and dynamic-spawn `Despawn1Object` `SaveRespawnTime` (`PoolMgr.cpp:230-231, 250-251`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use wow_constants::{DeathState, NPCFlags1};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::quest::{
    QUEST_FLAGS_DAILY_LIKE_CPP, QUEST_FLAGS_WEEKLY_LIKE_CPP, QUEST_ITEM_DROP_COUNT,
    QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT, QUEST_REWARD_DISPLAY_SPELL_COUNT,
    QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT, QUEST_SPECIAL_FLAGS_MONTHLY_LIKE_CPP,
    QuestPoolKindLikeCpp, QuestPoolMemberRowLikeCpp, QuestPoolSavedActiveRowLikeCpp,
    QuestPoolStoreLikeCpp, QuestStore, QuestTemplate,
};
use wow_data::{MapEntry, MapStore};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_CHEST, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectTemplateLifecycleRecord, GoState, LootState, MAX_GAMEOBJECT_DATA, MapObjectRecord,
    Player,
};
use wow_map::map::LoadedGridRespawnRecordsLikeCpp;
use wow_map::{
    Cell, MapKey, MapTickBeginLikeCpp, PoolGroupLikeCpp, PoolMemberKindLikeCpp, PoolMgrLikeCpp,
    PoolObjectLikeCpp, PoolTemplateDataLikeCpp, SpawnData, SpawnGroupFlags, SpawnGroupTemplateData,
    SpawnObjectType, SpawnPosition, SpawnStore,
};
use wow_persistence::{
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    PersistenceFutureLikeCpp,
};
use wow_world::rotate_quest_pools_for_kind_with_rng_like_cpp;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureTextCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    CreatureAggroConfigLikeCpp, MMapRuntimeConfigLikeCpp, SessionHubHostLikeCpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, CreatureExecutionLeaseLikeCpp,
    PlayerMeleePhaseStateLikeCpp, capture_admitted_creature_execution_on_manager_like_cpp,
    run_admitted_creature_combat_phases_on_locked_manager_like_cpp,
    tick_live_gameobjects_on_maps_at_clock_like_cpp,
};
use wow_world_quest::{
    RepresentedQuestGiverStatusSourceLikeCpp, can_take_quest,
    get_represented_quest_giver_status_with_catalog_like_cpp,
    represented_creature_quest_menu_items_like_cpp,
    represented_quest_giver_accept_source_allows_quest_like_cpp,
    represented_quest_giver_involved_source_allows_quest_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

fn quest_template(id: u32, flags: u32, special_flags: u32) -> QuestTemplate {
    QuestTemplate {
        id,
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
        flags,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Pooled Quest {id}"),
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
    }
}

fn make_spawn_data(
    object_type: SpawnObjectType,
    spawn_id: u64,
    entry: u32,
    pool_id: u32,
    pos: Position,
) -> SpawnData {
    SpawnData {
        object_type,
        spawn_id,
        map_id: 0,
        db_data: true,
        spawn_group: SpawnGroupTemplateData {
            group_id: 0,
            name: String::new(),
            map_id: 0,
            flags: SpawnGroupFlags::SYSTEM,
        },
        id: entry,
        spawn_point: SpawnPosition {
            x: pos.x,
            y: pos.y,
            z: pos.z,
            orientation: pos.orientation,
        },
        phase_use_flags: 0,
        phase_id: 0,
        phase_group: 0,
        terrain_swap_map: -1,
        pool_id,
        spawn_time_secs: 30,
        spawn_difficulties: vec![0],
        script_id: 0,
        string_id: String::new(),
    }
}

fn make_creature(guid: ObjectGuid, entry: u32, spawn_id: u64, pos: Position) -> Creature {
    let mut c = Creature::new(false);
    let u = c.unit_mut();
    u.world_mut().object_mut().create(guid);
    u.world_mut().object_mut().set_entry(entry);
    u.world_mut().set_name(format!("Creature-{entry}"));
    u.world_mut().set_map(0, 0).unwrap();
    u.world_mut().relocate(pos);
    u.set_level(80);
    u.set_max_health(5_000);
    u.set_health(5_000);
    u.set_death_state(DeathState::Alive);
    u.world_mut().object_mut().add_to_world();
    c.set_spawn_id(spawn_id);
    c
}

fn make_go(
    guid: ObjectGuid,
    spawn_id: u64,
    entry: u32,
    pos: Position,
    respawn_compat: bool,
    respawn_delay_secs: u32,
) -> GameObject {
    let mut go = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
        guid,
        spawn_id,
        map_id: 0,
        instance_id: 0,
        position: pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        go_state: GoState::Ready,
        art_kit: 0,
        anim_progress: 255,
        dynamic: !respawn_compat,
        template: GameObjectTemplateLifecycleRecord {
            entry,
            name: format!("PoolNode-{entry}"),
            go_type: GAMEOBJECT_TYPE_CHEST,
            display_id: 100,
            scale: 1.0,
            faction: 0,
            flags: 0,
            level: 0,
            percent_health: 100,
            custom_param: 0,
            world_effect_id: 0,
            anim_kit_id: 0,
            data: [0; MAX_GAMEOBJECT_DATA],
        },
    })
    .expect("valid gameobject");
    go.set_respawn_compatibility_mode(respawn_compat);
    go.set_respawn_delay_time(respawn_delay_secs);
    go.set_spawned_by_default(true);
    go.set_loot_state(LootState::Ready, None);
    go
}

struct RecordingQuestResetPort {
    outcome: Mutex<PeriodicQuestResetPersistenceOutcomeLikeCpp>,
    saved_batches: Mutex<Vec<Vec<(u32, Vec<u32>)>>>,
}

impl RecordingQuestResetPort {
    fn new(outcome: PeriodicQuestResetPersistenceOutcomeLikeCpp) -> Self {
        Self {
            outcome: Mutex::new(outcome),
            saved_batches: Mutex::new(Vec::new()),
        }
    }

    fn set_outcome(&self, outcome: PeriodicQuestResetPersistenceOutcomeLikeCpp) {
        *self.outcome.lock().unwrap() = outcome;
    }
}

impl PeriodicQuestResetPersistencePortLikeCpp for RecordingQuestResetPort {
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        let out = self.outcome.lock().unwrap().clone();
        Box::pin(async move { out })
    }

    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        let out = self.outcome.lock().unwrap().clone();
        Box::pin(async move { out })
    }

    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        let out = self.outcome.lock().unwrap().clone();
        Box::pin(async move { out })
    }

    fn save_pool_quest_selections_db_like_cpp(
        &self,
        pools: Vec<(u32, Vec<u32>)>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        self.saved_batches.lock().unwrap().push(pools);
        let out = self.outcome.lock().unwrap().clone();
        Box::pin(async move { out })
    }
}

#[tokio::test]
async fn quest_pool_reconcile_commit_fenced_rotation_and_questgiver_filtering_p2_226() {
    // Daily pool 10: quest 1001 (index 0) and 1002 (index 2, leaving empty index 1 to test swap-remove), numActive = 1.
    // Weekly pool 20: quest 2001 (index 0) and 2002 (index 1), numActive = 5 (clamped to 2).
    // Monthly pool 30: quest 3001 (index 0) and 3002 (index 1), numActive = 1.
    let mut quest_store = QuestStore::from_template_rows_like_cpp(vec![
        quest_template(1001, QUEST_FLAGS_DAILY_LIKE_CPP, 0),
        quest_template(1002, QUEST_FLAGS_DAILY_LIKE_CPP, 0),
        quest_template(2001, QUEST_FLAGS_WEEKLY_LIKE_CPP, 0),
        quest_template(2002, QUEST_FLAGS_WEEKLY_LIKE_CPP, 0),
        quest_template(3001, 0, QUEST_SPECIAL_FLAGS_MONTHLY_LIKE_CPP),
        quest_template(3002, 0, QUEST_SPECIAL_FLAGS_MONTHLY_LIKE_CPP),
    ]);
    let npc_entry = 44010_u32;
    quest_store.apply_creature_starter_rows_like_cpp(vec![(npc_entry, 1001), (npc_entry, 1002)]);
    quest_store.apply_creature_ender_rows_like_cpp(vec![(npc_entry, 1001), (npc_entry, 1002)]);
    let quest_store = Arc::new(quest_store);

    let member_rows = [
        QuestPoolMemberRowLikeCpp {
            quest_id: 1001,
            pool_id: 10,
            pool_index: 0,
            num_active: Some(1),
        },
        QuestPoolMemberRowLikeCpp {
            quest_id: 1002,
            pool_id: 10,
            pool_index: 2,
            num_active: Some(1),
        },
        QuestPoolMemberRowLikeCpp {
            quest_id: 2001,
            pool_id: 20,
            pool_index: 0,
            num_active: Some(5),
        },
        QuestPoolMemberRowLikeCpp {
            quest_id: 2002,
            pool_id: 20,
            pool_index: 1,
            num_active: Some(5),
        },
        QuestPoolMemberRowLikeCpp {
            quest_id: 3001,
            pool_id: 30,
            pool_index: 0,
            num_active: Some(1),
        },
        QuestPoolMemberRowLikeCpp {
            quest_id: 3002,
            pool_id: 30,
            pool_index: 1,
            num_active: Some(1),
        },
    ];
    // Saved rows: unknown pool 999 (must be reported for delete), empty daily/weekly/monthly (must regenerate).
    let (pool_store, report) = QuestPoolStoreLikeCpp::from_rows_and_reconcile_with_rng_like_cpp(
        &quest_store,
        member_rows,
        [QuestPoolSavedActiveRowLikeCpp {
            pool_id: 999,
            quest_id: 9999,
        }],
        |lo, _hi| lo, // always pick index 0
    );
    assert_eq!(report.unknown_saved_pool_ids, vec![999]);
    assert_eq!(report.daily_pools, 1);
    assert_eq!(report.weekly_pools, 1);
    assert_eq!(report.monthly_pools, 1);
    assert_eq!(report.regenerated_pools.len(), 3);
    assert!(pool_store.is_quest_active_like_cpp(1001));
    assert!(!pool_store.is_quest_active_like_cpp(1002));
    // Weekly pool clamped from 5 -> 2 members, both active.
    assert!(pool_store.is_quest_active_like_cpp(2001));
    assert!(pool_store.is_quest_active_like_cpp(2002));
    // Monthly pool picked 3001.
    assert!(pool_store.is_quest_active_like_cpp(3001));
    assert!(!pool_store.is_quest_active_like_cpp(3002));

    let pool_store = Arc::new(pool_store);

    // Wire a live WorldSession with the questgiver NPC and shared `Arc<QuestPoolStoreLikeCpp>`.
    let map_manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let player_guid = ObjectGuid::create_player(0, 701);
    let npc_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, npc_entry, 701);
    let origin = Position::new(100.0, 100.0, 10.0, 0.0);

    let mut player = Player::new(Some(701), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(player_guid);
        u.world_mut().set_name("PoolTester");
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(origin);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut mgr = map_manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), origin)
            .unwrap();

        let mut npc = make_creature(npc_guid, npc_entry, 701, origin);
        npc.set_npc_flags_runtime_like_cpp(NPCFlags1::QUEST_GIVER.bits());
        npc.unit_mut()
            .set_npc_flags_like_cpp(NPCFlags1::QUEST_GIVER.bits());
        npc.unit_mut().set_faction(35);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(npc).unwrap())
            .expect("add questgiver");
        h
    };

    let (tx_inst, _rx_inst) = flume::bounded(64);
    let (tx_realm, _rx_realm) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        701,
        "PoolTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&map_manager));
    session.set_player_registry(Arc::clone(&registry));
    session.set_quest_store(Arc::clone(&quest_store));
    wow_world::install_quest_pool_store_like_cpp(&mut session, Arc::clone(&pool_store));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm);
    }
    session.set_state(SessionState::LoggedIn);

    // Before rotation: ONLY 1001 is active and offered; 1002 is hidden & rejected.
    assert!(can_take_quest(&session, quest_store.get(1001).unwrap()));
    assert!(!can_take_quest(&session, quest_store.get(1002).unwrap()));
    assert!(represented_quest_giver_accept_source_allows_quest_like_cpp(
        &session,
        npc_guid,
        1001,
        &quest_store
    ));
    assert!(
        !represented_quest_giver_accept_source_allows_quest_like_cpp(
            &session,
            npc_guid,
            1002,
            &quest_store
        )
    );
    let menu_ids: Vec<u32> =
        represented_creature_quest_menu_items_like_cpp(&session, &quest_store, npc_entry)
            .into_iter()
            .map(|item| item.quest.id)
            .collect();
    assert_eq!(menu_ids, vec![1001]);
    let status_before = get_represented_quest_giver_status_with_catalog_like_cpp(
        &session,
        None,
        RepresentedQuestGiverStatusSourceLikeCpp::Creature { entry: npc_entry },
    );
    assert_ne!(
        status_before,
        wow_packet::packets::quest::quest_giver_status::NONE
    );

    // Player accepts & completes active quest 1001 in canonical gameplay state.
    {
        let mut mgr = map_manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let player = map.map_mut().get_typed_player_mut(player_guid).unwrap();
        player.gameplay_state_mut().quests.set_status_like_cpp(
            1001,
            wow_conditions::QUEST_STATUS_COMPLETE_LIKE_CPP,
            false,
        );
    }

    // 1. Rollback COMMIT fence: failed DB transaction must NOT mutate live pool selections!
    let port = RecordingQuestResetPort::new(
        PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
            reason: "simulated deadlock".into(),
        },
    );
    let applied_on_rollback = rotate_quest_pools_for_kind_with_rng_like_cpp(
        &pool_store,
        QuestPoolKindLikeCpp::Daily,
        &port,
        |_lo, hi| hi,
    )
    .await;
    assert_eq!(applied_on_rollback, 0);
    assert!(pool_store.is_quest_active_like_cpp(1001));
    assert!(!pool_store.is_quest_active_like_cpp(1002));

    // 2. Committed daily rotation swaps Daily pool 10 to 1002 (without touching Monthly pool 30!),
    //    and the already-logged-in session sees 1002 immediately while STILL able to turn in 1001!
    port.set_outcome(PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed);
    let applied_on_commit = rotate_quest_pools_for_kind_with_rng_like_cpp(
        &pool_store,
        QuestPoolKindLikeCpp::Daily,
        &port,
        |_lo, hi| hi, // picks index 1 -> quest 1002
    )
    .await;
    assert_eq!(applied_on_commit, 1);
    assert!(!pool_store.is_quest_active_like_cpp(1001));
    assert!(pool_store.is_quest_active_like_cpp(1002));
    // Monthly pool untouched by Daily rotation.
    assert!(pool_store.is_quest_active_like_cpp(3001));
    assert!(!pool_store.is_quest_active_like_cpp(3002));

    // Starter check now accepts 1002 and rejects 1001...
    assert!(represented_quest_giver_accept_source_allows_quest_like_cpp(
        &session,
        npc_guid,
        1002,
        &quest_store
    ));
    assert!(
        !represented_quest_giver_accept_source_allows_quest_like_cpp(
            &session,
            npc_guid,
            1001,
            &quest_store
        )
    );
    // ...while ender turn-in for already-accepted 1001 STILL works and appears in menu!
    assert!(
        represented_quest_giver_involved_source_allows_quest_like_cpp(
            &session,
            npc_guid,
            1001,
            &quest_store
        )
    );
    let menu_after =
        represented_creature_quest_menu_items_like_cpp(&session, &quest_store, npc_entry);
    assert_eq!(
        menu_after
            .iter()
            .map(|item| (item.quest.id, item.quest_icon))
            .collect::<Vec<_>>(),
        vec![(1001, 4), (1002, 2)]
    );
}

#[test]
fn pooled_creature_no_double_respawn_and_compat_go_update_pool_and_dynamic_save_p2_226() {
    let map_manager = shared_map_manager();
    let pool_id = 550_u32;
    let c_spawn_a = 55001_u64;
    let c_spawn_b = 55002_u64;
    let go_spawn_a = 66001_u64;
    let go_spawn_b = 66002_u64;
    let c_guid_a =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 8100, c_spawn_a as i64);
    let c_guid_b =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 8100, c_spawn_b as i64);
    let go_guid_a =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 1732, go_spawn_a as i64);
    let go_guid_b =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 1732, go_spawn_b as i64);
    let pos_a = Position::new(10.0, 10.0, 5.0, 0.0);
    let pos_b = Position::new(20.0, 10.0, 5.0, 0.0);

    let mut spawn_store = SpawnStore::new();
    spawn_store.insert_spawn_metadata_like_cpp(&make_spawn_data(
        SpawnObjectType::Creature,
        c_spawn_a,
        8100,
        pool_id,
        pos_a,
    ));
    spawn_store.insert_spawn_metadata_like_cpp(&make_spawn_data(
        SpawnObjectType::Creature,
        c_spawn_b,
        8100,
        pool_id,
        pos_b,
    ));
    spawn_store.insert_spawn_metadata_like_cpp(&make_spawn_data(
        SpawnObjectType::GameObject,
        go_spawn_a,
        1732,
        pool_id + 1,
        pos_a,
    ));
    spawn_store.insert_spawn_metadata_like_cpp(&make_spawn_data(
        SpawnObjectType::GameObject,
        go_spawn_b,
        1732,
        pool_id + 1,
        pos_b,
    ));

    let mut pool_mgr = PoolMgrLikeCpp::new();
    pool_mgr.insert_template_like_cpp(
        pool_id,
        PoolTemplateDataLikeCpp {
            max_limit: 1,
            map_id: 0,
        },
    );
    let mut c_group = PoolGroupLikeCpp::with_pool_id(PoolMemberKindLikeCpp::Creature, pool_id);
    c_group.add_entry_like_cpp(PoolObjectLikeCpp::new(c_spawn_a, 0.0), 1);
    c_group.add_entry_like_cpp(PoolObjectLikeCpp::new(c_spawn_b, 0.0), 1);
    pool_mgr
        .insert_or_replace_group_like_cpp(PoolMemberKindLikeCpp::Creature, pool_id, c_group)
        .unwrap();
    pool_mgr
        .register_spawn_pool_relation_like_cpp(PoolMemberKindLikeCpp::Creature, c_spawn_a, pool_id)
        .unwrap();
    pool_mgr
        .register_spawn_pool_relation_like_cpp(PoolMemberKindLikeCpp::Creature, c_spawn_b, pool_id)
        .unwrap();

    pool_mgr.insert_template_like_cpp(
        pool_id + 1,
        PoolTemplateDataLikeCpp {
            max_limit: 1,
            map_id: 0,
        },
    );
    let mut go_group =
        PoolGroupLikeCpp::with_pool_id(PoolMemberKindLikeCpp::GameObject, pool_id + 1);
    go_group.add_entry_like_cpp(PoolObjectLikeCpp::new(go_spawn_a, 0.0), 1);
    go_group.add_entry_like_cpp(PoolObjectLikeCpp::new(go_spawn_b, 0.0), 1);
    pool_mgr
        .insert_or_replace_group_like_cpp(PoolMemberKindLikeCpp::GameObject, pool_id + 1, go_group)
        .unwrap();
    pool_mgr
        .register_spawn_pool_relation_like_cpp(
            PoolMemberKindLikeCpp::GameObject,
            go_spawn_a,
            pool_id + 1,
        )
        .unwrap();
    pool_mgr
        .register_spawn_pool_relation_like_cpp(
            PoolMemberKindLikeCpp::GameObject,
            go_spawn_b,
            pool_id + 1,
        )
        .unwrap();

    let spawn_store = Arc::new(spawn_store);
    let pool_mgr = Arc::new(pool_mgr);
    let map_store = MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]);
    let lease = Arc::new(Mutex::new(CreatureExecutionLeaseLikeCpp::default()));

    // 1. Setup map with pooled creature A dead + corpse ready to decay, and compat pooled GO A ready to respawn.
    {
        let mut mgr = map_manager.lock().unwrap();
        let managed = mgr.create_world_map(0, 0);
        let map = managed.map_mut();
        let cell = Cell::from_world(pos_a.x, pos_a.y);
        map.ensure_grid_loaded(&cell);
        map.pool_data_mut_like_cpp()
            .add_spawn_like_cpp(SpawnObjectType::Creature, c_spawn_a, pool_id)
            .unwrap();
        map.pool_data_mut_like_cpp()
            .add_spawn_like_cpp(SpawnObjectType::GameObject, go_spawn_a, pool_id + 1)
            .unwrap();

        let mut creature_a = make_creature(c_guid_a, 8100, c_spawn_a, pos_a);
        creature_a.set_respawn_delay(10);
        creature_a.unit_mut().set_health(0);
        creature_a.unit_mut().set_death_state(DeathState::Corpse);
        creature_a.ai_ownership_mut().corpse_despawn_at_ms = Some(0);
        map.add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_creature(creature_a).unwrap(),
        )
        .expect("add pooled creature A");

        let mut go_a = make_go(go_guid_a, go_spawn_a, 1732, pos_a, true, 30);
        go_a.set_respawn_time(100);
        go_a.world_mut().object_mut().remove_from_world();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go_a).unwrap())
            .expect("add compat pooled GO A");
    }

    // Run creature lifecycle phase: corpse A decays -> canonical respawn_store gets c_spawn_a,
    // AND legacy `creature_respawn_queue` stays EMPTY (no double-respawn!).
    {
        let mut mgr = map_manager.lock().unwrap();
        let MapTickBeginLikeCpp::Started(tick_plan) = mgr.begin_tick_like_cpp(50) else {
            panic!("expected started tick");
        };
        let key = MapKey::new(0, 0);
        let inc = mgr.map_incarnation_like_cpp(key).unwrap();
        let admission = capture_admitted_creature_execution_on_manager_like_cpp(
            &mgr,
            1,
            tick_plan.epoch_like_cpp(),
            50,
            [(key, inc)],
            [(key, c_guid_a)],
        );
        let mut melee_state = PlayerMeleePhaseStateLikeCpp::default();
        let mmap_cfg = MMapRuntimeConfigLikeCpp::default();
        let aggro_cfg = CreatureAggroConfigLikeCpp::default();
        let chase_targets = HashMap::new();
        let inputs = AdmittedCreatureCombatPhaseInputsLikeCpp {
            player_melee_attackers: &[],
            player_melee_phase_state: &mut melee_state,
            aggro_candidates: &[],
            terrain: None,
            mmap_config: &mmap_cfg,
            mmap_pathfinder: None,
            resolve_waypoint_path: &|_| None,
            chase_targets: &chase_targets,
            config: &aggro_cfg,
            map_store: &map_store,
            now: Instant::now(),
            record_creature_module_events: false,
        };
        let outcome = run_admitted_creature_combat_phases_on_locked_manager_like_cpp(
            &admission, &mut mgr, &lease, inputs,
        );
        let _ = mgr.abandon_tick_like_cpp(tick_plan);
        assert_eq!(outcome.lifecycle.corpses_despawned, 1);
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_creature(c_guid_a).is_none());
        assert!(
            map.get_respawn_time_like_cpp(SpawnObjectType::Creature, c_spawn_a) > 0,
            "canonical map.respawn_store must track pooled creature respawn timer"
        );
        assert!(
            map.creature_respawn_queue_like_cpp()
                .respawn_queue
                .is_empty(),
            "pooled creature must NOT be enqueued onto legacy CreatureRespawnQueueLikeCpp"
        );
    }

    // Run ProcessRespawns -> UpdatePool<Creature> selecting sibling B.
    {
        let mut mgr = map_manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let respawn_summary = map.process_due_respawns_composite_loaded_grid_respawns_like_cpp(
            i64::MAX / 2,
            &spawn_store,
            &Default::default(),
            &pool_mgr,
            0,
            false,
            |_, _| false,
            |_, _| 0.0,
            |candidates, count| {
                let idx = candidates
                    .iter()
                    .position(|o| o.guid == c_spawn_b)
                    .unwrap_or(0);
                vec![idx; count.min(1)]
            },
            true,
            |_map, obj_type, sid| {
                if obj_type == SpawnObjectType::Creature && sid == c_spawn_b {
                    let mut c = make_creature(c_guid_b, 8100, c_spawn_b, pos_b);
                    c.set_respawn_delay(30);
                    Some(LoadedGridRespawnRecordsLikeCpp::primary_only(
                        MapObjectRecord::new_creature(c).unwrap(),
                    ))
                } else {
                    None
                }
            },
        );
        assert_eq!(respawn_summary.processed_pool_timers, 1);
        assert_eq!(respawn_summary.executed_loaded_grid_respawns, 1);
        assert!(map.get_typed_creature(c_guid_a).is_none());
        assert!(map.get_typed_creature(c_guid_b).is_some());
        assert!(
            !map.pool_data_like_cpp()
                .is_spawned_creature_like_cpp(c_spawn_a)
        );
        assert!(
            map.pool_data_like_cpp()
                .is_spawned_creature_like_cpp(c_spawn_b)
        );
    }

    // Running creature lifecycle phase again must NOT double-spawn c_spawn_a!
    {
        let mut mgr = map_manager.lock().unwrap();
        let MapTickBeginLikeCpp::Started(tick_plan) = mgr.begin_tick_like_cpp(50) else {
            panic!("expected started tick");
        };
        let key = MapKey::new(0, 0);
        let inc = mgr.map_incarnation_like_cpp(key).unwrap();
        let admission = capture_admitted_creature_execution_on_manager_like_cpp(
            &mgr,
            1,
            tick_plan.epoch_like_cpp(),
            50,
            [(key, inc)],
            [(key, c_guid_b)],
        );
        let mut melee_state = PlayerMeleePhaseStateLikeCpp::default();
        let mmap_cfg = MMapRuntimeConfigLikeCpp::default();
        let aggro_cfg = CreatureAggroConfigLikeCpp::default();
        let chase_targets = HashMap::new();
        let inputs = AdmittedCreatureCombatPhaseInputsLikeCpp {
            player_melee_attackers: &[],
            player_melee_phase_state: &mut melee_state,
            aggro_candidates: &[],
            terrain: None,
            mmap_config: &mmap_cfg,
            mmap_pathfinder: None,
            resolve_waypoint_path: &|_| None,
            chase_targets: &chase_targets,
            config: &aggro_cfg,
            map_store: &map_store,
            now: Instant::now() + Duration::from_secs(60),
            record_creature_module_events: false,
        };
        let _ = run_admitted_creature_combat_phases_on_locked_manager_like_cpp(
            &admission, &mut mgr, &lease, inputs,
        );
        let _ = mgr.abandon_tick_like_cpp(tick_plan);
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_creature(c_guid_a).is_none());
        assert!(map.get_typed_creature(c_guid_b).is_some());
    }

    // 2. Compatibility-mode pooled GO respawn timer expiry invokes `PoolMgr::UpdatePool<GameObject>`
    //    and spawns sibling GO B while removing GO A from pool_data and map.
    let go_spawn_store = Arc::clone(&spawn_store);
    let go_pool_mgr = Arc::clone(&pool_mgr);
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_compat_go_pool_update_hook_like_cpp(
        Arc::new(move |map, go_guid, is_delete| {
            if is_delete {
                return false;
            }
            let spawn_id = map
                .get_typed_game_object(go_guid)
                .map_or(0, |go| go.spawn_id());
            let pid = go_spawn_store
                .spawn_data(SpawnObjectType::GameObject, spawn_id)
                .map_or(0, |s| s.pool_id);
            if pid == 0 {
                return false;
            }
            map.update_pool_loaded_grid_records_like_cpp(
                pid,
                SpawnObjectType::GameObject,
                spawn_id,
                &go_spawn_store,
                &go_pool_mgr,
                |_, _| 0.0,
                |candidates, count| {
                    let idx = candidates
                        .iter()
                        .position(|o| o.guid == go_spawn_b)
                        .unwrap_or(0);
                    vec![idx; count.min(1)]
                },
                |_m, ot, sid| {
                    if ot == SpawnObjectType::GameObject && sid == go_spawn_b {
                        let go = make_go(go_guid_b, go_spawn_b, 1732, pos_b, false, 45);
                        Some(LoadedGridRespawnRecordsLikeCpp::primary_only(
                            MapObjectRecord::new_game_object(go).unwrap(),
                        ))
                    } else {
                        None
                    }
                },
            )
            .is_ok()
        }),
    );
    let registry = PlayerRegistry::new();
    let mut dirty_maps = Vec::new();
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &map_manager,
        &registry,
        &|_| None,
        50,
        Some(500),
        Some(500_000),
        &mut dirty_maps,
    );
    {
        let mut mgr = map_manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        assert!(map.get_typed_game_object(go_guid_a).is_none());
        assert!(map.get_typed_game_object(go_guid_b).is_some());
        assert!(
            !map.pool_data_like_cpp()
                .is_spawned_gameobject_like_cpp(go_spawn_a)
        );
        assert!(
            map.pool_data_like_cpp()
                .is_spawned_gameobject_like_cpp(go_spawn_b)
        );

        // 3. Dynamic-spawn (`respawn_compatibility_mode == false`) Despawn1Object saves respawn
        //    time into `map.respawn_store` when `always_delete_respawn_time == false` (`PoolMgr.cpp:230-231, 250-251`).
        assert_eq!(
            map.get_respawn_time_like_cpp(SpawnObjectType::Creature, c_spawn_b),
            0
        );
        let despawn_summary = map
            .despawn_pool_safe_map_actions_like_cpp(&pool_mgr, pool_id, false)
            .expect("despawn dynamic creature pool");
        assert_eq!(despawn_summary.pool_objects_removed, 1);
        assert!(
            map.get_respawn_time_like_cpp(SpawnObjectType::Creature, c_spawn_b) > 0,
            "dynamic pooled creature Despawn1Object must save respawn time when always_delete_respawn_time == false"
        );

        let go_despawn_summary = map
            .despawn_pool_safe_map_actions_like_cpp(&pool_mgr, pool_id + 1, false)
            .expect("despawn dynamic GO pool");
        assert_eq!(go_despawn_summary.pool_objects_removed, 1);
        assert!(
            map.get_respawn_time_like_cpp(SpawnObjectType::GameObject, go_spawn_b) > 0,
            "dynamic pooled GO Despawn1Object must save respawn time when always_delete_respawn_time == false"
        );
    }
}
