//! Production wow-world (without cfg(test)) periodic-save tests (#47):
//! - C++ `Player::LoadFromDB` (`Player.cpp:17628-17630`) first-save randomization
//!   and post-save reset to exact `CONFIG_INTERVAL_SAVE` (`Player.cpp:19326`).
//! - Production `MapManager::begin_tick_like_cpp` + `PlayerRecovery` phase
//!   passes executing periodic saves with in-flight canonical Player mutations,
//!   lock-free map access across `.await`, and rollback retention.

use super::*;
use wow_world::session::directory::PlayerRegistry;
use wow_world::session::mailbox::{
    PlayerRecoveryAdmission, PlayerRecoveryStatus, RunPlayerRecoveryRequest,
    SessionPhasePassOutcomeLikeCpp, SessionPhasePermitLikeCpp, SessionPhaseRequestLikeCpp,
};

fn make_catalogs(maps: &Arc<MapStore>) -> SessionHandlerCatalogsLikeCpp {
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.player_bootstrap = Arc::new(PlayerBootstrapCatalogsLikeCpp {
        create_info: Arc::new(PlayerCreateInfoStoreLikeCpp::from_rows_like_cpp(
            [PlayerCreateInfoRowLikeCpp {
                race: 1,
                class: 1,
                create_position: PlayerCreatePositionLikeCpp {
                    map_id: 0,
                    position: Position::new(1.0, 2.0, 3.0, 0.0),
                    transport_guid: None,
                },
                create_position_npe: None,
                npe_transport_template_valid: true,
            }],
            maps,
            |_| true,
            |_| true,
            |_| true,
        )),
        cast_spells: Arc::new(PlayerCreateInfoCastSpellStoreLikeCpp::default()),
        glyph_properties: Arc::new(wow_data::GlyphPropertiesStore::from_entries([])),
        talent_tabs: Arc::new(wow_data::TalentTabStore::from_entries([])),
        trait_node_entries: Arc::new(wow_data::trait_tree::TraitNodeEntryStore::from_entries([])),
        custom_spells: Arc::new(PlayerCreateInfoCustomSpellStoreLikeCpp::default()),
        start_all_spells: false,
        start_all_explored: false,
        start_all_reputation: false,
    });
    catalogs
}

fn resume_tick_without_pools(
    manager: &Arc<std::sync::Mutex<wow_map::MapManager>>,
    plan: wow_map::MapTickPlanLikeCpp,
) {
    let mut no_loader = |_: &mut wow_map::Map, _, _| None;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .resume_tick_like_cpp(plan, None, Some(&mut no_loader)),
        wow_map::MapTickResumeLikeCpp::Resumed
    );
}

fn begin_recovery_tick(
    manager: &Arc<std::sync::Mutex<wow_map::MapManager>>,
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    coordinator_epoch: u64,
    diff_ms: u32,
) -> (
    wow_map::MapTickPlanLikeCpp,
    SessionPhaseRequestLikeCpp,
    flume::Receiver<wow_world::session::mailbox::PlayerRecoveryReply>,
) {
    let map_key = wow_map::MapKey {
        map_id: 0,
        instance_id: 0,
    };
    let (plan, handle, residence_revision, map_incarnation) = {
        let mut owner = manager.lock().unwrap();
        let wow_map::MapTickBeginLikeCpp::Started(plan) = owner.begin_tick_like_cpp(diff_ms) else {
            panic!("expected canonical map tick to start for diff_ms={diff_ms}");
        };
        let (handle, residence_revision) = owner
            .current_player_admission_like_cpp(guid)
            .expect("logged-in canonical player admission");
        let map_incarnation = owner
            .map_incarnation_like_cpp(map_key)
            .expect("map 0 incarnation");
        (plan, handle, residence_revision, map_incarnation)
    };
    let registration = registry
        .session_phase_address_like_cpp(guid)
        .expect("registered session phase address")
        .registration();
    let permit = SessionPhasePermitLikeCpp::new_like_cpp();
    let (response_tx, response_rx) = flume::bounded(1);
    let request = SessionPhaseRequestLikeCpp::PlayerRecovery(RunPlayerRecoveryRequest {
        admission: PlayerRecoveryAdmission {
            coordinator_id: 1,
            tick_epoch: coordinator_epoch,
            map_tick_epoch: plan.epoch_like_cpp(),
            registration,
            handle,
            map_key,
            map_incarnation,
            residence_revision,
            diff_ms: plan.effective_diff_ms(),
            unix_time_ns: u128::from(coordinator_epoch) * 50_000_000,
        },
        permit,
        response_tx,
    });
    (plan, request, response_rx)
}

