//! Session scenarios exercising the represented pets responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    add_rep_bpet, add_rep_bpet_packet_info, bpet_clear_fanfare, bpet_set_battle_slot,
    bpet_summon_toggle, bpet_update_notify, mutate_canonical_player,
    rep_bpet_active_level_criteria, rep_bpet_cage_items, rep_bpet_data_updates,
    rep_bpet_level_criteria, rep_bpet_query_companion, rep_pet_guid,
    rep_temp_unsummoned_pet_number, set_bpet_xp_game_table, set_rep_bpet_xp_per_level,
    set_rep_pet_stable, temp_pet_resummon_requests,
};

#[tokio::test]
async fn battle_pet_grant_level_caps_at_max_resets_xp_and_sends_update_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x18f);
    install_represented_battle_pet_stat_stores_like_cpp(&mut session);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            creature_id: 22,
            display_id: 33,
            breed: 7,
            level: 23,
            exp: 5,
            flags: 6,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            owner_info: None,
            name: String::new(),
            name_timestamp: 0,
            declined_names: None,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_level_represented(&mut session, pet_guid, 5),
        RepresentedBattlePetGrantLevelOutcomeLikeCpp::Changed
    );

    let pet = battle_pet(&session, pet_guid).expect("leveled pet");
    assert_eq!(pet.level, MAX_BATTLE_PET_LEVEL_LIKE_CPP);
    assert_eq!(pet.exp, 0);
    assert_eq!(pet.health, 1225);
    assert_eq!(pet.max_health, 1225);
    assert_eq!(pet.power, 131);
    assert_eq!(pet.speed, 84);
    assert_eq!(pet.save_info, RepresentedBattlePetSaveInfoLikeCpp::Changed);
    assert_eq!(
        rep_bpet_level_criteria(&session),
        &[
            RepresentedBattlePetLevelCriteriaLikeCpp {
                species: 11,
                level: 24
            },
            RepresentedBattlePetLevelCriteriaLikeCpp {
                species: 11,
                level: 25
            }
        ]
    );

    let packets = drain_server_packet_bytes(&send_rx);
    assert_eq!(packets.len(), 1);
    let mut packet = wow_packet::WorldPacket::from_bytes(&packets[0]);
    assert_eq!(
        packet.read_uint16().expect("opcode"),
        ServerOpcodes::BattlePetUpdates as u16
    );
    assert_eq!(packet.read_uint32().expect("pet count"), 1);
    assert!(!packet.read_bit().expect("pet added"));
    assert_eq!(packet.read_packed_guid().expect("pet guid"), pet_guid);
    assert_eq!(packet.read_uint32().expect("species"), 11);
    assert_eq!(packet.read_uint32().expect("creature"), 22);
    assert_eq!(packet.read_uint32().expect("display"), 33);
    assert_eq!(packet.read_uint16().expect("breed"), 7);
    assert_eq!(packet.read_uint16().expect("level"), 25);
    assert_eq!(packet.read_uint16().expect("exp"), 0);
    assert_eq!(packet.read_uint16().expect("flags"), 6);
    assert_eq!(packet.read_uint32().expect("power"), 131);
    assert_eq!(packet.read_uint32().expect("health"), 1225);
    assert_eq!(packet.read_uint32().expect("max health"), 1225);
    assert_eq!(packet.read_uint32().expect("speed"), 84);
    assert_eq!(packet.read_uint8().expect("quality"), 3);
}
#[tokio::test]
async fn battle_pet_grant_level_does_not_abort_when_calculate_stats_returns_early_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x190);
    install_represented_battle_pet_stat_stores_like_cpp(&mut session);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            breed: 99,
            level: 23,
            exp: 5,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_level_represented(&mut session, pet_guid, 1),
        RepresentedBattlePetGrantLevelOutcomeLikeCpp::Changed
    );

    let pet = battle_pet(&session, pet_guid).expect("leveled pet");
    assert_eq!(pet.level, 24);
    assert_eq!(pet.exp, 5);
    assert_eq!(pet.max_health, 100);
    assert_eq!(pet.power, 10);
    assert_eq!(pet.speed, 20);
    assert_eq!(pet.health, 100);
    assert_eq!(
        rep_bpet_level_criteria(&session),
        &[RepresentedBattlePetLevelCriteriaLikeCpp {
            species: 11,
            level: 24
        }]
    );
    assert_eq!(pet.save_info, RepresentedBattlePetSaveInfoLikeCpp::Changed);
}
#[tokio::test]
async fn battle_pet_grant_experience_applies_cpp_gates_without_side_effects() {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x191);
    let max_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x192);
    let unknown_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x193);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            breed: 7,
            level: 23,
            exp: 5,
            health: 50,
            max_health: 100,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    add_rep_bpet_packet_info(
        &mut session,
        max_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 12,
            breed: 7,
            level: MAX_BATTLE_PET_LEVEL_LIKE_CPP,
            exp: 5,
            health: 50,
            max_health: 100,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );

    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::NoJournalLock
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            unknown_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::UnknownPet
    );
    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            0,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::InvalidXpOrSource
    );
    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::Invalid,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::InvalidXpOrSource
    );
    install_represented_battle_pet_species_flags_like_cpp(
        &mut session,
        11,
        wow_data::BATTLE_PET_SPECIES_FLAG_CANT_BATTLE_LIKE_CPP,
    );
    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::CantBattle
    );
    install_represented_battle_pet_species_flags_like_cpp(&mut session, 11, 0);
    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            max_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::AlreadyMaxLevel
    );
    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            1,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::MissingXpRow
    );

    let pet = battle_pet(&session, pet_guid).expect("unchanged pet");
    assert_eq!(pet.level, 23);
    assert_eq!(pet.exp, 5);
    assert_eq!(pet.health, 50);
    assert_eq!(pet.max_health, 100);
    assert!(rep_bpet_level_criteria(&session).is_empty());
    assert!(rep_bpet_active_level_criteria(&session).is_empty());
    assert!(drain_server_packet_bytes(&send_rx).is_empty());
}
#[tokio::test]
async fn battle_pet_grant_experience_prefers_real_game_table_over_represented_projection_like_cpp()
{
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x197);
    install_represented_battle_pet_stat_stores_like_cpp(&mut session);
    set_rep_bpet_xp_per_level(&mut session, 23, 999);
    set_rep_bpet_xp_per_level(&mut session, 24, 999);

    let mut rows = vec![wow_data::BattlePetXpEntryLikeCpp::default(); 24];
    rows[22] = wow_data::BattlePetXpEntryLikeCpp {
        wins: 2.0,
        xp: 50.0,
    };
    rows[23] = wow_data::BattlePetXpEntryLikeCpp {
        wins: 4.0,
        xp: 25.0,
    };
    set_bpet_xp_game_table(
        &mut session,
        Arc::new(wow_data::BattlePetXpGameTableLikeCpp::from_rows(rows)),
    );

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            breed: 7,
            level: 23,
            exp: 20,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            150,
            RepresentedBattlePetXpSourceLikeCpp::SpellEffect,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::Changed
    );

    let pet = battle_pet(&session, pet_guid).expect("experienced pet");
    assert_eq!(pet.level, 24);
    assert_eq!(pet.exp, 70);
}
#[tokio::test]
async fn battle_pet_grant_experience_pet_battle_applies_multiplier_and_active_criteria_like_cpp() {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x195);
    install_represented_battle_pet_stat_stores_like_cpp(&mut session);
    set_rep_bpet_xp_per_level(&mut session, 23, 100);
    set_rep_bpet_xp_per_level(&mut session, 24, 100);
    set_rep_bpet_xp_per_level(&mut session, 25, 100);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            breed: 7,
            level: 23,
            exp: 0,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            200,
            RepresentedBattlePetXpSourceLikeCpp::PetBattle,
            1.5,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::Changed
    );

    let pet = battle_pet(&session, pet_guid).expect("experienced pet");
    assert_eq!(pet.level, MAX_BATTLE_PET_LEVEL_LIKE_CPP);
    assert_eq!(pet.exp, 0);
    assert_eq!(pet.health, 1225);
    assert_eq!(pet.max_health, 1225);
    assert_eq!(pet.power, 131);
    assert_eq!(pet.speed, 84);
    let expected = [
        RepresentedBattlePetLevelCriteriaLikeCpp {
            species: 11,
            level: 24,
        },
        RepresentedBattlePetLevelCriteriaLikeCpp {
            species: 11,
            level: 25,
        },
    ];
    assert_eq!(rep_bpet_level_criteria(&session), &expected);
    assert_eq!(rep_bpet_active_level_criteria(&session), &expected);
}
#[tokio::test]
async fn battle_pet_grant_experience_missing_later_xp_row_keeps_prior_criteria_but_not_pet_mutation_like_cpp()
 {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x196);
    set_rep_bpet_xp_per_level(&mut session, 23, 100);
    set_rep_bpet_xp_per_level(&mut session, 24, 100);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            breed: 7,
            level: 23,
            exp: 0,
            power: 10,
            health: 50,
            max_health: 100,
            speed: 20,
            quality: 3,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_grant_xp_represented(
            &mut session,
            pet_guid,
            250,
            RepresentedBattlePetXpSourceLikeCpp::PetBattle,
            1.0,
        ),
        RepresentedBattlePetGrantExperienceOutcomeLikeCpp::MissingXpRow
    );

    let pet = battle_pet(&session, pet_guid).expect("unchanged pet");
    assert_eq!(pet.level, 23);
    assert_eq!(pet.exp, 0);
    assert_eq!(pet.health, 50);
    assert_eq!(pet.max_health, 100);
    assert_eq!(
        rep_bpet_level_criteria(&session),
        &[RepresentedBattlePetLevelCriteriaLikeCpp {
            species: 11,
            level: 24
        }]
    );
    assert_eq!(
        rep_bpet_active_level_criteria(&session),
        &[RepresentedBattlePetLevelCriteriaLikeCpp {
            species: 11,
            level: 24
        }]
    );
    assert!(drain_server_packet_bytes(&send_rx).is_empty());
}
#[test]
fn battle_pet_summon_toggles_known_pet_and_ignores_unknown_like_cpp() {
    let (mut session, _, _) = make_session();
    let pet_guid = ObjectGuid::new(0, 0x135);
    let other_guid = ObjectGuid::new(0, 0x136);
    let unknown_guid = ObjectGuid::new(0, 0x137);

    add_rep_bpet(
        &mut session,
        pet_guid,
        0,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );
    add_rep_bpet(
        &mut session,
        other_guid,
        0,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );

    assert!(bpet_summon_toggle(&mut session, pet_guid));
    assert_eq!(
        crate::session::hub_ref(&session).represented_summoned_battle_pet_guid_like_cpp(),
        Some(pet_guid)
    );

    assert!(bpet_summon_toggle(&mut session, other_guid));
    assert_eq!(
        crate::session::hub_ref(&session).represented_summoned_battle_pet_guid_like_cpp(),
        Some(other_guid)
    );

    assert!(bpet_summon_toggle(&mut session, other_guid));
    assert_eq!(
        crate::session::hub_ref(&session).represented_summoned_battle_pet_guid_like_cpp(),
        None
    );

    assert!(!bpet_summon_toggle(&mut session, unknown_guid));
    assert_eq!(
        crate::session::hub_ref(&session).represented_summoned_battle_pet_guid_like_cpp(),
        None
    );
}
#[test]
fn battle_pet_update_notify_requires_known_active_pet_like_cpp() {
    let (mut session, _, _) = make_session();
    let pet_guid = ObjectGuid::new(0, 0x138);
    let other_guid = ObjectGuid::new(0, 0x139);
    let unknown_guid = ObjectGuid::new(0, 0x13a);

    add_rep_bpet(
        &mut session,
        pet_guid,
        0,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );
    add_rep_bpet(
        &mut session,
        other_guid,
        0,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );

    assert!(!bpet_update_notify(&mut session, pet_guid));
    assert_eq!(rep_bpet_data_updates(&session), &[]);

    assert!(bpet_summon_toggle(&mut session, pet_guid));
    assert!(!bpet_update_notify(&mut session, other_guid));
    assert!(!bpet_update_notify(&mut session, unknown_guid));
    assert_eq!(rep_bpet_data_updates(&session), &[]);

    assert!(bpet_update_notify(&mut session, pet_guid));
    assert_eq!(rep_bpet_data_updates(&session), &[pet_guid]);
}
#[test]
fn battle_pet_update_notify_sets_canonical_player_pet_data_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = Arc::new(std::sync::Mutex::new(wow_map::MapManager::new(60_000, 1)));
    let player_guid = ObjectGuid::create_player(1, 42);
    let pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 0x13b);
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
        player_guid,
        "PetOwner".to_string(),
        Position::new(10.0, 20.0, 30.0, 0.0),
        571,
        1,
        1,
        80,
        0,
    ));
    ensure_world_map(&mut session).expect("canonical player map");
    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            creature_id: 22,
            display_id: 33,
            breed: 44,
            level: 17,
            exp: 0,
            flags: 0,
            power: 0,
            health: 0,
            max_health: 0,
            speed: 0,
            quality: 3,
            owner_info: None,
            name: String::new(),
            name_timestamp: 0,
            declined_names: None,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
        },
    );
    assert!(bpet_summon_toggle(&mut session, pet_guid));

    assert!(bpet_update_notify(&mut session, pet_guid));

    let (summoned_guid, quality, level, player_mask, active_mask, unit_mask) =
        mutate_canonical_player(&session, |player| {
            (
                player.active_data().summoned_battle_pet_guid,
                player.data().current_battle_pet_breed_quality,
                player.unit().data().wild_battle_pet_level,
                player.player_data_changes_mask().clone(),
                player.active_player_data_changes_mask().clone(),
                player.unit().unit_data_changes_mask().clone(),
            )
        })
        .expect("canonical player");
    assert_eq!(summoned_guid, pet_guid);
    assert_eq!(quality, 3);
    assert_eq!(level, 17);
    assert!(player_mask.is_set(wow_entities::PLAYER_DATA_CURRENT_BATTLE_PET_BREED_QUALITY_BIT));
    assert!(active_mask.is_set(wow_entities::ACTIVE_PLAYER_DATA_SUMMONED_BATTLE_PET_GUID_BIT));
    assert!(unit_mask.is_set(wow_entities::UNIT_DATA_WILD_BATTLE_PET_LEVEL_BIT));
}
#[test]
fn battle_pet_query_companion_reads_canonical_map_unitdata_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let unit_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 777, 42);
    let owner_guid = ObjectGuid::create_player(1, 42);
    let battle_pet_guid = ObjectGuid::create_global(HighGuid::BattlePet, 0, 43);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_creature_indexed_on_map_with_level(
        &canonical,
        unit_guid,
        777,
        Position::default(),
        571,
        0,
        1,
    );
    {
        let mut manager = canonical.lock().unwrap();
        let creature = manager
            .find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(unit_guid)
            .unwrap();
        creature.set_summon_like_cpp(true);
        creature
            .unit_mut()
            .subsystems_mut()
            .control
            .set_owner_guid(Some(owner_guid));
        creature
            .unit_mut()
            .set_battle_pet_companion_guid_like_cpp(Some(battle_pet_guid));
        creature
            .unit_mut()
            .set_battle_pet_companion_name_timestamp_like_cpp(1234);
    }

    assert_eq!(
        rep_bpet_query_companion(&session, unit_guid),
        Some(RepresentedBattlePetQueryCompanionLikeCpp {
            creature_id: 777,
            name_timestamp: 1234,
            is_summon: true,
            owner_is_player: true,
            battle_pet_companion_guid: Some(battle_pet_guid),
        })
    );
}

