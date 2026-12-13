use super::*;
use crate::handlers::test_support::session_helpers::set_rep_player_phase_shift;

#[tokio::test]
async fn area_phase_uses_live_conditions_and_updates_after_quest_or_aura_changes() {
    const MAP: u32 = 571;
    const PHASE: u32 = 70;
    const AURA_PHASE: u32 = 71;
    const AREA: u32 = 101;
    const EVENT: u32 = 86;
    const QUEST: u32 = 1234;
    const SPELL: u32 = 6000;
    let (mut session, _, receiver) = make_session();
    let manager = shared_canonical_map_manager();
    let guid = ObjectGuid::create_player(1, 49_620);
    session.set_canonical_map_manager(Arc::clone(&manager));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        guid,
        "PhaseObserver".to_string(),
        Position::ZERO,
        MAP as u16,
        1,
        8,
        80,
        0,
    ));
    let handle = {
        let mut manager = manager.lock().unwrap();
        manager.create_world_map(MAP, 0);
        let mut player = Box::new(wow_entities::Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
        player.set_race_class_gender(1, 8, wow_constants::Gender::Male);
        let handle = manager.install_detached_player_like_cpp(player).unwrap();
        manager
            .attach_player_like_cpp(handle, wow_map::MapKey::new(MAP, 0), Position::ZERO)
            .unwrap();
        handle
    };
    session.core.player_handle_like_cpp = Some(handle);
    session.set_state(crate::session::SessionState::LoggedIn);
    wow_world_entities::apply_move_init_active_mover_complete_like_cpp(&mut session, 0);

    let areas = Arc::new(wow_data::AreaTableStore::from_entries(
        [AREA, AREA + 1].map(|id| wow_data::AreaTableEntry {
            id,
            continent_id: MAP as u16,
            parent_area_id: 0,
            area_bit: 0,
            exploration_level: 0,
            mount_flags: 0,
            flags: 0,
        }),
    ));
    let phases = Arc::new(wow_data::PhaseStore::from_entries(
        [PHASE, AURA_PHASE].map(|id| wow_data::PhaseEntry { id, flags: 0 }),
    ));
    let mut rules = wow_data::PhaseInfoStore::from_phase_store_like_cpp(&phases);
    rules.load_area_phases_from_rows_like_cpp(&areas, &phases, [(AREA, PHASE), (AREA, AURA_PHASE)]);
    let conditions = Arc::new(
        wow_data::ConditionEntriesByTypeStore::from_conditions_like_cpp(
            [
                (PHASE, wow_constants::ConditionType::Class, 128),
                (PHASE, wow_constants::ConditionType::ActiveEvent, EVENT),
                (PHASE, wow_constants::ConditionType::QuestTaken, QUEST),
                (AURA_PHASE, wow_constants::ConditionType::Aura, SPELL),
            ]
            .map(|(source_group, condition_type, condition_value1)| {
                wow_data::Condition {
                    source_type: wow_constants::ConditionSourceType::Phase,
                    source_group,
                    source_entry: AREA as i32,
                    condition_type,
                    condition_value1,
                    ..Default::default()
                }
            }),
        ),
    );
    rules.attach_phase_conditions_like_cpp(&conditions);
    let active = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let source = Arc::clone(&active);
    session.set_player_area_phases_like_cpp(Arc::new(
        wow_world_core::phasing::PlayerAreaPhaseCatalogLikeCpp::new(rules, move || {
            Some(
                source
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .then_some(EVENT)
                    .into_iter()
                    .collect(),
            )
        }),
    ));
    session.set_condition_store(conditions);
    session.set_phase_group_store(Arc::new(wow_data::PhaseGroupStore::from_entries(
        &phases,
        [],
    )));
    session.set_phase_store(phases);
    session.set_area_table_store(areas);
    let _ = drain_server_packet_bytes(&receiver);
    let has_phase = |session: &crate::session::WorldSession, phase| {
        session
            .core
            .with_owned_player_like_cpp(|player| {
                player
                    .unit()
                    .world()
                    .phase_shift()
                    .has_phase_like_cpp(phase)
            })
            .unwrap()
    };

    wow_world_instances::update_area_represented_with_rest_update_like_cpp(
        &mut session,
        AREA,
        false,
    );
    assert!(!has_phase(&session, PHASE));
    active.store(true, std::sync::atomic::Ordering::Relaxed);
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(!has_phase(&session, PHASE));

    let apply_test_quest = |session: &crate::session::WorldSession| {
        session
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.gameplay_state_mut().quests.set_status_like_cpp(
                    QUEST,
                    wow_constants::quest::QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                    true,
                );
            })
            .unwrap();
    };
    apply_test_quest(&session);
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(has_phase(&session, PHASE));

    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.insert_player_visible_aura_like_cpp(wow_entities::AuraApplicationLikeCpp {
                spell_id: SPELL as i32,
                difficulty_id: 0,
                caster_guid: guid,
                slot: 1,
                duration_total: 60000,
                duration_remaining: 60000,
                stack_count: 1,
                aura_flags: 0,
                effect_mask: 1,
                aura_interrupt_flags: 0,
                aura_interrupt_flags2: 0,
                represented_effect: None,
                represented_amount: 0,
                represented_effect_amounts: Vec::new(),
                represented_misc_value: None,
                represented_multiplier: 1.0,
                applied_at: Instant::now(),
            });
        })
        .unwrap();
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(has_phase(&session, PHASE));
    assert!(has_phase(&session, AURA_PHASE));

    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.remove_player_visible_aura_like_cpp(1);
            player
                .gameplay_state_mut()
                .quests
                .remove_status_like_cpp(QUEST);
        })
        .unwrap();
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(!has_phase(&session, PHASE));
    assert!(!has_phase(&session, AURA_PHASE));

    apply_test_quest(&session);
    session
        .process_represented_session_commands_like_cpp()
        .await;
    assert!(has_phase(&session, PHASE));
    wow_world_instances::update_area_represented_with_rest_update_like_cpp(
        &mut session,
        AREA + 1,
        false,
    );
    assert!(!has_phase(&session, PHASE));
}

