// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.229 end-to-end integration tests:
//! 1. `UnitCondition.db2` hydration & `ConditionMgr::IsUnitMeetingCondition` (`ConditionMgr.cpp:3608-3921`,
//!    `SpellInfo.cpp:4454-4455`), including `eval_player_caster_unit_condition_like_cpp` and
//!    `select_spell_visual_id_with_evaluators`.
//! 2. `CONDITION_SOURCE_TYPE_AREATRIGGER_CLIENT_TRIGGERED` (`MiscHandler.cpp:506`) full canonical
//!    snapshot evaluation (quests, auras, items, skills + fail-closed `script_id != 0`).
//! 3. `CONDITION_SOURCE_TYPE_SPELL_PROC` (`SpellAuras.cpp:1866`) gating live proc evaluation.
//! 4. `CONDITION_SOURCE_TYPE_SMART_EVENT` (`SmartScript.cpp:258, 2546-2553`) gating reactive
//!    `SmartScript` callbacks and polling `OnUpdate` with `min(repeatMin, 5000)` recheck.
//! 5. `CONDITION_SOURCE_TYPE_VEHICLE_SPELL` + passive vehicle spell self-cast (`Player.cpp:21286-21307`)
//!    and `CONDITION_SOURCE_TYPE_CREATURE_TEMPLATE_VEHICLE` `1000ms` periodic passenger eject
//!    (`CombatAI.cpp:267-301`, `SmartAI.cpp:877-904`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_ai::{
    SmartEventContext, SmartEventType, SmartScriptHolder, SmartScriptRuntime, SmartScriptStore,
    SmartScriptType,
};
use wow_conditions::{clear_condition_mgr_store_like_cpp, set_condition_mgr_store_like_cpp};
use wow_constants::{ConditionSourceType, ConditionType, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{SpellVisualCasterKind, select_spell_visual_id_with_evaluators};
use wow_data::spell_db2::SpellXSpellVisualEntry;
use wow_data::vehicle::{VEHICLE_SEAT_FLAG_CAN_CONTROL, VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT};
use wow_data::{
    Condition, ConditionEntriesByTypeStore, ConditionPresenceCatalog, MapEntry, MapStore,
    SpellStore, UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP, UnitConditionEntryLikeCpp,
    UnitConditionStoreLikeCpp, VehicleEntry, VehicleSeatEntry, VehicleSeatStore, VehicleStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, make_unit_action_button_like_cpp,
};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    FullPlayerConditionContextLikeCpp, SessionHubHostLikeCpp,
    build_smart_event_condition_filter_on_map_like_cpp,
    evaluate_spell_proc_conditions_on_map_like_cpp,
    is_area_trigger_client_conditions_met_for_player_like_cpp,
};
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, dispatch_gossip_hello_smart_ai_like_cpp,
    reset_vehicle_condition_timers_for_tests_like_cpp,
    tick_vehicle_template_conditions_on_maps_like_cpp,
};
use wow_world_entities::{
    ensure_creature_vehicle_kit_on_map_like_cpp, enter_vehicle_from_core_like_cpp,
};
use wow_world_spell::eval_player_caster_unit_condition_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_TEST_LOCK: Mutex<()> = Mutex::new(());

struct SpawnedPlayer {
    session: WorldSession,
    inst_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
    guid: ObjectGuid,
}

fn spawn_test_player(
    canonical: &wow_world_core::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
) -> SpawnedPlayer {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(8); // Mage
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, inst_rx) = flume::bounded(256);
    let (tx_realm, realm_rx) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        account_id,
        0,
        0,
        1,
        8,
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
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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

    SpawnedPlayer {
        session,
        inst_rx,
        realm_rx,
        guid,
    }
}

fn make_cond(
    source_type: ConditionSourceType,
    source_group: u32,
    source_entry: i32,
    source_id: u32,
    condition_type: ConditionType,
    v1: u32,
    v2: u32,
) -> Condition {
    Condition {
        source_type,
        source_group,
        source_entry,
        source_id,
        else_group: 0,
        condition_type,
        condition_target: 0,
        condition_value1: v1,
        condition_value2: v2,
        condition_value3: 0,
        condition_string_value1: String::new(),
        negative_condition: false,
        error_type: 0,
        error_text_id: 0,
        reference_id: 0,
        script_id: 0,
    }
}