#[test]
fn resummon_pet_temporary_unsummoned_failed_load_clears_number_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 8_422);
    let position = Position::new(17.0, 27.0, 37.0, 1.2);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "TemporaryPetMissingStable".to_string(),
        position,
        571,
        1,
        3,
        80,
        0,
    ));
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 0);
    session
        .fixtures
        .pets
        .represented_temporary_unsummoned_pet_number_like_cpp = 42;
    set_rep_pet_stable(
        &mut session,
        represented_hunter_pet_stable_like_cpp(99, 500),
    );

    wow_world_lifecycle::resummon_pet_temporary_unsummoned_like_cpp(&mut session);

    assert_eq!(temp_pet_resummon_requests(&session), 1);
    assert_eq!(
        rep_temp_unsummoned_pet_number(&session),
        0,
        "C++ clears m_temporaryUnsummonedPetNumber after a failed LoadPetFromDB attempt"
    );
    assert_eq!(rep_pet_guid(&session), None);
}
#[test]
fn resummon_pet_temporary_unsummoned_skips_when_pet_already_active_like_cpp() {
    let (mut session, _, _send_rx) = make_session();
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 571, 0, 500, 8421);
    session
        .fixtures
        .pets
        .represented_temporary_unsummoned_pet_number_like_cpp = 42;
    session.set_represented_pet_mode_state_like_cpp(
        Some(pet_guid),
        wow_packet::packets::pet::REACT_DEFENSIVE_LIKE_CPP,
        wow_packet::packets::pet::COMMAND_FOLLOW_LIKE_CPP,
    );

    wow_world_lifecycle::resummon_pet_temporary_unsummoned_like_cpp(&mut session);

    assert_eq!(temp_pet_resummon_requests(&session), 1);
    assert_eq!(rep_temp_unsummoned_pet_number(&session), 42);
    assert_eq!(rep_pet_guid(&session), Some(pet_guid));
}
#[test]
fn battle_pet_clear_fanfare_clears_known_pet_only_like_cpp() {
    let (mut session, _, _) = make_session();
    let pet_guid = ObjectGuid::new(0, 0x123);
    let new_pet_guid = ObjectGuid::new(0, 0x124);
    let unknown_guid = ObjectGuid::new(0, 0x125);

    add_rep_bpet(
        &mut session,
        pet_guid,
        BATTLE_PET_FLAG_FANFARE_NEEDED_LIKE_CPP | 0x10,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
    );
    add_rep_bpet(
        &mut session,
        new_pet_guid,
        BATTLE_PET_FLAG_FANFARE_NEEDED_LIKE_CPP,
        RepresentedBattlePetSaveInfoLikeCpp::New,
    );

    assert!(bpet_clear_fanfare(&mut session, pet_guid));
    assert!(bpet_clear_fanfare(&mut session, new_pet_guid));
    assert!(!bpet_clear_fanfare(&mut session, unknown_guid));

    assert_eq!(
        battle_pet(&session, pet_guid),
        Some(RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
            0x10,
            RepresentedBattlePetSaveInfoLikeCpp::Changed,
        ))
    );
    assert_eq!(
        battle_pet(&session, new_pet_guid),
        Some(RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
            0,
            RepresentedBattlePetSaveInfoLikeCpp::New,
        ))
    );
}
#[tokio::test]
async fn battle_pet_cage_battle_pet_applies_cpp_gates_without_side_effects() {
    let (mut session, _, send_rx) = make_session();
    let pet_guid = ObjectGuid::new(0, 0x180);
    let slotted_guid = ObjectGuid::new(0, 0x181);
    let damaged_guid = ObjectGuid::new(0, 0x182);
    let unknown_guid = ObjectGuid::new(0, 0x183);

    add_rep_bpet_packet_info(
        &mut session,
        pet_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 11,
            creature_id: 22,
            display_id: 33,
            breed: 44,
            level: 17,
            exp: 0,
            flags: 0,
            power: 0,
            health: 100,
            max_health: 100,
            speed: 0,
            quality: 3,
            owner_info: None,
            name: String::new(),
            name_timestamp: 0,
            declined_names: None,
            save_info: RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
        },
    );
    add_rep_bpet_packet_info(
        &mut session,
        slotted_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 12,
            health: 100,
            max_health: 100,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    add_rep_bpet_packet_info(
        &mut session,
        damaged_guid,
        RepresentedBattlePetDataLikeCpp {
            species: 13,
            health: 99,
            max_health: 100,
            ..RepresentedBattlePetDataLikeCpp::minimal_like_cpp(
                0,
                RepresentedBattlePetSaveInfoLikeCpp::Unchanged,
            )
        },
    );
    assert!(bpet_set_battle_slot(&mut session, slotted_guid, 1));

    assert_eq!(
        bp_cage_represented(&mut session, pet_guid, true, true),
        RepresentedBattlePetCageOutcomeLikeCpp::NoJournalLock
    );
    session.send_battle_pet_journal_lock_status_like_cpp().await;
    let _ = drain_server_packet_bytes(&send_rx);

    assert_eq!(
        bp_cage_represented(&mut session, unknown_guid, true, true),
        RepresentedBattlePetCageOutcomeLikeCpp::UnknownPet
    );
    install_represented_battle_pet_species_flags_like_cpp(
        &mut session,
        11,
        wow_data::BATTLE_PET_SPECIES_FLAG_NOT_TRADABLE_LIKE_CPP,
    );
    assert_eq!(
        bp_cage_represented(&mut session, pet_guid, true, true),
        RepresentedBattlePetCageOutcomeLikeCpp::NotTradable
    );
    install_represented_battle_pet_species_flags_like_cpp(&mut session, 11, 0);
    assert_eq!(
        bp_cage_represented(&mut session, slotted_guid, true, true),
        RepresentedBattlePetCageOutcomeLikeCpp::InBattleSlot
    );
    assert_eq!(
        bp_cage_represented(&mut session, damaged_guid, true, true),
        RepresentedBattlePetCageOutcomeLikeCpp::Damaged
    );
    assert_eq!(
        bp_cage_represented(&mut session, pet_guid, false, true),
        RepresentedBattlePetCageOutcomeLikeCpp::InventoryUnavailable
    );
    assert_eq!(
        bp_cage_represented(&mut session, pet_guid, true, false),
        RepresentedBattlePetCageOutcomeLikeCpp::StoreFailed
    );

    assert!(rep_bpet_cage_items(&session).is_empty());
    assert_eq!(
        battle_pet(&session, pet_guid)
            .expect("pet still present")
            .save_info,
        RepresentedBattlePetSaveInfoLikeCpp::Unchanged
    );
    assert!(drain_server_packet_bytes(&send_rx).is_empty());
}
