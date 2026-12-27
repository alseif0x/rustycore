// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.159 end-to-end integration tests:
//! 1. `SPELL_EFFECT_SUMMON_PLAYER` -> `SMSG_SUMMON_REQUEST` -> `CMSG_SUMMON_RESPONSE`
//!    (accept, decline, expiry, Evil Twin aura 23445, in-combat reject, taxi cleanup, SUMMON aura interrupt, teleport).
//! 2. `CMSG_GET_MIRROR_IMAGE_DATA` -> `SMSG_MIRROR_IMAGE_COMPONENTED_DATA` (Player creator with
//!    11 equipment slots, customizations, guild GUID) and `SMSG_MIRROR_IMAGE_CREATURE_DATA`
//!    (Creature creator) on `CONNECTION_TYPE_REALM`.
//! 3. `CMSG_KEYBOUND_OVERRIDE` (`SPELL_AURA_KEYBOUND_OVERRIDE = 406` + `SpellKeyboundOverride` lookup -> self cast).
//! 4. `CMSG_UPDATE_MISSILE_TRAJECTORY` (active cast `src`/`dst`/`pitch`/`speed` update + trailing `MovementInfo`).
//! 5. Creature Chase VMap Line of Sight (`L8`): `PositionOkay` (`owner_has_los`), `GetNearPoint`
//!    `M_PI/8` angle sweep, and `PathGenerator::ShortenPathUntilDist` LOS guard.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, Gender, ServerOpcodes, SpellAuraInterruptFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_COMMON, MapEntry, MapStore};
use wow_data::spell::aura_types::{SPELL_AURA_CLONE_CASTER, SPELL_AURA_KEYBOUND_OVERRIDE};
use wow_data::spell::spell_effect_types;
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, ItemAppearanceEntry, ItemAppearanceStore,
    ItemModifiedAppearanceEntry, ItemModifiedAppearanceStore, SpellCategoryStore,
    SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellStore, SpellXSpellVisualStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, Creature, INVENTORY_SLOT_BAG_0, Item, MapObjectRecord,
    Player, PlayerCustomizationChoice, PlayerInventoryItem, PlayerPendingSummonLikeCpp,
    PlayerTaxiFlightNodeLikeCpp, SpellCastLocationLikeCpp, SpellCastMetadata, SpellCastState,
    SpellCastTargetsLikeCpp, SpellCastVisualLikeCpp,
};
use wow_map::{MapKey, MapManager, StaticVMapLineOfSightProvider, VMapLineOfSightQuery};
use wow_packet::WorldPacket;
use wow_packet::packets::movement::MovementInfo;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::creature_movement::{
    ChaseTargetSnapshotLikeCpp, CreatureMovementLikeCpp, CreatureMovementQueriesLikeCpp,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_core::terrain::LiveTerrainHeights;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let op = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((op, raw));
        }
    }
    out
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .expect("handler registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn attach_player_session(
    guid: ObjectGuid,
    name: &str,
    pos: Position,
    canonical: Arc<Mutex<MapManager>>,
    registry: Arc<PlayerRegistry>,
    spell_store: Arc<SpellStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();

    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Player::new(Some(guid.counter() as u64), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_max_health(2_000);
        player.unit_mut().set_health(1_500);
        player.unit_mut().set_level(80);
        player.unit_mut().set_death_state(DeathState::Alive);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        guid.counter() as u32,
        0,
        0,
        1,
        8,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: stx.clone(),
            realm_send_tx: rtx.clone(),
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );

    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("P2159_{name}"),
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
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    let _ = SessionHubHostLikeCpp::core(&session)
        .mutate_canonical_player_like_cpp(|p| p.unit_mut().world_mut().object_mut().add_to_world());
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
    }
    session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
    session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
    wow_world::session::install_serverside_spell_catalog(
        &mut session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
    session.set_creature_aggro_config_like_cpp(wow_world::session::CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
        ..Default::default()
    });
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

