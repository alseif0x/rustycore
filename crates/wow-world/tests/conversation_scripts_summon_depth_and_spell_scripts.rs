// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.125 integration tests:
//! 1. `ConversationScript` hooks (`OnConversationCreate`, `OnConversationStart` from SmartAI
//!    `CreateConversation`, and `OnConversationLineStarted` from `CMSG_CONVERSATION_LINE_STARTED`)
//!    invoked strictly outside `MapManager` lock.
//! 2. `summon_temporary_creature_like_cpp` equipment (`LoadEquipment(1)`), power/mana
//!    (`ChrClasses.db2` + `base_stats.generate_mana_like_cpp`), and `creature_template_addon`
//!    (mount/sheath/emote/auras + default melee sheath when addon absent).
//! 3. `sSpellScripts` (`spell_scripts`) immediate (`delay == 0`) & delayed (`delay > 0`) execution
//!    from boss / SmartAI `CastSpell` carrying `SPELL_EFFECT_DUMMY` (`3`) or
//!    `SPELL_EFFECT_SCRIPT_EFFECT` (`77`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::{ClientOpcodes, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::character_progression::{ChrClassesEntry, ChrClassesStore};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCRIPT_EFFECT;
use wow_data::{
    CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP, ConversationActorRowLikeCpp,
    ConversationDataStoreLikeCpp, ConversationLineEntryLikeCpp, ConversationLineTemplateLikeCpp,
    ConversationTemplateRowLikeCpp, CreatureAddonRowLikeCpp, CreatureAddonStoreLikeCpp,
    CreatureBaseStatsRecordLikeCpp, CreatureBaseStatsStoreLikeCpp,
    CreatureClassificationHealthRatesLikeCpp, CreatureDifficultyRecordLikeCpp,
    CreatureDifficultyStoreLikeCpp, CreatureEquipmentInfoLikeCpp, CreatureEquipmentItemLikeCpp,
    CreatureEquipmentStoreLikeCpp, CreatureModelInfoStoreLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    EventScriptStepLikeCpp, ScriptCommandLikeCpp, SpellEffectInfo, SpellInfo,
    SpellScriptStoreLikeCpp, SpellStore,
};
use wow_entities::{
    Creature, CreatureAddonAuraEffectLikeCpp, GameObject, GoState, MapObjectRecord, Player,
};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_world::clear_scheduled_event_scripts_for_tests_like_cpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, SmartScriptTickSummaryLikeCpp,
    WorldSession, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, DurableCreatureRuntimeCommandsLikeCpp,
};
use wow_world_core::session::{
    ConversationScriptEventKindLikeCpp, SessionHubHostLikeCpp, SessionState,
    global_conversation_script_registry_like_cpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, CreatureSummonTemplateCatalogsLikeCpp,
    SmartScriptPendingCastLikeCpp, deliver_creature_text_packets_like_cpp,
    run_admitted_creature_smart_scripts_like_cpp, summon_temporary_creature_like_cpp,
};

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {opcode:?} must be registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn spawn_test_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    map_id: u16,
    instance_id: u32,
    pos: Position,
) -> (PlayerHandle, flume::Receiver<Vec<u8>>) {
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
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(5_000);
        p.unit_mut().set_health(5_000);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                "ConvTester",
                u32::try_from(guid.counter()).unwrap(),
                0,
                0,
                1,
                8,
                0,
                2,
                "enUS",
                Some(handle),
            ),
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
    (handle, send_rx)
}

