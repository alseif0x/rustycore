// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.120 integration tests (`L27` / `L15`):
//! 1. `DELAYED_BG_MOUNT_RESTORE` (`0x08`) and `DELAYED_BG_TAXI_RESTORE` (`0x10`)
//!    scheduled on LFG exit (`TeleportToBGEntryPoint`) and executed post-teleport
//!    via `process_delayed_bg_restore_operations_like_cpp` + `continue_taxi_flight_like_cpp`.
//! 2. Multi-encounter `BossInfo::DungeonEncounters[4]` on The Nexus (`576`) and The Oculus
//!    (`578`), difficulty-matched primary `SMSG_BOSS_KILL` (`527`), and LFG `OnDungeonEncounterDone`
//!    matching WotLK Classic final encounter ID (`2011`).
//! 3. `SpellXSpellVisual` resolution on boss / SmartAI casts (`SMSG_SPELL_START` + `SMSG_SPELL_GO`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use wow_constants::{ServerOpcodes, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_COMMON, MAP_INSTANCE};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP, QuestStore, QuestTemplate,
};
use wow_data::spell::aura_types::SPELL_AURA_MOUNTED;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_data::{
    Db2Position3, DifficultyEntry, DifficultyStore, DungeonEncounterEntry, DungeonEncounterStore,
    LFG_TYPE_DUNGEON_LIKE_CPP, LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP,
    LfgDungeonRewardLikeCpp, LfgDungeonRewardRowLikeCpp, LfgDungeonStoreLikeCpp,
    LfgDungeonTemplateRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
    MapDifficultyStore, MapEntry, MapStore, SpellEffectInfo, SpellInfo, SpellStore,
    SpellXSpellVisualEntry, SpellXSpellVisualStore, TaxiNetworkCatalogLikeCpp, TaxiNodesDb2Entry,
    TaxiNodesDb2Store, TaxiPathEntry, TaxiPathNodeEntry, TaxiPathNodeStore, TaxiPathStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, DELAYED_BG_MOUNT_RESTORE_LIKE_CPP,
    DELAYED_BG_TAXI_RESTORE_LIKE_CPP, MapObjectRecord, Player, RepresentedAuraEffectLikeCpp,
};
use wow_instances::InstanceLockMgr;
use wow_map::{ManagedMapKind, MapKey, MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_social::group::{GROUP_FLAG_LFG_LIKE_CPP, GroupInfo, GroupRegistry, PendingInvites};
use wow_world::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    BossEncounterLfgContextLikeCpp, BossEncounterLockContextLikeCpp,
    BossEncounterPostLifecycleConfigLikeCpp, CreatureTextCatalogsLikeCpp,
    SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{SmartScriptPendingCastLikeCpp, deliver_creature_text_packets_like_cpp};
use wow_world_instances::lfg_manager::LfgQueueManagerLikeCpp;
use wow_world_instances::{
    EncounterStateLikeCpp, create_wotlk_instance_script_like_cpp,
    drain_pending_completed_dungeon_encounters_like_cpp, execute_lfg_teleport_on_host_like_cpp,
    instance_script_clear_like_cpp, instance_script_register_like_cpp,
    push_pending_completed_dungeon_encounters_like_cpp,
};
use wow_world_spell::process_delayed_bg_restore_operations_like_cpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn make_map_store() -> Arc<MapStore> {
    let mk = |id, instance_type| MapEntry {
        id,
        instance_type,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    };
    Arc::new(MapStore::from_entries([
        mk(571, MAP_COMMON),
        mk(576, MAP_INSTANCE),
    ]))
}

#[allow(clippy::too_many_arguments)]
fn make_lfg_session(
    guid: ObjectGuid,
    handle: PlayerHandle,
    map_id: u16,
    manager: Arc<Mutex<MapManager>>,
    groups: Arc<GroupRegistry>,
    maps: Arc<MapStore>,
    spell_store: Arc<SpellStore>,
    taxi_catalog: Arc<TaxiNetworkCatalogLikeCpp>,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        120_001,
        "LfgRestore".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(manager);
    session.set_group_registry(groups, Arc::new(PendingInvites::new()));
    session.set_map_store(maps);
    {
        let cats = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cats.spell_catalogs.spell_store = Some(spell_store);
        cats.taxi_network_catalog = Some(taxi_catalog);
        cats.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
            id: 1,
            instance_type: 1,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }])));
        cats.maps.difficulty_store = Some(Arc::new(MapDifficultyStore::from_entries([
            MapDifficultyEntry {
                id: 1,
                message: String::new(),
                map_id: 576,
                difficulty_id: 1,
                lock_id: 0,
                reset_interval: 0,
                max_players: 5,
                flags: 0,
            },
        ])));
    }
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    session.set_state(SessionState::LoggedIn);
    (session, srx)
}