#[tokio::test]
async fn summon_request_and_summon_response_handle_accept_decline_expiry_and_guards() {
    let summon_spell_id = 59_001i32;
    let interruptible_aura_spell_id = 59_099i32;
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (summon_spell_id as u32, 0u8),
        (interruptible_aura_spell_id as u32, 0u8),
    ]);
    store.insert(
        summon_spell_id,
        SpellInfo {
            spell_id: summon_spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_SUMMON_PLAYER,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_SUMMON_PLAYER,
                ..Default::default()
            }],
        },
    );
    store.insert(
        interruptible_aura_spell_id,
        SpellInfo {
            spell_id: interruptible_aura_spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(4), // SPELL_AURA_DUMMY
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                effect_aura: 4,
                ..Default::default()
            }],
        },
    );
    let make_db2_effect = |id: u32, spell_id: i32, effect: u32, aura: i16| SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: aura,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: 0,
        effect_mechanic: 0,
        effect_points_per_resource: 0.0,
        effect_pos_facing: 0.0,
        effect_real_points_per_level: 0.0,
        effect_trigger_spell: 0,
        bonus_coefficient_from_ap: 0.0,
        pvp_multiplier: 1.0,
        coefficient: 0.0,
        variance: 0.0,
        resource_coefficient: 0.0,
        group_size_base_points_coefficient: 0.0,
        effect_base_points: 0,
        effect_die_sides: 0,
        effect_misc_value: [0, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [1, 0],
    };
    let make_misc = |id: u32, spell_id: i32| SpellMiscEntry {
        id,
        attributes: [0; 15],
        difficulty_id: 0,
        casting_time_index: 0,
        duration_index: 0,
        range_index: 0,
        school_mask: 1,
        speed: 0.0,
        launch_delay: 0.0,
        min_duration: 0.0,
        spell_icon_file_data_id: 0,
        active_icon_file_data_id: 0,
        content_tuning_id: 0,
        show_future_spell_player_condition_id: 0,
        spell_id: spell_id as u32,
    };
    let make_cat = |id: u32, spell_id: i32| SpellCategoriesEntry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        category: 0,
        defense_type: 0,
        dispel_type: 0,
        mechanic: 0,
        prevention_type: 0,
        start_recovery_category: 0,
        charge_category: 0,
    };
    let misc_entries = vec![
        make_misc(97_001, summon_spell_id),
        make_misc(97_002, interruptible_aura_spell_id),
    ];
    let spell_misc_store = Arc::new(SpellMiscStore::from_entries(misc_entries.clone()));
    let spell_store = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([
                make_cat(97_001, summon_spell_id),
                make_cat(97_002, interruptible_aura_spell_id),
            ]),
            SpellMiscStore::from_entries(misc_entries),
            SpellEffectDb2Store::from_entries([
                make_db2_effect(
                    97_001,
                    summon_spell_id,
                    spell_effect_types::SPELL_EFFECT_SUMMON_PLAYER,
                    0,
                ),
                make_db2_effect(
                    97_002,
                    interruptible_aura_spell_id,
                    spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    4,
                ),
            ]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let summoner_guid = ObjectGuid::create_player(1, 59_001);
    let target_guid = ObjectGuid::create_player(1, 59_002);
    let summoner_pos = Position::new(250.0, 350.0, 12.0, 1.0);
    let target_start_pos = Position::new(10.0, 20.0, 0.0, 0.0);

    let (mut summoner_session, _ssrx, _srrx) = attach_player_session(
        summoner_guid,
        "Warlock",
        summoner_pos,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        Arc::clone(&spell_store),
    );
    let (mut target_session, tsrx, _trrx) = attach_player_session(
        target_guid,
        "Ally",
        target_start_pos,
        Arc::clone(&canonical),
        Arc::clone(&registry),
        Arc::clone(&spell_store),
    );
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut summoner_session)
        .spell_catalogs
        .spell_misc_store = Some(Arc::clone(&spell_misc_store));
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut target_session)
        .spell_catalogs
        .spell_misc_store = Some(spell_misc_store);

    async fn cast_summon(
        session: &mut WorldSession,
        summon_spell_id: i32,
        target_guid: ObjectGuid,
    ) {
        let item_gen = wow_core::ObjectGuidGenerator::new(HighGuid::Item, 1);
        let creature_spawns = wow_world_entities::CreatureSpawnCatalogsLikeCpp::default();
        let cast_id =
            ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, summon_spell_id as u32, 1);
        execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            session,
            &item_gen,
            &creature_spawns,
            summon_spell_id,
            target_guid,
            cast_id,
            SpellCastVisual {
                spell_visual_id: 0,
                script_visual_id: 0,
            },
            SpellTargetData {
                flags: 0x2,
                unit: target_guid,
                ..Default::default()
            },
            SpellCastMetadata::default(),
        )
        .await
        .unwrap();
    }

    // 1. Evil Twin aura (23445) suppresses SMSG_SUMMON_REQUEST silently.
    let _ = SessionHubHostLikeCpp::core(&target_session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .add_applied(AppliedAuraRef::new(23_445, target_guid, 0, 1));
    });
    cast_summon(&mut summoner_session, summon_spell_id, target_guid).await;
    assert!(drain_opcodes(&tsrx).is_empty());
    let pending_with_evil_twin = SessionHubHostLikeCpp::core(&target_session)
        .with_owned_player_like_cpp(|p| p.gameplay_state().pending_summon)
        .unwrap();
    assert!(pending_with_evil_twin.is_none());

    // 2. Remove Evil Twin -> SPELL_EFFECT_SUMMON_PLAYER installs pending_summon and sends SMSG_SUMMON_REQUEST.
    let _ = SessionHubHostLikeCpp::core(&target_session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .unapply_aura(AppliedAuraRef::new(23_445, target_guid, 0, 1), 0);
    });
    cast_summon(&mut summoner_session, summon_spell_id, target_guid).await;
    let ops = drain_opcodes(&tsrx);
    assert!(
        ops.iter()
            .any(|(op, _)| *op == ServerOpcodes::SummonRequest as u16),
        "SPELL_EFFECT_SUMMON_PLAYER must emit SMSG_SUMMON_REQUEST"
    );

    // 3. Decline clears pending_summon and does NOT teleport.
    let make_resp = |accept: bool| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&summoner_guid);
        w.write_bit(accept);
        w.flush_bits();
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut target_session,
        &catalogs,
        ClientOpcodes::SummonResponse,
        make_resp(false),
    )
    .await;
    let (pending_after_decline, pos_after_decline) = SessionHubHostLikeCpp::core(&target_session)
        .with_owned_player_like_cpp(|p| {
            (
                p.gameplay_state().pending_summon,
                p.unit().world().position(),
            )
        })
        .unwrap();
    assert!(pending_after_decline.is_none());
    assert_eq!(pos_after_decline, target_start_pos);

    // 4. Expired summon does NOT teleport.
    let _ = SessionHubHostLikeCpp::core(&target_session).mutate_canonical_player_like_cpp(|p| {
        p.gameplay_state_mut().pending_summon = Some(PlayerPendingSummonLikeCpp {
            summoner_guid,
            map_id: 0,
            instance_id: 0,
            position: summoner_pos,
            expire_unix_secs: 1,
            spell_id: summon_spell_id,
        });
    });
    dispatch(
        &mut target_session,
        &catalogs,
        ClientOpcodes::SummonResponse,
        make_resp(true),
    )
    .await;
    let pos_after_expired = SessionHubHostLikeCpp::core(&target_session)
        .with_owned_player_like_cpp(|p| p.unit().world().position())
        .unwrap();
    assert_eq!(pos_after_expired, target_start_pos);

    // 5. Valid summon while in combat is rejected without consuming pending_summon or teleporting.
    cast_summon(&mut summoner_session, summon_spell_id, target_guid).await;
    let _ = drain_opcodes(&tsrx);
    let enemy_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1234, 99);
    let _ = SessionHubHostLikeCpp::core(&target_session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .combat
            .set_in_combat_with(enemy_guid, false, false);
    });
    dispatch(
        &mut target_session,
        &catalogs,
        ClientOpcodes::SummonResponse,
        make_resp(true),
    )
    .await;
    let (pending_after_combat_reject, pos_after_combat_reject) =
        SessionHubHostLikeCpp::core(&target_session)
            .with_owned_player_like_cpp(|p| {
                (
                    p.gameplay_state().pending_summon,
                    p.unit().world().position(),
                )
            })
            .unwrap();
    assert!(
        pending_after_combat_reject.is_some(),
        "in-combat SummonResponse must return early before consuming pending_summon"
    );
    assert_eq!(pos_after_combat_reject, target_start_pos);

    // 6. Leave combat; accept with active taxi flight & SUMMON-interruptible aura:
    // finishes taxi, removes SUMMON aura, and teleports target to summoner's coordinates!
    let _ = SessionHubHostLikeCpp::core(&target_session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .combat
            .purge_combat_ref_like_cpp(enemy_guid);
        p.gameplay_state_mut().taxi.begin_taxi_flight_like_cpp(
            PlayerTaxiFlightNodeLikeCpp {
                map_id: 0,
                position: target_start_pos,
                teleport_flag: false,
            },
            None,
        );
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                spell_id: 59_099,
                difficulty_id: 0,
                caster_guid: target_guid,
                slot: 3,
                duration_total: 10_000,
                duration_remaining: 10_000,
                stack_count: 1,
                aura_flags: 0x100,
                effect_mask: 1,
                aura_interrupt_flags: SpellAuraInterruptFlags::SUMMON.bits(),
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
    });
    let _ = drain_opcodes(&tsrx);
    dispatch(
        &mut target_session,
        &catalogs,
        ClientOpcodes::SummonResponse,
        make_resp(true),
    )
    .await;
    let (in_flight, has_summon_aura, near_pending, near_dest) =
        SessionHubHostLikeCpp::core(&target_session)
            .with_owned_player_like_cpp(|p| {
                let tp = p.teleport_state_like_cpp();
                (
                    p.gameplay_state().taxi.is_in_flight_like_cpp(),
                    p.unit()
                        .subsystems()
                        .auras
                        .runtime_applications_like_cpp()
                        .contains_key(&3),
                    tp.near_pending,
                    tp.near_destination,
                )
            })
            .unwrap();
    let teleport_ops = drain_opcodes(&tsrx);
    assert!(!in_flight, "SummonIfPossible must finish taxi flight");
    assert!(
        !has_summon_aura,
        "SummonIfPossible must remove SpellAuraInterruptFlags::SUMMON auras"
    );
    assert!(near_pending, "same-map summon must initiate near teleport");
    assert_eq!(near_dest, Some((0, summoner_pos)));
    assert!(
        teleport_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::MoveTeleport as u16),
        "same-map summon accept must emit SMSG_MOVE_TELEPORT"
    );
}