#[tokio::test]
async fn conversation_script_hooks_fire_create_start_and_line_started_outside_map_lock() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let player_guid = ObjectGuid::create_player(1, 125_101);
    let (player_handle, _send_rx) = spawn_test_player(
        &manager,
        &registry,
        player_guid,
        0,
        0,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );

    let npc_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 12501, 125_102);
    {
        let mut mgr = manager.lock().unwrap();
        let mut npc = Creature::new(false);
        npc.unit_mut().world_mut().object_mut().create(npc_guid);
        npc.unit_mut().world_mut().object_mut().set_entry(12501);
        npc.unit_mut().world_mut().set_map(0, 0).unwrap();
        npc.unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        npc.unit_mut().set_max_health(1000);
        npc.unit_mut().set_health(1000);
        npc.set_ai_identity_runtime(12501, 35, 0, 0);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(npc).unwrap())
            .unwrap();
    }

    let conv_store = Arc::new(ConversationDataStoreLikeCpp::from_sources_like_cpp(
        [ConversationLineEntryLikeCpp {
            id: 7001,
            broadcast_text_id: 0,
            spell_visual_kit_id: 0,
            additional_duration_ms: 4_000,
            next_conversation_line_id: 0,
            anim_kit_id: 0,
            speech_type: 0,
            start_animation: 0,
            end_animation: 0,
        }],
        [ConversationLineTemplateLikeCpp {
            id: 7001,
            ui_camera_id: 0,
            actor_idx: 0,
            flags: 0,
            chat_type: 0,
        }],
        [ConversationActorRowLikeCpp {
            conversation_id: 1250,
            conversation_actor_id: 1,
            conversation_actor_guid: 0,
            idx: 0,
            creature_id: 12501,
            creature_display_info_id: 100,
            no_actor_object: 0,
            active_player_object: 0,
        }],
        [ConversationTemplateRowLikeCpp {
            id: 1250,
            first_line_id: 7001,
            texture_kit_id: 0,
            flags: CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP,
            script_name: "conv_p2_125_hook_test".to_string(),
        }],
        |_| true,
        |_| true,
        |_| true,
    ));

    let script = SmartScriptHolder {
        entry_or_guid: 12501,
        source_type: SmartScriptType::Creature,
        event_id: 0,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::Aggro as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::CreateConversation as u8,
        action_params: [1250, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::ActionInvoker as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(Arc::new(SmartScriptStore::from_rows(vec![script])))
        .with_conversations_like_cpp(conv_store);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = Arc::clone(&seen);
    let mgr_cb = Arc::clone(&manager);
    global_conversation_script_registry_like_cpp().register_handler_like_cpp(
        "conv_p2_125_hook_test",
        Arc::new(move |ev| {
            // Must execute strictly outside `MapManager` lock!
            let can_lock = mgr_cb.try_lock().is_ok();
            assert!(
                can_lock,
                "ConversationScript callback fired while MapManager was locked"
            );
            seen_cb.lock().unwrap().push((
                ev.kind,
                ev.conversation_id,
                ev.conversation_guid,
                ev.line_id,
                ev.actor_guid,
            ));
        }),
    );

    let mut phases = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: vec![(0, 0, npc_guid)],
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: Vec::new(),
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    };
    phases
        .aggro_committed_starts
        .push(CreatureAttackStartLikeCppCommand {
            attacker_guid: npc_guid,
            victim_guid: player_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        });
    let _summary = run_admitted_creature_smart_scripts_like_cpp(
        &phases,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );

    let events_after_create = seen.lock().unwrap().clone();
    assert_eq!(events_after_create.len(), 2);
    assert_eq!(
        events_after_create[0].0,
        ConversationScriptEventKindLikeCpp::Create
    );
    assert_eq!(
        events_after_create[1].0,
        ConversationScriptEventKindLikeCpp::Start
    );
    assert_eq!(events_after_create[0].1, 1250);
    let conv_guid = events_after_create[0].2;

    // Now send CMSG_CONVERSATION_LINE_STARTED on a logged-in WorldSession.
    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, _send_rx2) = flume::unbounded();
    let mut session = WorldSession::new(
        125,
        "ConvTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(player_handle);
        core.current_map_id = 0;
    }
    session.set_state(SessionState::LoggedIn);

    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&conv_guid);
    pkt.write_uint32(7001);
    pkt.reset_read();
    dispatch_client_packet(
        &mut session,
        &handler_catalogs,
        ClientOpcodes::ConversationLineStarted,
        pkt,
    )
    .await;

    let all_events = seen.lock().unwrap().clone();
    assert_eq!(all_events.len(), 3);
    assert_eq!(
        all_events[2].0,
        ConversationScriptEventKindLikeCpp::LineStarted
    );
    assert_eq!(all_events[2].1, 1250);
    assert_eq!(all_events[2].2, conv_guid);
    assert_eq!(all_events[2].3, Some(7001));
    assert_eq!(all_events[2].4, Some(player_guid));

    global_conversation_script_registry_like_cpp()
        .unregister_handler_like_cpp("conv_p2_125_hook_test");
}

