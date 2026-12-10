//! Spell handler misc scenarios.
//!
//! Split out of the inline test module under #624; assertions unchanged.

use super::*;

#[tokio::test]
async fn cancel_channelling_interrupts_matching_player_channel_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 8);
    install_canonical_player(&mut session, &canonical, player_guid);
    session.set_spell_store(basic_spell_store([12_345]));
    install_active_spell_cast(&mut session, 12_345, cast_id);
    install_canonical_channeled_spell(&mut session, player_guid, 12_345);

    session
        .handle_cancel_channelling(cancel_channelling_packet(12_345, 40))
        .await;

    assert_eq!(canonical_channeled_spell_id(&mut session), None);
    assert!(session.active_spell_cast_snapshot_like_cpp().is_none());
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_channelling_mismatched_spell_preserves_channel_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 9);
    install_canonical_player(&mut session, &canonical, player_guid);
    session.set_spell_store(basic_spell_store([67_890]));
    install_active_spell_cast(&mut session, 12_345, cast_id);
    let spell = install_canonical_channeled_spell(&mut session, player_guid, 12_345);

    session
        .handle_cancel_channelling(cancel_channelling_packet(67_890, 40))
        .await;

    assert_eq!(
        canonical_channeled_spell_id(&mut session),
        Some(spell.spell_id)
    );
    assert_eq!(
        session
            .active_spell_cast_snapshot_like_cpp()
            .as_ref()
            .map(|active_cast| active_cast.spell_id),
        Some(12_345)
    );
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_channelling_zero_spell_preserves_channel_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 10);
    install_canonical_player(&mut session, &canonical, player_guid);
    session.set_spell_store(basic_spell_store([12_345]));
    install_active_spell_cast(&mut session, 12_345, cast_id);
    let spell = install_canonical_channeled_spell(&mut session, player_guid, 12_345);

    session
        .handle_cancel_channelling(cancel_channelling_packet(0, 40))
        .await;

    assert_eq!(
        canonical_channeled_spell_id(&mut session),
        Some(spell.spell_id)
    );
    assert_eq!(
        session
            .active_spell_cast_snapshot_like_cpp()
            .as_ref()
            .map(|active_cast| active_cast.spell_id),
        Some(12_345)
    );
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_channelling_missing_spellinfo_preserves_channel_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 11);
    install_canonical_player(&mut session, &canonical, player_guid);
    session.set_spell_store(basic_spell_store([]));
    install_active_spell_cast(&mut session, 12_345, cast_id);
    let spell = install_canonical_channeled_spell(&mut session, player_guid, 12_345);

    session
        .handle_cancel_channelling(cancel_channelling_packet(12_345, 40))
        .await;

    assert_eq!(
        canonical_channeled_spell_id(&mut session),
        Some(spell.spell_id)
    );
    assert_eq!(
        session
            .active_spell_cast_snapshot_like_cpp()
            .as_ref()
            .map(|active_cast| active_cast.spell_id),
        Some(12_345)
    );
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_queued_spell_clears_only_pending_request_like_cpp() {
    let (mut session, send_rx) = make_session();
    let active_cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 7);
    let pending_cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 1, 8);
    install_active_spell_cast(&mut session, 12_345, active_cast_id);
    install_pending_spell_cast_request(&mut session, 67_890, pending_cast_id);

    session
        .handle_cancel_queued_spell(WorldPacket::new_empty())
        .await;

    assert_eq!(
        session
            .active_spell_cast_snapshot_like_cpp()
            .as_ref()
            .map(|active_cast| active_cast.spell_id),
        Some(12_345)
    );
    assert!(session.pending_spell_cast_for_test_like_cpp().is_none());

    let packets = drain_server_packet_bytes(&send_rx);
    assert_eq!(packets.len(), 1);
    assert_eq!(
        cast_failed_fields_like_cpp(&packets[0]),
        (pending_cast_id, 67_890, 32),
        "C++ Player::CancelPendingCastRequest sends SPELL_FAILED_DONT_REPORT for the queued request"
    );
}
#[tokio::test]
async fn cancel_queued_spell_without_pending_request_is_silent_like_cpp() {
    let (mut session, send_rx) = make_session();

    session
        .handle_cancel_queued_spell(WorldPacket::new_empty())
        .await;

    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_empty_spell_handlers_stay_silent_without_runtime_slots_like_cpp() {
    let (mut session, send_rx) = make_session();

    session
        .handle_cancel_auto_repeat_spell(WorldPacket::new_empty())
        .await;
    session
        .handle_cancel_growth_aura(WorldPacket::new_empty())
        .await;
    session
        .handle_cancel_mount_aura(WorldPacket::new_empty())
        .await;

    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn cancel_mod_speed_no_control_ignores_non_mover_guid_like_cpp() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);
    session.set_player_guid(Some(player_guid));
    session.set_spell_store(mod_speed_no_control_spell_store(12_345, false));

    session
        .execute_spell(12_345, player_guid)
        .await
        .expect("represented mod-speed-no-control aura should apply");
    let _ = drain_server_opcodes(&send_rx);

    assert!(
        !session
            .try_handle_cancel_mod_speed_no_control_auras_like_cpp(
                cancel_mod_speed_no_control_packet(other_guid),
            )
            .await
    );

    assert!(session.fixtures.auras.visible_auras.values().any(|aura| {
        aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::ModSpeedNoControl)
    }));
}
#[tokio::test]
async fn self_res_unlisted_spell_stays_silent_like_cpp() {
    let (mut session, send_rx) = make_session();
    let spell_id = 20_000;

    session.set_player_guid(Some(ObjectGuid::create_player(1, 20_000)));
    session.set_spell_store(self_res_spell_store(spell_id));
    session.set_player_health_like_cpp(0, 100);

    session.handle_self_res(int32_spell_packet(spell_id)).await;

    assert!(!session.player_is_alive_like_cpp());
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn self_res_missing_spell_info_keeps_self_res_spell_like_cpp() {
    let (mut session, send_rx) = make_session();
    let spell_id = 20_002;

    session.set_player_guid(Some(ObjectGuid::create_player(1, 20_002)));
    session.set_player_health_like_cpp(0, 100);
    session.add_represented_self_res_spell_like_cpp(spell_id);

    session.handle_self_res(int32_spell_packet(spell_id)).await;

    assert!(!session.player_is_alive_like_cpp());
    assert!(session.has_represented_self_res_spell_like_cpp(spell_id));
    assert!(send_rx.is_empty());
}
#[tokio::test]
async fn queued_spell_with_mana_cost_deducts_when_executed_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let spell_id = 13_354;
    install_canonical_player(&mut session, &canonical, player_guid);
    set_canonical_player_mana_like_cpp(&mut session, 500, 1000);
    session.set_known_spells_like_cpp(vec![spell_id]);
    session.set_spell_store(
        spell_store_with_global_cooldown_and_mana_power_cost_like_cpp(spell_id, 1_500, 50, 10.0),
    );
    session.mutate_cast_execution_like_cpp(|state| {
        state.last_cast_time =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(1_200))
    });

    session
        .handle_cast_spell(cast_spell_packet(spell_id, player_guid))
        .await;

    assert!(
        session
            .pending_spell_cast_for_test_like_cpp()
            .as_ref()
            .is_some_and(|pending| pending.spell_id == spell_id)
    );
    assert!(
        send_rx.is_empty(),
        "C++ Player::_pendingSpellCastRequest queues without executing or spending power"
    );
    assert_eq!(canonical_player_mana_like_cpp(&mut session), 500);

    session.mutate_cast_execution_like_cpp(|state| {
        state.last_cast_time =
            Some(std::time::Instant::now() - std::time::Duration::from_millis(1_500))
    });
    session.tick_pending_spell_cast_request_like_cpp().await;

    assert!(session.pending_spell_cast_for_test_like_cpp().is_none());
    assert_eq!(
        canonical_player_mana_like_cpp(&mut session),
        350,
        "queued C++ casts still run Spell::TakePower when the pending request executes"
    );
    let opcodes = drain_server_opcodes(&send_rx);
    assert!(opcodes.contains(&ServerOpcodes::UpdateObject));
    assert!(opcodes.contains(&ServerOpcodes::SpellGo));
    assert!(!opcodes.contains(&ServerOpcodes::CooldownEvent));
}
#[tokio::test]
async fn mana_cost_spell_on_non_mana_class_does_not_spend_primary_power_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 42);
    let spell_id = 13_355;
    install_canonical_player(&mut session, &canonical, player_guid);
    assert!(session.sync_canonical_player_primary_power_like_cpp(PowerType::Rage, 500, 1000, 0));
    session.set_known_spells_like_cpp(vec![spell_id]);
    session.set_spell_store(spell_store_with_mana_power_cost_like_cpp(spell_id, 50, 0.0));

    session
        .handle_cast_spell(cast_spell_packet(spell_id, player_guid))
        .await;

    assert_eq!(
        canonical_player_power_like_cpp(&mut session, PowerType::Rage),
        500,
        "C++ GetPowerIndexByClass has no Mana slot for warrior, so mana-cost spells cannot spend Rage as Mana"
    );
    let packets = drain_server_packet_bytes(&send_rx);
    assert_eq!(packets.len(), 2);
    assert_eq!(
        &packets[0][..2],
        &(ServerOpcodes::SpellPrepare as u16).to_le_bytes()
    );
    assert_eq!(
        cast_failed_reason_like_cpp(&packets[1]),
        SpellCastResult::NoPower as i32
    );
}
#[tokio::test]
async fn item_template_addon_port_preserves_found_rows_and_request_order() {
    let fixture = ItemTemplateAddonCatalogPortFixtureLikeCpp::new(
        [ItemTemplateAddonMoneyOutcomeLikeCpp::Found(
            wow_persistence::ItemTemplateAddonMoneyRowLikeCpp {
                min_money: Some(120),
                max_money: Some(100),
            },
        )],
        [ItemTemplateAddonLootMetadataOutcomeLikeCpp::Found(
            wow_persistence::ItemTemplateAddonLootMetadataRowLikeCpp {
                flags_cu: ITEM_FLAGS_CU_FOLLOW_LOOT_RULES_LIKE_CPP,
                quest_log_item_id: 77,
            },
        )],
    );
    let (mut session, _send_rx) = make_session();
    session.set_item_template_addon_catalog_persistence_port_like_cpp(fixture.clone());

    assert_eq!(
        wow_world_loot_ops::load_item_template_addon_money_loot_like_cpp(&session, 1001).await,
        (100, 120)
    );
    assert_eq!(
        wow_world_loot_ops::load_item_template_addon_loot_metadata_like_cpp(&session, 1002).await,
        ItemTemplateAddonLootMetadataLikeCpp {
            flags_cu: ITEM_FLAGS_CU_FOLLOW_LOOT_RULES_LIKE_CPP,
            quest_log_item_id: 77,
        }
    );
    assert_eq!(
        *fixture.money_requests.lock().unwrap(),
        [ItemTemplateAddonCatalogRequestLikeCpp { item_entry: 1001 }]
    );
    assert_eq!(
        *fixture.metadata_requests.lock().unwrap(),
        [ItemTemplateAddonCatalogRequestLikeCpp { item_entry: 1002 }]
    );
}
#[tokio::test]
async fn item_template_addon_port_preserves_absent_malformed_and_failed_defaults() {
    let fixture = ItemTemplateAddonCatalogPortFixtureLikeCpp::new(
        [
            ItemTemplateAddonMoneyOutcomeLikeCpp::Found(
                wow_persistence::ItemTemplateAddonMoneyRowLikeCpp {
                    min_money: Some(10),
                    max_money: None,
                },
            ),
            ItemTemplateAddonMoneyOutcomeLikeCpp::Missing,
            ItemTemplateAddonMoneyOutcomeLikeCpp::Failed {
                reason: "world read failed".into(),
            },
        ],
        [
            ItemTemplateAddonLootMetadataOutcomeLikeCpp::Missing,
            ItemTemplateAddonLootMetadataOutcomeLikeCpp::Failed {
                reason: "world read failed".into(),
            },
        ],
    );
    let (mut session, _send_rx) = make_session();
    session.set_item_template_addon_catalog_persistence_port_like_cpp(fixture);

    for item_entry in [2001, 2002, 2003] {
        assert_eq!(
            wow_world_loot_ops::load_item_template_addon_money_loot_like_cpp(&session, item_entry)
                .await,
            (0, 0)
        );
    }
    for item_entry in [2004, 2005] {
        assert_eq!(
            wow_world_loot_ops::load_item_template_addon_loot_metadata_like_cpp(
                &session, item_entry
            )
            .await,
            ItemTemplateAddonLootMetadataLikeCpp::default()
        );
    }

    let (session_without_port, _send_rx) = make_session();
    assert_eq!(
        wow_world_loot_ops::load_item_template_addon_money_loot_like_cpp(
            &session_without_port,
            2006
        )
        .await,
        (0, 0)
    );
    assert_eq!(
        wow_world_loot_ops::load_item_template_addon_loot_metadata_like_cpp(
            &session_without_port,
            2007
        )
        .await,
        ItemTemplateAddonLootMetadataLikeCpp::default()
    );
}
