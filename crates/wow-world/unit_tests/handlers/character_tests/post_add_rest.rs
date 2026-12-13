use super::sickness_loading::{
    SICKNESS_SPELL_ID, canonical_aura_session, capture_player_save_request, sickness_catalog_info,
    sickness_effect, sickness_rows, spell_info,
};
use super::*;
use std::sync::Arc;
use wow_core::guid::HighGuid;

#[test]
fn same_area_sanctuary_uses_known_catalog_and_publishes_only_native_map_values() {
    use wow_constants::UnitPvpFlags;
    let other = UnitPvpFlags::PVP | UnitPvpFlags::FFA_PVP;
    for (mode, initial, expected) in [
        ("normal", other | UnitPvpFlags::SANCTUARY, other),
        ("normal_noop", other, other),
        ("missing_row", other | UnitPvpFlags::SANCTUARY, other),
        ("sanctuary", other, other | UnitPvpFlags::SANCTUARY),
        (
            "missing_catalog",
            other | UnitPvpFlags::SANCTUARY,
            other | UnitPvpFlags::SANCTUARY,
        ),
    ] {
        let (mut session, output) = make_session_with_send_capacity(64);
        let guid = ObjectGuid::create_player(1, 92_800);
        session.set_player_guid(Some(guid));
        crate::canonical_player_access::install_canonical_player_owner_for_test(
            &mut session,
            571,
            0,
        );
        set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
        crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(20, 20);
        if mode != "missing_catalog" {
            let rows = if mode == "missing_row" {
                vec![]
            } else {
                vec![wow_data::AreaTableEntry {
                    id: 20,
                    continent_id: 571,
                    parent_area_id: 0,
                    area_bit: -1,
                    exploration_level: 0,
                    mount_flags: 0,
                    flags: if mode == "sanctuary" {
                        wow_data::AREA_FLAG_NO_PVP_LIKE_CPP
                    } else {
                        0
                    },
                }]
            };
            session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries(rows)));
        }
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.unit_mut().replace_all_pvp_flags_like_cpp(initial);
            })
            .unwrap();
        let manager = Arc::clone(session.core.canonical_map_manager.as_ref().unwrap());
        manager.lock().unwrap().update(1);
        session
            .send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp(
            );
        while output.try_recv().is_ok() {}

        // Same-area returns false for criteria, but still runs native UpdateArea effects.
        assert!(
            !wow_world_instances::update_area_represented_with_rest_update_like_cpp(
                &mut session,
                20,
                false,
            )
        );
        assert!(
            output.try_recv().is_err(),
            "area flags have no immediate packet: {mode}"
        );
        session
            .core
            .with_owned_player_like_cpp(|player| {
                assert_eq!(player.unit().pvp_flags_like_cpp(), expected, "{mode}");
                assert_eq!(
                    player.unit().unit_data_changes_mask().is_set(64),
                    mode != "missing_catalog"
                );
                assert_eq!(
                    player.unit().unit_data_changes_mask().is_set(78),
                    mode != "missing_catalog"
                );
            })
            .unwrap();
        manager.lock().unwrap().update(1);
        let count = session
            .send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp(
            );
        if mode == "missing_catalog" || mode == "normal_noop" {
            assert_eq!(count, 0, "no Object update is queued for {mode}");
            assert!(
                output.try_recv().is_err(),
                "no UpdateObject packet is emitted for {mode}"
            );
            continue;
        }
        assert_eq!(count, 1);
        let packet = output.try_recv().expect("owner native PvP VALUES");
        let mut wire = wow_packet::WorldPacket::from_bytes(&packet);
        assert_eq!(
            wire.read_uint16().unwrap(),
            ServerOpcodes::UpdateObject as u16
        );
        assert_eq!(wire.read_uint32().unwrap(), 1);
        assert_eq!(wire.read_uint16().unwrap(), 571);
        assert_eq!(wire.read_uint8().unwrap(), 0); // no destroy/out-of-range list
        let _block_bytes = wire.read_uint32().unwrap();
        assert_eq!(wire.read_uint8().unwrap(), 0); // VALUES
        assert_eq!(wire.read_packed_guid().unwrap(), guid);
        assert_eq!(wire.read_uint32().unwrap(), 10); // types + Unit mask + PvP byte
        assert_eq!(wire.read_uint32().unwrap(), 1 << 5); // UnitData only
        assert_eq!(wire.read_uint8().unwrap(), 1 << 2); // mask group64-95
        assert_eq!(wire.read_bytes(4).unwrap(), vec![0, 0, 0x40, 1]); // bits64/78
        assert_eq!(wire.read_uint8().unwrap(), expected.bits());
        assert_eq!(wire.remaining(), 0);
        assert!(output.try_recv().is_err());
        assert_eq!(session.send_represented_player_unit_values_updates_from_last_map_send_object_updates_like_cpp(), 0);
    }
}