#[test]
fn summon_temporary_creature_applies_mana_equipment_and_template_addon() {
    let mut mgr = MapManager::new(300_000, 10);
    let summoner_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 12500, 125_200);
    {
        let mut summoner = Creature::new(false);
        summoner
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(summoner_guid);
        summoner.unit_mut().world_mut().set_map(571, 0).unwrap();
        summoner
            .unit_mut()
            .world_mut()
            .relocate(Position::new(1.0, 1.0, 0.0, 0.0));
        summoner.set_ai_identity_runtime(12500, 14, 0, 0);
        mgr.create_world_map(571, 0)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
            .unwrap();
    }

    let tpl_mage = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 12510,
        unit_class: 8, // Mage
        faction: 14,
        ..Default::default()
    };
    let tpl_plain = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 12511,
        unit_class: 1, // Warrior (no addon)
        faction: 14,
        ..Default::default()
    };
    let mk_diff = |entry: u32, mana_modifier: f32| CreatureDifficultyRecordLikeCpp {
        entry,
        difficulty_id: 0,
        min_level: 80,
        max_level: 80,
        health_scaling_expansion: 2,
        health_modifier: 1.0,
        mana_modifier,
        armor_modifier: 1.0,
        damage_modifier: 1.0,
        creature_difficulty_id: 0,
        type_flags: 0,
        type_flags2: 0,
        loot_id: 0,
        pickpocket_loot_id: 0,
        skin_loot_id: 0,
        gold_min: 0,
        gold_max: 0,
        static_flags: [0; 8],
    };
    let diffs = CreatureDifficultyStoreLikeCpp::from_records(
        [mk_diff(12510, 1.5), mk_diff(12511, 1.0)],
        |_| 1.0,
    );
    let base_stats = CreatureBaseStatsStoreLikeCpp::from_records([(
        80,
        8,
        CreatureBaseStatsRecordLikeCpp {
            base_health: [10_000; 3],
            base_mana: 4_000,
            base_armor: 0,
            attack_power: 0,
            ranged_attack_power: 0,
            base_damage: [0.0; 3],
        },
    )]);
    let equip_store = CreatureEquipmentStoreLikeCpp::from_entries([(
        12510,
        1,
        CreatureEquipmentInfoLikeCpp {
            items: [
                CreatureEquipmentItemLikeCpp {
                    item_id: 19_019,
                    appearance_mod_id: 2,
                    item_visual: 5,
                },
                CreatureEquipmentItemLikeCpp {
                    item_id: 32_837,
                    appearance_mod_id: 0,
                    item_visual: 0,
                },
                CreatureEquipmentItemLikeCpp::default(),
            ],
        },
    )]);
    let addon_store = CreatureAddonStoreLikeCpp::from_rows_like_cpp(
        [],
        [CreatureAddonRowLikeCpp {
            owner_id: 12510,
            path_id: 0,
            mount: 14_334,
            stand_state: 0,
            anim_tier: 0,
            vis_flags: 0,
            sheath_state: 2, // SHEATH_STATE_RANGED
            pvp_flags: 0,
            emote: 10,
            ai_anim_kit: 0,
            movement_anim_kit: 0,
            melee_anim_kit: 0,
            visibility_distance_type: 0,
            auras: "21562".to_string(),
        }],
        |_| false,
        |e| e == 12510,
        |_| true,
        |_| true,
        |_| true,
        |_| true,
        |_| false,
        |_| -1,
        |_| {
            vec![CreatureAddonAuraEffectLikeCpp {
                effect_index: 0,
                aura_type: 4,
                amount: 0,
                misc_value: 0,
            }]
        },
        |_| 0x0100,
    );
    let chr_classes = ChrClassesStore::from_entries([
        ChrClassesEntry {
            id: 8,
            display_power: PowerType::Mana as u8,
            ..Default::default()
        },
        ChrClassesEntry {
            id: 1,
            display_power: PowerType::Rage as u8,
            ..Default::default()
        },
    ]);
    let cats = CreatureSummonTemplateCatalogsLikeCpp {
        template_store: Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            tpl_mage, tpl_plain,
        ])),
        difficulty_store: Arc::new(diffs),
        base_stats_store: Arc::new(base_stats),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        model_info_store: Arc::new(CreatureModelInfoStoreLikeCpp::from_entries([])),
        equipment_store: Some(Arc::new(equip_store)),
        addon_store: Some(Arc::new(addon_store)),
        chr_classes_store: Some(Arc::new(chr_classes)),
        power_type_store: None,
    };

    let mage_guid = summon_temporary_creature_like_cpp(
        &mut mgr,
        571,
        0,
        summoner_guid,
        12510,
        Some(Position::new(5.0, 5.0, 0.0, 0.0)),
        0,
        false,
        None,
        Some(&cats),
    )
    .expect("mage summoned");
    let plain_guid = summon_temporary_creature_like_cpp(
        &mut mgr,
        571,
        0,
        summoner_guid,
        12511,
        Some(Position::new(6.0, 5.0, 0.0, 0.0)),
        0,
        false,
        None,
        Some(&cats),
    )
    .expect("plain summoned");

    let map = mgr.find_map(571, 0).unwrap().map();
    let mage = map.get_typed_creature(mage_guid).unwrap();
    assert_eq!(mage.unit().data().display_power, PowerType::Mana as u8);
    assert_eq!(mage.unit().data().max_power[0], 6_000);
    assert_eq!(mage.unit().data().power[0], 6_000);
    assert_eq!(mage.unit().data().virtual_items[0].item_id, 19_019);
    assert_eq!(
        mage.unit().data().virtual_items[0].item_appearance_mod_id,
        2
    );
    assert_eq!(mage.unit().data().virtual_items[0].item_visual, 5);
    assert_eq!(mage.unit().data().virtual_items[1].item_id, 32_837);
    assert_eq!(mage.unit().data().mount_display_id, 14_334);
    assert_eq!(mage.unit().data().sheathe_state, 2);
    assert_eq!(mage.unit().data().emote_state, 10);
    assert!(
        mage.unit()
            .subsystems()
            .auras
            .has_aura_spell_like_cpp(21562)
    );

    let plain = map.get_typed_creature(plain_guid).unwrap();
    assert_eq!(plain.unit().data().display_power, PowerType::Rage as u8);
    assert_eq!(plain.unit().data().sheathe_state, 1); // C++ default SHEATH_STATE_MELEE
}

