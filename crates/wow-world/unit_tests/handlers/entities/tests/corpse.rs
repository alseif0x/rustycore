// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! corpse capability handler tests.

use super::*;
use crate::handlers::test_support::session_shim_helpers_12 as s12;
use crate::session::WorldSession;

#[path = "corpse/birth_visibility.rs"]
mod birth_visibility;
#[path = "corpse/bones_birth.rs"]
mod bones_birth;
mod death_timer_driver;
#[path = "corpse/live_pet.rs"]
mod live_pet;
#[path = "corpse/logout_release.rs"]
mod logout_release;
#[path = "corpse/native_death.rs"]
mod native_death;
mod reclaim_packet;
#[path = "corpse/recovery_fences.rs"]
mod recovery_fences;
mod release;
mod resurrection_response;
#[path = "corpse/selected_recovery.rs"]
mod selected_recovery;

fn keep_driver_input_open(session: &mut WorldSession) -> flume::Sender<wow_packet::WorldPacket> {
    let (packet_tx, packet_rx) = flume::bounded(8);
    set_session_packet_rx(session, packet_rx);
    packet_tx
}

async fn handle_resurrect_response(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    let creature_spawns = creature_spawn_catalogs(&session);
    wow_world_entities::handle_resurrect_response(
        session,
        wow_world_entities::ResurrectionOperationCatalogs {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: None,
        },
        pkt,
    )
    .await;
}

async fn continue_resurrection_after_valid_teleport(session: &mut WorldSession) -> bool {
    let generators = s12::id_gens(&session);
    let creature_spawns = creature_spawn_catalogs(&session);
    assert!(wow_world_entities::mark_player_resurrection_teleport_completed(session));
    wow_world_entities::continue_player_resurrection_after_teleport(
        session,
        wow_world_entities::ResurrectionOperationCatalogs {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: None,
        },
    )
    .await
}

/// CMSG_REPOP_REQUEST with the test session's catalogs (#43).
/// CMSG_RECLAIM_CORPSE with the test session's catalogs (#43 slice 2).
async fn handle_reclaim_corpse(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    let creature_spawns = creature_spawn_catalogs(&session);
    let graveyards = wow_data::GraveyardStore::default();
    wow_world_entities::handle_reclaim_corpse(
        session,
        wow_world_entities::CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: &graveyards,
        },
        pkt,
    )
    .await;
}

pub(super) async fn handle_repop_request(session: &mut WorldSession, pkt: WorldPacket) {
    let generators = s12::id_gens(&session);
    let creature_spawns = creature_spawn_catalogs(&session);
    let graveyards = wow_data::GraveyardStore::default();
    wow_world_entities::handle_repop_request(
        session,
        wow_world_entities::CorpseLifecycleCatalogsLikeCpp {
            item_guid_generator: generators.item.as_ref(),
            creature_spawns: &creature_spawns,
            graveyards: &graveyards,
        },
        pkt,
    )
    .await;
}

#[tokio::test]
async fn request_cemetery_list_without_links_sends_no_response_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(1234, 5678);
    session.set_graveyard_store(Arc::new(GraveyardStore::default()));

    s12::handle_request_cemetery_list(&mut session, request_cemetery_list_packet(None)).await;

    assert!(
        send_rx.try_recv().is_err(),
        "C++ returns without SMSG_REQUEST_CEMETERY_LIST_RESPONSE when no graveyards match"
    );
}