#[tokio::test]
async fn cancelled_post_add_retains_rest_update_through_reentry() {
    let (mut session, send_rx) = make_session_with_send_capacity(64);
    let guid = ObjectGuid::create_player(1, 42);
    let position = Position::new(1.0, 2.0, 3.0, 0.5);
    let terrain_dir = std::env::temp_dir().join(format!(
        "rustycore-rest-cancel-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&terrain_dir).unwrap();
    session.set_mmap_runtime_config_like_cpp(crate::session::MMapRuntimeConfigLikeCpp {
        data_dir: terrain_dir.to_string_lossy().into_owned(),
        enabled: true,
        disabled_map_ids: Default::default(),
    });
    session.set_map_store(crate::teleport_test_fixtures::world_maps([571]));
    session.set_player_guid(Some(guid));
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 571, 0);
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    set_player_pos(&mut session, position);
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 20,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: wow_data::AREA_FLAG_ALLIANCE_RESTING_LIKE_CPP,
        },
    ])));
    assert!(update_zone(&mut session, 20, 20));
    assert!(rep_is_resting(&session));
    drain_server_opcodes(&send_rx);

    let port = CollectionLoadPortLikeCpp::for_initial_world_states([]);
    let reached = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let signal = Arc::clone(&reached);
    port.initial_world_state_outcomes
        .lock()
        .unwrap()
        .push_back(Box::pin(async move {
            signal.store(true, std::sync::atomic::Ordering::SeqCst);
            std::future::pending().await
        }));
    session.set_player_lifecycle_port_like_cpp(port.clone());
    {
        let mut operation = Box::pin(send_init_pkts_after_add(
            &mut session,
            guid,
            &position,
            571,
            false,
        ));
        assert!(
            std::future::poll_fn(|cx| std::task::Poll::Ready(operation.as_mut().poll(cx)))
                .await
                .is_pending()
        );
        assert!(reached.load(std::sync::atomic::Ordering::SeqCst));
        // Drop exactly at the controlled world-state read, without a timeout or abandoned task.
    }
    assert!(!rep_is_resting(&session));
    assert!(
        player_rest_state_snapshot(&session)
            .unwrap()
            .deferred_flag_update_dirty_like_cpp()
    );
    let before_resume = drain_server_opcodes(&send_rx);
    assert!(!before_resume.contains(&ServerOpcodes::InitWorldStates));

    port.initial_world_state_outcomes
        .lock()
        .unwrap()
        .push_back(Box::pin(async {
            PlayerInitialWorldStatesLoadOutcomeLikeCpp {
                templates: PlayerInitialWorldStateRowsLikeCpp::Loaded(vec![]),
                saved_values: PlayerInitialWorldStateRowsLikeCpp::Loaded(vec![]),
            }
        }));
    assert!(send_init_pkts_after_add(&mut session, guid, &position, 571, false).await);
    let after_resume = drain_server_opcodes(&send_rx);
    assert_eq!(
        after_resume.last(),
        Some(&ServerOpcodes::UpdateObject),
        "the pending rest update must survive both cancellation and same-zone reentry"
    );
    assert!(
        !wow_world_instances::take_player_deferred_rest_flag_update_dirty_like_cpp(&mut session),
        "accepted publication retires the marker"
    );

    // A disconnected sink is not acceptance, including the normal known-zone path.
    assert!(update_zone_no_rest_pkt(&mut session, 20, 20));
    drop(send_rx);
    assert!(!update_zone(&mut session, 20, 20));
    assert!(
        player_rest_state_snapshot(&session)
            .unwrap()
            .deferred_flag_update_dirty_like_cpp()
    );
    assert!(!send_resting_flag_update(&session));
    std::fs::remove_dir(terrain_dir).unwrap();
}