fn add_visible_aura(player: &mut Player, spell_id: i32, slot: u8) {
    player.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: player.unit().world().object().guid(),
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0x010D, // AFLAG_POSITIVE (0x0100) | duration/scalable
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<Option<ServerOpcodes>> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push(WorldPacket::from_bytes(&raw).server_opcode());
    }
    out
}

#[test]
fn unit_condition_db2_evaluation_and_spell_visual_selection_like_cpp() {
    let _guard = GLOBAL_TEST_LOCK.lock().unwrap();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let player = spawn_test_player(&canonical, &registry, 1, 100, "FrostMage", Position::ZERO);

    // UnitCondition 501: Class == 8 (Mage) && HasHelpfulAuraSpell == 1459 (Arcane Intellect).
    let cond_501 = UnitConditionEntryLikeCpp {
        id: 501,
        flags: 0,
        variable: [2, 17, 0, 0, 0, 0, 0, 0],
        op: [1, 1, 0, 0, 0, 0, 0, 0],
        value: [8, 1459, 0, 0, 0, 0, 0, 0],
    };
    // UnitCondition 502 (OR): HealthPct <= 30 || Level >= 80
    let cond_502 = UnitConditionEntryLikeCpp {
        id: 502,
        flags: UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP,
        variable: [12, 3, 0, 0, 0, 0, 0, 0],
        op: [4, 6, 0, 0, 0, 0, 0, 0],
        value: [30, 80, 0, 0, 0, 0, 0, 0],
    };
    let uc_store = Arc::new(UnitConditionStoreLikeCpp::from_entries([
        cond_501, cond_502,
    ]));
    let presence = ConditionPresenceCatalog::from_effective_ids([], [501, 502])
        .with_unit_condition_store(uc_store);

    // Without aura 1459: cond 501 fails, cond 502 passes (level 80 >= 80).
    let core = SessionHubHostLikeCpp::core(&player.session);
    assert_eq!(
        eval_player_caster_unit_condition_like_cpp(core, 501, Some(&presence), None),
        Some(false)
    );
    assert_eq!(
        eval_player_caster_unit_condition_like_cpp(core, 502, Some(&presence), None),
        Some(true)
    );

    // Spell visual selection picks row 2 (cond 502) when row 1 (cond 501) fails, then switches to row 1!
    let row1 = SpellXSpellVisualEntry {
        id: 9001,
        difficulty_id: 0,
        spell_visual_id: 1,
        probability: 1.0,
        flags: 0,
        priority: 0,
        spell_icon_file_id: 0,
        active_icon_file_id: 0,
        viewer_unit_condition_id: 0,
        viewer_player_condition_id: 0,
        caster_unit_condition_id: 501,
        caster_player_condition_id: 0,
        spell_id: 133,
    };
    let row2 = SpellXSpellVisualEntry {
        id: 9002,
        caster_unit_condition_id: 502,
        ..row1
    };
    let pick = || {
        select_spell_visual_id_with_evaluators(
            &[&row1, &row2],
            Some(&presence),
            SpellVisualCasterKind::Player,
            |_| Ok(true),
            |cid| {
                Ok(
                    eval_player_caster_unit_condition_like_cpp(core, cid, Some(&presence), None)
                        .unwrap_or(false),
                )
            },
        )
        .unwrap()
    };
    assert_eq!(pick(), 9002);

    // Apply Arcane Intellect (1459) -> cond 501 passes -> row 9001 selected!
    {
        let mut g = canonical.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player.guid)
            .unwrap();
        add_visible_aura(p, 1459, 0);
    }
    assert_eq!(
        eval_player_caster_unit_condition_like_cpp(core, 501, Some(&presence), None),
        Some(true)
    );
    assert_eq!(pick(), 9001);
}

