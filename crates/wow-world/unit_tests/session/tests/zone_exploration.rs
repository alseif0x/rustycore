//! Session scenarios for zone transitions and area exploration (#1441 T4).

use super::*;
use crate::handlers::test_support::session_helpers::rep_reveal_world_map_overlay_criteria;
use crate::handlers::test_support::session_helpers::set_exploration_base_xp_store;
use crate::handlers::test_support::session_helpers::{
    rep_area_zone_criteria, rep_explored_zones_db_string,
};

#[test]
fn update_zone_coalesces_faction_to_city_zero_crossings_into_one_final_update_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE1A5);
    let canonical = shared_canonical_map_manager();
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "RestTransition".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        10,
        0,
    );
    insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 0);
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(10, 101);
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 20,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: wow_data::AREA_FLAG_LINKED_CHAT_LIKE_CPP,
        },
        wow_data::AreaTableEntry {
            id: 102,
            continent_id: 571,
            parent_area_id: 20,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
    ])));
    assert!(set_rest_flag(
        &mut session,
        REST_FLAG_IN_FACTION_AREA_LIKE_CPP,
        0
    ));
    let _ = drain_server_packet_bytes(&send_rx);

    assert!(update_zone(&mut session, 20, 102));

    let update_count = drain_server_packet_bytes(&send_rx)
        .iter()
        .filter(|packet| {
            packet.len() >= 2
                && u16::from_le_bytes([packet[0], packet[1]]) == ServerOpcodes::UpdateObject as u16
        })
        .count();
    assert_eq!(
        update_count, 1,
        "C++ leaves the update-field bit dirty across the faction-off/city-on sequence and flushes one final value"
    );
    assert_eq!(
        session
            .fixtures
            .progression
            .rest_mgr_test_fixture_like_cpp
            .represented_rest_flag_mask_like_cpp,
        REST_FLAG_IN_CITY_LIKE_CPP
    );
    assert!(
        session
            .canonical_player_has_player_flag_like_cpp(player_guid, PLAYER_FLAGS_RESTING_LIKE_CPP)
            .unwrap_or(false)
    );
}
#[test]
fn update_zone_with_overlapping_tavern_flag_does_not_dirty_player_flags_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE1A6);
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "RestOverlap".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        10,
        0,
    );
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(10, 101);
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 20,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: wow_data::AREA_FLAG_LINKED_CHAT_LIKE_CPP,
        },
        wow_data::AreaTableEntry {
            id: 102,
            continent_id: 571,
            parent_area_id: 20,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
    ])));
    assert!(set_rest_flag(
        &mut session,
        REST_FLAG_IN_FACTION_AREA_LIKE_CPP,
        0
    ));
    assert!(!set_rest_flag(
        &mut session,
        REST_FLAG_IN_TAVERN_LIKE_CPP,
        42
    ));
    let _ = drain_server_packet_bytes(&send_rx);

    assert!(update_zone(&mut session, 20, 102));

    let update_count = drain_server_packet_bytes(&send_rx)
        .iter()
        .filter(|packet| {
            packet.len() >= 2
                && u16::from_le_bytes([packet[0], packet[1]]) == ServerOpcodes::UpdateObject as u16
        })
        .count();
    assert_eq!(update_count, 0, "the RestMgr mask never crossed zero");
    assert_eq!(
        session
            .fixtures
            .progression
            .rest_mgr_test_fixture_like_cpp
            .represented_rest_flag_mask_like_cpp,
        REST_FLAG_IN_TAVERN_LIKE_CPP | REST_FLAG_IN_CITY_LIKE_CPP
    );
}
#[test]
fn update_zone_missing_zone_keeps_area_criteria_but_skips_top_level_like_cpp() {
    let (mut session, _, _) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE1A1);
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "MissingZone".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    );
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(10, 100);
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([])));

    assert!(update_zone(&mut session, 20, 101));
    assert_eq!(
        crate::session::hub_ref(&session).player_zone_area_like_cpp(),
        Some((20, 101))
    );
    assert_eq!(
        rep_area_zone_criteria(&session),
        &[
            RepresentedAreaZoneCriteriaLikeCpp::EnterArea(101),
            RepresentedAreaZoneCriteriaLikeCpp::LeaveArea(100),
        ],
        "C++ Player::UpdateZone returns after UpdateArea when AreaTable lacks the new zone"
    );
}