#[test]
fn aura_restore_matches_raw_caster_and_item_keys_and_scopes_recalculation() {
    let sickness = sickness_catalog_info();
    let buff_id = 90_010;
    let non_selected_buff = spell_info(
        buff_id,
        vec![sickness_effect(
            0,
            wow_data::spell::aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE,
            -30,
            127,
        )],
    );
    let (mut session, player_guid, _) =
        canonical_aura_session([sickness, non_selected_buff], 15_007);
    let item_guid = ObjectGuid::create_world_object(HighGuid::Item, 0, 1, 571, 0, 1, 800);
    let raw_empty_caster_row = crate::session::CharacterAuraRowLikeCpp {
        caster_guid: ObjectGuid::EMPTY,
        item_guid,
        spell_id: buff_id as u32,
        effect_mask: 1,
        recalculate_mask: 0,
        difficulty: 0,
        stack_count: 1,
        max_duration_ms: -1,
        remain_time_ms: -1,
        remain_charges: 0,
        cast_item_id: 1234,
        cast_item_level: 40,
    };
    let selected_scope_row = crate::session::CharacterAuraRowLikeCpp {
        caster_guid: player_guid,
        item_guid: ObjectGuid::EMPTY,
        spell_id: buff_id as u32,
        effect_mask: 1,
        recalculate_mask: 1,
        difficulty: 0,
        stack_count: 1,
        max_duration_ms: -1,
        remain_time_ms: -1,
        remain_charges: 0,
        cast_item_id: 0,
        cast_item_level: -1,
    };
    let effect = |caster_guid, item_guid, amount, base_amount| {
        crate::session::CharacterAuraEffectRowLikeCpp {
            caster_guid,
            item_guid,
            spell_id: buff_id as u32,
            effect_mask: 1,
            effect_index: 0,
            amount,
            base_amount,
        }
    };

    assert_eq!(
        load_char_auras(
            &mut session,
            [raw_empty_caster_row, selected_scope_row],
            [
                effect(ObjectGuid::EMPTY, item_guid, 17, -76),
                effect(ObjectGuid::EMPTY, ObjectGuid::EMPTY, 777, -99),
                effect(player_guid, item_guid, 888, -99),
                effect(player_guid, ObjectGuid::EMPTY, 33, -44),
            ],
            0,
        ),
        2
    );

    let (raw_caster_aura, scoped_recalc_aura, metadata) = crate::session::hub_ref(&session)
        .core
        .with_owned_player_like_cpp(|player| {
            let auras = &player.unit().subsystems().auras;
            let raw_caster_aura = auras
                .runtime_applications_like_cpp()
                .values()
                .find(|aura| aura.caster_guid.is_empty())
                .expect("empty C++ caster GUID is preserved")
                .clone();
            let scoped_recalc_aura = auras
                .runtime_applications_like_cpp()
                .values()
                .find(|aura| aura.caster_guid == player_guid)
                .expect("self-cast non-selected buff")
                .clone();
            let metadata = auras
                .aura_persistence_metadata(raw_caster_aura.slot)
                .expect("loaded item provenance")
                .clone();
            (raw_caster_aura, scoped_recalc_aura, metadata)
        })
        .expect("canonical Player owner");
    assert_eq!(raw_caster_aura.caster_guid, ObjectGuid::EMPTY);
    assert_eq!(raw_caster_aura.aura_flags & 0x1, 0);
    assert_eq!(raw_caster_aura.represented_effect_amounts[0].amount, 17);
    assert_eq!(
        (
            metadata.item_guid,
            metadata.cast_item_id,
            metadata.cast_item_level,
        ),
        (item_guid, 1234, 40),
        "effect rows with a different item or caster do not replace the complete key"
    );
    assert_eq!(scoped_recalc_aura.represented_effect_amounts[0].amount, 33);
    let (state, hub) = crate::session::split_spell_state_ref(&session);
    assert_eq!(
        state.resolved_player_aura_authority_complete_like_cpp(hub),
        Some(false),
        "unsupported recalculation on another buff preserves DB state but cannot authorize sickness replacement"
    );
}