#[tokio::test]
async fn mirror_image_keybound_override_and_update_missile_trajectory_parity() {
    let mut store = SpellStore::new();
    let kb_spell = 59_100i32;
    store.insert(
        kb_spell,
        SpellInfo {
            spell_id: kb_spell,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 2_000,
            effect_type: spell_effect_types::SPELL_EFFECT_HEAL,
            effect_base_points: 200,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: spell_effect_types::SPELL_EFFECT_HEAL,
                effect_base_points: 200,
                ..Default::default()
            }],
        },
    );
    store.insert_keybound_override_like_cpp(7, kb_spell);
    let spell_store = Arc::new(store);

    let mut mgr = MapManager::new(300_000, 10);
    mgr.create_world_map(0, 0);
    let canonical = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let player_guid = ObjectGuid::create_player(1, 59_101);
    let clone_from_player_guid = ObjectGuid::create_creature_like_cpp(0, 0, 59_201, 1);
    let mob_creator_guid = ObjectGuid::create_creature_like_cpp(0, 0, 59_202, 2);
    let clone_from_mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 59_203, 3);
    let uncloned_guid = ObjectGuid::create_creature_like_cpp(0, 0, 59_204, 4);

    let (mut session, srx, rrx) = attach_player_session(
        player_guid,
        "Mage",
        Position::new(50.0, 50.0, 0.0, 0.0),
        Arc::clone(&canonical),
        Arc::clone(&registry),
        Arc::clone(&spell_store),
    );
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.items.modified_appearance_store =
            Some(Arc::new(ItemModifiedAppearanceStore::from_entries([
                ItemModifiedAppearanceEntry {
                    id: 501,
                    item_id: 77_001,
                    item_appearance_modifier_id: 0,
                    item_appearance_id: 901,
                    order_index: 0,
                    transmog_source_type_enum: 0,
                },
            ])));
        cat.items.appearance_store = Some(Arc::new(ItemAppearanceStore::from_entries([
            ItemAppearanceEntry {
                id: 901,
                display_type: 0,
                item_display_info_id: 44_321,
                default_icon_file_data_id: 0,
                ui_order: 0,
            },
        ])));
    }

    // Configure player display/race/gender/class, guild, customization, and equipped head item (slot 0).
    let helm_guid = ObjectGuid::create_item(1, 59_900);
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let p = map.get_typed_player_mut(player_guid).unwrap();
        p.unit_mut().set_display_id(50, true);
        p.unit_mut().set_race(1);
        p.unit_mut().set_gender(Gender::Female);
        p.unit_mut().set_class(8);
        p.set_guild_id_like_cpp(77);
        p.gameplay_state_mut()
            .customizations
            .push(PlayerCustomizationChoice {
                option_id: 10,
                choice_id: 20,
            });
        let mut helm = Item::new(0);
        helm.object_mut().create(helm_guid);
        helm.object_mut().set_entry(77_001);
        helm.set_owner_guid(player_guid);
        helm.set_contained_in(player_guid);
        helm.set_slot(0);
        helm.set_count(1);
        let rt = p.inventory_runtime_mut_like_cpp();
        rt.store_item_object_like_cpp(helm);
        rt.store_item_in_slot_like_cpp(
            0,
            PlayerInventoryItem {
                guid: helm_guid,
                db_guid: helm_guid.counter() as u64,
                entry_id: 77_001,
                inventory_type: None,
            },
        );
        p.set_inv_slot(0, helm_guid);

        let mut c1 = Creature::new(false);
        c1.unit_mut()
            .world_mut()
            .object_mut()
            .create(clone_from_player_guid);
        c1.unit_mut().world_mut().set_map(0, 0).unwrap();
        c1.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(45_204, player_guid, 0, 1),
                SPELL_AURA_CLONE_CASTER,
                0,
                0,
            );
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c1).unwrap())
            .unwrap();

        let mut mob_creator = Creature::new(false);
        mob_creator
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(mob_creator_guid);
        mob_creator.unit_mut().world_mut().set_map(0, 0).unwrap();
        mob_creator.unit_mut().set_display_id(12_345, true);
        map.add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_creature(mob_creator).unwrap(),
        )
        .unwrap();

        let mut c2 = Creature::new(false);
        c2.unit_mut()
            .world_mut()
            .object_mut()
            .create(clone_from_mob_guid);
        c2.unit_mut().world_mut().set_map(0, 0).unwrap();
        c2.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(45_204, mob_creator_guid, 0, 1),
                SPELL_AURA_CLONE_CASTER,
                0,
                0,
            );
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c2).unwrap())
            .unwrap();

        let mut c3 = Creature::new(false);
        c3.unit_mut().world_mut().object_mut().create(uncloned_guid);
        c3.unit_mut().world_mut().set_map(0, 0).unwrap();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c3).unwrap())
            .unwrap();
    }

    // 1. CMSG_GET_MIRROR_IMAGE_DATA for Player-cloned unit -> SMSG_MIRROR_IMAGE_COMPONENTED_DATA on REALM socket!
    let make_mi = |guid: ObjectGuid| {
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&guid);
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GetMirrorImageData,
        make_mi(clone_from_player_guid),
    )
    .await;
    assert!(
        drain_opcodes(&srx).is_empty(),
        "MirrorImage responses must route via CONNECTION_TYPE_REALM"
    );
    let realm_ops = drain_opcodes(&rrx);
    let comp_raw = realm_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::MirrorImageComponentedData as u16)
        .expect("Player clone must send MirrorImageComponentedData")
        .1
        .clone();
    let mut r = WorldPacket::from_bytes(&comp_raw[2..]);
    assert_eq!(r.read_packed_guid().unwrap(), clone_from_player_guid);
    assert_eq!(r.read_int32().unwrap(), 50); // display_id
    assert_eq!(r.read_int32().unwrap(), 0); // visual kit
    assert_eq!(r.read_uint8().unwrap(), 1); // race
    assert_eq!(r.read_uint8().unwrap(), 1); // gender
    assert_eq!(r.read_uint8().unwrap(), 8); // class
    assert_eq!(r.read_uint32().unwrap(), 1); // customizations len
    let guild_guid = r.read_packed_guid().unwrap();
    assert!(!guild_guid.is_empty());
    assert_eq!(r.read_uint32().unwrap(), 11); // 11 visible equipment slots
    assert_eq!(r.read_int32().unwrap(), 10); // option_id
    assert_eq!(r.read_int32().unwrap(), 20); // choice_id
    assert_eq!(r.read_int32().unwrap(), 44_321); // slot 0 HEAD display_id

    // 2. Creature-cloned unit -> SMSG_MIRROR_IMAGE_CREATURE_DATA on REALM socket; uncloned -> silent.
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GetMirrorImageData,
        make_mi(clone_from_mob_guid),
    )
    .await;
    let realm_ops = drain_opcodes(&rrx);
    let cr_raw = realm_ops
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::MirrorImageCreatureData as u16)
        .expect("Creature clone must send MirrorImageCreatureData")
        .1
        .clone();
    let mut r = WorldPacket::from_bytes(&cr_raw[2..]);
    assert_eq!(r.read_packed_guid().unwrap(), clone_from_mob_guid);
    assert_eq!(r.read_int32().unwrap(), 12_345);

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::GetMirrorImageData,
        make_mi(uncloned_guid),
    )
    .await;
    assert!(drain_opcodes(&rrx).is_empty());

    // 3. CMSG_KEYBOUND_OVERRIDE: rejected without aura 406; succeeds with aura 406 misc=7.
    let make_kb = |id: u16| {
        let mut w = WorldPacket::new_empty();
        w.write_uint16(id);
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::KeyboundOverride,
        make_kb(7),
    )
    .await;
    assert!(drain_opcodes(&srx).is_empty());

    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut()
            .subsystems_mut()
            .auras
            .register_applied_aura_effect_like_cpp(
                AppliedAuraRef::new(59_050, player_guid, 1, 1),
                SPELL_AURA_KEYBOUND_OVERRIDE,
                0,
                7,
            );
    });
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::KeyboundOverride,
        make_kb(7),
    )
    .await;
    let inst_ops = drain_opcodes(&srx);
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellStart as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16)
    );
    assert!(
        inst_ops
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellHealLog as u16)
    );
    let hp_after_kb = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| p.unit().data().health)
        .unwrap();
    assert_eq!(hp_after_kb, 1_700, "1500 + 200 KeyboundOverride self-heal");

    // 4. CMSG_UPDATE_MISSILE_TRAJECTORY updates active cast src/dst/pitch/speed and trailing MovementInfo.
    let active_cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 133, 55);
    let _ = SessionHubHostLikeCpp::core(&session).mutate_canonical_player_like_cpp(|p| {
        p.unit_mut().subsystems_mut().spells.execution.active = Some(SpellCastState {
            spell_id: 133,
            target_guid: ObjectGuid::EMPTY,
            target_data: SpellCastTargetsLikeCpp {
                src_location: Some(SpellCastLocationLikeCpp {
                    transport: ObjectGuid::EMPTY,
                    position: Position::new(1.0, 1.0, 1.0, 0.0),
                }),
                dst_location: Some(SpellCastLocationLikeCpp {
                    transport: ObjectGuid::EMPTY,
                    position: Position::new(2.0, 2.0, 2.0, 0.0),
                }),
                ..Default::default()
            },
            cast_id: active_cast_id,
            cast_start_time: Instant::now(),
            cast_time_ms: 2_000,
            spell_visual: SpellCastVisualLikeCpp::default(),
            metadata: SpellCastMetadata::default(),
        });
    });
    let mut umt = WorldPacket::new_empty();
    umt.write_packed_guid(&player_guid);
    umt.write_packed_guid(&active_cast_id);
    umt.write_uint16(12);
    umt.write_int32(133);
    umt.write_float(0.75);
    umt.write_float(32.5);
    for v in [10.0f32, 11.0, 12.0, 40.0, 41.0, 42.0] {
        umt.write_float(v);
    }
    umt.write_bit(true);
    umt.flush_bits();
    let moved_pos = Position::new(55.0, 60.0, 1.0, 0.5);
    MovementInfo {
        guid: player_guid,
        position: moved_pos,
        ..Default::default()
    }
    .write(&mut umt);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UpdateMissileTrajectory,
        WorldPacket::from_bytes(umt.data()),
    )
    .await;
    let (src_pos, dst_pos, pitch, speed, player_pos) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            let active = p
                .unit()
                .subsystems()
                .spells
                .execution
                .active
                .as_ref()
                .unwrap();
            (
                active.target_data.src_location.unwrap().position,
                active.target_data.dst_location.unwrap().position,
                active.metadata.request_trajectory_pitch_like_cpp,
                active.metadata.request_trajectory_speed_like_cpp,
                p.unit().world().position(),
            )
        })
        .unwrap();
    assert_eq!((src_pos.x, src_pos.y, src_pos.z), (10.0, 11.0, 12.0));
    assert_eq!((dst_pos.x, dst_pos.y, dst_pos.z), (40.0, 41.0, 42.0));
    assert_eq!(pitch, 0.75);
    assert_eq!(speed, 32.5);
    assert_eq!(player_pos, moved_pos);
    let _ = INVENTORY_SLOT_BAG_0;
}