#[tokio::test]
async fn request_cemetery_list_ignores_payload_and_sends_zone_ids_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(4321, 8765);
    let (graveyards, condition_store) = graveyard_store_with_links(4321, [11, 12], []);
    session.set_graveyard_store(graveyards);
    session.set_condition_store(condition_store);

    s12::handle_request_cemetery_list(&mut session, request_cemetery_list_packet(Some(1))).await;

    let (is_gossip_triggered, cemetery_ids) =
        read_cemetery_list_response(&send_rx.try_recv().unwrap());
    assert!(
        !is_gossip_triggered,
        "C++ request has no gossip bool payload; response always sets false here"
    );
    assert_eq!(cemetery_ids, vec![11, 12]);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn request_cemetery_list_filters_conditions_and_caps_at_sixteen_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_player_guid(Some(ObjectGuid::create_player(1, 42)));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    crate::session::hub_mut(&mut session).set_player_zone_area_like_cpp(2222, 3333);
    let conditions = [
        graveyard_team_condition(2222, 100, wow_data::TEAM_HORDE_LIKE_CPP),
        graveyard_team_condition(2222, 101, wow_data::TEAM_ALLIANCE_LIKE_CPP),
    ];
    let (graveyards, condition_store) = graveyard_store_with_links(2222, 100..120, conditions);
    session.set_graveyard_store(graveyards);
    session.set_condition_store(condition_store);

    s12::handle_request_cemetery_list(&mut session, request_cemetery_list_packet(None)).await;

    let (_, cemetery_ids) = read_cemetery_list_response(&send_rx.try_recv().unwrap());
    assert_eq!(
        cemetery_ids,
        (101..117).collect::<Vec<_>>(),
        "C++ skips failed condition rows and continues until 16 accepted IDs"
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn repop_request_dead_non_ghost_sets_ghost_and_repop_count_like_cpp() {
    let (mut session, _send_rx, realm_rx, _player_guid, _port) =
        dead_player_session_with_graveyard_like_cpp(42);

    handle_repop_request(&mut session, repop_request_packet(true)).await;

    assert!(!player_is_alive(&session));
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        1
    );
    // SMSG_PRE_RESSURECT is the first realm-connection packet of BuildPlayerRepop.
    assert_eq!(
        sent_opcodes(&realm_rx).first().copied(),
        Some(ServerOpcodes::PreRessurect as u16)
    );
}

#[tokio::test]
async fn repop_request_alive_or_already_ghost_returns_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager_for_misc_test();
    let player_guid = ObjectGuid::create_player(1, 43);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map_for_misc_test(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );

    wow_world_entities::set_player_alive_like_cpp(&mut session, true);
    handle_repop_request(&mut session, repop_request_packet(false)).await;
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        0
    );
    assert!(!crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());

    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    wow_world_entities::set_player_ghost_flag_like_cpp(&mut session, true);
    handle_repop_request(&mut session, repop_request_packet(false)).await;
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        0
    );
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
}

#[tokio::test]
async fn client_port_graveyard_dead_ghost_repops_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager_for_misc_test();
    let player_guid = ObjectGuid::create_player(1, 4301);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map_for_misc_test(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );
    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    wow_world_entities::set_player_ghost_flag_like_cpp(&mut session, true);

    let handled = try_port_graveyard(&mut session, port_graveyard_packet()).await;

    assert!(handled);
    assert!(!player_is_alive(&session));
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        1
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn client_port_graveyard_alive_or_not_ghost_returns_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager_for_misc_test();
    let player_guid = ObjectGuid::create_player(1, 4302);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map_for_misc_test(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );

    wow_world_entities::set_player_alive_like_cpp(&mut session, true);
    assert!(try_port_graveyard(&mut session, port_graveyard_packet()).await);
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        0
    );
    assert!(player_is_alive(&session));

    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    wow_world_entities::set_player_ghost_flag_like_cpp(&mut session, false);
    assert!(try_port_graveyard(&mut session, port_graveyard_packet()).await);
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        0
    );
    assert!(!crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());

    let mut non_empty = WorldPacket::new_empty();
    non_empty.write_uint8(1);
    non_empty.reset_read();
    assert!(!try_port_graveyard(&mut session, non_empty).await);
}