#[test]
fn spell_scripts_execute_immediate_and_delayed_steps_from_boss_dummy_and_script_effects() {
    clear_scheduled_event_scripts_for_tests_like_cpp();
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let player_guid = ObjectGuid::create_player(1, 125_301);
    let (_handle, send_rx) = spawn_test_player(
        &manager,
        &registry,
        player_guid,
        574,
        125_300,
        Position::new(20.0, 20.0, 0.0, 0.0),
    );
    let caster_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 574, 0, 12520, 125_302);
    let door_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 574, 0, 190_001, 125_303);
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(574, 125_300).unwrap().map_mut();
        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(caster_guid);
        boss.unit_mut().world_mut().set_map(574, 125_300).unwrap();
        boss.unit_mut()
            .world_mut()
            .relocate(Position::new(22.0, 20.0, 0.0, 0.0));
        boss.unit_mut().set_max_health(50_000);
        boss.unit_mut().set_health(50_000);
        boss.set_ai_identity_runtime(12520, 14, 0, 0);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();

        let mut door = GameObject::new();
        door.world_mut().object_mut().create(door_guid);
        door.set_spawn_id(125_303);
        door.world_mut().set_map(574, 125_300).unwrap();
        door.world_mut()
            .relocate(Position::new(25.0, 20.0, 0.0, 0.0));
        door.set_go_state(GoState::Ready);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(door).unwrap())
            .unwrap();
    }

    let mut spell_store = SpellStore::default();
    spell_store.insert(
        125_500,
        SpellInfo {
            spell_id: 125_500,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCRIPT_EFFECT,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 1,
                effect: SPELL_EFFECT_SCRIPT_EFFECT,
                ..Default::default()
            }],
        },
    );
    let spell_scripts = SpellScriptStoreLikeCpp::from_rows_like_cpp([
        (
            1,
            EventScriptStepLikeCpp {
                event_id: 125_500,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::PlaySound,
                datalong: 12_345,
                datalong2: 0,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ),
        (
            1,
            EventScriptStepLikeCpp {
                event_id: 125_500,
                delay_secs: 2,
                command: ScriptCommandLikeCpp::OpenDoor,
                datalong: 125_303,
                datalong2: 0,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ),
    ]);

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_spell_store_like_cpp(Arc::new(spell_store))
        .with_spell_scripts_like_cpp(Arc::new(spell_scripts));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id: 574,
        instance_id: 125_300,
        caster_guid,
        invoker_guid: Some(player_guid),
        spell_id: 125_500,
        cast_flags: 0,
        self_cast: false,
        invoker_cast: true,
    });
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
    let _ = deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    // Immediate step (delay == 0) emitted PlaySound(12345); door still Ready (delay == 2s).
    let mut saw_sound = false;
    while let Ok(raw) = send_rx.try_recv() {
        if raw.len() >= 2 && u16::from_le_bytes([raw[0], raw[1]]) == ServerOpcodes::PlaySound as u16
        {
            let mut r = WorldPacket::from_bytes(&raw[2..]);
            if r.read_uint32().unwrap_or(0) == 12_345 {
                saw_sound = true;
            }
        }
    }
    assert!(
        saw_sound,
        "expected immediate sSpellScripts PlaySound(12345)"
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(574, 125_300)
            .unwrap()
            .map()
            .get_typed_game_object(door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );

    // Advance 2_000 ms -> delayed OpenDoor step opens door!
    let _ = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        2_000,
        None,
        &mut dirty,
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(574, 125_300)
            .unwrap()
            .map()
            .get_typed_game_object(door_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );
    clear_scheduled_event_scripts_for_tests_like_cpp();
}