#[test]
fn areatrigger_client_and_spell_proc_conditions_evaluate_full_snapshots_like_cpp() {
    let _guard = GLOBAL_TEST_LOCK.lock().unwrap();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let player = spawn_test_player(
        &canonical,
        &registry,
        2,
        200,
        "TriggerTester",
        Position::ZERO,
    );

    // AreaTrigger 777 requires QuestRewarded(9001) AND Aura(1459) — both previously rejected by 17-type whitelist!
    // AreaTrigger 778 has script_id != 0 -> must still fail closed!
    // SpellProc for aura 44544 (Fingers of Frost) requires actor to have Aura(7302).
    let mut scripted_at = make_cond(
        ConditionSourceType::AreaTriggerClientTriggered,
        0,
        778,
        0,
        ConditionType::None,
        0,
        0,
    );
    scripted_at.script_id = 42;
    let store = ConditionEntriesByTypeStore::from_conditions_like_cpp([
        make_cond(
            ConditionSourceType::AreaTriggerClientTriggered,
            0,
            777,
            0,
            ConditionType::QuestRewarded,
            9001,
            0,
        ),
        make_cond(
            ConditionSourceType::AreaTriggerClientTriggered,
            0,
            777,
            0,
            ConditionType::Aura,
            1459,
            0,
        ),
        scripted_at,
        make_cond(
            ConditionSourceType::SpellProc,
            0,
            44544,
            0,
            ConditionType::Aura,
            7302,
            0,
        ),
    ]);

    let ctx = FullPlayerConditionContextLikeCpp::default();
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        // Before quest/auras: both AreaTrigger 777 & SpellProc 44544 fail; scripted 778 fails closed.
        assert!(!is_area_trigger_client_conditions_met_for_player_like_cpp(
            &store,
            777,
            map.get_typed_player(player.guid).unwrap(),
            &ctx,
        ));
        assert!(!is_area_trigger_client_conditions_met_for_player_like_cpp(
            &store,
            778,
            map.get_typed_player(player.guid).unwrap(),
            &ctx,
        ));
        assert!(!evaluate_spell_proc_conditions_on_map_like_cpp(
            Some(&store),
            map,
            44544,
            player.guid,
            ObjectGuid::EMPTY,
            &ctx,
        ));

        // Satisfy QuestRewarded(9001) + Aura(1459) + Aura(7302).
        let p = map.get_typed_player_mut(player.guid).unwrap();
        p.gameplay_state_mut()
            .quests
            .set_rewarded_like_cpp(9001, true);
        add_visible_aura(p, 1459, 0);
        add_visible_aura(p, 7302, 1);

        assert!(is_area_trigger_client_conditions_met_for_player_like_cpp(
            &store,
            777,
            map.get_typed_player(player.guid).unwrap(),
            &ctx,
        ));
        assert!(!is_area_trigger_client_conditions_met_for_player_like_cpp(
            &store,
            778,
            map.get_typed_player(player.guid).unwrap(),
            &ctx,
        ));
        assert!(evaluate_spell_proc_conditions_on_map_like_cpp(
            Some(&store),
            map,
            44544,
            player.guid,
            ObjectGuid::EMPTY,
            &ctx,
        ));
    }
}

