//! Session scenarios exercising the represented movement responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    add_rep_bpet, bpet_set_battle_slot, current_player_save_snapshot,
    install_session_realm_send_channel, player_move_speed, remove_session_currency,
    rep_bpet_journal, set_near_teleport_pending,
};

#[tokio::test]
async fn battle_pet_remove_pet_requires_lock_and_marks_removed_like_cpp() {
    let (mut session, _, _) = make_session();
    let pet_guid = ObjectGuid::new(0, 0x125);
    let new_pet_guid = ObjectGuid::new(0, 0x126);
    let unknown_guid = ObjectGuid::new(0, 0x127);

    add_rep_bpet(
        &mut session,
        pet_guid,
        0x10,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );
    add_rep_bpet(
        &mut session,
        new_pet_guid,
        0,
        RepresentedBattlePetSaveInfoLikeCpp::New,
    );
    assert!(bpet_set_battle_slot(&mut session, pet_guid, 1));

    assert!(!bp_remove_pet(&mut session, pet_guid));
    assert_eq!(
        battle_pet(&session, pet_guid),
        Some(RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
            0x10,
            RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
        ))
    );

    session.send_battle_pet_journal_lock_status_like_cpp().await;
    assert!(!bp_remove_pet(&mut session, unknown_guid));
    assert!(bp_remove_pet(&mut session, pet_guid));
    assert!(bp_remove_pet(&mut session, new_pet_guid));

    assert_eq!(
        battle_pet(&session, pet_guid),
        Some(RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
            0x10,
            RepresentedBattlePetSaveInfoLikeCpp::Removed,
        ))
    );
    assert_eq!(
        battle_pet(&session, new_pet_guid),
        Some(RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
            0,
            RepresentedBattlePetSaveInfoLikeCpp::Removed,
        ))
    );

    let journal = rep_bpet_journal(&session).expect("represented battle-pet journal");
    assert!(journal.pets.is_empty());
    assert_eq!(journal.slots[1].pet_guid, pet_guid);
}
#[test]
fn represented_faction_reaction_static_branch_uses_template_fallback_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let mut source = faction_template_entry(1, 72, 0, 0, 930);
    let target = faction_template_entry(2, 930, 0, 0, 0);
    session.set_faction_template_store(Arc::new(
        wow_data::progression_rewards::FactionTemplateStore::from_entries([
            source.clone(),
            target.clone(),
        ]),
    ));

    let input = RepresentedFactionReactionInputLikeCpp {
        source_faction_template_id: 1,
        target_faction_template_id: 2,
        target_has_player_owner: false,
        target_player_owner_is_current_session: false,
        target_player_contested_pvp: false,
        target_is_unit: true,
        target_ignores_reputation: false,
    };
    assert_eq!(
        faction_reaction_to(&session, input),
        wow_data::reputation::ReputationRankLikeCpp::Hostile
    );

    source.enemies = [0; 8];
    source.flags = wow_data::progression_rewards::FACTION_TEMPLATE_FLAG_HOSTILE_BY_DEFAULT_LIKE_CPP;
    session.set_faction_template_store(Arc::new(
        wow_data::progression_rewards::FactionTemplateStore::from_entries([source, target]),
    ));
    assert_eq!(
        faction_reaction_to(&session, input),
        wow_data::reputation::ReputationRankLikeCpp::Hostile
    );
}