#[test]
fn offline_expiration_is_a_complete_empty_restore() {
    let (mut session, player_guid, _) = canonical_aura_session([sickness_catalog_info()], 15_007);
    let (row, effects) = sickness_rows(player_guid, 10_000);
    assert_eq!(load_char_auras(&mut session, [row], effects, 11), 0);

    let no_runtime_sickness = crate::session::hub_ref(&session)
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .all(|aura| aura.spell_id != SICKNESS_SPELL_ID)
        })
        .expect("canonical Player owner");
    assert!(no_runtime_sickness);
    let (state, hub) = crate::session::split_spell_state_ref(&session);
    assert_eq!(
        state.resolved_player_aura_authority_complete_like_cpp(hub),
        Some(true),
        "legitimate offline expiry must not turn a complete read into a destructive-save hold"
    );
    let saved = capture_player_save_request(&session)
        .expect("the real PlayerSaveOwner captures the Player after legitimate expiry")
        .resurrection_sickness
        .expect("complete empty sickness group authorizes its scoped delete");
    assert!(saved.families.is_empty());
}

#[test]
fn missing_difficulty_catalog_keeps_sickness_persistence_incomplete() {
    let (mut session, player_guid, _) = canonical_aura_session([sickness_catalog_info()], 15_007);
    let (mut row, effects) = sickness_rows(player_guid, 90_000);
    row.difficulty = 1;

    assert_eq!(load_char_auras(&mut session, [row], effects, 0), 0);
    let (state, hub) = crate::session::split_spell_state_ref(&session);
    assert_eq!(
        state.resolved_player_aura_authority_complete_like_cpp(hub),
        Some(false),
        "unknown difficulty data must preserve the stored sickness rows"
    );
    let request = capture_player_save_request(&session)
        .expect("the rest of the Player request remains capturable");
    assert!(request.resurrection_sickness.is_none());
}

#[tokio::test]
async fn malformed_aura_guid_keeps_save_authority_incomplete() {
    let (mut session, player_guid, _) = canonical_aura_session([sickness_catalog_info()], 15_007);
    let mut malformed_caster = player_guid.to_raw_bytes().to_vec();
    malformed_caster.pop();
    let aura = wow_persistence::PlayerCharacterAuraLoadRowLikeCpp {
        caster_guid_binary: malformed_caster,
        item_guid_binary: ObjectGuid::EMPTY.to_raw_bytes().to_vec(),
        spell_id: 15_007,
        effect_mask: 0b111,
        recalculate_mask: 0b111,
        difficulty: 0,
        stack_count: 1,
        max_duration_ms: 600_000,
        remain_time_ms: 90_000,
        remain_charges: 0,
        cast_item_id: 0,
        cast_item_level: -1,
    };
    let port = CollectionLoadPortLikeCpp::for_login_auxiliary([
        PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
            wow_persistence::PlayerLoginAuxiliaryLoadedLikeCpp::CharacterAuras(vec![aura]),
        ),
        PlayerLoginAuxiliaryLoadOutcomeLikeCpp::Loaded(
            wow_persistence::PlayerLoginAuxiliaryLoadedLikeCpp::CharacterAuraEffects(Vec::new()),
        ),
    ]);
    let lifecycle_port: Arc<dyn PlayerLifecyclePortLikeCpp> = port.clone();

    wow_world_character::load_character_auras_for_login_like_cpp(
        &mut session,
        &lifecycle_port,
        player_guid,
        30,
    )
    .await;

    assert_eq!(
        port.login_auxiliary_requests(),
        [
            PlayerLoginAuxiliaryLoadRequestLikeCpp::CharacterAuras {
                player_guid: player_guid.counter() as u64,
            },
            PlayerLoginAuxiliaryLoadRequestLikeCpp::CharacterAuraEffects {
                player_guid: player_guid.counter() as u64,
            },
        ]
    );
    let (state, hub) = crate::session::split_spell_state_ref(&session);
    assert_eq!(
        state.resolved_player_aura_authority_complete_like_cpp(hub),
        Some(false),
        "an invalid raw key is skipped without authorizing an empty sickness replacement"
    );
    let request = capture_player_save_request(&session)
        .expect("the canonical owner still captures the rest of the Player request");
    assert!(
        request.resurrection_sickness.is_none(),
        "invalid key decoding cannot turn the loaded absence into a sickness delete"
    );
}