#[tokio::test]
async fn delayed_bg_mount_and_taxi_restore_execute_after_lfg_return() {
    let maps = make_map_store();
    let groups = Arc::new(GroupRegistry::new());
    let lfg_db2 = LfgDungeonsStore::from_entries([LfgDungeonsEntry {
        id: 225,
        name: "The Nexus".into(),
        description: String::new(),
        min_level: 70,
        max_level: 80,
        type_id: LFG_TYPE_DUNGEON_LIKE_CPP,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: 576,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 0,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 71,
        target_level_min: 70,
        target_level_max: 75,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 526,
        count_tank: 1,
        count_healer: 1,
        count_damage: 3,
        min_count_tank: 1,
        min_count_healer: 1,
        min_count_damage: 3,
        bonus_reputation_amount: 0,
        mentor_item_level: 0,
        mentor_char_level: 0,
        flags: [0; 2],
    }]);
    let map_diffs = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: 576,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]);
    let dungeons = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &lfg_db2,
        &map_diffs,
        [LfgDungeonTemplateRowLikeCpp {
            dungeon_id: 225,
            position_x: 150.0,
            position_y: -20.0,
            position_z: -16.0,
            orientation: 3.14,
            required_item_level: 0,
        }],
        [],
        &QuestStore::default(),
    )
    .store;
    let nexus_entry = dungeons.get(225).unwrap().entry_like_cpp();

    let mount_spell_id = 32_242_i32;
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        mount_spell_id,
        SpellInfo {
            spell_id: mount_spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 6,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_MOUNTED),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: 6,
                effect_aura: SPELL_AURA_MOUNTED,
                effect_misc_value_1: 18_360,
                ..Default::default()
            }],
        },
    );
    let spell_store = Arc::new(spell_store);

    let taxi_catalog = Arc::new(TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(
        &TaxiNodesDb2Store::from_entries([
            TaxiNodesDb2Entry {
                id: 10,
                name: "Start".into(),
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                continent_id: 571,
                condition_id: 0,
                character_bit_number: 0,
                flags: 1,
                facing: 0.0,
                mount_creature_id: [0, 0],
            },
            TaxiNodesDb2Entry {
                id: 20,
                name: "End".into(),
                pos: Db2Position3 {
                    x: 200.0,
                    y: 0.0,
                    z: 0.0,
                },
                continent_id: 571,
                condition_id: 0,
                character_bit_number: 1,
                flags: 1,
                facing: 0.0,
                mount_creature_id: [0, 0],
            },
        ]),
        &TaxiPathStore::from_entries([TaxiPathEntry {
            id: 778,
            from_taxi_node: 10,
            to_taxi_node: 20,
            cost: 0,
        }]),
        &TaxiPathNodeStore::from_entries([
            TaxiPathNodeEntry {
                id: 1,
                loc: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                path_id: 778,
                node_index: 0,
                continent_id: 571,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
            TaxiPathNodeEntry {
                id: 2,
                loc: Db2Position3 {
                    x: 100.0,
                    y: 0.0,
                    z: 0.0,
                },
                path_id: 778,
                node_index: 1,
                continent_id: 571,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
            TaxiPathNodeEntry {
                id: 3,
                loc: Db2Position3 {
                    x: 200.0,
                    y: 0.0,
                    z: 0.0,
                },
                path_id: 778,
                node_index: 2,
                continent_id: 571,
                flags: 0,
                delay: 0,
                arrival_event_id: 0,
                departure_event_id: 0,
            },
        ]),
    ));

    // --- Case 1: Mounted player enters Nexus, exits, and DELAYED_BG_MOUNT_RESTORE re-applies mount ---
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let p_mount = ObjectGuid::create_player(1, 120_001);
    let h_mount = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(571, 0);
        mgr.create_world_map(576, 120_001);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_mount);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
        player
            .unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: mount_spell_id,
                difficulty_id: 0,
                caster_guid: p_mount,
                slot: 0,
                duration_total: -1,
                duration_remaining: -1,
                stack_count: 1,
                aura_flags: 1,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: Some(RepresentedAuraEffectLikeCpp::Mounted),
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: Some(18_360),
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(571, 0), Position::new(50.0, 0.0, 0.0, 0.0))
            .unwrap();
        h
    };
    groups
        .make_or_update_lfg_group_like_cpp(120_101, &[(p_mount, 2)], 1, nexus_entry)
        .unwrap();
    let (mut sess_m, rx_m) = make_lfg_session(
        p_mount,
        h_mount,
        571,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&maps),
        Arc::clone(&spell_store),
        Arc::clone(&taxi_catalog),
    );
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut sess_m, Some(&dungeons), None, false, true)
            .await
    );
    // Simulate landing inside Nexus without mount aura (dismounted inside dungeon).
    {
        let mut mgr = manager.lock().unwrap();
        mgr.attach_player_like_cpp(
            h_mount,
            MapKey::new(576, 120_001),
            Position::new(150.0, -20.0, -16.0, 3.14),
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(h_mount, |p| {
            p.unit_mut()
                .subsystems_mut()
                .auras
                .clear_runtime_applications_like_cpp();
            p.teleport_state_mut_like_cpp().far_pending = false;
            p.teleport_state_mut_like_cpp().far_destination = None;
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut sess_m).current_map_id = 576;
    sess_m.set_state(SessionState::LoggedIn);
    let _ = drain_opcodes(&rx_m);

    // Exit dungeon -> schedules DELAYED_BG_MOUNT_RESTORE | DELAYED_BG_TAXI_RESTORE.
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut sess_m, Some(&dungeons), None, true, true).await
    );
    let scheduled = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(h_mount, |p| p.gameplay_state().delayed_operations)
        .unwrap();
    assert_eq!(
        scheduled & (DELAYED_BG_MOUNT_RESTORE_LIKE_CPP | DELAYED_BG_TAXI_RESTORE_LIKE_CPP),
        DELAYED_BG_MOUNT_RESTORE_LIKE_CPP | DELAYED_BG_TAXI_RESTORE_LIKE_CPP
    );

    // Simulate landing back on Northrend (571) and running post-worldport delayed restore.
    {
        let mut mgr = manager.lock().unwrap();
        mgr.attach_player_like_cpp(
            h_mount,
            MapKey::new(571, 0),
            Position::new(50.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut sess_m).current_map_id = 571;
    let _ = drain_opcodes(&rx_m);

    assert_eq!(
        process_delayed_bg_restore_operations_like_cpp(&mut sess_m),
        (true, false)
    );
    assert_eq!(
        process_delayed_bg_restore_operations_like_cpp(&mut sess_m),
        (false, false)
    );
    let ops_m: Vec<u16> = drain_opcodes(&rx_m).into_iter().map(|(op, _)| op).collect();
    assert!(ops_m.contains(&(ServerOpcodes::AuraUpdate as u16)));
    let (has_mount, rem_flags, rem_spell) = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(h_mount, |p| {
            (
                p.unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == mount_spell_id),
                p.gameplay_state().delayed_operations,
                p.gameplay_state().bg_entry_point.unwrap().mount_spell,
            )
        })
        .unwrap();
    assert!(has_mount);
    assert_eq!(rem_flags, 0);
    assert_eq!(rem_spell, 0);

    // --- Case 2: Player mid-taxi between node 10 -> 20 enters Nexus, exits, and ContinueTaxiFlight resumes ---
    let p_taxi = ObjectGuid::create_player(1, 120_002);
    let h_taxi = {
        let mut mgr = manager.lock().unwrap();
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_taxi);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
        player
            .gameplay_state_mut()
            .taxi
            .replace_destinations_like_cpp(vec![10, 20]);
        player
            .unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::ON_TAXI);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(571, 0), Position::new(150.0, 0.0, 0.0, 0.0))
            .unwrap();
        h
    };
    groups
        .make_or_update_lfg_group_like_cpp(120_102, &[(p_taxi, 2)], 1, nexus_entry)
        .unwrap();
    let (mut sess_t, rx_t) = make_lfg_session(
        p_taxi,
        h_taxi,
        571,
        Arc::clone(&manager),
        Arc::clone(&groups),
        Arc::clone(&maps),
        Arc::clone(&spell_store),
        Arc::clone(&taxi_catalog),
    );
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut sess_t, Some(&dungeons), None, false, true)
            .await
    );
    // Simulate landing inside Nexus, then exiting back to Northrend.
    {
        let mut mgr = manager.lock().unwrap();
        mgr.attach_player_like_cpp(
            h_taxi,
            MapKey::new(576, 120_001),
            Position::new(150.0, -20.0, -16.0, 3.14),
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(h_taxi, |p| {
            p.teleport_state_mut_like_cpp().far_pending = false;
            p.teleport_state_mut_like_cpp().far_destination = None;
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut sess_t).current_map_id = 576;
    sess_t.set_state(SessionState::LoggedIn);
    assert!(
        execute_lfg_teleport_on_host_like_cpp(&mut sess_t, Some(&dungeons), None, true, true).await
    );
    {
        let mut mgr = manager.lock().unwrap();
        mgr.attach_player_like_cpp(
            h_taxi,
            MapKey::new(571, 0),
            Position::new(150.0, 0.0, 0.0, 0.0),
        )
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut sess_t).current_map_id = 571;
    let _ = drain_opcodes(&rx_t);

    assert_eq!(
        process_delayed_bg_restore_operations_like_cpp(&mut sess_t),
        (false, true)
    );
    let ops_t: Vec<u16> = drain_opcodes(&rx_t).into_iter().map(|(op, _)| op).collect();
    assert!(ops_t.contains(&(ServerOpcodes::OnMonsterMove as u16)));
    let (in_flight, rem_taxi) = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(h_taxi, |p| {
            (
                p.gameplay_state().taxi.is_in_flight_like_cpp(),
                p.gameplay_state().bg_entry_point.unwrap().taxi_path,
            )
        })
        .unwrap();
    assert!(in_flight);
    assert_eq!(rem_taxi, [0, 0]);
}

#[test]
fn multi_encounter_lfg_matching_and_boss_cast_spell_x_spell_visual_parity() {
    // Verify multi-difficulty DungeonEncounters[4] arrays on Nexus (576) and Oculus (578).
    let mut nexus = create_wotlk_instance_script_like_cpp(576, 120_576).unwrap();
    let keristrasza = nexus.set_boss_state_like_cpp(4, EncounterStateLikeCpp::Done);
    assert_eq!(keristrasza.dungeon_encounter_completed, Some(526));
    assert_eq!(
        keristrasza.dungeon_encounters_completed,
        [526, 527, 2011, 0]
    );

    let mut oculus = create_wotlk_instance_script_like_cpp(578, 120_578).unwrap();
    let eregos = oculus.set_boss_state_like_cpp(3, EncounterStateLikeCpp::Done);
    assert_eq!(eregos.dungeon_encounter_completed, Some(534));
    assert_eq!(eregos.dungeon_encounters_completed, [534, 535, 2013, 0]);

    // Set up Heroic Nexus (576, difficulty 2) with a boss caster and player in an LFG group
    // whose LfgDungeons.FinalEncounterID is the WotLK Classic slot (`2011`, index 2!).
    let map_id = 576_u16;
    let instance_id = 120_777_u32;
    let p_guid = ObjectGuid::create_player(1, 120_777);
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 26_723, 120_777);
    instance_script_clear_like_cpp(map_id, instance_id);
    instance_script_register_like_cpp(nexus);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_map_entry(
            u32::from(map_id),
            instance_id,
            2,
            ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
        );
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(p_guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 0.0, 0.0, 0.0));
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(1000);
        player.unit_mut().set_health(1000);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(boss_guid);
        boss.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        boss.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        boss.unit_mut().set_max_health(5000);
        boss.unit_mut().set_health(5000);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(p_guid).unwrap()
    };

    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let visible = wow_world::session::mailbox::SharedClientVisibleGuidsLikeCpp::default();
    visible.insert(boss_guid);
    registry.register_or_replace(
        p_guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "Hero",
                120_777,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: Position::new(10.0, 0.0, 0.0, 0.0),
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
            client_visible_guids_like_cpp: visible,
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let group_registry = GroupRegistry::new();
    let mut grp = GroupInfo::new(p_guid);
    grp.group_guid = 120_901;
    grp.group_flags = GROUP_FLAG_LFG_LIKE_CPP;
    group_registry.register_group_like_cpp(120_901, grp);
    let grp_guid = ObjectGuid::create_group(120_901);

    let df_quest = QuestTemplate {
        id: 24_788,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 80,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 5,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 25_000,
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
        expansion: 2,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: "Daily".into(),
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
    };
    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![df_quest]));

    let mk_lfg = |id, type_id, mid, final_enc| LfgDungeonsEntry {
        id,
        name: format!("D{id}"),
        description: String::new(),
        min_level: 80,
        max_level: 80,
        type_id,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: mid,
        difficulty_id: 2,
        min_gear: 0.0,
        group_id: 0,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: final_enc,
        count_tank: 1,
        count_healer: 1,
        count_damage: 3,
        min_count_tank: 1,
        min_count_healer: 1,
        min_count_damage: 3,
        bonus_reputation_amount: 0,
        mentor_item_level: 0,
        mentor_char_level: 0,
        flags: [0; 2],
    };
    let map_diff_store = Arc::new(MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 2,
        message: String::new(),
        map_id: 576,
        difficulty_id: 2,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]));
    let lfg_db2 = LfgDungeonsStore::from_entries([
        mk_lfg(226, LFG_TYPE_HEROIC_LIKE_CPP, 576, 2011),
        mk_lfg(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 0),
    ]);
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &lfg_db2,
            &map_diff_store,
            [],
            [LfgDungeonRewardRowLikeCpp {
                dungeon_id: 262,
                reward: LfgDungeonRewardLikeCpp {
                    max_level: 80,
                    first_quest_id: 24_788,
                    other_quest_id: 24_788,
                },
            }],
            &quest_store,
        )
        .store,
    );
    let mut lfg_mgr_val = LfgQueueManagerLikeCpp::default();
    let _ = lfg_mgr_val.join_lfg(p_guid, None, &[], 0x08, vec![262], 1_700_000_000);
    lfg_mgr_val.start_dungeon_run_like_cpp(grp_guid, 262, 226, vec![(p_guid, 1)]);
    let lfg_mgr = Arc::new(Mutex::new(lfg_mgr_val));

    let dungeon_encounter_store = Arc::new(DungeonEncounterStore::from_entries([
        DungeonEncounterEntry {
            id: 526,
            map_id: 576,
            difficulty_id: 1,
            order_index: 4,
            bit: 4,
            flags: 0,
            faction: -1,
        },
        DungeonEncounterEntry {
            id: 527,
            map_id: 576,
            difficulty_id: 2,
            order_index: 4,
            bit: 4,
            flags: 0,
            faction: -1,
        },
    ]));
    let difficulty_store = Arc::new(DifficultyStore::from_entries([DifficultyEntry {
        id: 2,
        instance_type: 1,
        flags: 0,
        fallback_difficulty_id: 0,
        toggle_difficulty_id: 0,
    }]));
    let visual_store = Arc::new(SpellXSpellVisualStore::from_entries([
        // Higher ID conditional row must be skipped for creature caster.
        SpellXSpellVisualEntry {
            id: 44_999,
            difficulty_id: 2,
            spell_visual_id: 9_999,
            probability: 1.0,
            flags: 0,
            priority: 0,
            spell_icon_file_id: 0,
            active_icon_file_id: 0,
            viewer_unit_condition_id: 0,
            viewer_player_condition_id: 0,
            caster_unit_condition_id: 0,
            caster_player_condition_id: 55,
            spell_id: 50_997,
        },
        // Unconditional Normal row.
        SpellXSpellVisualEntry {
            id: 44_101,
            difficulty_id: 0,
            spell_visual_id: 1_101,
            probability: 1.0,
            flags: 0,
            priority: 0,
            spell_icon_file_id: 0,
            active_icon_file_id: 0,
            viewer_unit_condition_id: 0,
            viewer_player_condition_id: 0,
            caster_unit_condition_id: 0,
            caster_player_condition_id: 0,
            spell_id: 50_997,
        },
        // Unconditional Heroic row -> must be selected on map difficulty 2!
        SpellXSpellVisualEntry {
            id: 44_202,
            difficulty_id: 2,
            spell_visual_id: 2_202,
            probability: 1.0,
            flags: 0,
            priority: 0,
            spell_icon_file_id: 0,
            active_icon_file_id: 0,
            viewer_unit_condition_id: 0,
            viewer_player_condition_id: 0,
            caster_unit_condition_id: 0,
            caster_player_condition_id: 0,
            spell_id: 50_997,
        },
    ]));
    let mut spell_store = SpellStore::new();
    spell_store.insert(
        50_997,
        SpellInfo {
            spell_id: 50_997,
            cast_time_ms: 1500,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 100,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: 100,
                ..Default::default()
            }],
        },
    );

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_spell_store_like_cpp(Arc::new(spell_store))
        .with_spell_visual_stores_like_cpp(visual_store, Arc::clone(&difficulty_store));

    let _ = drain_pending_completed_dungeon_encounters_like_cpp();
    push_pending_completed_dungeon_encounters_like_cpp(map_id, instance_id, [526, 527, 2011, 0]);

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: boss_guid,
        spell_id: 50_997,
        cast_flags: 0,
        self_cast: false,
        invoker_cast: true,
        invoker_guid: Some(p_guid),
    });

    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            encounter_lock: Some(BossEncounterLockContextLikeCpp {
                instance_lock_mgr: Arc::new(RwLock::new(InstanceLockMgr::default())),
                dungeon_encounter_store,
                map_store: make_map_store(),
                map_difficulty_store: map_diff_store,
                difficulty_store,
            }),
            lfg: Some(BossEncounterLfgContextLikeCpp {
                lfg_dungeon_store: lfg_store,
                quest_store,
                quest_money_reward_store: None,
                quest_xp_store: None,
                max_player_level: 80,
                lfg_manager_override: Some(lfg_mgr),
            }),
            guild_registry: None,
            arena_persistence: None,
        });

    let lfg_lookup = |pg: ObjectGuid| {
        let st = group_registry.member_group_state_like_cpp(pg)?;
        let g = group_registry.get(&st.group_guid)?;
        g.is_lfg_group_like_cpp()
            .then(|| ObjectGuid::create_group(st.group_guid))
    };
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &lfg_lookup,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    let inst_pkts = drain_opcodes(&send_rx);
    let realm_pkts = drain_opcodes(&realm_rx);

    // 1. SMSG_BOSS_KILL carries Heroic difficulty-matched `527` (NOT Normal `526`).
    let boss_kill = inst_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BossKill as u16)
        .expect("SMSG_BOSS_KILL must be emitted");
    assert_eq!(
        WorldPacket::from_bytes(&boss_kill.1).read_uint32().unwrap(),
        527
    );

    // 2. LFG reward matches WotLK Classic slot `2011` and delivers SMSG_LFG_PLAYER_REWARD on realm socket!
    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::LfgPlayerReward as u16),
        "SMSG_LFG_PLAYER_REWARD must fire when FinalEncounterID matches slot 2 (`2011`)"
    );

    // 3. Both SMSG_SPELL_START and SMSG_SPELL_GO carry Heroic unconditional SpellXSpellVisual.ID == 44_202!
    for (expected_op, expected_flags) in [
        (ServerOpcodes::SpellStart as u16, 0x0000_0002_u32),
        (ServerOpcodes::SpellGo as u16, 0x0000_0100_u32),
    ] {
        let (_, payload) = inst_pkts
            .iter()
            .find(|(op, _)| *op == expected_op)
            .unwrap_or_else(|| panic!("expected opcode 0x{expected_op:04X}"));
        let mut r = WorldPacket::from_bytes(payload);
        let _caster = r.read_packed_guid().unwrap();
        let _caster_unit = r.read_packed_guid().unwrap();
        let _cast_id = r.read_packed_guid().unwrap();
        let _orig_id = r.read_packed_guid().unwrap();
        assert_eq!(r.read_int32().unwrap(), 50_997);
        assert_eq!(
            r.read_uint32().unwrap(),
            44_202,
            "expected Heroic SpellXSpellVisual.ID"
        );
        assert_eq!(r.read_uint32().unwrap(), expected_flags);
    }

    instance_script_clear_like_cpp(map_id, instance_id);
}