#[test]
fn represented_mount_speed_uses_cpp_not_stack_bonus_order_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    session.set_mount_capability_store(Arc::new(wow_data::MountCapabilityStore::from_entries([
        wow_data::MountCapabilityEntry {
            id: 77,
            flags: wow_data::MOUNT_CAPABILITY_FLAG_GROUND,
            req_riding_skill: 0,
            req_area_id: 0,
            req_spell_aura_id: 0,
            req_spell_known_id: 0,
            mod_spell_aura_id: 12_347,
            req_map_id: 0,
        },
    ])));
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        12_347,
        wow_data::SpellInfo {
            spell_id: 12_347,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: 0,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                wow_data::SpellEffectInfo {
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED,
                    effect_base_points: 60,
                    effect_index: 0,
                    ..Default::default()
                },
                wow_data::SpellEffectInfo {
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura:
                        wow_data::spell::aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK,
                    effect_base_points: 150,
                    effect_index: 1,
                    ..Default::default()
                },
            ],
        },
    );
    session.set_spell_store(Arc::new(spell_store));
    let effect = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOUNTED,
        effect_base_points: 77,
        effect_misc_value_1: 0,
        ..Default::default()
    };

    apply_mounted_aura(&mut session, 100, ObjectGuid::EMPTY, &effect).unwrap();

    assert!(
        (player_move_speed(&session, UnitMoveTypeLikeCpp::Run) - 28.0).abs() < 0.0001,
        "C++ Unit::UpdateSpeed uses max(stack_bonus, non_stack_bonus) before AddPct(main_speed_mod)"
    );
    assert!(
        drain_server_opcodes(&send_rx).contains(&ServerOpcodes::MoveSetRunSpeed),
        "not-stack mounted speed changes are client-visible through Unit::SetSpeedRate"
    );
}
#[test]
fn represented_non_mounted_flight_speed_sums_cpp_flight_modifiers_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    let caster = ObjectGuid::create_player(1, 42);
    let flight = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED,
        effect_base_points: 20,
        effect_index: 0,
        ..Default::default()
    };
    let vehicle_flight = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED,
        effect_base_points: 30,
        effect_index: 1,
        ..Default::default()
    };
    let not_stack = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK,
        effect_base_points: 100,
        effect_index: 2,
        ..Default::default()
    };

    apply_aura_mod(
        &mut session,
        20_024,
        caster,
        &flight,
        RepresentedAuraEffectLikeCpp::FlightSpeed,
        30_000,
    )
    .unwrap();
    apply_aura_mod(
        &mut session,
        20_025,
        caster,
        &vehicle_flight,
        RepresentedAuraEffectLikeCpp::VehicleFlightSpeed,
        30_000,
    )
    .unwrap();
    apply_aura_mod(
        &mut session,
        20_026,
        caster,
        &not_stack,
        RepresentedAuraEffectLikeCpp::FlightSpeedNotStack,
        30_000,
    )
    .unwrap();
    crate::session::hub_mut(&mut session).recompute_represented_flight_speed_rate_like_cpp();

    assert!(
        (player_move_speed(&session, UnitMoveTypeLikeCpp::Flight) - 21.0).abs() < 0.0001,
        "C++ MOVE_FLIGHT non-mounted branch sums flight and vehicle-flight mods after max(not-stack, stack)"
    );
    assert!(
        drain_server_opcodes(&send_rx).contains(&ServerOpcodes::MoveSetFlightSpeed),
        "non-mounted flight speed changes are observable through Unit::SetSpeedRate"
    );
}
#[test]
fn represented_non_mounted_flight_speed_removal_recomputes_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    let caster = ObjectGuid::create_player(1, 42);
    let flight = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED,
        effect_base_points: 20,
        effect_index: 0,
        ..Default::default()
    };
    let vehicle_flight = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED,
        effect_base_points: 30,
        effect_index: 1,
        ..Default::default()
    };
    let mut spell_store =
        crate::selected_spell_fixtures::canonical_spell_store([(20_027, 0), (20_028, 0)]);
    let mut flight_info = test_spell_info_like_cpp(20_027);
    flight_info.effects = vec![flight.clone()];
    spell_store.insert(20_027, flight_info);
    let mut vehicle_flight_info = test_spell_info_like_cpp(20_028);
    vehicle_flight_info.effects = vec![vehicle_flight.clone()];
    spell_store.insert(20_028, vehicle_flight_info);
    session.set_spell_store(Arc::new(spell_store));

    apply_aura_mod(
        &mut session,
        20_027,
        caster,
        &flight,
        RepresentedAuraEffectLikeCpp::FlightSpeed,
        30_000,
    )
    .unwrap();
    apply_aura_mod(
        &mut session,
        20_028,
        caster,
        &vehicle_flight,
        RepresentedAuraEffectLikeCpp::VehicleFlightSpeed,
        30_000,
    )
    .unwrap();
    crate::session::hub_mut(&mut session).recompute_represented_flight_speed_rate_like_cpp();
    assert!((player_move_speed(&session, UnitMoveTypeLikeCpp::Flight) - 10.5).abs() < 0.0001);
    let vehicle_flight_slot = session
        .fixtures
        .auras
        .visible_auras
        .iter()
        .find_map(|(&slot, aura)| {
            (aura.represented_effect == Some(RepresentedAuraEffectLikeCpp::VehicleFlightSpeed))
                .then_some(slot)
        })
        .unwrap();

    remove_aura(&mut session, vehicle_flight_slot).unwrap();

    assert!(
        (player_move_speed(&session, UnitMoveTypeLikeCpp::Flight) - 8.4).abs() < 0.0001,
        "C++ aura removal recomputes MOVE_FLIGHT and drops the removed vehicle-flight modifier"
    );
}