async fn run_recovery_tick(
    session: &mut WorldSession,
    manager: &Arc<std::sync::Mutex<wow_map::MapManager>>,
    registry: &Arc<PlayerRegistry>,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    guid: ObjectGuid,
    epoch: &mut u64,
    diff_ms: u32,
) {
    *epoch += 1;
    let (plan, request, response_rx) =
        begin_recovery_tick(manager, registry, guid, *epoch, diff_ms);
    assert!(
        session
            .run_requested_session_phase_like_cpp(request, catalogs)
            .await
            .is_none()
    );
    let reply = response_rx
        .try_recv()
        .expect("player recovery pass should send its completion reply");
    assert_eq!(reply.outcome, SessionPhasePassOutcomeLikeCpp::Ran);
    assert_eq!(reply.status, Some(PlayerRecoveryStatus::Completed));
    resume_tick_without_pools(manager, plan);
}

#[tokio::test]
async fn production_login_randomizes_first_periodic_save_and_resets_to_exact_interval() {
    let mut fixture = module_hook::fixture();
    let registry = Arc::new(PlayerRegistry::new());
    fixture.session.set_player_registry(Arc::clone(&registry));
    fixture.session.set_player_save_interval_ms_like_cpp(2_000);
    module_hook::run_login(&mut fixture.session, &fixture.maps).await;
    assert_eq!(fixture.session.state(), SessionState::LoggedIn);

    let guid = ObjectGuid::create_player(1, 42);
    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(Vec::new()),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *fixture.port.save_probe.lock().unwrap() = Some(Arc::clone(&probe));
    let catalogs = make_catalogs(&fixture.maps);
    let mut epoch = 0_u64;

    // C++ `Player.cpp:17630`: first save lies in [1000, 3000] for interval 2000.
    // Advancing 990 ms must never trigger the first periodic save.
    run_recovery_tick(
        &mut fixture.session,
        &fixture.port.manager,
        &registry,
        &catalogs,
        guid,
        &mut epoch,
        990,
    )
    .await;
    assert!(
        probe.requests.lock().unwrap().is_empty(),
        "first periodic save must not fire before interval / 2 (1000 ms)"
    );

    // Stepping in 50 ms ticks up to 3000 ms total must trigger the first save
    // once inside [1000, 3000].
    let mut elapsed = 990_u32;
    let mut first_fire_ms = None;
    while elapsed < 3_000 {
        let step = (3_000 - elapsed).min(50);
        run_recovery_tick(
            &mut fixture.session,
            &fixture.port.manager,
            &registry,
            &catalogs,
            guid,
            &mut epoch,
            step,
        )
        .await;
        elapsed += step;
        if probe.requests.lock().unwrap().len() == 1 {
            first_fire_ms = Some(elapsed);
            break;
        }
    }
    let first_fire_ms = first_fire_ms.expect("first periodic save must fire by interval * 3 / 2");
    assert!(
        (1_000..=3_000).contains(&first_fire_ms),
        "first periodic save fired at {first_fire_ms} ms, outside [1000, 3000]"
    );

    // C++ `Player.cpp:19326`: subsequent periodic save uses exact CONFIG_INTERVAL_SAVE (2000 ms).
    run_recovery_tick(
        &mut fixture.session,
        &fixture.port.manager,
        &registry,
        &catalogs,
        guid,
        &mut epoch,
        1_990,
    )
    .await;
    assert_eq!(
        probe.requests.lock().unwrap().len(),
        1,
        "second periodic save must not fire before exact interval (2000 ms)"
    );
    run_recovery_tick(
        &mut fixture.session,
        &fixture.port.manager,
        &registry,
        &catalogs,
        guid,
        &mut epoch,
        10,
    )
    .await;
    assert_eq!(
        probe.requests.lock().unwrap().len(),
        2,
        "second periodic save must fire at exact CONFIG_INTERVAL_SAVE"
    );
}