#[tokio::test]
async fn reclaim_corpse_without_corpse_returns_like_cpp() {
    let (mut session, send_rx) = make_session();
    let canonical = shared_canonical_map_manager_for_misc_test();
    let player_guid = ObjectGuid::create_player(1, 44);
    let corpse_guid = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 571, 0, 0, 99);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map_for_misc_test(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );
    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    wow_world_entities::set_player_ghost_flag_like_cpp(&mut session, true);
    let _ = crate::session::hub_mut(&mut session).sync_canonical_player_health_like_cpp(0, 100);

    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;

    // C++ `HandleReclaimCorpse` returns when `GetCorpse()` is null.
    assert!(!player_is_alive(&session));
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn reclaim_corpse_alive_or_not_ghost_returns_like_cpp() {
    let (mut session, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager_for_misc_test();
    let player_guid = ObjectGuid::create_player(1, 45);
    let corpse_guid = ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, 571, 0, 0, 100);
    session.set_player_guid(Some(player_guid));
    set_loaded_identity(&mut session, 571, 1, 1, 80, 0);
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map_for_misc_test(
        &canonical,
        player_guid,
        Position::new(1.0, 2.0, 3.0, 0.0),
        571,
        0,
    );

    wow_world_entities::set_player_alive_like_cpp(&mut session, true);
    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;
    assert!(player_is_alive(&session));
    assert!(!crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());

    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;
    assert!(!player_is_alive(&session));
    assert!(!crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
}

#[tokio::test]
async fn instance_lock_response_decline_repops_and_clears_pending_bind_like_cpp() {
    let (mut session, _send_rx) = make_session();
    install_pending_bind_instance_context_like_cpp(
        &mut session,
        ObjectGuid::create_player(1, 42),
        0,
        77,
        4,
        10,
    );
    assert!(set_canonical_player_pending_bind_for_test_like_cpp(
        &session,
        crate::session::RepresentedPendingBind {
            map_id: 0,
            instance_id: 77,
            completed_mask: 0xA5,
            time_until_lock_ms: 60_000,
        },
    ));

    instance_lock_response(&mut session, WorldPacket::from_bytes(&[0x00])).await;

    assert!(canonical_player_pending_bind_for_test_like_cpp(&session).is_none());
    assert!(
        session
            .instances
            .represented_confirmed_pending_binds_for_test_like_cpp()
            .is_empty()
    );
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        1
    );
}

fn sent_opcodes(send_rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    std::iter::from_fn(|| send_rx.try_recv().ok())
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect()
}

#[test]
fn water_walking_publication_is_idempotent_and_uses_the_unit_counter() {
    let (mut session, send_rx) = make_session();
    let player_guid = ObjectGuid::create_player(1, 4_306);
    session.set_player_guid(Some(player_guid));
    crate::canonical_player_access::install_canonical_player_owner_for_test(&mut session, 571, 0);

    for expected in 0..3 {
        assert_eq!(
            crate::session::hub_mut(&mut session).next_movement_counter_like_cpp(),
            Some(expected)
        );
    }
    assert!(crate::session::hub_mut(&mut session).set_player_water_walking(true));
    let water_walk = send_rx.try_recv().expect("water-walk status packet");
    assert_eq!(
        u16::from_le_bytes([water_walk[0], water_walk[1]]),
        ServerOpcodes::MoveSetWaterWalk as u16
    );
    assert_eq!(&water_walk[water_walk.len() - 4..], &3u32.to_le_bytes());
    assert!(
        crate::session::hub_ref(&session)
            .player_movement_flags_like_cpp()
            .contains(wow_constants::MovementFlag::WATER_WALK)
    );

    assert!(!crate::session::hub_mut(&mut session).set_player_water_walking(true));
    assert_eq!(
        crate::session::hub_ref(&session).movement_counter_like_cpp(),
        Some(4),
        "an idempotent call does not consume a movement sequence"
    );
    assert!(send_rx.try_recv().is_err());

    assert!(crate::session::hub_mut(&mut session).set_player_water_walking(false));
    let land_walk = send_rx.try_recv().expect("land-walk status packet");
    assert_eq!(
        u16::from_le_bytes([land_walk[0], land_walk[1]]),
        ServerOpcodes::MoveSetLandWalk as u16
    );
    assert_eq!(&land_walk[land_walk.len() - 4..], &4u32.to_le_bytes());
    assert!(
        !crate::session::hub_ref(&session)
            .player_movement_flags_like_cpp()
            .contains(wow_constants::MovementFlag::WATER_WALK)
    );
    assert_eq!(
        crate::session::hub_ref(&session).movement_counter_like_cpp(),
        Some(5)
    );
}

pub(super) struct RecordingCorpsePortLikeCpp {
    saves: std::sync::Mutex<Vec<wow_persistence::CorpseSaveRequestLikeCpp>>,
    deletes: std::sync::Mutex<Vec<u64>>,
    fail_next_save: std::sync::atomic::AtomicBool,
    fail_next_delete: std::sync::atomic::AtomicBool,
    delete_pending: std::sync::atomic::AtomicBool,
    delete_started: tokio::sync::Notify,
    delete_release: tokio::sync::Semaphore,
}