#[test]
fn smart_event_conditions_gate_reactive_gossip_and_polling_5000ms_recheck_like_cpp() {
    let _guard = GLOBAL_TEST_LOCK.lock().unwrap();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(10.0, 20.0, 0.0, 0.0);
    let player = spawn_test_player(&canonical, &registry, 3, 300, "SmartGuest", pos);

    // Spawn creature 55100 with:
    // - event_id 0 (`SMART_EVENT_GOSSIP_HELLO = 64`): SetFaction(35) gated by Aura(21562)
    // - event_id 1 (`SMART_EVENT_UPDATE_OOC = 1`, repeatMin=30_000): SetFaction(77) gated by Aura(21562)
    let entry: u32 = 55100;
    let npc_guid = ObjectGuid::create_creature_like_cpp(1, 0, entry, 551);
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(npc_guid);
        c.unit_mut().world_mut().object_mut().set_entry(entry);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().relocate(pos);
        c.set_faction(14);
        c.unit_mut().set_max_health(1_000);
        c.unit_mut().set_health(1_000);
        c.unit_mut().set_death_state(DeathState::Alive);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    let gossip_row = SmartScriptHolder {
        entry_or_guid: i64::from(entry),
        source_type: SmartScriptType::Creature,
        event_id: 0,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::GossipHello as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0, 0, 0, 0, 0],
        event_param_string: String::new(),
        action_type: 2, // SMART_ACTION_SET_FACTION
        action_params: [35, 0, 0, 0, 0, 0, 0],
        target_type: 1, // SELF
        target_params: [0, 0, 0, 0],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let ooc_row = SmartScriptHolder {
        event_id: 1,
        event_type: SmartEventType::UpdateOoc as u8,
        event_params: [100, 100, 30_000, 30_000, 0], // initial 100ms, repeatMin 30s!
        action_params: [77, 0, 0, 0, 0, 0, 0],
        ..gossip_row.clone()
    };

    // ConditionSourceType::SmartEvent keys by (event_id + 1, entry_or_guid, source_type)!
    let cond_store = Arc::new(ConditionEntriesByTypeStore::from_conditions_like_cpp([
        make_cond(
            ConditionSourceType::SmartEvent,
            1,
            entry as i32,
            0,
            ConditionType::Aura,
            21562,
            0,
        ),
        make_cond(
            ConditionSourceType::SmartEvent,
            2,
            entry as i32,
            0,
            ConditionType::Aura,
            21562,
            0,
        ),
    ]));

    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.smart_scripts = Arc::new(SmartScriptStore::from_rows(vec![
        gossip_row.clone(),
        ooc_row.clone(),
    ]));
    catalogs.condition_store = Some(Arc::clone(&cond_store));

    // 1. Reactive GossipHello without aura 21562 -> condition fails -> faction stays 14!
    let _ = dispatch_gossip_hello_smart_ai_like_cpp(
        0,
        0,
        npc_guid,
        player.guid,
        false,
        &catalogs,
        &canonical,
        &registry,
        |_| None,
    );
    {
        let g = canonical.lock().unwrap();
        assert_eq!(
            g.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(npc_guid)
                .unwrap()
                .faction(),
            14
        );
    }

    // 2. Polling UpdateOoc with repeatMin=30_000ms: fails at 100ms, re-arms to min(30_000, 5_000) = 5_000ms!
    let mut rt = SmartScriptRuntime::new(&[ooc_row.clone()], 42);
    let filter_fail = {
        let g = canonical.lock().unwrap();
        build_smart_event_condition_filter_on_map_like_cpp(
            Some(cond_store.as_ref()),
            g.find_map(0, 0).unwrap().map(),
            &[ooc_row.clone()],
            npc_guid,
            &[Some(player.guid)],
            &FullPlayerConditionContextLikeCpp::default(),
        )
    };
    let mut ctx = SmartEventContext {
        invoker: Some(player.guid),
        is_player_invoker: true,
        condition_filter: filter_fail,
        ..Default::default()
    };
    assert!(rt.on_update(100, &ctx, None).is_empty());

    // Grant aura 21562 -> at 4_900ms still waiting (5_000ms recheck, NOT 30_000ms!), at +200ms fires!
    {
        let mut g = canonical.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player.guid)
            .unwrap();
        add_visible_aura(p, 21562, 0);
    }
    ctx.condition_filter = {
        let g = canonical.lock().unwrap();
        build_smart_event_condition_filter_on_map_like_cpp(
            Some(cond_store.as_ref()),
            g.find_map(0, 0).unwrap().map(),
            &[ooc_row],
            npc_guid,
            &[Some(player.guid)],
            &FullPlayerConditionContextLikeCpp::default(),
        )
    };
    assert!(rt.on_update(4_900, &ctx, None).is_empty());
    assert_eq!(rt.on_update(200, &ctx, None).len(), 1);

    // 3. Reactive GossipHello now that player has aura 21562 -> fires & sets faction to 35!
    let _ = dispatch_gossip_hello_smart_ai_like_cpp(
        0,
        0,
        npc_guid,
        player.guid,
        false,
        &catalogs,
        &canonical,
        &registry,
        |_| None,
    );
    {
        let g = canonical.lock().unwrap();
        assert_eq!(
            g.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(npc_guid)
                .unwrap()
                .faction(),
            35
        );
    }
}

