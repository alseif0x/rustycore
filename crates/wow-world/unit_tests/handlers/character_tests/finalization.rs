//! Finalization and failed-login retirement through character consumers.

use super::*;

#[path = "transfer_routing.rs"]
mod transfer_routing;

#[path = "reputation_retention.rs"]
mod reputation_retention;

#[test]
fn late_login_sequence_failure_releases_claim_and_partial_player_like_cpp() {
    let guid = ObjectGuid::create_player(1, 9_001_701);
    let (mut failed, _failed_rx) = make_session_with_send_capacity(1);
    assert!(try_claim_char_login(&mut failed, guid));
    assert!(failed.ensure_login_player_controller_like_cpp(
        guid,
        "LateFenceFailure".to_string(),
        Position::ZERO,
        1,
        1,
        1,
        10,
        0,
    ));

    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut failed, 1, 0);
    wow_world_character::abort_partial_login_sequence_like_cpp(&mut failed);

    assert_eq!(failed.state(), crate::session::SessionState::Disconnecting);
    assert!(failed.player_guid().is_none());
    let (mut retry, _retry_rx) = make_session_with_send_capacity(1);
    assert!(
        try_claim_char_login(&mut retry, guid),
        "the failed login must not retain the only process-wide character claim"
    );
    release_char_login_claim(&mut retry);
}

#[test]
fn recovery_fences_character_abort_kicks_but_retains_held_owner_and_claim() {
    let guid = ObjectGuid::create_player(1, 9_001_702);
    let (mut session, _send_rx) = make_session_with_send_capacity(4);
    assert!(try_claim_char_login(&mut session, guid));
    assert!(session.ensure_login_player_controller_like_cpp(
        guid,
        "HeldCorpseLogin".to_string(),
        Position::ZERO,
        571,
        1,
        1,
        80,
        0,
    ));
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 571, 0);
    let handle = session
        .core
        .player_handle_like_cpp
        .expect("canonical Player handle");
    let manager = session
        .core
        .canonical_map_manager
        .as_ref()
        .expect("canonical MapManager")
        .clone();
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            assert!(player.begin_resurrection_operation(
                wow_entities::PlayerResurrectionOperation::CorpseLogin {
                    validated_corpse_location: None,
                },
                wow_entities::PlayerResurrectionPhase::RecoveryCorpseBonesInFlight,
            ));
        })
        .unwrap();

    wow_world_character::abort_partial_login_sequence_like_cpp(&mut session);

    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert_eq!(session.player_guid(), Some(guid));
    assert_eq!(session.core.player_handle_like_cpp, Some(handle));
    assert!(
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |player| player.guid() == guid)
            .unwrap()
    );
    let mut replacement = make_session_with_send_capacity(4).0;
    assert!(!try_claim_char_login(&mut replacement, guid));
}

#[tokio::test]
async fn unavailable_login_grid_aborts_before_success_login_packets_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let guid = ObjectGuid::create_player(1, 46);
    assert!(session.ensure_login_player_controller_like_cpp(
        guid,
        "PreflightFailure".to_string(),
        Position::ZERO,
        1,
        1,
        1,
        10,
        0,
    ));
    let player_grid_loader: crate::session::PlayerGridLoadResolverLikeCpp =
        Arc::new(|_, _, _| crate::session::PlayerGridLoadOutcomeLikeCpp {
            map_unavailable: true,
            ..Default::default()
        });
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 1, 0);
    let generators = s12::id_gens(&session);
    let creature_spawn_catalogs = creature_spawn_catalogs(&session);
    let feature_policy = s12::support_feature_policy_for_test_like_cpp(&session);

    assert!(
        !wow_world_character::send_login_sequence(
            &mut session,
            generators.item.as_ref(),
            &wow_data::trait_tree::TraitNodeEntryStore::from_entries([]),
            &creature_spawn_catalogs,
            &feature_policy,
            &player_grid_loader,
            guid,
            1,
            1,
            0,
            10,
            49,
            &Position::ZERO,
            1,
            0,
            CharacterLoginLocationLikeCpp {
                map_id: 1,
                bind_area_id: Some(0),
                position: Position::ZERO,
            },
            None,
            [(0, 0, 0); 19],
            [ObjectGuid::EMPTY; 141],
            Vec::new(),
            PlayerCombatStats::default(),
            0,
            0,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            [0; 180],
            Vec::new(),
            Vec::new(),
        )
        .await
    );

    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert!(session.player_guid().is_none());
    assert!(
        send_rx.try_recv().is_err(),
        "C++ LoadFromDB failure happens before DungeonDifficultySet/LoginVerifyWorld"
    );
}

