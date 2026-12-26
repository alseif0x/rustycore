// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.240 end-to-end integration tests:
//! 1. Battleground/Arena prep countdown (`WaitJoin -> InProgress`), `SMSG_START_TIMER` (`0x25A5`,
//!    `CONNECTION_TYPE_REALM`), `StartingEventCloseDoors` -> `StartingEventOpenDoors` (`GoState`),
//!    `AtStartOfEncounter(Battleground)` + `SPELL_ARENA_PREPARATION` (`32727`) & `<= 30s` positive
//!    aura strip, and 300s `_ProcessOfflineQueue` removal.
//! 2. Arena `HandlePlayerUnderMap` rescue (`MovementHandler.cpp:439` `SMSG_MOVE_TELEPORT` instead
//!    of lethal void damage) and `Battleground::HandleAreaTrigger` (`EotS` `4530` exploit teleport
//!    during `WaitJoin`, Dalaran Sewers `5347` Demonic Circle `48018` removal).
//! 3. Live `SPELL_AURA_BIND_SIGHT` (`1`) viewpoint apply (`ActivePlayerData::FarsightObject`),
//!    vehicle-board `Player::StopCastingBindSight` (`Vehicle.cpp:854`), and `BindSight` removal.
//! 4. Live `SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS` (`332`) / `TRIGGERED` (`333`) cast override and
//!    `SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST` (`0x0004_0000`) zero-power-cost execution.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{DeathState, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::aura_types::{
    SPELL_AURA_BIND_SIGHT, SPELL_AURA_MOD_INVISIBILITY, SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS,
    SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS_TRIGGERED,
};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::{
    MapEntry, MapStore, SpellEffectInfo, SpellInfo, SpellPowerCostInfoLikeCpp, SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraRef, Creature, GameObject, GoState,
    MapObjectRecord, Player, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
};
use wow_map::MapKey;
use wow_packet::packets::movement::MovementInfo;
use wow_packet::packets::spell::SpellCastVisual;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, SessionState, WorldSession,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::CreatureTextCatalogsLikeCpp;
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, apply_bind_sight_viewpoint_from_core_like_cpp,
    handle_under_map_like_cpp, stop_casting_bind_sight_from_core_like_cpp,
};
use wow_world_instances::{
    ARENA_COUNTDOWN_MAX_SECS_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP, BgAreaTriggerActionLikeCpp, BgTeamLikeCpp,
    SPELL_ARENA_PREPARATION_LIKE_CPP, SPELL_WARL_DEMONIC_CIRCLE_LIKE_CPP,
    bg_match_begin_wait_join_prep_like_cpp, bg_match_clear_instance_like_cpp,
    bg_match_mark_player_offline_like_cpp, bg_match_player_score_snapshot_like_cpp,
    bg_match_register_arena_player_like_cpp, bg_runtime_match_snapshot_like_cpp,
    handle_bg_area_trigger_like_cpp, install_global_bg_under_map_rescue_hook_like_cpp,
};
use wow_world_spell::{
    SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP, SpellbookHostLikeCpp,
    represented_cast_spell_info_like_cpp, represented_cast_spell_info_with_trigger_flags_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn mk_spell(spell_id: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 2,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: Vec::new(),
    }
}

fn test_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
        MapEntry {
            id: 559,
            instance_type: 4,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 566,
            instance_type: 3,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 617,
            instance_type: 4,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

#[allow(clippy::too_many_arguments)]
fn spawn_session_on_map(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    map_id: u32,
    instance_id: u32,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(map_id, instance_id).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(8);
        u.set_level(80);
        u.set_max_health(20_000);
        u.set_health(20_000);
        u.set_max_power(PowerType::Mana, 10_000);
        u.set_power(PowerType::Mana, 50);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(map_id, instance_id).is_none() {
            g.create_world_map(map_id, instance_id);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(map_id, instance_id), pos)
            .unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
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
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let reg = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new(name, account_id, 0, 1, 8, 0, 2),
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
    (session, rx_inst, rx_realm, guid)
}

fn aura_app(
    spell_id: i32,
    caster: ObjectGuid,
    slot: u8,
    dur_total: i32,
    dur_rem: i32,
    flags: u32,
    interrupt_flags2: u32,
) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: dur_total,
        duration_remaining: dur_rem,
        stack_count: 1,
        aura_flags: flags,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: interrupt_flags2,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
}