#[test]
fn update_zone_recovers_disabled_war_mode_only_for_known_zone_like_cpp() {
    const WAR_MODE_DESIRED: u32 = 0x0000_0800;
    const WAR_MODE_ACTIVE: u32 = 0x0000_0400;
    const LOCAL_WAR_MODE: u32 = 0x0000_0800;
    const LOCAL_FLAGS_PRESERVED: u32 = 0x0000_8088;
    const OTHER_PLAYER_FLAG: u32 = 0x0000_0040;
    let aura_spell_ids = [269_083, 282_559, 90_003, 90_004];
    let mut spell_store = crate::selected_spell_fixtures::canonical_spell_store(
        aura_spell_ids.map(|spell_id| (spell_id as u32, 0)),
    );
    for spell_id in aura_spell_ids {
        let mut info = test_spell_info_like_cpp(spell_id);
        info.effect_type = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
        info.aura_type = Some(wow_data::spell::aura_types::SPELL_AURA_DUMMY);
        info.effects.push(wow_data::SpellEffectInfo {
            effect_index: 0,
            effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_aura: wow_data::spell::aura_types::SPELL_AURA_DUMMY,
            ..Default::default()
        });
        spell_store.insert(spell_id, info);
    }
    let spell_store = Arc::new(spell_store);

    for (desired, in_pvp, known_zone) in [
        (false, false, true),
        (false, true, true),
        (true, false, true),
        (false, false, false),
    ] {
        let (mut session, _, _player_guid) = session_with_canonical_player_for_away_like_cpp();
        assert!(session.adopt_registered_canonical_player_fixture_like_cpp());
        // Removal preflight resolves catalog effects even for inert auras.
        session.set_spell_store(Arc::clone(&spell_store));
        crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(10, 101);
        let rows = if known_zone {
            vec![
                wow_data::AreaTableEntry {
                    id: 20,
                    continent_id: 571,
                    parent_area_id: 0,
                    area_bit: -1,
                    exploration_level: 0,
                    mount_flags: 0,
                    flags: 0,
                },
                wow_data::AreaTableEntry {
                    id: 102,
                    continent_id: 571,
                    parent_area_id: 20,
                    area_bit: -1,
                    exploration_level: 0,
                    mount_flags: 0,
                    flags: 0,
                },
            ]
        } else {
            Vec::new()
        };
        session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries(rows)));
        session
            .mutate_canonical_player_like_cpp(|player| {
                player.set_player_flag(WAR_MODE_ACTIVE | OTHER_PLAYER_FLAG);
                if desired {
                    player.set_player_flag(WAR_MODE_DESIRED);
                }
                if in_pvp {
                    player.set_player_flag(PLAYER_FLAGS_IN_PVP_LIKE_CPP);
                }
                player.set_player_local_flags_like_cpp(LOCAL_WAR_MODE | LOCAL_FLAGS_PRESERVED);
                player.unit_mut().replace_all_pvp_flags_like_cpp(
                    UnitPvpFlags::PVP | UnitPvpFlags::FFA_PVP | UnitPvpFlags::UNK1,
                );

                let outside = test_visible_aura(1, 269_083);
                let inside = test_visible_aura(2, 282_559);
                let mut interrupted = test_visible_aura(3, 90_003);
                interrupted.aura_interrupt_flags2 = 0x0002_0000;
                let unrelated = test_visible_aura(4, 90_004);
                let auras = &mut player.unit_mut().subsystems_mut().auras;
                auras.insert_runtime_application_like_cpp(outside);
                auras.insert_runtime_application_like_cpp(inside);
                auras.insert_runtime_application_like_cpp(interrupted);
                auras.insert_runtime_application_like_cpp(unrelated);
                player.clear_data_changes();
            })
            .expect("canonical Player fixture");

        assert!(update_zone(&mut session, 20, 102));

        let recover = known_zone && !desired;
        let state = session
            .mutate_canonical_player_like_cpp(|player| {
                (
                    player.gameplay_state().active_local_flags,
                    player.has_player_flag(WAR_MODE_DESIRED),
                    player.has_player_flag(WAR_MODE_ACTIVE),
                    player.has_player_flag(PLAYER_FLAGS_IN_PVP_LIKE_CPP),
                    player.has_player_flag(OTHER_PLAYER_FLAG),
                    player.unit().pvp_flags_like_cpp(),
                    player.active_player_data_changes_mask().is_set(69),
                    player.player_data_changes_mask().is_set(7),
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .runtime_applications_like_cpp()
                        .keys()
                        .copied()
                        .collect::<Vec<_>>(),
                )
            })
            .expect("canonical Player fixture");
        assert_eq!(
            state.0,
            LOCAL_FLAGS_PRESERVED | if recover { 0 } else { LOCAL_WAR_MODE },
            "the local War Mode flag clears only for a known zone with desired mode disabled"
        );
        assert_eq!(state.1, desired);
        assert_eq!(state.2, !recover);
        assert_eq!(state.3, in_pvp);
        assert!(state.4, "unrelated PlayerFlags survive recovery");
        let expected_pvp = UnitPvpFlags::FFA_PVP
            | UnitPvpFlags::UNK1
            | if in_pvp || !recover {
                UnitPvpFlags::PVP
            } else {
                UnitPvpFlags::empty()
            };
        assert_eq!(state.5, expected_pvp);
        assert_eq!(state.6, recover);
        assert_eq!(state.7, recover);
        let mut aura_slots = state.8;
        aura_slots.sort_unstable();
        assert_eq!(
            aura_slots,
            if recover { vec![4] } else { vec![1, 2, 3, 4] },
            "known disabled War Mode removes both spells, then WarModeLeave auras"
        );
    }
}
#[tokio::test]
async fn check_area_explore_marks_block_sends_update_and_records_criteria_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE202);
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "Explorer".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    );
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 9_001,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: 65,
            exploration_level: 12,
            mount_flags: 0,
            flags: 0,
        },
    ])));
    let canonical = shared_canonical_map_manager();
    session.set_canonical_map_manager(Arc::clone(&canonical));
    insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 0);
    assert!(session.adopt_registered_canonical_player_fixture_like_cpp());

    assert!(
        session
            .check_area_explore_and_outdoor_represented_like_cpp(9_001)
            .await
    );
    assert_eq!(
        rep_explored_zones_db_string(&session)
            .expect("test Player explored-zones owner resolves")
            .split_whitespace()
            .take(4)
            .collect::<Vec<_>>(),
        vec!["0", "0", "2", "0"]
    );
    assert_eq!(rep_reveal_world_map_overlay_criteria(&session), &[9_001]);
    {
        let manager = canonical.lock().unwrap();
        let player = manager
            .find_map(571, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert_eq!(player.explored_zones_block_like_cpp(1), Some(2));
    }
    assert!(
        drain_server_opcodes(&send_rx).contains(&ServerOpcodes::UpdateObject),
        "C++ SetUpdateFieldFlagValue must be visible to the player through UpdateObject"
    );

    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(9_001)
            .await
    );
    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        rep_reveal_world_map_overlay_criteria(&session),
        &[9_001],
        "C++ only updates criteria when the area bit was newly discovered"
    );
}
#[tokio::test]
async fn check_area_explore_awards_exploration_xp_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE204);
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "ExplorerXp".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        10,
        0,
    );
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 9_004,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: 66,
            exploration_level: 12,
            mount_flags: 0,
            flags: 0,
        },
    ])));
    set_exploration_base_xp_store(
        &mut session,
        Arc::new(ExplorationBaseXpStoreLikeCpp::from_rows_like_cpp([
            wow_data::ExplorationBaseXpRowLikeCpp {
                level: 12,
                base_xp: 120,
            },
        ])),
    );
    session.set_exploration_xp_rate_like_cpp(1.5);
    session.set_min_discovered_scaled_xp_ratio_like_cpp(0);

    assert!(
        session
            .check_area_explore_and_outdoor_represented_like_cpp(9_004)
            .await
    );
    assert_eq!(session.player_xp_like_cpp(), 180);

    let packets = drain_server_packet_bytes(&send_rx);
    assert!(packets.iter().any(|bytes| {
        wow_packet::WorldPacket::from_bytes(bytes).server_opcode() == Some(ServerOpcodes::LogXpGain)
    }));
    let exploration = packets
        .iter()
        .find(|bytes| {
            wow_packet::WorldPacket::from_bytes(bytes).server_opcode()
                == Some(ServerOpcodes::ExplorationExperience)
        })
        .expect("C++ sends SMSG_EXPLORATION_EXPERIENCE after GiveXP");
    let mut pkt = wow_packet::WorldPacket::from_bytes(exploration);
    pkt.skip_opcode();
    assert_eq!(pkt.read_int32().unwrap(), 9_004);
    assert_eq!(pkt.read_int32().unwrap(), 180);
    assert_eq!(pkt.remaining(), 0);
}
#[tokio::test]
async fn check_area_explore_max_level_sends_zero_exploration_xp_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 0xE205);
    session.ensure_login_player_controller_like_cpp(
        player_guid,
        "ExplorerMax".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    );
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 9_005,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: 67,
            exploration_level: 12,
            mount_flags: 0,
            flags: 0,
        },
    ])));
    set_exploration_base_xp_store(
        &mut session,
        Arc::new(ExplorationBaseXpStoreLikeCpp::from_rows_like_cpp([
            wow_data::ExplorationBaseXpRowLikeCpp {
                level: 12,
                base_xp: 120,
            },
        ])),
    );

    assert!(
        session
            .check_area_explore_and_outdoor_represented_like_cpp(9_005)
            .await
    );
    assert_eq!(session.player_xp_like_cpp(), 0);

    let packets = drain_server_packet_bytes(&send_rx);
    assert!(!packets.iter().any(|bytes| {
        wow_packet::WorldPacket::from_bytes(bytes).server_opcode() == Some(ServerOpcodes::LogXpGain)
    }));
    let exploration = packets
        .iter()
        .find(|bytes| {
            wow_packet::WorldPacket::from_bytes(bytes).server_opcode()
                == Some(ServerOpcodes::ExplorationExperience)
        })
        .expect("C++ sends SMSG_EXPLORATION_EXPERIENCE with zero at max level");
    let mut pkt = wow_packet::WorldPacket::from_bytes(exploration);
    pkt.skip_opcode();
    assert_eq!(pkt.read_int32().unwrap(), 9_005);
    assert_eq!(pkt.read_int32().unwrap(), 0);
    assert_eq!(pkt.remaining(), 0);
}
#[tokio::test]
async fn check_area_explore_rejects_missing_and_invalid_area_bits_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    session.set_area_table_store(Arc::new(wow_data::AreaTableStore::from_entries([
        wow_data::AreaTableEntry {
            id: 9_002,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: -1,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
        wow_data::AreaTableEntry {
            id: 9_003,
            continent_id: 571,
            parent_area_id: 0,
            area_bit: (wow_entities::PLAYER_EXPLORED_ZONES_SIZE_LIKE_CPP * 64) as i16,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        },
    ])));

    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(0)
            .await
    );
    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(123_456)
            .await
    );
    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(9_002)
            .await
    );
    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(9_003)
            .await
    );
    assert!(
        rep_explored_zones_db_string(&session)
            .expect("test Player explored-zones owner resolves")
            .split_whitespace()
            .all(|token| token == "0")
    );
    assert!(rep_reveal_world_map_overlay_criteria(&session).is_empty());
    assert!(send_rx.try_recv().is_err());
}
#[tokio::test]
async fn check_area_explore_indoor_outdoor_removal_is_config_gated_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(9_201, test_spell_info_like_cpp(9_201));
    let mut indoor_attributes = [0; 15];
    indoor_attributes[0] = wow_data::spell::attributes::SPELL_ATTR0_ONLY_INDOORS;
    spell_store.insert_spell_misc_attributes_like_cpp(9_201, indoor_attributes);
    session.set_spell_store(Arc::new(spell_store));
    session
        .fixtures
        .auras
        .visible_auras
        .insert(1, test_visible_aura(1, 9_201));
    set_is_outdoors(&mut session, true);

    assert!(
        !session
            .check_area_explore_and_outdoor_represented_like_cpp(0)
            .await
    );
    assert!(
        session.fixtures.auras.visible_auras.contains_key(&1),
        "C++ only calls RemoveAurasWithAttribute when CONFIG_VMAP_INDOOR_CHECK is enabled"
    );
}