#[test]
fn login_without_grid_resolver_fails_closed_like_cpp() {
    let (mut session, send_rx) = make_session_with_send_capacity(1);
    let guid = ObjectGuid::create_player(1, 43);
    assert!(session.ensure_login_player_controller_like_cpp(
        guid,
        "MissingResolver".to_string(),
        Position::ZERO,
        1,
        1,
        1,
        10,
        0,
    ));

    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 1, 0);
    assert!(!continue_login_after_grid(&mut session, guid, 1, 0, None));

    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert!(session.player_guid().is_none());
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn logout_releases_active_loot_views_like_cpp_remove_from_world() {
    let (mut session, send_rx) = make_session_with_send_capacity(4);
    session.set_player_lifecycle_port_like_cpp(CollectionLoadPortLikeCpp::new([]));
    let player_guid = ObjectGuid::create_player(1, 42);
    let loot_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 1, 19_030);
    let canonical: crate::session::SharedCanonicalMapManager =
        Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 1,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    assert!(session.ensure_login_player_controller_like_cpp(
        player_guid,
        "LogoutOwner".to_string(),
        Position::ZERO,
        1,
        1,
        1,
        10,
        0,
    ));
    let _ = ensure_world_map(&mut session);
    assert_eq!(
        current_player_map_key(&session),
        Some(wow_map::MapKey::new(1, 0))
    );
    assert!(
        session
            .lifecycle
            .try_claim_character_login_like_cpp(player_guid)
    );
    // Resting: C++ instant logout (`MiscHandler.cpp:244`), so this request
    // runs `LogoutPlayer(true)` instead of the 20 s countdown (#54).
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.set_player_flag(crate::session::PLAYER_FLAGS_RESTING_LIKE_CPP)
        })
        .unwrap();
    session.loot.set_active_loot_guid(loot_guid);
    session.loot.insert_cached_loot_for_owner_like_cpp(
        loot_guid,
        CreatureLoot {
            loot_guid,
            coins: 0,
            unlooted_count: 0,
            loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
            dungeon_encounter_id: 0,
            loot_method: 0,
            loot_master: ObjectGuid::EMPTY,
            round_robin_player: ObjectGuid::EMPTY,
            player_ffa_items: Vec::new(),
            players_looting: Vec::new(),
            allowed_looters: Vec::new(),
            items: vec![LootEntry {
                loot_list_id: 0,
                item_id: 25,
                quantity: 1,
                random_properties_id: 0,
                random_properties_seed: 0,
                item_context: 0,
                flags: LootEntryFlags::default(),
                allowed_looters: vec![player_guid],
                roll_winner: ObjectGuid::EMPTY,
                ffa_looted_by: Vec::new(),
                taken: false,
            }],
            looted_by_player: false,
        },
    );

    logout_request(&mut session, LogoutRequest { idle_logout: false }).await;

    let sent = send_rx.try_recv().unwrap();
    let mut sent = WorldPacket::from_bytes(&sent);
    assert_eq!(
        sent.read_uint16().unwrap(),
        wow_constants::ServerOpcodes::LootReleaseAll as u16
    );
    assert_eq!(sent.remaining(), 0);

    let sent = send_rx.try_recv().unwrap();
    let mut sent = WorldPacket::from_bytes(&sent);
    assert_eq!(
        sent.read_uint16().unwrap(),
        wow_constants::ServerOpcodes::LogoutResponse as u16
    );

    let sent = send_rx.try_recv().unwrap();
    let mut sent = WorldPacket::from_bytes(&sent);
    assert_eq!(
        sent.read_uint16().unwrap(),
        wow_constants::ServerOpcodes::LootRelease as u16
    );
    assert_eq!(sent.read_packed_guid().unwrap(), loot_guid);
    assert_eq!(sent.read_packed_guid().unwrap(), player_guid);

    assert!(
        send_rx.try_recv().is_err(),
        "failed persistence must not publish LogoutComplete"
    );
    assert!(!session.loot.is_active_loot_guid(loot_guid));
    assert!(
        !session.loot.cached_loot_contains_owner_like_cpp(loot_guid),
        "loot release retires the packet-cache copy before persistence"
    );
    assert_eq!(session.player_guid(), Some(player_guid));
    assert_eq!(
        session.finalization_report_like_cpp().unwrap().disposition,
        crate::FinalizationDisposition::RetainAndEscalate
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(1, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .is_some(),
        "failed persistence retains the canonical Player"
    );
    let (mut replacement, _) = make_session_with_send_capacity(1);
    assert!(
        !try_claim_char_login(&mut replacement, player_guid),
        "failed finalization retains its claim"
    );
    release_char_login_claim(&mut replacement);
}