#[test]
fn arena_prep_doors_start_timer_match_start_cleanup_and_offline_queue_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let (map_id, inst_id) = (559u16, 240_101u32);
    bg_match_clear_instance_like_cpp(map_id, inst_id);

    let (_sess, _rx_inst, _rx_realm, p_guid) = spawn_session_on_map(
        &canonical,
        &registry,
        u32::from(map_id),
        inst_id,
        24001,
        240_001,
        "ArenaPrepP240",
        Position::xyz(4092.2, 2872.0, 12.16),
    );
    let opp_guid = ObjectGuid::create_player(0, 240_002);

    // Spawn an Arena gate GameObject on map 559 and seed player auras:
    // - slot 0: SPELL_ARENA_PREPARATION (32727) -> stripped at match start
    // - slot 1: short 20s positive buff (0x0100) -> stripped at Arena start
    // - slot 2: 60s positive buff -> preserved
    // - slot 3: 15s invisibility aura -> preserved
    // - slot 4: StartOfEncounter aura (interrupt_flags2 = 0x100) -> stripped via AtStartOfEncounter
    let door_guid = ObjectGuid::create_gameobject_like_cpp(0, map_id, 183_978, 240_901);
    {
        let mut g = canonical.lock().unwrap();
        let map = g
            .find_map_mut(u32::from(map_id), inst_id)
            .unwrap()
            .map_mut();
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(door_guid);
        go.world_mut().set_map(u32::from(map_id), inst_id).unwrap();
        go.set_go_state(GoState::Active);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();

        let p = map.get_typed_player_mut(p_guid).unwrap();
        p.insert_player_visible_aura_like_cpp(aura_app(
            SPELL_ARENA_PREPARATION_LIKE_CPP,
            p_guid,
            0,
            60_000,
            60_000,
            0x0100,
            0,
        ));
        p.insert_player_visible_aura_like_cpp(aura_app(
            24_010, p_guid, 1, 20_000, 18_000, 0x0100, 0,
        ));
        p.insert_player_visible_aura_like_cpp(aura_app(
            24_011, p_guid, 2, 60_000, 55_000, 0x0100, 0,
        ));
        let mut inv = aura_app(24_012, p_guid, 3, 15_000, 15_000, 0x0100, 0);
        inv.represented_effect = Some(wow_entities::RepresentedAuraEffectLikeCpp::Invisibility);
        p.insert_player_visible_aura_like_cpp(inv);
        p.insert_player_visible_aura_like_cpp(aura_app(
            24_013, p_guid, 4, 300_000, 290_000, 0x0100, 0x100,
        ));
    }

    bg_match_register_arena_player_like_cpp(
        map_id,
        inst_id,
        p_guid,
        BgTeamLikeCpp::Alliance,
        false,
        2,
        0,
    );
    bg_match_register_arena_player_like_cpp(
        map_id,
        inst_id,
        opp_guid,
        BgTeamLikeCpp::Horde,
        false,
        2,
        0,
    );
    bg_match_begin_wait_join_prep_like_cpp(map_id, inst_id, vec![door_guid]);

    let mut inv_spell = mk_spell(24_012);
    inv_spell.effects.push(SpellEffectInfo {
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_AURA,
        effect_aura: SPELL_AURA_MOD_INVISIBILITY,
        ..Default::default()
    });
    let mut sp_store = SpellStore::new();
    sp_store.insert(24_012, inv_spell);
    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.spell_store = Some(Arc::new(sp_store));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let get_rec = || registry.creature_text_recipients(|_| None);
    let mut dirty_maps = Vec::new();

    // Tick 1 (100ms): BG_STARTING_EVENT_1 closes doors (GoState::Ready) & sends StartTimer(60s) on REALM.
    let del1 = hook(
        &catalogs,
        &canonical,
        &get_rec,
        &|_| None,
        None,
        100,
        None,
        &mut dirty_maps,
    );
    {
        let g = canonical.lock().unwrap();
        let door = g
            .find_map(u32::from(map_id), inst_id)
            .unwrap()
            .map()
            .get_typed_game_object(door_guid)
            .unwrap();
        assert_eq!(door.data().state, GoState::Ready as i8);
    }
    let st_pkt = del1
        .iter()
        .find(|d| {
            d.recipient_guid == p_guid
                && d.realm
                && opcode_of(&d.packet_bytes) == ServerOpcodes::StartTimer as u16
        })
        .expect("StartTimer over REALM");
    assert_eq!(
        i32::from_le_bytes(st_pkt.packet_bytes[2..6].try_into().unwrap()),
        ARENA_COUNTDOWN_MAX_SECS_LIKE_CPP
    );

    // Advance remaining prep intervals (30s + 15s + 15s) -> BG_STARTING_EVENT_4 opens doors & starts Arena.
    let mut all_start_deliveries = Vec::new();
    for step in [30_000, 15_000, 15_000] {
        all_start_deliveries.extend(hook(
            &catalogs,
            &canonical,
            &get_rec,
            &|_| None,
            None,
            step,
            None,
            &mut dirty_maps,
        ));
    }
    {
        let g = canonical.lock().unwrap();
        let map = g.find_map(u32::from(map_id), inst_id).unwrap().map();
        assert_eq!(
            map.get_typed_game_object(door_guid).unwrap().data().state,
            GoState::Active as i8
        );
        let apps = map
            .get_typed_player(p_guid)
            .unwrap()
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        assert!(!apps.contains_key(&0), "Arena Preparation must be removed");
        assert!(
            !apps.contains_key(&1),
            "<=30s positive buff must be stripped"
        );
        assert!(apps.contains_key(&2), "60s positive buff must remain");
        assert!(apps.contains_key(&3), "Invisibility aura must remain");
        assert!(
            !apps.contains_key(&4),
            "StartOfEncounter aura must be stripped"
        );
    }
    let inst_ops: Vec<u16> = all_start_deliveries
        .iter()
        .filter(|d| d.recipient_guid == p_guid && !d.realm)
        .map(|d| opcode_of(&d.packet_bytes))
        .collect();
    assert!(inst_ops.contains(&(ServerOpcodes::AuraUpdate as u16)));

    // Offline opponent eviction after 300s (marked offline at unix_now() - 400s -> immediately due).
    let past = wow_world_core::session::connection_identity::unix_now()
        - BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP
        - 10;
    bg_match_mark_player_offline_like_cpp(map_id, inst_id, opp_guid, past);
    let _ = hook(
        &catalogs,
        &canonical,
        &get_rec,
        &|_| None,
        None,
        1_000,
        None,
        &mut dirty_maps,
    );
    let snap = bg_runtime_match_snapshot_like_cpp(map_id, inst_id).unwrap();
    assert_eq!(snap.winner, Some(BgTeamLikeCpp::Alliance));
    assert!(
        bg_match_player_score_snapshot_like_cpp(map_id, inst_id, opp_guid)
            .team
            .is_none()
    );
    bg_match_clear_instance_like_cpp(map_id, inst_id);
}