#[tokio::test]
async fn production_periodic_save_preserves_in_flight_mutations_and_recovers_after_rollback() {
    let mut fixture = module_hook::fixture();
    let registry = Arc::new(PlayerRegistry::new());
    fixture.session.set_player_registry(Arc::clone(&registry));
    fixture.session.set_player_save_interval_ms_like_cpp(100);
    module_hook::run_login(&mut fixture.session, &fixture.maps).await;
    let guid = ObjectGuid::create_player(1, 42);
    let catalogs = make_catalogs(&fixture.maps);
    let mut epoch = 0_u64;

    // Seed an initial New spell (10) on the canonical Player.
    {
        let mut owner = fixture.port.manager.lock().unwrap();
        let player = owner
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        player
            .gameplay_state_mut()
            .spells
            .replace_rows_like_cpp(std::collections::BTreeMap::from([(10, spell(10))]), true);
    }

    // Wave 1: periodic save stalls in flight while canonical state mutates.
    let wave1 = Arc::new(SaveProbe {
        requests: Mutex::new(Vec::new()),
        released: AtomicBool::new(false),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 2 },
    });
    *fixture.port.save_probe.lock().unwrap() = Some(Arc::clone(&wave1));

    epoch += 1;
    let (plan1, request1, reply1_rx) =
        begin_recovery_tick(&fixture.port.manager, &registry, guid, epoch, 150);
    let mut save1 = Box::pin(
        fixture
            .session
            .run_requested_session_phase_like_cpp(request1, &catalogs),
    );
    assert!(
        std::future::poll_fn(|cx| std::task::Poll::Ready(save1.as_mut().poll(cx).is_pending()))
            .await,
        "periodic save should pause at the async DB port"
    );
    assert_eq!(wave1.requests.lock().unwrap().len(), 1);

    // Map lock must be free while SQL is in flight; mutate canonical Player concurrently.
    {
        let mut owner = fixture
            .port
            .manager
            .try_lock()
            .expect("in-flight periodic save must not hold canonical MapManager lock");
        let player = owner
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        // Mutate spell 10 (captured as New) and add spell 20 while wave 1 is in flight.
        if let Some(existing) = player.gameplay_state_mut().spells.row_mut_like_cpp(10) {
            existing.favorite = true;
        }
        player
            .gameplay_state_mut()
            .spells
            .insert_row_like_cpp(20, spell(20));
        player.unit_mut().set_level(12);
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(10.0, 20.0, 30.0, 1.0));
    }

    wave1.released.store(true, Ordering::SeqCst);
    assert!(save1.await.is_none());
    let reply1 = reply1_rx
        .try_recv()
        .expect("wave 1 recovery pass should reply after DB release");
    assert_eq!(reply1.outcome, SessionPhasePassOutcomeLikeCpp::Ran);
    assert_eq!(reply1.status, Some(PlayerRecoveryStatus::Completed));
    resume_tick_without_pools(&fixture.port.manager, plan1);

    // Verify wave 1 ACK rebased mutated spell 10 (New -> Changed) and preserved spell 20 (New).
    {
        let owner = fixture.port.manager.lock().unwrap();
        let player = owner
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        let spells = player.gameplay_state().spells.rows_like_cpp();
        assert_eq!(
            spells.get(&10).map(|row| (row.state, row.favorite)),
            Some((wow_entities::PlayerSpellLoadState::Changed, true)),
            "in-flight mutation of captured New spell must rebase to Changed, never Unchanged or duplicate New"
        );
        assert_eq!(
            spells.get(&20).map(|row| row.state),
            Some(wow_entities::PlayerSpellLoadState::New),
            "spell learned after wave 1 capture must remain New for the next save"
        );
    }

    // Wave 2 (negative control): rollback must preserve every dirty spell and newer level/pos.
    let wave2_fail = Arc::new(SaveProbe {
        requests: Mutex::new(Vec::new()),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Failed {
            reason: "controlled periodic-save deadlock rollback".into(),
        },
    });
    *fixture.port.save_probe.lock().unwrap() = Some(Arc::clone(&wave2_fail));
    run_recovery_tick(
        &mut fixture.session,
        &fixture.port.manager,
        &registry,
        &catalogs,
        guid,
        &mut epoch,
        100,
    )
    .await;
    assert_eq!(wave2_fail.requests.lock().unwrap().len(), 1);
    {
        let owner = fixture.port.manager.lock().unwrap();
        let player = owner
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        let spells = player.gameplay_state().spells.rows_like_cpp();
        assert_eq!(
            spells.get(&10).map(|row| row.state),
            Some(wow_entities::PlayerSpellLoadState::Changed),
            "rolled-back periodic save must not clear Changed spell"
        );
        assert_eq!(
            spells.get(&20).map(|row| row.state),
            Some(wow_entities::PlayerSpellLoadState::New),
            "rolled-back periodic save must not clear New spell"
        );
    }

    // Wave 3: recovery periodic save commits the rebased Changed spell 10, New spell 20, and new level/pos.
    let wave3_ok = Arc::new(SaveProbe {
        requests: Mutex::new(Vec::new()),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 4 },
    });
    *fixture.port.save_probe.lock().unwrap() = Some(Arc::clone(&wave3_ok));
    run_recovery_tick(
        &mut fixture.session,
        &fixture.port.manager,
        &registry,
        &catalogs,
        guid,
        &mut epoch,
        100,
    )
    .await;
    let requests = wave3_ok.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].character.level, 12);
    assert_eq!(requests[0].character.position.x, 10.0);
    assert_eq!(requests[0].character.position.y, 20.0);
    assert_eq!(requests[0].character.position.z, 30.0);
    let Some(PlayerSpellSaveGroupLikeCpp::Complete { rows, .. }) = &requests[0].spells else {
        panic!("expected Complete spell save group in recovery wave");
    };
    assert!(rows.iter().any(|row| {
        row.spell_id == 10 && row.state == PlayerSpellStateLikeCpp::Changed && row.favorite
    }));
    assert!(
        rows.iter()
            .any(|row| row.spell_id == 20 && row.state == PlayerSpellStateLikeCpp::New)
    );
    drop(requests);

    // After wave 3 commits with no newer mutations, both spells acknowledge to Unchanged.
    let owner = fixture.port.manager.lock().unwrap();
    let player = owner
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap();
    let spells = player.gameplay_state().spells.rows_like_cpp();
    assert_eq!(
        spells.get(&10).map(|row| row.state),
        Some(wow_entities::PlayerSpellLoadState::Unchanged)
    );
    assert_eq!(
        spells.get(&20).map(|row| row.state),
        Some(wow_entities::PlayerSpellLoadState::Unchanged)
    );
}

