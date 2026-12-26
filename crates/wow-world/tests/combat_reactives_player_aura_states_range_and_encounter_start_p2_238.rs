// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.238 end-to-end integration tests:
//! 1. Victim melee reactives (`Dodge`/`Parry`/`Block`, Rogue Dodge skip), 4s reactive timer
//!    expiry, live player health-threshold `AuraState` VALUES sync, and 15s open-world combat
//!    range drop (plus dungeon retention) via `SessionCore`.
//! 2. Live `Unit::AtStartOfEncounter` aura cleanup + `SMSG_INSTANCE_ENCOUNTER_START` /
//!    `SMSG_AURA_UPDATE` delivery through `boss_encounter_post_lifecycle_hook_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use wow_constants::{DeathState, ServerOpcodes, UnitFlags};
use wow_core::{ObjectGuid, Position};
use wow_data::{MapEntry, MapStore};
use wow_entities::{
    AURA_STATE_DEFENSIVE, AURA_STATE_HEALTHY_75_PERCENT, AURA_STATE_WOUND_HEALTH_20_80,
    AURA_STATE_WOUND_HEALTH_35_80, AURA_STATE_WOUNDED_20_PERCENT, AURA_STATE_WOUNDED_25_PERCENT,
    AURA_STATE_WOUNDED_35_PERCENT, AuraApplicationLikeCpp, Player,
    REACTIVE_TIMER_START_MS_LIKE_CPP, ReactiveTypeLikeCpp,
};
use wow_instances::InstanceLockMgr;
use wow_map::{ManagedMapKind, MapKey};
use wow_social::group::GroupRegistry;
use wow_social::guild::GuildRegistry;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, SessionState, SmartScriptTickSummaryLikeCpp,
    WorldSession, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP, SessionHubHostLikeCpp,
    apply_at_start_of_encounter_to_player_like_cpp,
};
use wow_world_creature::{
    CLASS_ROGUE_LIKE_CPP, CreatureTextCatalogsLikeCpp,
    HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP, SmartScriptInstanceDataEventLikeCpp,
    record_victim_melee_reactive_like_cpp,
    tick_player_reactives_health_states_and_combat_range_from_core_like_cpp,
};
use wow_world_instances::instance_script_register_for_map_like_cpp;
use wow_world_spell::melee_rules::RepresentedMeleeOutcomeLikeCpp;
use wow_world_test_support::map_objects::{add_canonical_test_creature_on_map, shared_map_manager};

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn test_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 631, // Icecrown Citadel (Raid)
            instance_type: 2,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

#[allow(clippy::too_many_arguments)]
fn spawn_session_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    group_reg: &Arc<GroupRegistry>,
    guilds: &Arc<GuildRegistry>,
    lock_mgr: &Arc<RwLock<InstanceLockMgr>>,
    map_id: u32,
    instance_id: u32,
    is_dungeon: bool,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    class_id: u8,
    pos: Position,
) -> (WorldSession, flume::Receiver<Vec<u8>>, ObjectGuid) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(map_id, instance_id).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(class_id);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(map_id, instance_id).is_none() {
            if is_dungeon {
                g.create_map_entry(
                    map_id,
                    instance_id,
                    3,
                    ManagedMapKind::Dungeon {
                        has_reset_schedule: true,
                    },
                );
            } else {
                g.create_world_map(map_id, instance_id);
            }
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(map_id, instance_id), pos)
            .unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, _rx_realm) = flume::bounded(256);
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
    session.set_map_store(test_map_store());
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.directory.group_registry = Some(Arc::clone(group_reg));
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.instance_lock_mgr = Some(Arc::clone(lock_mgr));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let reg = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new(name, account_id, 0, 1, class_id, 0, 2),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: map_id as u16,
            instance_id,
            position: pos,
            is_in_world: true,
            level: 80,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: tx_realm,
        send_tx: tx_inst,
        command_tx: cmd_tx,
        session_phase_tx: detached_session_phase_rail_like_cpp(),
        durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
            DurableCreatureRuntimeCommandsLikeCpp::default(),
        )),
        client_visible_guids_like_cpp: Default::default(),
        client_visible_transports_like_cpp: Default::default(),
        advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
        visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
    };
    let _ = registry.register_or_replace(guid, reg, Default::default());
    (session, rx_inst, guid)
}