#[tokio::test]
async fn arena_under_map_rescue_bg_triggers_bind_sight_and_override_spells_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    install_global_bg_under_map_rescue_hook_like_cpp();

    // 1. Arena HandlePlayerUnderMap rescue (Nagrand 559) emits MoveTeleport instead of void death.
    let (mut arena_sess, rx_arena_inst, _rx_arena_realm, arena_guid) = spawn_session_on_map(
        &canonical,
        &registry,
        559,
        240_201,
        24003,
        240_003,
        "UnderMapP240",
        Position::xyz(4055.0, 2919.0, -5000.0),
    );
    let mut move_info = MovementInfo::default();
    move_info.position = Position::new(4055.0, 2919.0, -5000.0, 1.25);
    let spawn_cats = CreatureSpawnCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let dmg_ev =
        handle_under_map_like_cpp(&mut arena_sess, &move_info, &spawn_cats, &item_gen).await;
    assert!(
        dmg_ev.is_none(),
        "Arena under-map rescue must skip void death"
    );
    let mut arena_ops = Vec::new();
    while let Ok(pkt) = rx_arena_inst.try_recv() {
        arena_ops.push(opcode_of(&pkt));
    }
    assert!(
        arena_ops.contains(&(ServerOpcodes::MoveTeleport as u16)),
        "expected MoveTeleport rescue packet, got {arena_ops:?}"
    );
    {
        let g = canonical.lock().unwrap();
        let p = g
            .find_map(559, 240_201)
            .unwrap()
            .map()
            .get_typed_player(arena_guid)
            .unwrap();
        assert!(p.unit().is_alive());
    }

    // 2. BG AreaTrigger exploit teleport (EotS WaitJoin 4530) & Dalaran Sewers 5347 Demonic Circle.
    bg_match_begin_wait_join_prep_like_cpp(BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, 240_202, Vec::new());
    assert!(matches!(
        handle_bg_area_trigger_like_cpp(
            BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
            240_202,
            BgTeamLikeCpp::Horde,
            4530,
            false
        ),
        BgAreaTriggerActionLikeCpp::ExploitTeleport(_)
    ));
    bg_match_clear_instance_like_cpp(BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, 240_202);
    bg_match_register_arena_player_like_cpp(
        617,
        240_203,
        arena_guid,
        BgTeamLikeCpp::Alliance,
        false,
        2,
        0,
    );
    assert_eq!(
        handle_bg_area_trigger_like_cpp(617, 240_203, BgTeamLikeCpp::Alliance, 5347, true),
        BgAreaTriggerActionLikeCpp::RemoveAuraSpell(SPELL_WARL_DEMONIC_CIRCLE_LIKE_CPP)
    );
    bg_match_clear_instance_like_cpp(617, 240_203);

    // 3. BindSight apply/stop & Override Actionbar Spells (332 + ATTR8 / 333) with zero-power check.
    let (mut world_sess, rx_world_inst, _rx_world_realm, player_guid) = spawn_session_on_map(
        &canonical,
        &registry,
        0,
        0,
        24004,
        240_004,
        "SightOverrideP240",
        Position::xyz(10.0, 20.0, 0.0),
    );
    let creature_guid = ObjectGuid::create_creature_like_cpp(0, 0, 240_888, 240_888);
    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(creature_guid);
        c.unit_mut().world_mut().object_mut().set_entry(240_888);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut().world_mut().object_mut().add_to_world();
        {
            let auras = &mut c.unit_mut().subsystems_mut().auras;
            auras.set_visible(0, AuraRef::new(24_050, player_guid));
            auras.register_applied_aura_type_like_cpp(
                AppliedAuraRef::new(24_050, player_guid, 0, 1),
                SPELL_AURA_BIND_SIGHT,
            );
        }
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }
    assert!(apply_bind_sight_viewpoint_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&world_sess),
        player_guid,
        creature_guid,
    ));
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .active_data()
            .farsight_object,
        creature_guid
    );
    let fs_pkt = rx_world_inst
        .try_recv()
        .expect("FarsightObject VALUES update");
    assert_eq!(opcode_of(&fs_pkt), ServerOpcodes::UpdateObject as u16);

    assert!(stop_casting_bind_sight_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&world_sess),
        player_guid,
        None,
    ));
    {
        let g = canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        assert_eq!(
            map.get_typed_player(player_guid)
                .unwrap()
                .active_data()
                .farsight_object,
            ObjectGuid::EMPTY
        );
        assert!(
            !map.get_typed_creature(creature_guid)
                .unwrap()
                .unit()
                .subsystems()
                .auras
                .has_aura_type_like_cpp(SPELL_AURA_BIND_SIGHT)
        );
    }

    // 4. SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS (332) with ATTR8 ignore-cost + 333 triggered override.
    let base_spell = mk_spell(24_100);
    let mut override_target = mk_spell(24_101);
    override_target.power_costs.push(SpellPowerCostInfoLikeCpp {
        order_index: 0,
        power_type: PowerType::Mana as i8,
        mana_cost: 5_000, // Player only has 50 mana -> must succeed due to ignore-cost override!
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        required_aura_spell_id: 0,
        optional_cost: 0,
    });
    let mut aura_332 = mk_spell(24_102);
    aura_332.effects.push(SpellEffectInfo {
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_AURA,
        effect_aura: SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS,
        effect_misc_value_1: 24_100,
        effect_base_points: 24_101,
        ..Default::default()
    });
    let mut aura_333 = mk_spell(24_103);
    aura_333.effects.push(SpellEffectInfo {
        effect_index: 0,
        effect: SPELL_EFFECT_APPLY_AURA,
        effect_aura: SPELL_AURA_OVERRIDE_ACTIONBAR_SPELLS_TRIGGERED,
        effect_misc_value_1: 24_100,
        effect_base_points: 24_101,
        ..Default::default()
    });
    let mut store = SpellStore::new();
    store.insert(24_100, base_spell.clone());
    store.insert(24_101, override_target);
    store.insert(24_102, aura_332);
    store.insert(24_103, aura_333);
    let mut attrs = [0u32; 15];
    attrs[8] = SPELL_ATTR8_IGNORE_SPELLCAST_OVERRIDE_COST_LIKE_CPP;
    store.insert_spell_misc_attributes_like_cpp(24_102, attrs);
    world_sess.set_spell_store(Arc::new(store));
    {
        let mut g = canonical.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        p.insert_player_visible_aura_like_cpp(aura_app(24_102, player_guid, 5, -1, -1, 0x0100, 0));
    }

    let (resolved, trig_flags) =
        represented_cast_spell_info_with_trigger_flags_like_cpp(&world_sess, &base_spell);
    assert_eq!(resolved.spell_id, 24_101);
    assert_eq!(trig_flags, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP);
    assert_eq!(
        represented_cast_spell_info_like_cpp(&world_sess, &base_spell).spell_id,
        24_101
    );

    // Live check_spell_power_like_cpp must succeed despite 5,000 mana cost > 50 player mana.
    let (spell_state, mut hub) = SpellbookHostLikeCpp::split_spell_state_mut(&mut world_sess);
    assert!(spell_state.check_spell_power_like_cpp(
        &mut hub,
        &resolved,
        ObjectGuid::EMPTY,
        resolved.spell_id,
        &SpellCastVisual::default(),
    ));
}