#[tokio::test]
async fn production_four_sessions_stagger_first_periodic_save_and_preserve_concurrent_updates() {
    let manager = Arc::new(std::sync::Mutex::new(wow_map::MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]));
    let port = Arc::new(LoginPort {
        retain_after_save: AtomicBool::new(false),
        finalization_probe: std::sync::Mutex::new(None),
        save_probe: std::sync::Mutex::new(None),
        reached_pet_load: AtomicBool::new(false),
        reached_inventory_load: AtomicBool::new(false),
        stop_at_pet_load: false,
        manager: Arc::clone(&manager),
        full_login: AtomicBool::new(true),
        seed_self_res_spells_on_customizations_load: AtomicBool::new(false),
        unit_flags2_load_probe: std::sync::Mutex::new(None),
        events: std::sync::Mutex::new(Vec::new()),
    });
    let dispatch = wow_world::session::registry::build_dispatch_table();
    let catalogs = make_catalogs(&maps);

    const INTERVAL_MS: u32 = 10_000;
    const STEP_MS: u32 = 50;
    let guids = [
        ObjectGuid::create_player(1, 101),
        ObjectGuid::create_player(1, 102),
        ObjectGuid::create_player(1, 103),
        ObjectGuid::create_player(1, 104),
    ];

    let mut sessions = Vec::with_capacity(guids.len());
    let mut _send_rxs = Vec::with_capacity(guids.len());
    for (idx, guid) in guids.iter().copied().enumerate() {
        let (_, packet_rx) = flume::bounded(8);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            (idx as u32) + 1,
            format!("periodic-load-{idx}"),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx,
            Arc::clone(&dispatch),
        );
        session.set_map_store(Arc::clone(&maps));
        session.set_canonical_map_manager(Arc::clone(&manager));
        session.set_player_registry(Arc::clone(&registry));
        session.set_player_lifecycle_port_like_cpp(port.clone());
        session.set_player_save_interval_ms_like_cpp(INTERVAL_MS);
        session.set_player_loading(Some(guid));
        module_hook::run_login(&mut session, &maps).await;
        assert_eq!(session.state(), SessionState::LoggedIn);
        sessions.push((guid, session));
        _send_rxs.push(send_rx);
    }

    let probe = Arc::new(SaveProbe {
        requests: Mutex::new(Vec::new()),
        released: AtomicBool::new(true),
        outcome: PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    });
    *port.save_probe.lock().unwrap() = Some(Arc::clone(&probe));

    let map_key = wow_map::MapKey {
        map_id: 0,
        instance_id: 0,
    };
    let mut first_fires = std::collections::BTreeMap::<i64, u32>::new();
    let mut second_fires = std::collections::BTreeMap::<i64, u32>::new();
    let mut epoch = 0_u64;
    let mut elapsed = 0_u32;

    while elapsed < 25_000 && second_fires.len() < guids.len() {
        epoch += 1;
        elapsed += STEP_MS;

        let (plan, admissions, map_incarnation) = {
            let mut owner = manager.lock().unwrap();
            let wow_map::MapTickBeginLikeCpp::Started(plan) = owner.begin_tick_like_cpp(STEP_MS)
            else {
                panic!("expected canonical map tick to start");
            };
            let map_incarnation = owner
                .map_incarnation_like_cpp(map_key)
                .expect("map 0 incarnation");
            let mut admissions = Vec::with_capacity(sessions.len());
            for &(guid, _) in &sessions {
                let (handle, residence_revision) = owner
                    .current_player_admission_like_cpp(guid)
                    .expect("logged-in player admission");
                admissions.push((guid, handle, residence_revision));
            }
            (plan, admissions, map_incarnation)
        };

        for ((guid, session), (_, handle, residence_revision)) in
            sessions.iter_mut().zip(admissions.into_iter())
        {
            let before = probe.requests.lock().unwrap().len();
            let registration = registry
                .session_phase_address_like_cpp(*guid)
                .expect("registered session phase address")
                .registration();
            let permit = SessionPhasePermitLikeCpp::new_like_cpp();
            let (response_tx, response_rx) = flume::bounded(1);
            let request = SessionPhaseRequestLikeCpp::PlayerRecovery(RunPlayerRecoveryRequest {
                admission: PlayerRecoveryAdmission {
                    coordinator_id: 1,
                    tick_epoch: epoch,
                    map_tick_epoch: plan.epoch_like_cpp(),
                    registration,
                    handle,
                    map_key,
                    map_incarnation,
                    residence_revision,
                    diff_ms: plan.effective_diff_ms(),
                    unix_time_ns: u128::from(epoch) * 50_000_000,
                },
                permit,
                response_tx,
            });
            assert!(
                session
                    .run_requested_session_phase_like_cpp(request, &catalogs)
                    .await
                    .is_none()
            );
            let reply = response_rx
                .try_recv()
                .expect("player recovery pass should send completion reply");
            assert_eq!(reply.outcome, SessionPhasePassOutcomeLikeCpp::Ran);
            assert_eq!(reply.status, Some(PlayerRecoveryStatus::Completed));

            let requests = probe.requests.lock().unwrap();
            if requests.len() > before {
                assert_eq!(requests.len(), before + 1);
                let saved = &requests[before];
                assert_eq!(saved.player_guid, guid.counter() as u64);
                let counter = guid.counter();
                if let std::collections::btree_map::Entry::Vacant(slot) = first_fires.entry(counter)
                {
                    assert!(
                        (5_000..=15_000).contains(&elapsed),
                        "session {counter} first save fired at {elapsed} ms, outside [5000, 15000]"
                    );
                    slot.insert(elapsed);
                    drop(requests);
                    // Mutate canonical state after first save so the second save proves
                    // independent per-session progression is persisted without cross-talk.
                    let mut owner = manager.lock().unwrap();
                    let player = owner
                        .find_map_mut(0, 0)
                        .unwrap()
                        .map_mut()
                        .get_typed_player_mut(*guid)
                        .unwrap();
                    let offset = (counter - 100) as f32;
                    player.unit_mut().set_level((10 + (counter - 100)) as u8);
                    player.unit_mut().world_mut().relocate(Position::new(
                        offset * 10.0,
                        offset * 20.0,
                        offset * 30.0,
                        0.5,
                    ));
                } else {
                    let first = first_fires[&counter];
                    assert_eq!(
                        elapsed - first,
                        INTERVAL_MS,
                        "session {counter} second save must fire at exact CONFIG_INTERVAL_SAVE"
                    );
                    let offset = (counter - 100) as f32;
                    assert_eq!(saved.character.level, (10 + (counter - 100)) as u8);
                    assert_eq!(saved.character.position.x, offset * 10.0);
                    assert_eq!(saved.character.position.y, offset * 20.0);
                    assert_eq!(saved.character.position.z, offset * 30.0);
                    second_fires.insert(counter, elapsed);
                }
            }
        }

        resume_tick_without_pools(&manager, plan);
    }

    assert_eq!(first_fires.len(), guids.len());
    assert_eq!(second_fires.len(), guids.len());
    let unique_first_ticks: std::collections::BTreeSet<u32> =
        first_fires.values().copied().collect();
    assert!(
        unique_first_ticks.len() >= 2,
        "4 sessions with 10000 ms interval should stagger across distinct ticks, got {first_fires:?}"
    );
}