#[test]
fn reactives_health_aura_states_and_open_world_vs_dungeon_combat_drop_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    let (warrior_session, warrior_rx, warrior_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        0,
        0,
        false,
        23801,
        238_001,
        "WarriorP238",
        1,
        Position::xyz(0.0, 0.0, 0.0),
    );
    let (_rogue_session, _rogue_rx, rogue_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        0,
        0,
        false,
        23802,
        238_002,
        "RogueP238",
        CLASS_ROGUE_LIKE_CPP,
        Position::xyz(5.0, 0.0, 0.0),
    );
    let (dungeon_session, _dungeon_rx, dungeon_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        631,
        55,
        true,
        23803,
        238_003,
        "RaiderP238",
        1,
        Position::xyz(0.0, 0.0, 0.0),
    );

    let near_mob = ObjectGuid::create_creature_like_cpp(0, 0, 23810, 1);
    let far_mob = ObjectGuid::create_creature_like_cpp(0, 0, 23811, 2);
    let dungeon_far_mob = ObjectGuid::create_creature_like_cpp(631, 55, 23812, 3);
    add_canonical_test_creature_on_map(
        &canonical,
        near_mob,
        23810,
        Position::xyz(20.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_creature_on_map(
        &canonical,
        far_mob,
        23811,
        Position::xyz(160.0, 0.0, 0.0),
        0,
        0,
        0,
    );
    add_canonical_test_creature_on_map(
        &canonical,
        dungeon_far_mob,
        23812,
        Position::xyz(160.0, 0.0, 0.0),
        0,
        631,
        55,
    );

    // 1. Trigger victim melee reactives (Warrior Dodge succeeds; Rogue Dodge skips, Rogue Parry succeeds).
    {
        let mut guard = canonical.lock().unwrap();
        let ow = guard.find_map_mut(0, 0).unwrap().map_mut();
        {
            let w = ow.get_typed_player_mut(warrior_guid).unwrap().unit_mut();
            w.set_health(1_800); // 18% HP -> below 20/25/35%
            assert!(record_victim_melee_reactive_like_cpp(
                w,
                RepresentedMeleeOutcomeLikeCpp::Dodge,
                false,
            ));
            assert_eq!(
                w.subsystems()
                    .auras
                    .reactive_timer_ms_like_cpp(ReactiveTypeLikeCpp::Defense),
                REACTIVE_TIMER_START_MS_LIKE_CPP
            );
            assert!(w.subsystems().auras.has_aura_state(AURA_STATE_DEFENSIVE));
            for mob in [near_mob, far_mob] {
                let _ = w
                    .subsystems_mut()
                    .combat
                    .set_in_combat_with(mob, false, false);
            }
            w.set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        }
        for mob in [near_mob, far_mob] {
            let c = ow.get_typed_creature_mut(mob).unwrap();
            c.enter_combat(warrior_guid);
            let _ =
                c.unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_in_combat_with(warrior_guid, false, false);
            c.unit_mut().set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        }
        {
            let r = ow.get_typed_player_mut(rogue_guid).unwrap().unit_mut();
            assert!(!record_victim_melee_reactive_like_cpp(
                r,
                RepresentedMeleeOutcomeLikeCpp::Dodge,
                true,
            ));
            assert!(!r.subsystems().auras.has_aura_state(AURA_STATE_DEFENSIVE));
            assert!(record_victim_melee_reactive_like_cpp(
                r,
                RepresentedMeleeOutcomeLikeCpp::Parry,
                true,
            ));
            assert!(r.subsystems().auras.has_aura_state(AURA_STATE_DEFENSIVE));
        }

        let dg = guard.find_map_mut(631, 55).unwrap().map_mut();
        {
            let dp = dg.get_typed_player_mut(dungeon_guid).unwrap().unit_mut();
            let _ = dp
                .subsystems_mut()
                .combat
                .set_in_combat_with(dungeon_far_mob, false, false);
            dp.set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        }
        {
            let dc = dg.get_typed_creature_mut(dungeon_far_mob).unwrap();
            dc.enter_combat(dungeon_guid);
            let _ = dc.unit_mut().subsystems_mut().combat.set_in_combat_with(
                dungeon_guid,
                false,
                false,
            );
            dc.unit_mut().set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
        }
    }

    let w_core = SessionHubHostLikeCpp::core(&warrior_session);
    // Tick 3,999ms: reactive still active; health-threshold bits sync & emit UpdateObject.
    let s1 = tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(w_core, 3_999);
    assert!(s1.aura_state_updated && s1.packets_sent == 1 && s1.combat_refs_dropped == 0);
    let pkt1 = warrior_rx
        .try_recv()
        .expect("UpdateObject for health AuraState");
    assert_eq!(opcode_of(&pkt1), ServerOpcodes::UpdateObject as u16);
    {
        let guard = canonical.lock().unwrap();
        let auras = &guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(warrior_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras;
        assert!(auras.has_aura_state(AURA_STATE_DEFENSIVE));
        assert!(auras.has_aura_state(AURA_STATE_WOUNDED_20_PERCENT));
        assert!(auras.has_aura_state(AURA_STATE_WOUNDED_25_PERCENT));
        assert!(auras.has_aura_state(AURA_STATE_WOUNDED_35_PERCENT));
        assert!(auras.has_aura_state(AURA_STATE_WOUND_HEALTH_20_80));
        assert!(auras.has_aura_state(AURA_STATE_WOUND_HEALTH_35_80));
        assert!(!auras.has_aura_state(AURA_STATE_HEALTHY_75_PERCENT));
    }

    // Tick +1ms (total 4,000ms): reactive expires, health bits remain, UpdateObject emitted.
    let s2 = tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(w_core, 1);
    assert!(s2.aura_state_updated && s2.packets_sent == 1);
    let pkt2 = warrior_rx
        .try_recv()
        .expect("UpdateObject on reactive expiry");
    assert_eq!(opcode_of(&pkt2), ServerOpcodes::UpdateObject as u16);
    {
        let guard = canonical.lock().unwrap();
        let auras = &guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(warrior_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras;
        assert!(!auras.has_aura_state(AURA_STATE_DEFENSIVE));
        assert!(auras.has_aura_state(AURA_STATE_WOUNDED_20_PERCENT));
    }

    // Tick +11,000ms (total 15,000ms): far_mob (160y) dropped + reciprocal cleared; near_mob stays.
    let s3 = tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(
        w_core,
        HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP - 4_000,
    );
    assert_eq!((s3.combat_refs_dropped, s3.left_combat), (1, false));
    {
        let guard = canonical.lock().unwrap();
        let ow = guard.find_map(0, 0).unwrap().map();
        let wu = ow.get_typed_player(warrior_guid).unwrap().unit();
        assert!(wu.subsystems().combat.is_in_combat_with(near_mob));
        assert!(!wu.subsystems().combat.is_in_combat_with(far_mob));
        let fu = ow.get_typed_creature(far_mob).unwrap().unit();
        assert!(!fu.subsystems().combat.has_combat());
        assert!(!fu.unit_flags_like_cpp().contains(UnitFlags::IN_COMBAT));
    }

    // Move near_mob to 180y and tick 15s: Warrior drops last combat ref & leaves combat.
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(near_mob)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::xyz(180.0, 0.0, 0.0));
    }
    let s4 = tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(
        w_core,
        HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP,
    );
    assert!(s4.combat_refs_dropped == 1 && s4.left_combat && s4.packets_sent == 1);
    let pkt4 = warrior_rx
        .try_recv()
        .expect("UpdateObject clearing IN_COMBAT");
    assert_eq!(opcode_of(&pkt4), ServerOpcodes::UpdateObject as u16);

    // Dungeon player with far mob (160y) MUST retain combat after 15s (`!GetMap()->IsDungeon()`).
    let d_core = SessionHubHostLikeCpp::core(&dungeon_session);
    let sd = tick_player_reactives_health_states_and_combat_range_from_core_like_cpp(
        d_core,
        HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP,
    );
    assert_eq!((sd.combat_refs_dropped, sd.left_combat), (0, false));
    {
        let guard = canonical.lock().unwrap();
        let du = guard
            .find_map(631, 55)
            .unwrap()
            .map()
            .get_typed_player(dungeon_guid)
            .unwrap()
            .unit();
        assert!(du.subsystems().combat.is_in_combat_with(dungeon_far_mob));
        assert!(du.unit_flags_like_cpp().contains(UnitFlags::IN_COMBAT));
    }
}

#[test]
fn boss_encounter_start_hook_runs_at_start_of_encounter_and_delivers_aura_update_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    let (_session, _rx, player_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        631,
        77,
        true,
        23804,
        238_004,
        "EncounterStartP238",
        1,
        Position::xyz(10.0, 10.0, 0.0),
    );
    let _ = instance_script_register_for_map_like_cpp(631, 77);

    let add_vis = |p: &mut Player, slot: u8, spell_id: i32, flags2: u32| {
        p.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 3,
            caster_guid: player_guid,
            slot,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: flags2,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
    };

    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(631, 77)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        add_vis(
            p,
            0,
            71_001,
            SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP,
        );
        add_vis(
            p,
            1,
            71_002,
            SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP,
        );
        add_vis(p, 2, 71_003, 0);
    }

    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let snapshot = || registry.creature_text_recipients(|_| None);
    let smart_summary = SmartScriptTickSummaryLikeCpp {
        instance_data_events: vec![SmartScriptInstanceDataEventLikeCpp {
            map_id: 631,
            instance_id: 77,
            field: 0,
            data: 1, // EncounterState::InProgress
            is_boss_state: true,
            guid: None,
        }],
        ..Default::default()
    };
    let mut dirty_maps = Vec::new();
    let deliveries = hook(
        &catalogs,
        &canonical,
        &snapshot,
        &|_| None,
        None,
        100,
        Some(&smart_summary),
        &mut dirty_maps,
    );

    let opcodes: Vec<u16> = deliveries
        .iter()
        .filter(|d| d.recipient_guid == player_guid && !d.realm)
        .map(|d| opcode_of(&d.packet_bytes))
        .collect();
    assert!(
        opcodes.contains(&(ServerOpcodes::InstanceEncounterStart as u16)),
        "expected SMSG_INSTANCE_ENCOUNTER_START, got {opcodes:?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::AuraUpdate as u16)),
        "expected SMSG_AURA_UPDATE from AtStartOfEncounter, got {opcodes:?}"
    );

    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(631, 77)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        let vis = p.unit().subsystems().auras.runtime_applications_like_cpp();
        assert!(
            !vis.contains_key(&0),
            "StartOfEncounter aura must be removed"
        );
        assert!(
            !vis.contains_key(&1),
            "StartOfDungeonEncounter aura must be removed"
        );
        assert!(vis.contains_key(&2), "unrelated aura must be preserved");

        // Non-dungeon (Battleground) encounter start keeps StartOfDungeonEncounter, removes StartOfEncounter.
        add_vis(
            p,
            4,
            71_004,
            SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP,
        );
        add_vis(
            p,
            5,
            71_005,
            SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP,
        );
        let bg_out = apply_at_start_of_encounter_to_player_like_cpp(p, false, 0, None, None);
        assert!(bg_out.proc_flag_encounter_start_fired && bg_out.removed_aura_count == 1);
        let vis = p.unit().subsystems().auras.runtime_applications_like_cpp();
        assert!(!vis.contains_key(&4));
        assert!(vis.contains_key(&5));
    }
}