#[test]
fn logout_save_snapshot_uses_pending_far_teleport_destination_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 72);
    let current_position = Position::new(10.0, 20.0, 30.0, 0.0);
    let teleport_destination = Position::new(100.0, 200.0, 300.0, 1.5);

    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "Teleporter".to_string(),
        current_position,
        571,
        1,
        3,
        80,
        0,
    ));
    assert!(set_pending_teleport(
        &mut session,
        Some((0, teleport_destination))
    ));

    let snapshot = current_player_save_snapshot(&session).expect("snapshot should exist");

    assert_eq!(snapshot.map_id, 0);
    assert_eq!(
        snapshot.instance_id, 0,
        "C++ Player::SaveToDB stores instance 0 while IsBeingTeleported() and saving GetTeleportDest"
    );
    assert_eq!(snapshot.position, teleport_destination);
}
#[test]
fn logout_save_snapshot_uses_pending_near_teleport_destination_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 73);
    let current_position = Position::new(10.0, 20.0, 30.0, 0.0);
    let teleport_destination = Position::new(44.0, 55.0, 66.0, 2.25);

    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "NearTeleporter".to_string(),
        current_position,
        571,
        1,
        3,
        80,
        0,
    ));
    set_near_teleport_pending(
        &mut session,
        true,
        Some((571, teleport_destination)),
        Some((10, 20)),
    );

    let snapshot = current_player_save_snapshot(&session).expect("snapshot should exist");

    assert_eq!(snapshot.map_id, 571);
    assert_eq!(
        snapshot.instance_id, 0,
        "C++ Player::SaveToDB also stores instance 0 for same-map pending teleport destinations"
    );
    assert_eq!(snapshot.position, teleport_destination);
}
#[tokio::test]
async fn periodic_player_save_defers_while_teleport_pending_like_cpp() {
    let (mut session, _, _) = make_session();
    session.core.state = SessionState::LoggedIn;
    session.set_player_save_interval_ms_like_cpp(100);
    assert!(set_pending_teleport(
        &mut session,
        Some((0, Position::new(10.0, 20.0, 30.0, 1.5)))
    ));
    session.lifecycle.update_player_save_timer_like_cpp(100);

    s14::process_pending_periodic_player_save_like_cpp(&mut session).await;

    assert!(
        session.lifecycle.pending_periodic_player_save_like_cpp(),
        "autosave remains pending until the teleport handshake clears"
    );
    assert_eq!(session.lifecycle.next_player_save_ms_like_cpp(), 0);
}
#[test]
fn player_currency_remove_and_save_state_match_cpp() {
    let (mut session, _, _) = make_session();
    session.set_currency_types_store(Arc::new(wow_data::CurrencyTypesStore::from_entries([
        currency_entry(395),
        currency_entry(396),
        currency_entry(397),
    ])));
    session.inventory.insert_player_currency_for_test_like_cpp(
        395,
        PlayerCurrency {
            state: PlayerCurrencyState::Unchanged,
            quantity: 42,
            weekly_quantity: 5,
            tracked_quantity: 6,
            increased_cap_quantity: 7,
            earned_quantity: 8,
            flags: 9,
        },
    );
    session.inventory.insert_player_currency_for_test_like_cpp(
        396,
        PlayerCurrency {
            state: PlayerCurrencyState::New,
            quantity: 3,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 0,
            flags: 0,
        },
    );
    session.inventory.insert_player_currency_for_test_like_cpp(
        397,
        PlayerCurrency {
            state: PlayerCurrencyState::Unchanged,
            quantity: 10,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 0,
            flags: 0,
        },
    );

    assert!(remove_session_currency(&mut session, 395, 100));
    assert_eq!(currency_qty(&session, 395), Some(0));
    assert_eq!(
        session
            .inventory
            .player_currency_for_test_like_cpp(&395)
            .map(|currency| currency.state),
        Some(PlayerCurrencyState::Changed)
    );
    assert!(!remove_session_currency(&mut session, 999, 1));

    let mut persisted_currencies = player_currencies(&session).unwrap();
    let request = session
        .catalogs
        .plan_player_currency_save_like_cpp(1, &mut persisted_currencies);
    set_player_currencies(&mut session, persisted_currencies);
    assert_eq!(request.rows.len(), 2);
    assert_eq!(
        session
            .inventory
            .player_currency_for_test_like_cpp(&395)
            .map(|currency| currency.state),
        Some(PlayerCurrencyState::Unchanged)
    );
    assert_eq!(
        session
            .inventory
            .player_currency_for_test_like_cpp(&396)
            .map(|currency| currency.state),
        Some(PlayerCurrencyState::Unchanged)
    );
    assert_eq!(
        session
            .inventory
            .player_currency_for_test_like_cpp(&397)
            .map(|currency| currency.state),
        Some(PlayerCurrencyState::Unchanged)
    );
}
#[test]
fn send_buy_and_sell_error_mirror_cpp_empty_vendor_fallback() {
    let (mut session, _, send_rx) = make_session();
    let vendor_guid = ObjectGuid::new(0, 0x0102);
    let item_guid = ObjectGuid::new(0, 0x0506);

    let (realm_tx, realm_rx) = flume::unbounded();
    install_session_realm_send_channel(&mut session, realm_tx);
    let expected = BuyFailed {
        vendor_guid,
        muid: 6948,
        reason: BuyResult::CantFindItem,
    }
    .to_bytes();
    send_buy_err(&session, BuyResult::CantFindItem, Some(vendor_guid), 6948);
    assert_eq!(realm_rx.try_recv().unwrap(), expected); // Opcodes.cpp:1183 REALM
    assert!(send_rx.try_recv().is_err());
    send_sell_err(&session, SellResult::CantSellItem, None, item_guid);
    let expected = SellResponse::error(ObjectGuid::EMPTY, item_guid, SellResult::CantSellItem);
    assert_eq!(realm_rx.try_recv().unwrap(), expected.to_bytes()); // Opcodes.cpp:2050 REALM
}
