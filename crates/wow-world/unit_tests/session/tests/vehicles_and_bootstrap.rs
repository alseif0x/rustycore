//! Session scenarios exercising the represented misc responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    make_inv_item_obj, session_inv_item_objs, session_inv_items, set_start_all_spells,
    start_all_spells,
};
use crate::handlers::test_support::session_helpers::{
    rep_eject_passenger, rep_vehicle_base_moves, rep_vehicle_seat_can_switch_from,
    session_player_next_level_xp, session_player_pos, session_player_xp, set_player_map_pos,
    set_rep_gray_level_override,
};
use crate::handlers::test_support::session_helpers::{
    session_player_health, set_player_level, set_session_player_health,
};
use crate::handlers::test_support::session_helpers::{
    set_start_all_reputation, start_all_reputation,
};

#[test]
fn canonical_player_existing_sync_receives_mount_collision_update_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let guid = ObjectGuid::create_player(1, 42);

    session.set_canonical_map_manager(Arc::clone(&canonical));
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
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        guid,
        "Tester".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        10,
        0,
    ));
    configure_player_shape_mount_collision_stores_like_cpp(&mut session);
    ensure_world_map(&mut session).expect("canonical map");

    let effect = wow_data::SpellEffectInfo {
        effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        effect_aura: wow_data::spell::aura_types::SPELL_AURA_MOUNTED,
        effect_base_points: 77,
        effect_misc_value_1: 1234,
        ..Default::default()
    };
    apply_mounted_aura(&mut session, 100, ObjectGuid::EMPTY, &effect).unwrap();

    assert_eq!(
        session.fixtures.vehicles.player_mount_display_id_like_cpp,
        4321
    );
    assert!((session.fixtures.movement.player_collision_height_like_cpp - 7.32).abs() < 0.0001);
    let manager = canonical.lock().unwrap();
    let player = manager
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap();
    assert_eq!(player.unit().data().mount_display_id, 4321);
    assert!((player.unit().collision_height_like_cpp() - 7.32).abs() < 0.0001);
    assert!((player.unit().world().collision_height_like_cpp() - 7.32).abs() < 0.0001);
}
#[test]
fn player_bootstrap_is_consumed_without_a_second_runtime_owner_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let guid = ObjectGuid::create_player(1, 42);
    let start = Position::new(1.0, 2.0, 3.0, 4.0);
    set_player_gold(&mut session, 1234);
    crate::session::hub_mut(&mut session).set_player_xp_like_cpp(55);
    crate::session::hub_mut(&mut session).set_player_next_level_xp_like_cpp(4000);
    crate::session::hub_mut(&mut session).set_selection_guid_like_cpp(Some(test_creature_guid(77)));
    set_known_spells(&mut session, vec![118, 133]);
    session.inventory.insert_player_currency_for_test_like_cpp(
        395,
        PlayerCurrency {
            state: PlayerCurrencyState::Unchanged,
            quantity: 9,
            weekly_quantity: 0,
            tracked_quantity: 0,
            increased_cap_quantity: 0,
            earned_quantity: 9,
            flags: 0,
        },
    );
    let item_guid = ObjectGuid::create_item(1, 500);
    insert_inv_item(
        &mut session,
        23,
        InventoryItem {
            guid: item_guid,
            entry_id: 700,
            db_guid: 500,
            inventory_type: None,
        },
    );
    let item_object =
        make_inv_item_obj(&session, item_guid, 700, guid, 2, 0, ItemContext::None, 23);
    session
        .inventory
        .insert_inventory_item_object_for_test_like_cpp(item_guid, item_object);

    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        guid,
        "Jaina".to_string(),
        start,
        571,
        1,
        8,
        70,
        0,
    ));

    assert_eq!(session.player_guid(), Some(guid));
    assert_eq!(
        crate::session::hub_ref(&session).player_name_like_cpp(),
        Some("Jaina".to_string())
    );
    assert_eq!(session_player_pos(&session), Some(start));
    assert_eq!(session.core.player_map_id_like_cpp(), 571);
    assert_eq!(crate::session::hub_ref(&session).player_race_like_cpp(), 1);
    assert_eq!(crate::session::hub_ref(&session).player_class_like_cpp(), 8);
    assert_eq!(
        crate::session::hub_ref(&session).player_level_like_cpp(),
        70
    );
    assert_eq!(
        crate::session::hub_ref(&session).player_gender_like_cpp(),
        0
    );
    assert_eq!(player_gold(&session), 1234);
    assert_eq!(session_player_xp(&session), 55);
    assert_eq!(session_player_next_level_xp(&session), 4000);
    assert_eq!(
        crate::session::hub_ref(&session).selection_guid_like_cpp(),
        Some(test_creature_guid(77))
    );
    assert_eq!(known_spells(&session), &[118, 133]);
    assert_eq!(currency_qty(&session, 395), Some(9));
    assert_eq!(session_inv_items(&session)[&23].guid, item_guid);
    assert_eq!(session_inv_item_objs(&session)[&item_guid].count(), 2);
    assert_eq!(session.core.player_guid, Some(guid));
    assert_eq!(
        session.fixtures.identity.player_name.as_deref(),
        Some("Jaina")
    );
    assert_eq!(session.fixtures.movement.player_position, Some(start));
    assert_eq!(session.core.current_map_id, 571);

    let moved = Position::new(5.0, 6.0, 7.0, 8.0);
    set_player_map_pos(&mut session, 1, moved);
    set_player_level(&mut session, 71);
    set_player_gold(&mut session, 2000);
    crate::session::hub_mut(&mut session).set_player_xp_like_cpp(66);
    wow_world_spell::learn_known_spell_like_cpp(&mut session, 116);
    remove_inv_item(&mut session, 23);

    assert_eq!(session_player_pos(&session), Some(moved));
    assert_eq!(session.core.player_map_id_like_cpp(), 1);
    assert_eq!(
        crate::session::hub_ref(&session).player_level_like_cpp(),
        71
    );
    assert_eq!(player_gold(&session), 2000);
    assert_eq!(session_player_xp(&session), 66);
    assert!(known_spells(&session).contains(&116));
    assert!(!session_inv_items(&session).contains_key(&23));
    assert_eq!(session.fixtures.movement.player_position, Some(moved));
    assert_eq!(session.core.current_map_id, 1);
    assert_eq!(session.fixtures.identity.player_level, 71);

    session.set_player_guid(None);
    assert_eq!(session.player_guid(), None);
    assert!(!session.core.player_bootstrap_attached_like_cpp);
}