#[test]
fn vehicle_spell_filter_passive_apply_and_creature_template_vehicle_1000ms_eject_like_cpp() {
    let _guard = GLOBAL_TEST_LOCK.lock().unwrap();
    reset_vehicle_condition_timers_for_tests_like_cpp();
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(5.0, 5.0, 0.0, 0.0);
    let pilot = spawn_test_player(&canonical, &registry, 4, 400, "SiegePilot", pos);

    // Configure vehicle creature 77001 with spells [60001 (gated by Aura 8888), 60002 (passive)].
    let veh_entry: u32 = 77001;
    let veh_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, veh_entry, 771);
    let seat_store = VehicleSeatStore::from_entries([VehicleSeatEntry {
        id: 700,
        flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL,
        flags_b: 0,
        flags_c: 0,
        attachment_offset_x: 0.0,
        attachment_offset_y: 0.0,
        attachment_offset_z: 0.0,
    }]);
    let veh_store = VehicleStore::from_entries([VehicleEntry {
        id: 701,
        flags: 0,
        flags_b: 0,
        seat_ids: [700, 0, 0, 0, 0, 0, 0, 0],
    }]);

    let mut spell_store = SpellStore::new();
    // SPELL_ATTR0_PASSIVE = 0x0000_0040
    spell_store.insert_spell_misc_attributes_like_cpp(
        60002,
        [0x0000_0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );

    // VehicleSpell: spell 60001 requires pilot to have Aura 8888 (pilot does NOT have it).
    // CreatureTemplateVehicle: requires pilot to have Aura 9999.
    let cond_store = Arc::new(ConditionEntriesByTypeStore::from_conditions_like_cpp([
        make_cond(
            ConditionSourceType::VehicleSpell,
            veh_entry,
            60001,
            0,
            ConditionType::Aura,
            8888,
            0,
        ),
        make_cond(
            ConditionSourceType::CreatureTemplateVehicle,
            0,
            veh_entry as i32,
            0,
            ConditionType::Aura,
            9999,
            0,
        ),
    ]));
    set_condition_mgr_store_like_cpp(Arc::clone(&cond_store));

    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(veh_guid);
        c.unit_mut().world_mut().object_mut().set_entry(veh_entry);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().relocate(pos);
        c.set_faction(1);
        c.set_spell(0, 60001);
        c.set_spell(1, 60002);
        c.unit_mut().set_max_health(10_000);
        c.unit_mut().set_health(10_000);
        c.unit_mut().set_death_state(DeathState::Alive);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
        assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
            map,
            veh_guid,
            701,
            Some(&veh_store),
            Some(&seat_store),
        ));
    }

    // Board vehicle: spell 60001 is filtered out of PetSpellsMessage; passive 60002 is self-applied!
    assert_eq!(
        enter_vehicle_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&pilot.session),
            Some(&spell_store),
            Some(&veh_store),
            Some(&seat_store),
            pilot.guid,
            veh_guid,
            0,
        ),
        Some(0)
    );
    let mut pet_spells_raw = None;
    while let Ok(raw) = pilot.inst_rx.try_recv() {
        let pkt = WorldPacket::from_bytes(&raw);
        if pkt.server_opcode() == Some(ServerOpcodes::PetSpellsMessage) {
            pet_spells_raw = Some(raw);
        }
    }
    let _ = drain_opcodes(&pilot.realm_rx);
    let raw = pet_spells_raw.expect("SMSG_PET_SPELLS_MESSAGE sent on vehicle board");
    // Verify packed action button for 60002 (slot 1, type 9) appears while gated 60001 (slot 0, type 8) is excluded!
    let has_u32 = |buf: &[u8], val: u32| buf.windows(4).any(|w| w == val.to_le_bytes());
    assert!(!has_u32(&raw, make_unit_action_button_like_cpp(60001, 8)));
    assert!(has_u32(&raw, make_unit_action_button_like_cpp(60002, 9)));
    {
        let g = canonical.lock().unwrap();
        let c = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(veh_guid)
            .unwrap();
        assert!(
            c.unit()
                .subsystems()
                .auras
                .applied_auras
                .iter()
                .any(|a| a.spell_id == 60002)
        );
    }

    // CreatureTemplateVehicle 1000ms timer: at 500ms pilot still seated; at +500ms pilot ejected!
    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.condition_store = Some(Arc::clone(&cond_store));
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&catalogs, &canonical, &registry, 500),
        0
    );
    {
        let g = canonical.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(pilot.guid)
            .unwrap();
        assert_eq!(p.unit().subsystems().vehicle.vehicle_guid, Some(veh_guid));
    }
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&catalogs, &canonical, &registry, 500),
        1
    );
    assert!(drain_opcodes(&pilot.realm_rx).contains(&Some(ServerOpcodes::ControlUpdate)));
    {
        let g = canonical.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(pilot.guid)
            .unwrap();
        assert!(p.unit().subsystems().vehicle.vehicle_guid.is_none());
    }

    clear_condition_mgr_store_like_cpp();
}