impl Default for RecordingCorpsePortLikeCpp {
    fn default() -> Self {
        Self {
            saves: std::sync::Mutex::new(Vec::new()),
            deletes: std::sync::Mutex::new(Vec::new()),
            fail_next_save: std::sync::atomic::AtomicBool::new(false),
            fail_next_delete: std::sync::atomic::AtomicBool::new(false),
            delete_pending: std::sync::atomic::AtomicBool::new(false),
            delete_started: tokio::sync::Notify::new(),
            delete_release: tokio::sync::Semaphore::new(0),
        }
    }
}

impl RecordingCorpsePortLikeCpp {
    pub(super) fn delete_requests(&self) -> Vec<u64> {
        self.deletes.lock().unwrap().clone()
    }

    pub(super) fn fail_next_delete(&self) {
        self.fail_next_delete
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) fn fail_next_save(&self) {
        self.fail_next_save
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) fn hold_delete(&self) {
        self.delete_pending
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(super) async fn wait_for_delete(&self) {
        self.delete_started.notified().await;
    }

    pub(super) fn release_delete(&self) {
        self.delete_pending
            .store(false, std::sync::atomic::Ordering::SeqCst);
        self.delete_release.add_permits(1);
    }
}

impl wow_persistence::MapCorpsePersistencePortLikeCpp for RecordingCorpsePortLikeCpp {
    fn load_map_corpses_like_cpp<'a>(
        &'a self,
        _request: wow_persistence::MapCorpseLoadRequestLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<'a, wow_persistence::MapCorpseLoadOutcomeLikeCpp>
    {
        Box::pin(async {
            wow_persistence::MapCorpseLoadOutcomeLikeCpp::Failed {
                reason: "not used".into(),
            }
        })
    }

    fn save_corpse_like_cpp<'a>(
        &'a self,
        request: wow_persistence::CorpseSaveRequestLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp,
    > {
        self.saves.lock().unwrap().push(request);
        let fail = self
            .fail_next_save
            .swap(false, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if fail {
                wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp::Failed {
                    reason: "controlled unconfirmed corpse save".into(),
                }
            } else {
                wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp::Committed
            }
        })
    }

    fn delete_corpse_like_cpp<'a>(
        &'a self,
        owner_guid: u64,
    ) -> wow_persistence::PersistenceFutureLikeCpp<
        'a,
        wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp,
    > {
        self.deletes.lock().unwrap().push(owner_guid);
        let fail = self
            .fail_next_delete
            .swap(false, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move {
            if self
                .delete_pending
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                self.delete_started.notify_one();
                self.delete_release
                    .acquire()
                    .await
                    .expect("the controlled corpse-delete gate remains open")
                    .forget();
            }
            if fail {
                wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp::Failed {
                    reason: "controlled unconfirmed corpse delete".into(),
                }
            } else {
                wow_persistence::CorpsePersistenceMutationOutcomeLikeCpp::Committed
            }
        })
    }
}

pub(super) fn human_race_entry_with_faction(
    faction_id: i16,
) -> wow_data::character_progression::ChrRacesEntry {
    wow_data::character_progression::ChrRacesEntry {
        id: 1,
        client_prefix: String::new(),
        client_file_string: String::new(),
        name: String::new(),
        flags: 0,
        male_display_id: 0,
        female_display_id: 0,
        high_res_male_display_id: 0,
        high_res_female_display_id: 0,
        res_sickness_spell_id: 15007,
        splash_sound_id: 0,
        create_screen_file_data_id: 0,
        select_screen_file_data_id: 0,
        low_res_screen_file_data_id: 0,
        altered_form_start_visual_kit_id: [0; 3],
        altered_form_finish_visual_kit_id: [0; 3],
        heritage_armor_achievement_id: 0,
        starting_level: 1,
        ui_display_order: 0,
        playable_race_bit: 0,
        female_skeleton_file_data_id: 0,
        male_skeleton_file_data_id: 0,
        helmet_anim_scaling_race_id: 0,
        transmogrify_disabled_slot_mask: 0,
        faction_id,
        cinematic_sequence_id: 0,
        base_language: 0,
        creature_type: 0,
        alliance: 0,
        race_related: 0,
        unaltered_visual_race_id: 0,
        default_class_id: 0,
        neutral_race_id: 0,
    }
}