#[test]
fn canonical_player_identity_is_the_post_install_authority_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let guid = ObjectGuid::create_player(1, 4242);
    session.set_player_guid(Some(guid));
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map(&canonical, guid, Position::ZERO, 571, 0);
    assert!(session.adopt_registered_canonical_player_fixture_like_cpp());

    let handle = session
        .core
        .player_handle_like_cpp
        .expect("canonical handle");
    canonical
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |player| {
            player.unit_mut().world_mut().set_name("CanonicalOwner");
            player.set_race_class_gender(4, 3, wow_constants::Gender::Female);
            player.unit_mut().set_level(42);
        })
        .expect("canonical player");

    session.fixtures.identity.player_name = Some("stale fixture name".into());
    session.fixtures.identity.player_race = 1;
    session.fixtures.identity.player_class = 1;
    session.fixtures.identity.player_level = 1;
    session.fixtures.identity.player_gender = 0;
    assert_eq!(
        crate::session::hub_ref(&session).player_name_like_cpp(),
        Some("CanonicalOwner".into())
    );
    assert_eq!(crate::session::hub_ref(&session).player_race_like_cpp(), 4);
    assert_eq!(crate::session::hub_ref(&session).player_class_like_cpp(), 3);
    assert_eq!(
        crate::session::hub_ref(&session).player_level_like_cpp(),
        42
    );
    assert_eq!(
        crate::session::hub_ref(&session).player_gender_like_cpp(),
        1
    );

    set_loaded_identity(&mut session, 571, 2, 8, 60, 0);
    assert_eq!(crate::session::hub_ref(&session).player_race_like_cpp(), 2);
    assert_eq!(crate::session::hub_ref(&session).player_class_like_cpp(), 8);
    assert_eq!(
        crate::session::hub_ref(&session).player_level_like_cpp(),
        60
    );
    assert_eq!(
        crate::session::hub_ref(&session).player_gender_like_cpp(),
        0
    );
}