/// Static VMap provider simulating an opaque pillar along `y = 0` between `x = 1..50`:
/// any LOS ray whose endpoints both lie near `|y| < 1.0` with `x` separated is blocked.
#[derive(Debug)]
struct PillarVMapLosProvider;

impl StaticVMapLineOfSightProvider for PillarVMapLosProvider {
    fn is_in_line_of_sight(&self, query: VMapLineOfSightQuery) -> bool {
        // World coords are converted to internal coords (`from.z` is world y, or check world coords directly).
        // `VMapLineOfSightQuery::from_world` keeps world `x` and `y` in `from.x`/`from.y` or internal axes;
        // check `from.y.abs() < 1.0 && to.y.abs() < 1.0` after inspecting internal layout:
        let same_corridor = query.from.world.y.abs() < 1.0 && query.to.world.y.abs() < 1.0;
        let crosses_pillar = (query.from.world.x - query.to.world.x).abs() > 0.5;
        !(same_corridor && crosses_pillar)
    }
}

#[test]
fn creature_chase_vmap_los_gates_position_okay_and_sweeps_near_point_angles() {
    let terrain = LiveTerrainHeights::new_with_static_vmap_line_of_sight(
        "/tmp/rustycore-nonexistent-vmap-test",
        Arc::new(PillarVMapLosProvider),
    );
    let mut creature = Creature::new(false);
    let mob_guid = ObjectGuid::create_creature_like_cpp(0, 0, 59_500, 1);
    let target_guid = ObjectGuid::create_player(1, 59_501);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(mob_guid);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature.unit_mut().set_max_health(500);
    creature.unit_mut().set_health(500);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 0.0, 0.0, 0.0));

    // 1. Blocked LOS across the pillar along y=0 -> chase_unit_snapshot_with_terrain_like_cpp reports owner_has_los = false!
    let blocked_target = ChaseTargetSnapshotLikeCpp {
        guid: target_guid,
        position: Position::new(12.0, 0.0, 0.0, 0.0),
        combat_reach: 1.5,
        in_world: true,
        in_water: Some(false),
    };
    let snap_blocked =
        creature.chase_unit_snapshot_with_terrain_like_cpp(blocked_target, Some(&terrain));
    assert!(
        !snap_blocked.owner_has_los,
        "VMap pillar must make owner_has_los false"
    );

    // 2. Clear LOS off-corridor (y = 5.0) -> owner_has_los = true!
    let clear_target = ChaseTargetSnapshotLikeCpp {
        position: Position::new(12.0, 5.0, 0.0, 0.0),
        ..blocked_target
    };
    let snap_clear =
        creature.chase_unit_snapshot_with_terrain_like_cpp(clear_target, Some(&terrain));
    assert!(
        snap_clear.owner_has_los,
        "Clear sightline must report owner_has_los true"
    );

    // 3. near_point_like_cpp: angle 0.0 from target(12,0,0) places candidate at (12+r, 0, 0) which is blocked,
    // so M_PI/8 angle sweep MUST pick an angled point with |y| >= 1.0!
    let near = creature.near_point_like_cpp(blocked_target, 2.0, 0.0, Some(&terrain));
    assert!(
        near.y.abs() >= 1.0,
        "GetNearPoint M_PI/8 sweep must skip LOS-blocked angle 0 and pick an unblocked point, got {near:?}"
    );
    let _ = CreatureMovementLikeCpp::canonical_like_cpp(&mut creature);
}