/// A dead (not yet released) human on map 571 with the Alliance default
/// graveyard (WorldSafeLocs 4) on the same map.
pub(super) fn dead_player_session_with_graveyard_like_cpp(
    guid_counter: i64,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
    Arc<RecordingCorpsePortLikeCpp>,
) {
    dead_player_session_on_map_like_cpp(
        guid_counter,
        crate::teleport_test_fixtures::world_maps([571]),
    )
}

pub(super) fn dead_player_session_on_map_like_cpp(
    guid_counter: i64,
    maps: Arc<wow_data::MapStore>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
    Arc<RecordingCorpsePortLikeCpp>,
) {
    let (session, send_rx, realm_rx, player_guid, port) =
        dead_player_session_on_map_with_optional_port(guid_counter, maps, true, 64);
    (
        session,
        send_rx,
        realm_rx,
        player_guid,
        port.expect("fixture requested corpse persistence"),
    )
}

fn dead_player_session_without_corpse_port(
    guid_counter: i64,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let (session, send_rx, realm_rx, player_guid, _) =
        dead_player_session_on_map_with_optional_port(
            guid_counter,
            crate::teleport_test_fixtures::world_maps([571]),
            false,
            16,
        );
    (session, send_rx, realm_rx, player_guid)
}

/// Supplies the selected DB2 rows required by the production release casts.
pub(super) fn install_release_cast_spell_fixture(session: &mut WorldSession) {
    let spells = crate::selected_spell_fixtures::canonical_spell_store([(8326, 0), (20584, 0)]);
    let mut misc_rows = Vec::new();
    let mut effect_rows = Vec::new();
    for (spell_id, aura_types, base_points, misc_value, attributes_1) in [
        (
            wow_world_entities::SPELL_GHOST_LIKE_CPP,
            [
                wow_data::spell::aura_types::SPELL_AURA_GHOST,
                wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SPEED,
                wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED,
            ],
            [-20, 49, 49],
            [0, 0, 0],
            0x0000_0400,
        ),
        (
            wow_world_entities::SPELL_WISP_SPIRIT_AURA_LIKE_CPP,
            [
                wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SPEED,
                wow_data::spell::aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED,
                wow_data::spell::aura_types::SPELL_AURA_TRANSFORM,
            ],
            [74, 74, -1],
            [0, 0, 12_861],
            0x1000_0400,
        ),
    ] {
        effect_rows.extend(
            aura_types
                .into_iter()
                .zip(base_points)
                .zip(misc_value)
                .enumerate()
                .map(
                    |(effect_index, ((effect_aura, effect_base_points), effect_misc_value_1))| {
                        wow_data::SpellEffectDb2Entry {
                            id: spell_id as u32 * 10 + effect_index as u32,
                            difficulty_id: 0,
                            effect_index: effect_index as i32,
                            effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                            effect_amplitude: 0.0,
                            effect_attributes: 0,
                            effect_aura: i16::try_from(effect_aura)
                                .expect("release aura type fits i16"),
                            effect_aura_period: 0,
                            effect_base_points,
                            effect_bonus_coefficient: 0.0,
                            effect_chain_amplitude: 0.0,
                            effect_chain_targets: 0,
                            effect_die_sides: 1,
                            effect_item_type: 0,
                            effect_mechanic: 0,
                            effect_points_per_resource: 0.0,
                            effect_pos_facing: 0.0,
                            effect_real_points_per_level: 0.0,
                            effect_trigger_spell: 0,
                            bonus_coefficient_from_ap: 0.0,
                            pvp_multiplier: 0.0,
                            coefficient: 0.0,
                            variance: 0.0,
                            resource_coefficient: 0.0,
                            group_size_base_points_coefficient: 0.0,
                            effect_misc_value: [effect_misc_value_1, 0],
                            effect_radius_index: [0; 2],
                            effect_spell_class_mask: [0; 4],
                            implicit_target: [0; 2],
                            spell_id: spell_id as u32,
                        }
                    },
                ),
        );
        let mut attributes = [0; 15];
        attributes[0] = 0x2D80_0100;
        attributes[1] = attributes_1;
        attributes[3] = 0x0010_0000;
        misc_rows.push(wow_data::SpellMiscEntry {
            id: spell_id as u32,
            spell_id: spell_id as u32,
            attributes: attributes.map(|value| value as i32),
            duration_index: 21,
            ..Default::default()
        });
    }
    let misc = wow_data::SpellMiscStore::from_entries(misc_rows.clone());
    let spells = spells.hydrate_effective_core_db2_like_cpp(
        wow_data::EffectiveCoreSpellDb2StoresLikeCpp::new(
            wow_data::SpellCategoriesStore::from_entries([]),
            wow_data::SpellMiscStore::from_entries(misc_rows),
            wow_data::SpellEffectDb2Store::from_entries(effect_rows),
            wow_data::SpellShapeshiftStore::from_entries([]),
            wow_data::SpellInterruptsStore::from_entries([]),
            wow_data::SpellCastTimesStore::from_entries([]),
            wow_data::SpellCooldownsStore::from_entries([]),
            wow_data::SpellCastingRequirementsStore::from_entries([]),
            wow_data::SpellPowerStore::from_entries([]),
            wow_data::SpellPowerDifficultyStore::from_entries([]),
        ),
    );
    session.set_spell_store(Arc::new(spells));
    session.set_spell_misc_store(Arc::new(misc));
    session
        .set_spell_aura_options_store(Arc::new(wow_data::SpellAuraOptionsStore::from_entries([])));
    session.set_spell_proc_store(Arc::new(wow_data::SpellProcStoreLikeCpp::default()));
    session.set_spell_class_options_store(Arc::new(
        wow_data::SpellClassOptionsStore::from_entries([]),
    ));
    session.set_spell_label_store(Arc::new(wow_data::SpellLabelStore::from_entries([])));
    session.set_spell_duration_store(Arc::new(wow_data::SpellDurationStore::from_entries([
        wow_data::SpellDurationEntry {
            id: 21,
            duration: -1,
            duration_per_level: 0,
            max_duration: -1,
        },
    ])));
    session.set_creature_template_lifecycle_store_like_cpp(Arc::new(
        wow_data::CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            wow_data::CreatureTemplateLifecycleRecordLikeCpp {
                entry: 12_861,
                name: "Wisp Spirit".into(),
                scale: 1.0,
                models: vec![wow_data::CreatureTemplateLifecycleModelLikeCpp {
                    creature_display_id: 1_825,
                    display_scale: 1.0,
                    probability: 1.0,
                }],
                ..Default::default()
            },
        ]),
    ));
    session.set_creature_model_info_store(Arc::new(
        wow_data::CreatureModelInfoStoreLikeCpp::from_entries([
            wow_data::CreatureModelInfoLikeCpp {
                display_id: 1_825,
                bounding_radius: 0.5,
                combat_reach: 1.5,
                display_id_other_gender: 0,
                is_trigger: false,
            },
        ]),
    ));
    session.set_creature_aggro_config_like_cpp(crate::session::CreatureAggroConfigLikeCpp {
        spell_x_spell_visual_store: Some(Arc::new(wow_data::SpellXSpellVisualStore::from_entries(
            [wow_data::SpellXSpellVisualEntry {
                id: 241_720,
                difficulty_id: 0,
                spell_visual_id: 886,
                probability: 1.0,
                flags: 0,
                priority: 0,
                spell_icon_file_id: 0,
                active_icon_file_id: 0,
                viewer_unit_condition_id: 0,
                viewer_player_condition_id: 0,
                caster_unit_condition_id: 0,
                caster_player_condition_id: 0,
                spell_id: wow_world_entities::SPELL_GHOST_LIKE_CPP as u32,
            }],
        ))),
        ..Default::default()
    });
    crate::session::install_condition_presence_catalog(
        session,
        Arc::new(wow_data::ConditionPresenceCatalog::from_effective_ids(
            [],
            [],
        )),
    );
    crate::session::install_serverside_spell_catalog(
        session,
        Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
    );
}