#[test]
fn gray_level_matches_cpp_formula_and_script_override_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    assert_eq!(crate::session::hub_ref(&session).gray_level(6), 0);
    assert_eq!(crate::session::hub_ref(&session).gray_level(7), 0);
    assert_eq!(crate::session::hub_ref(&session).gray_level(34), 24);
    assert_eq!(crate::session::hub_ref(&session).gray_level(35), 25);
    assert_eq!(crate::session::hub_ref(&session).gray_level(39), 29);
    assert_eq!(crate::session::hub_ref(&session).gray_level(60), 50);
    assert_eq!(crate::session::hub_ref(&session).gray_level(80), 70);

    set_rep_gray_level_override(&mut session, 80, 79);
    assert_eq!(crate::session::hub_ref(&session).gray_level(80), 79);
}
/// The three shared handles are registration input beside the private registry
/// entry, not gameplay state (#361). A session publishes gameplay facts by
/// replacing the projection, and that publish must not be able to detach or
/// swap a handle a producer resolves against.
/// C++ anchor: `Player::m_clientGUIDs` (`Object.h`) and the session's own
/// visibility/combat-logging state live on the player, never in the copy other
#[test]
fn represented_current_vehicle_seat_switch_gate_matches_cpp() {
    let (mut session, _, _) = make_session();

    assert!(!rep_vehicle_seat_can_switch_from(&session));

    session.fixtures.vehicles.player_vehicle_seat_flags_like_cpp =
        Some(wow_data::VEHICLE_SEAT_FLAG_CAN_ATTACK);
    assert!(
        !rep_vehicle_seat_can_switch_from(&session),
        "C++ VehicleSeatEntry::CanSwitchFromSeat only checks VEHICLE_SEAT_FLAG_CAN_SWITCH"
    );

    session.fixtures.vehicles.player_vehicle_seat_flags_like_cpp =
        Some(wow_data::VEHICLE_SEAT_FLAG_CAN_ATTACK | wow_data::VEHICLE_SEAT_FLAG_CAN_SWITCH);
    assert!(rep_vehicle_seat_can_switch_from(&session));
}
#[test]
fn represented_vehicle_switch_same_vehicle_records_cpp_change_seat_plan() {
    let (mut session, _, _) = make_session();
    let base = test_creature_guid(61_001);

    session.fixtures.vehicles.player_vehicle_seat_flags_like_cpp =
        Some(wow_data::VEHICLE_SEAT_FLAG_CAN_SWITCH);
    session.set_player_moved_unit_guid_like_cpp(base);

    assert!(req_vehicle_switch_seat(&mut session, base, 4));
    assert_eq!(
        session.represented_vehicle_seat_change_requests_like_cpp(),
        &[RepresentedVehicleSeatChangeRequestLikeCpp {
            seat_id: 4,
            next: true,
        }]
    );

    let mut mismatched_status = wow_packet::packets::movement::MovementInfo {
        guid: test_creature_guid(61_002),
        flags: MovementFlag::ROOT | MovementFlag::FORWARD,
        time: 1_001,
        position: Position::new(2.0, 3.0, 4.0, 0.5),
        ..wow_packet::packets::movement::MovementInfo::default()
    };
    assert!(!rep_move_change_vehicle_seats(
        &mut session,
        &mut mismatched_status,
        ObjectGuid::EMPTY,
        0,
    ));
    assert!(!mismatched_status.flags.contains(MovementFlag::ROOT));
    assert!(
        rep_vehicle_base_moves(&session).is_empty(),
        "C++ validates status before the GUID mismatch return, but does not copy movement"
    );
    assert_eq!(
        session
            .represented_vehicle_seat_change_requests_like_cpp()
            .len(),
        1,
        "C++ returns when moveChangeVehicleSeats.Status.guid does not match vehicle_base"
    );

    let move_position = Position::new(5.0, 6.0, 7.0, 1.25);
    let mut status = wow_packet::packets::movement::MovementInfo {
        guid: base,
        flags: MovementFlag::ROOT | MovementFlag::FORWARD,
        time: 2_002,
        position: move_position,
        ..wow_packet::packets::movement::MovementInfo::default()
    };
    assert!(rep_move_change_vehicle_seats(
        &mut session,
        &mut status,
        ObjectGuid::EMPTY,
        u8::MAX,
    ));
    assert_eq!(
        rep_vehicle_base_moves(&session),
        &[RepresentedVehicleBaseMovementLikeCpp {
            vehicle_guid: base,
            sanitized_flags: MovementFlag::FORWARD,
            position: move_position,
            time: 2_002,
        }]
    );
    assert_eq!(
        session.represented_vehicle_seat_change_requests_like_cpp(),
        &[
            RepresentedVehicleSeatChangeRequestLikeCpp {
                seat_id: 4,
                next: true,
            },
            RepresentedVehicleSeatChangeRequestLikeCpp {
                seat_id: -1,
                next: false,
            },
        ]
    );
}
#[tokio::test]
async fn vehicle_switch_handlers_record_same_vehicle_change_seat_like_cpp() {
    let (mut session, _, _) = make_session();
    let base = test_creature_guid(61_101);
    session.fixtures.vehicles.player_vehicle_seat_flags_like_cpp =
        Some(wow_data::VEHICLE_SEAT_FLAG_CAN_SWITCH);
    session.set_player_moved_unit_guid_like_cpp(base);

    wow_world_entities::handle_request_vehicle_switch_seat(
        &mut session,
        wow_packet::packets::vehicle::RequestVehicleSwitchSeat {
            vehicle: base,
            seat_index: 2,
        },
    )
    .await;
    move_change_vehicle_seats(
        &mut session,
        wow_packet::packets::vehicle::MoveChangeVehicleSeats {
            status: wow_packet::packets::movement::MovementInfo {
                guid: base,
                flags: MovementFlag::FORWARD,
                time: 3_003,
                position: Position::new(8.0, 9.0, 10.0, 2.0),
                ..wow_packet::packets::movement::MovementInfo::default()
            },
            dst_vehicle: ObjectGuid::EMPTY,
            dst_seat_index: 1,
        },
    )
    .await;

    assert_eq!(
        rep_vehicle_base_moves(&session),
        &[RepresentedVehicleBaseMovementLikeCpp {
            vehicle_guid: base,
            sanitized_flags: MovementFlag::FORWARD,
            position: Position::new(8.0, 9.0, 10.0, 2.0),
            time: 3_003,
        }]
    );
    assert_eq!(
        session.represented_vehicle_seat_change_requests_like_cpp(),
        &[
            RepresentedVehicleSeatChangeRequestLikeCpp {
                seat_id: 2,
                next: true,
            },
            RepresentedVehicleSeatChangeRequestLikeCpp {
                seat_id: -1,
                next: true,
            },
        ]
    );
}
#[test]
fn player_registry_publishes_player_vehicle_kit_snapshot_like_cpp() {
    let (mut session, _, _) = make_session();
    let guid = ObjectGuid::create_player(1, 62_050);
    let registry = Arc::new(PlayerRegistry::default());
    bind_canonical_test_player_to_registry_like_cpp(
        &mut session,
        &registry,
        guid,
        Position::ZERO,
        571,
    );
    session.set_player_guid(Some(guid));
    set_loaded_player_name(&mut session, "VehicleKitPublisher".to_string());
    set_player_map_pos(&mut session, 571, Position::ZERO);
    session.set_player_registry(Arc::clone(&registry));

    session.register_in_player_registry();
    session.fixtures.vehicles.player_mount_vehicle_kit_like_cpp = Some(
        represented_vehicle_kit_with_passenger_like_cpp(guid, test_creature_guid(62_051), true),
    );
    session.sync_player_registry_state_like_cpp();
    assert!(
        registry
            .vehicle_interaction_snapshot(guid)
            .unwrap()
            .has_vehicle_kit,
        "C++ RideVehicleInteract gates on target Player::GetVehicleKit(), not Player::GetVehicle() passenger state"
    );
}
#[test]
fn represented_ride_vehicle_interact_requires_cpp_gates() {
    let target = ObjectGuid::create_player(1, 62_101);

    let mut no_vehicle_kit = represented_vehicle_interact_session_like_cpp(
        target,
        false,
        Position::new(2.0, 0.0, 0.0, 0.0),
        true,
        wow_data::map::MAP_COMMON,
    );
    assert!(!ride_vehicle_interact(&mut no_vehicle_kit, target));

    let mut not_raid_member = represented_vehicle_interact_session_like_cpp(
        target,
        true,
        Position::new(2.0, 0.0, 0.0, 0.0),
        false,
        wow_data::map::MAP_COMMON,
    );
    assert!(!ride_vehicle_interact(&mut not_raid_member, target));

    let mut too_far = represented_vehicle_interact_session_like_cpp(
        target,
        true,
        Position::new(6.0, 0.0, 0.0, 0.0),
        true,
        wow_data::map::MAP_COMMON,
    );
    assert!(!ride_vehicle_interact(&mut too_far, target));

    let mut arena = represented_vehicle_interact_session_like_cpp(
        target,
        true,
        Position::new(2.0, 0.0, 0.0, 0.0),
        true,
        wow_data::map::MAP_ARENA,
    );
    assert!(!ride_vehicle_interact(&mut arena, target));
}
#[tokio::test]
async fn ride_vehicle_interact_handler_records_enter_vehicle_plan_like_cpp() {
    let target = ObjectGuid::create_player(1, 62_201);
    let mut session = represented_vehicle_interact_session_like_cpp(
        target,
        true,
        Position::new(2.0, 0.0, 0.0, 0.0),
        true,
        wow_data::map::MAP_COMMON,
    );

    wow_world_entities::handle_ride_vehicle_interact(
        &mut session,
        wow_packet::packets::vehicle::RideVehicleInteract { vehicle: target },
    )
    .await;

    assert_eq!(
        session.represented_vehicle_enter_requests_like_cpp(),
        &[RepresentedVehicleEnterRequestLikeCpp {
            vehicle_guid: target
        }],
        "C++ HandleRideVehicleInteract calls _player->EnterVehicle(target player) after VehicleKit, raid, distance and non-arena gates"
    );
}
#[test]
fn represented_eject_passenger_removes_ejectable_passenger_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 55);
    let passenger_guid = ObjectGuid::create_player(1, 56);
    session.set_player_guid(Some(player_guid));
    session.fixtures.vehicles.player_mount_vehicle_kit_like_cpp = Some(
        represented_vehicle_kit_with_passenger_like_cpp(player_guid, passenger_guid, true),
    );

    assert!(rep_eject_passenger(&mut session, passenger_guid));

    assert!(
        session
            .fixtures
            .vehicles
            .player_mount_vehicle_kit_like_cpp
            .as_ref()
            .unwrap()
            .passenger(0)
            .is_none(),
        "C++ Unit::ExitVehicle removes the passenger from the vehicle seat"
    );
}
#[test]
fn represented_eject_passenger_rejects_non_ejectable_seat_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 57);
    let passenger_guid = ObjectGuid::create_player(1, 58);
    session.set_player_guid(Some(player_guid));
    session.fixtures.vehicles.player_mount_vehicle_kit_like_cpp = Some(
        represented_vehicle_kit_with_passenger_like_cpp(player_guid, passenger_guid, false),
    );

    assert!(!rep_eject_passenger(&mut session, passenger_guid));
    assert_eq!(
        session
            .fixtures
            .vehicles
            .player_mount_vehicle_kit_like_cpp
            .as_ref()
            .unwrap()
            .passenger(0),
        Some(passenger_guid)
    );
}
#[test]
fn represented_eject_passenger_rejects_without_vehicle_kit_or_unit_like_cpp() {
    let (mut session, _, _) = make_session();
    assert!(!rep_eject_passenger(&mut session, ObjectGuid::EMPTY));

    let player_guid = ObjectGuid::create_player(1, 59);
    let passenger_guid = ObjectGuid::create_player(1, 60);
    session.set_player_guid(Some(player_guid));
    session.fixtures.vehicles.player_mount_vehicle_kit_like_cpp = Some(
        represented_vehicle_kit_with_passenger_like_cpp(player_guid, passenger_guid, true),
    );

    assert!(!rep_eject_passenger(&mut session, ObjectGuid::EMPTY));
    assert_eq!(
        session
            .fixtures
            .vehicles
            .player_mount_vehicle_kit_like_cpp
            .as_ref()
            .unwrap()
            .passenger(0),
        Some(passenger_guid)
    );
}
#[test]
fn session_starts_authed() {
    let (session, _, _) = make_session();
    assert_eq!(session.state(), SessionState::Authed);
}
#[test]
fn player_start_config_snapshot_defaults_and_setters_match_cpp_keys() {
    let (mut session, _, _send_rx) = make_session();

    assert!(!start_all_explored(&session));
    assert!(!start_all_reputation(&session));
    assert!(!start_all_spells(&session));

    set_start_all_explored(&mut session, true);
    set_start_all_reputation(&mut session, true);
    set_start_all_spells(&mut session, true);

    assert!(start_all_explored(&session));
    assert!(start_all_reputation(&session));
    assert!(start_all_spells(&session));
}
#[tokio::test]
async fn primary_heal_mechanical_heals_player_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 743_i32;
    let player_guid = ObjectGuid::create_player(1, 60);
    session.set_player_guid(Some(player_guid));
    set_session_player_health(&mut session, 25, 80);
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_MECHANICAL,
            effect_base_points: 30,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("represented primary mechanical heal should execute");

    assert_eq!(session_player_health(&session), 55);
    assert_eq!(
        drain_server_opcodes(&send_rx),
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellHealLog,
            ServerOpcodes::UpdateObject,
        ]
    );
}
#[tokio::test]
async fn primary_heal_pct_heals_percent_of_player_max_health_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let spell_id = 735_i32;
    let player_guid = ObjectGuid::create_player(1, 52);
    session.set_player_guid(Some(player_guid));
    set_session_player_health(&mut session, 35, 80);

    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        spell_id,
        wow_data::SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_HEAL_PCT,
            effect_base_points: 50,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: Vec::new(),
        },
    );
    session.set_spell_store(Arc::new(spell_store));

    exec_spell(&mut session, spell_id, player_guid)
        .await
        .expect("represented primary heal-pct should execute");

    assert_eq!(
        session_player_health(&session),
        75,
        "C++ CountPctFromMaxHealth(50) heals 40 from an 80 max-health target"
    );
    let opcodes = drain_server_opcodes(&send_rx);
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::SpellGo,
            ServerOpcodes::SpellHealLog,
            ServerOpcodes::UpdateObject,
        ]
    );
}
#[test]
fn player_attack_rejects_typed_player_victim_without_pvp_snapshot_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let attacker = ObjectGuid::create_player(1, 47);
    let victim = ObjectGuid::create_player(1, 48);

    canonical.lock().unwrap().create_world_map(571, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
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
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        attacker,
        "Warrior".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    let _ = ensure_world_map(&mut session);

    let mut victim_player = Player::new(Some(8), false);
    victim_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(victim);
    victim_player
        .unit_mut()
        .world_mut()
        .set_map(571, 0)
        .unwrap();
    victim_player
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 20.0, 30.0, 0.0));
    victim_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .add_to_world();
    canonical
        .lock()
        .unwrap()
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_player(victim_player).unwrap())
        .unwrap();

    wow_world_entities::start_player_attack_like_cpp(&mut session, victim);
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(571, 0).unwrap().map();
        let attacker_entity = map.get_typed_player(attacker).unwrap();
        let victim_entity = map.get_typed_player(victim).unwrap();
        assert_eq!(attacker_entity.unit().attacking(), None);
        assert_eq!(attacker_entity.unit().data().target, ObjectGuid::EMPTY);
        assert!(!victim_entity.unit().has_attacker_like_cpp(attacker));
    }
    assert_eq!(session.fixtures.combat.combat_target, None);
    assert!(!session.fixtures.combat.in_combat);
}