#[test]
fn rejected_instance_login_retries_valid_homebind_before_disconnect_like_cpp() {
    run_login_grid_cleanup_test(|| {
        let (mut session, _send_rx) = make_session_with_send_capacity(2);
        let guid = ObjectGuid::create_player(1, 45);
        let saved_position = Position::new(1.0, 2.0, 3.0, 0.0);
        let homebind_position = Position::new(10.0, 20.0, 30.0, 1.0);
        let canonical: crate::session::SharedCanonicalMapManager =
            Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
            wow_data::MapEntry {
                id: 33,
                instance_type: wow_data::map::MAP_INSTANCE,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            wow_data::MapEntry {
                id: 1,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
        ])));
        assert!(session.ensure_login_player_controller_like_cpp(
            guid,
            "InstanceFallback".to_string(),
            saved_position,
            33,
            1,
            1,
            10,
            0,
        ));
        assert!(matches!(
            ensure_world_map(&mut session),
            Some(wow_map::CreateMapDecision::Reject { .. })
        ));
        assert!(current_player_map_key(&session).is_none());

        let mut map_id = 33;
        let mut zone_id = 999;
        let mut position = saved_position;
        assert!(retry_login_homebind(
            &mut session,
            &mut map_id,
            &mut zone_id,
            &mut position,
            CharacterLoginLocationLikeCpp {
                map_id: 1,
                bind_area_id: Some(12),
                position: homebind_position,
            },
        ));

        assert_eq!(map_id, 1);
        assert_eq!(zone_id, 12);
        assert_eq!(
            crate::session::hub_ref(&session).player_zone_area_like_cpp(),
            Some((12, 12))
        );
        assert_eq!(position, homebind_position);
        assert_eq!(
            current_player_map_key(&session),
            Some(wow_map::MapKey::new(1, 0))
        );
    });
}
#[test]
fn garrison_login_uses_create_map_world_branch_like_cpp() {
    run_login_grid_cleanup_test(|| {
        let (mut session, _send_rx) = make_session_with_send_capacity(1);
        let guid = ObjectGuid::create_player(1, 47);
        let canonical: crate::session::SharedCanonicalMapManager =
            Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
            wow_data::MapEntry {
                id: 1_151,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 2,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: wow_data::map::MAP_FLAG_GARRISON,
                flags2: 0,
            },
        ])));
        assert!(session.ensure_login_player_controller_like_cpp(
            guid,
            "GarrisonLogin".to_string(),
            Position::ZERO,
            1_151,
            1,
            1,
            10,
            0,
        ));

        assert!(matches!(
            ensure_world_map(&mut session),
            Some(wow_map::CreateMapDecision::Create {
                key,
                kind: wow_map::ManagedMapKind::World,
                ..
            }) if key == wow_map::MapKey::new(1_151, 0)
        ));
        assert_eq!(
            current_player_map_key(&session),
            Some(wow_map::MapKey::new(1_151, 0))
        );
    });
}
#[test]
fn garrison_login_rejects_unsupported_expansion_and_retries_homebind_like_cpp() {
    run_login_grid_cleanup_test(|| {
        let (mut session, _send_rx) = make_session_with_send_capacity(1);
        let guid = ObjectGuid::create_player(1, 48);
        let canonical: crate::session::SharedCanonicalMapManager =
            Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
            wow_data::MapEntry {
                id: 1,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
            wow_data::MapEntry {
                id: 1_151,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 3,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: wow_data::map::MAP_FLAG_GARRISON,
                flags2: 0,
            },
        ])));
        assert!(session.ensure_login_player_controller_like_cpp(
            guid,
            "UnsupportedGarrisonLogin".to_string(),
            Position::ZERO,
            1_151,
            1,
            1,
            10,
            0,
        ));

        assert!(matches!(
            ensure_world_map(&mut session),
            Some(wow_map::CreateMapDecision::Reject { .. })
        ));
        assert!(current_player_map_key(&session).is_none());
        assert!(canonical.lock().unwrap().find_map(1_151, 0).is_none());

        let mut map_id = 1_151;
        let mut zone_id = 999;
        let mut position = Position::ZERO;
        let homebind_position = Position::new(10.0, 20.0, 30.0, 1.0);
        assert!(retry_login_homebind(
            &mut session,
            &mut map_id,
            &mut zone_id,
            &mut position,
            CharacterLoginLocationLikeCpp {
                map_id: 1,
                bind_area_id: Some(12),
                position: homebind_position,
            },
        ));
        assert_eq!(map_id, 1);
        assert_eq!(zone_id, 12);
        assert_eq!(
            crate::session::hub_ref(&session).player_zone_area_like_cpp(),
            Some((12, 12))
        );
        assert_eq!(position, homebind_position);
        assert_eq!(
            current_player_map_key(&session),
            Some(wow_map::MapKey::new(1, 0))
        );
    });
}
#[test]
fn unavailable_login_grid_cleans_partial_player_and_kicks_without_failure_packet_like_cpp() {
    run_login_grid_cleanup_test(|| {
        let (mut session, send_rx) = make_session_with_send_capacity(1);
        let guid = ObjectGuid::create_player(1, 42);
        let canonical: crate::session::SharedCanonicalMapManager =
            Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
        let registry = Arc::new(crate::session::directory::PlayerRegistry::default());
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
            wow_data::MapEntry {
                id: 33,
                instance_type: wow_data::map::MAP_COMMON,
                expansion_id: 0,
                parent_map_id: -1,
                cosmetic_parent_map_id: -1,
                flags1: 0,
                flags2: 0,
            },
        ])));
        session.set_player_registry(Arc::clone(&registry));
        assert!(session.ensure_login_player_controller_like_cpp(
            guid,
            "GridFailure".to_string(),
            Position::ZERO,
            33,
            1,
            1,
            10,
            0,
        ));
        let _ = ensure_world_map(&mut session);
        session.register_in_player_registry();
        assert!(current_player_map_key(&session).is_some());
        assert!(registry.runtime_recipient(guid).is_some());

        assert!(!continue_login_after_grid(
            &mut session,
            guid,
            33,
            0,
            Some(crate::session::PlayerGridLoadOutcomeLikeCpp {
                map_unavailable: true,
                ..Default::default()
            }),
        ));

        assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
        assert!(session.player_guid().is_none());
        assert!(
            canonical
                .lock()
                .unwrap()
                .find_map(33, 0)
                .unwrap()
                .map()
                .get_typed_player(guid)
                .is_none()
        );
        assert!(registry.runtime_recipient(guid).is_none());
        assert!(send_rx.try_recv().is_err());
    });
}
#[test]
fn login_identity_hydrates_race_faction_into_registry_and_canonical_player_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(1);
    let guid = ObjectGuid::create_player(1, 42_001);
    let canonical: crate::session::SharedCanonicalMapManager =
        Arc::new(std::sync::Mutex::new(wow_map::MapManager::default()));
    let registry = Arc::new(crate::session::directory::PlayerRegistry::default());
    let mut race_entry = chr_race_entry(1, 0);
    race_entry.faction_id = 1;

    session.set_chr_races_store(Arc::new(ChrRacesStore::from_entries([race_entry])));
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_registry(Arc::clone(&registry));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 571,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));

    // Mirror the real LoadFromDB order: identity is loaded from the
    // character row before the controller/map/registry publication.
    session.set_player_guid(Some(guid));
    set_loaded_identity(&mut session, 571, 1, 1, 10, 0);
    assert!(session.ensure_login_player_controller_like_cpp(
        guid,
        "FactionLogin".to_string(),
        Position::ZERO,
        571,
        1,
        1,
        10,
        0,
    ));
    let _ = ensure_world_map(&mut session);
    session.register_in_player_registry();

    assert_eq!(registry.aggro_candidates()[0].faction_template_id, 1);
    let manager = canonical.lock().unwrap();
    let player = manager
        .find_map(571, 0)
        .expect("login map")
        .map()
        .get_typed_player(guid)
        .expect("canonical login player");
    assert_eq!(player.unit().data().faction_template, 1);
}
#[test]
fn login_passive_parry_and_block_capabilities_feed_first_stat_projection_like_cpp() {
    let (mut session, _send_rx) = make_session_with_send_capacity(1);
    let player_guid = ObjectGuid::create_player(1, 86);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_player_stats(Arc::new(PlayerStatsStore::from_entries([(
        (1, 1, 80),
        PlayerLevelStats {
            strength: 50,
            agility: 30,
            stamina: 40,
            intellect: 10,
            spirit: 20,
            base_mana: 0,
        },
    )])));
    session.set_chr_classes_store(Arc::new(ChrClassesStore::from_entries([chr_class_entry(
        1, 0,
    )])));
    attach_stat_update_player_with_mana_and_health(&mut session, player_guid, 0, 0, 100, 220);
    let parry_spell_id = 90_087;
    let block_spell_id = 90_088;
    session.set_spell_store(Arc::new(passive_combat_capability_spell_store_like_cpp(
        parry_spell_id,
        block_spell_id,
    )));

    assert_eq!(
        session
            .core
            .canonical_player_parry_block_snapshot_like_cpp(),
        (false, false)
    );
    assert_eq!(
        wow_world_spell::apply_login_known_spell_combat_capabilities_like_cpp(
            &mut session,
            &[parry_spell_id, block_spell_id,]
        ),
        2
    );
    assert_eq!(
        session
            .core
            .canonical_player_parry_block_snapshot_like_cpp(),
        (true, true)
    );
    let projection = s12::player_stat_system_projection_like_cpp(
        &mut session,
        1,
        1,
        80,
        &RepresentedPlayerGearStatsLikeCpp::default(),
    )
    .expect("warrior stat projection");
    assert_eq!(projection.parry_pct, 5.0);
    assert_eq!(projection.block_pct, 5.0);

    // C++ `CONFIG_STATS_LIMITS_*` (`World.cpp:1664-1668`) caps the published
    // percentages when `Stats.Limits.Enable` is set; the same projection feeds
    // the login create snapshot and the canonical effective-stats snapshot.
    session.set_stats_limits_like_cpp(wow_data::StatsLimitsLikeCpp {
        enabled: true,
        dodge: 1.0,
        parry: 1.0,
        block: 1.0,
        crit: 1.0,
    });
    let limited = s12::player_stat_system_projection_like_cpp(
        &mut session,
        1,
        1,
        80,
        &RepresentedPlayerGearStatsLikeCpp::default(),
    )
    .expect("warrior stat projection with limits");
    assert_eq!(limited.parry_pct, 1.0);
    assert_eq!(limited.block_pct, 1.0);
    assert!(limited.crit_pct <= 1.0);
    assert!(limited.ranged_crit_pct <= 1.0);
    assert!(limited.offhand_crit_pct <= 1.0);
}