#[tokio::test]
async fn area_trigger_visibility_tracks_phase_instance_and_expiry() {
    const MAP: u32 = 571;
    const INSTANCE: u32 = 7;
    const PHASE: u32 = 70;
    let position = Position::new(100.0, 200.0, 30.0, 0.0);
    let manager = shared_canonical_map_manager();
    let trigger_guid = test_area_trigger_guid(49_621, 49_621);
    let make_observer = |counter, instance, phase| {
        let (mut session, _, receiver) = make_session();
        let guid = ObjectGuid::create_player(1, counter);
        session.set_canonical_map_manager(Arc::clone(&manager));
        session.attach_player_controller_like_cpp(SessionPlayerController::new(
            guid,
            format!("Observer{counter}"),
            position,
            MAP as u16,
            1,
            1,
            80,
            0,
        ));
        add_canonical_test_player_on_map(&manager, guid, position, MAP, instance);
        set_rep_player_phase_shift(&mut session, PhaseShift::from_phases([phase]));
        wow_world_entities::apply_move_init_active_mover_complete_like_cpp(&mut session, 0);
        let _ = drain_server_packet_bytes(&receiver);
        (session, receiver)
    };
    let (mut eligible, _eligible_packets) = make_observer(49_622, INSTANCE, PHASE);
    let (mut wrong_phase, _other_phase_packets) = make_observer(49_623, INSTANCE, PHASE + 1);
    let (mut wrong_instance, _other_instance_packets) = make_observer(49_624, INSTANCE + 1, PHASE);

    {
        let mut trigger = wow_entities::AreaTrigger::new();
        let world = trigger.world_mut();
        world.object_mut().create(trigger_guid);
        world.object_mut().set_entry(49_621);
        world.set_map(MAP, INSTANCE).unwrap();
        world.relocate(position);
        *world.phase_shift_mut() = PhaseShift::from_phases([PHASE]);
        trigger.set_duration(1000);

        let mut manager = manager.lock().unwrap();
        let map = manager.find_map_mut(MAP, INSTANCE).unwrap().map_mut();
        map.add_to_map_like_cpp(AccessorObjectKind::AreaTrigger, trigger.world().clone())
            .unwrap();
        trigger.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(
            wow_entities::MapObjectRecord::new_area_trigger(trigger).unwrap(),
        )
        .unwrap();
    }

    let sees_trigger = |session: &crate::session::WorldSession| {
        session
            .core
            .client_visible_guids_like_cpp
            .contains(&trigger_guid)
    };
    s13::force_update_visibility_like_cpp(&mut eligible).await;
    s13::force_update_visibility_like_cpp(&mut wrong_phase).await;
    s13::force_update_visibility_like_cpp(&mut wrong_instance).await;
    assert!(sees_trigger(&eligible));
    assert!(!sees_trigger(&wrong_phase));
    assert!(!sees_trigger(&wrong_instance));

    set_rep_player_phase_shift(&mut wrong_phase, PhaseShift::from_phases([PHASE]));
    s13::force_update_visibility_like_cpp(&mut wrong_phase).await;
    assert!(sees_trigger(&wrong_phase));

    assert!(manager.lock().unwrap().update(1000).is_some());
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP, INSTANCE)
            .unwrap()
            .map()
            .with_area_trigger_like_cpp(trigger_guid, |_| ())
            .is_none()
    );
    s13::force_update_visibility_like_cpp(&mut eligible).await;
    s13::force_update_visibility_like_cpp(&mut wrong_phase).await;
    assert!(!sees_trigger(&eligible));
    assert!(!sees_trigger(&wrong_phase));
}