fn dead_player_session_on_map_with_optional_port(
    guid_counter: i64,
    maps: Arc<wow_data::MapStore>,
    install_port: bool,
    send_capacity: usize,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
    Option<Arc<RecordingCorpsePortLikeCpp>>,
) {
    let (_packet_tx, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::bounded(send_capacity);
    let mut session = WorldSession::new(
        1,
        "TestAccount".into(),
        0,
        2,
        9,
        54261,
        vec![0; 40],
        "enUS".into(),
        packet_rx,
        send_tx,
        crate::session::registry::build_dispatch_table(),
    );
    let (realm_tx, realm_rx) = flume::bounded(64);
    install_session_realm_send_channel(&mut session, realm_tx);
    let map_id = maps.entries().next().expect("one map").id;
    session.set_map_store(Arc::clone(&maps));
    let player_guid = ObjectGuid::create_player(1, guid_counter);
    session.set_player_guid(Some(player_guid));
    crate::canonical_player_access::install_canonical_player_owner_for_test(
        &mut session,
        map_id,
        0,
    );
    {
        // AddToMap's notifier visits native cells, including the corpse owner.
        let handle = session.core.player_handle_like_cpp.unwrap();
        let mut manager = session
            .core
            .canonical_map_manager
            .as_ref()
            .unwrap()
            .lock()
            .unwrap();
        manager.detach_player_like_cpp(handle).unwrap();
        manager
            .attach_player_like_cpp(
                handle,
                wow_map::MapKey::new(map_id, 0),
                Position::new(1.0, 2.0, 3.0, 0.0),
            )
            .unwrap();
    }
    crate::player_inventory_test_fixture::complete_known_empty_player_inventory_like_cpp(
        &mut session,
    );
    assert_eq!(
        wow_world_spell::load_represented_character_auras_like_cpp(&mut session, [], [], 0,),
        0,
        "the release fixture starts from known empty persisted Aura rows"
    );
    assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));
    session.set_item_effect_store(std::sync::Arc::new(
        wow_data::ItemEffectStore::from_entries([]),
    ));
    crate::player_inventory_test_fixture::complete_known_empty_player_currencies_like_cpp(
        &mut session,
    );
    install_release_cast_spell_fixture(&mut session);
    set_loaded_identity(&mut session, map_id as u16, 1, 1, 80, 0);
    set_player_pos(&mut session, Position::new(1.0, 2.0, 3.0, 0.0));
    set_session_player_health(&mut session, 0, 1_000);
    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    session.set_chr_races_store(Arc::new(
        wow_data::character_progression::ChrRacesStore::from_entries([
            human_race_entry_with_faction(1),
        ]),
    ));
    let (safe_locs, _) = wow_data::WorldSafeLocStore::from_rows_like_cpp(
        [wow_data::WorldSafeLocRow {
            id: wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP,
            map_id,
            x: 50.0,
            y: 60.0,
            z: 70.0,
            facing_degrees: 0.0,
        }],
        &maps,
    );
    session.set_world_safe_loc_store_like_cpp(Arc::new(safe_locs));
    let port = install_port.then(|| Arc::new(RecordingCorpsePortLikeCpp::default()));
    if let Some(port) = &port {
        set_map_corpse_port(&mut session, port.clone());
    }
    while send_rx.try_recv().is_ok() {}
    while realm_rx.try_recv().is_ok() {}
    (session, send_rx, realm_rx, player_guid, port)
}

pub(super) fn current_corpse_guid_like_cpp(
    session: &WorldSession,
    owner: ObjectGuid,
) -> Option<ObjectGuid> {
    let manager = crate::session::hub_ref(session)
        .core
        .canonical_map_manager
        .clone()?;
    let manager = manager.lock().unwrap();
    manager
        .find_map(571, 0)?
        .map()
        .corpse_guid_by_player_like_cpp(owner)
}

#[path = "corpse/reclaim_and_release.rs"]
mod reclaim_and_release;
pub(super) use self::reclaim_and_release::released_ghost_without_reclaim_delay_like_cpp;
use self::reclaim_and_release::{death_timer_from_driver, set_death_timer_for_driver};
