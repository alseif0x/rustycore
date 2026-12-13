//! Server scenarios (15) for [`super`] (split from main_tests.rs under #628).
//! These regressions drive the **real** world-server adapter, not a copy of it:
//! the session barrier read, the admission capture, the persistence-order gate
//! held across the mutation window, and the deferred publication handed to the
//! victim session only after every guard is released. Production does not call
//! the adapter — the production owner is still `RuntimeTickOwner::GlobalLegacy`
//! and the legacy scheduler, the stores and the canonical
//! `MapCreatureUpdateOwnerLikeCpp::ExternalRuntime` are unchanged — so the
//! isolation is asserted here rather than exercised by a loop.

use super::*;
use crate::creature_addon_spell_x_spell_visual_id_like_cpp;
use crate::quest_status_keep_abandoned_like_cpp;
use crate::{
    IsolatedCreatureExecutionRefusalLikeCpp,
    run_isolated_admitted_creature_execution_for_tick_like_cpp,
};
use wow_world::session::{
    AdmittedCreatureExecutionLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionLeaseLikeCpp, SharedCreatureExecutionLeaseLikeCpp,
};

/// Coordinator identity the isolated adapter claims these transitions under.
const F6_8D2_COORDINATOR_LIKE_CPP: u64 = 0x0F6D_2000;
/// The one admitted swing of the fixture attacker.
const F6_8D2_SWING_DAMAGE_LIKE_CPP: u32 = 10;
/// RNG seed of the admitted attacker, so the committed roll is exact.
const F6_8D2_ATTACKER_SEED_LIKE_CPP: u64 = 0x0F6D_2D2;

fn f6_8d2_canonical_map_manager_like_cpp() -> wow_world::SharedCanonicalMapManager {
    Arc::new(Mutex::new(wow_map::MapManager::default()))
}

fn f6_8d2_lease_like_cpp() -> SharedCreatureExecutionLeaseLikeCpp {
    Arc::new(Mutex::new(CreatureExecutionLeaseLikeCpp::new()))
}

fn f6_8d2_key_like_cpp() -> wow_map::MapKey {
    wow_map::MapKey::new(0, 0)
}

fn f6_8d2_position_like_cpp(x: f32) -> Position {
    Position::new(x, 10.0, 0.0, 0.0)
}

/// Arm one canonical creature for exactly one admitted transition.
fn arm_admitted_attacker_like_cpp(
    canonical: &wow_world::SharedCanonicalMapManager,
    guid: ObjectGuid,
    victim: ObjectGuid,
    seed: u64,
) {
    let mut guard = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let map = guard
        .find_map_mut(0, 0)
        .expect("the fixture attached the canonical map instance");
    map.map_mut()
        .with_creature_mut_like_cpp(guid, |creature| {
            creature.unit_mut().set_max_health(100);
            creature.unit_mut().set_health(100);
            creature.ai_ownership_mut().min_damage = F6_8D2_SWING_DAMAGE_LIKE_CPP;
            creature.ai_ownership_mut().max_damage = F6_8D2_SWING_DAMAGE_LIKE_CPP;
            creature
                .runtime_like_cpp_mut()
                .seed_runtime_rng_like_cpp(seed);
            creature.enter_combat(victim);
            creature
                .unit_mut()
                .subsystems_mut()
                .combat
                .current_victim_guid = Some(victim);
            creature.ai_ownership_mut().last_swing_ms = 0;
            creature.ai_ownership_mut().swing_timer_ms = 0;
            creature.schedule_creature_spell_slot_after_like_cpp(0, 0);
        })
        .expect("the admitted attacker is a canonical creature");
}

/// Admit one tick on the canonical manager and freeze the transition under test.
fn admitted_tick_and_capture_like_cpp(
    canonical: &wow_world::SharedCanonicalMapManager,
    objects: &[(wow_map::MapKey, ObjectGuid)],
) -> (
    wow_map::MapTickPlanLikeCpp,
    AdmittedCreatureExecutionLikeCpp,
) {
    let plan = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .begin_tick_like_cpp(1)
        .into_started()
        .expect("the fixture map update timer has passed");
    let admission = wow_world::session::capture_admitted_creature_execution_like_cpp(
        canonical,
        F6_8D2_COORDINATOR_LIKE_CPP,
        plan.epoch_like_cpp(),
        plan.effective_diff_ms(),
        plan.updated_maps_like_cpp()
            .iter()
            .map(|participant| (participant.key, participant.incarnation)),
        objects.iter().copied(),
    )
    .expect("the canonical owner is readable, so the admission is captured");
    (plan, admission)
}

/// The observable admitted state of one canonical creature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WiringAttackerStateLikeCpp {
    elapsed_ms: u64,
    last_swing_ms: u64,
    swing_timer_ms: u64,
    health: u64,
    due_slot: Option<usize>,
}

fn wiring_attacker_state_like_cpp(
    canonical: &wow_world::SharedCanonicalMapManager,
    guid: ObjectGuid,
) -> WiringAttackerStateLikeCpp {
    let guard = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard
        .find_map(0, 0)
        .expect("the fixture attached the canonical map instance")
        .map()
        .with_creature_like_cpp(guid, |creature| WiringAttackerStateLikeCpp {
            elapsed_ms: creature.runtime_elapsed_ms_like_cpp(),
            last_swing_ms: creature.ai_ownership().last_swing_ms,
            swing_timer_ms: creature.ai_ownership().swing_timer_ms,
            health: creature.unit().data().health,
            due_slot: creature.first_due_creature_spell_slot_like_cpp(),
        })
        .expect("the fixture creature is a canonical creature")
}

#[test]
fn isolated_admitted_execution_delivers_only_after_every_guard_is_released_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let canonical = registry
        .fixture_canonical_map_manager_like_cpp()
        .expect("the registry fixture binds the canonical manager the delivery resolves against");
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9002, 94_302);
    let victim = ObjectGuid::create_player(1, 94_301);
    let (victim_info, victim_rx) =
        make_registry_player_like_cpp(0, 0, f6_8d2_position_like_cpp(11.0), true);
    registry.register_or_replace(victim, victim_info, Default::default());
    add_canonical_test_creature_on_map_like_cpp(
        &canonical,
        attacker,
        f6_8d2_position_like_cpp(10.0),
        0,
        0,
        100,
    );
    arm_admitted_attacker_like_cpp(&canonical, attacker, victim, F6_8D2_ATTACKER_SEED_LIKE_CPP);

    let (plan, admission) =
        admitted_tick_and_capture_like_cpp(&canonical, &[(f6_8d2_key_like_cpp(), attacker)]);
    assert_eq!(admission.objects.len(), 1, "the tick selected one creature");

    let respawn_db_mutation_order: crate::SharedRespawnDbMutationOrderLikeCpp =
        Arc::new(Mutex::new(()));
    let lease = f6_8d2_lease_like_cpp();
    let outcome = run_isolated_admitted_creature_execution_for_tick_like_cpp(
        &plan,
        &canonical,
        &lease,
        F6_8D2_COORDINATOR_LIKE_CPP,
        Some(&respawn_db_mutation_order),
        &[(f6_8d2_key_like_cpp(), attacker)],
    );

    assert!(
        !outcome.refused_like_cpp(),
        "the admitted tick executes: {:?}",
        outcome.refusal
    );
    assert!(
        outcome.mutation_window_guarded,
        "the persistence-order gate is held across the whole mutation window"
    );
    assert_eq!(outcome.tick_epoch, plan.epoch_like_cpp());
    assert_eq!(outcome.diff_ms, plan.effective_diff_ms());
    assert_eq!(outcome.admitted_maps, 1);
    assert_eq!(outcome.captured_maps, 1);
    assert_eq!(outcome.captured_objects, 1);

    let execution = outcome
        .execution
        .as_ref()
        .expect("the isolated execution outcome is retained");
    assert_eq!(
        execution.admission,
        CreatureExecutionAdmissionLikeCpp::Admitted
    );
    assert_eq!(execution.clock_advanced_ms, u64::from(outcome.diff_ms));
    assert_eq!(execution.due_casts, 1);
    assert_eq!(
        execution.swing_damage,
        u64::from(F6_8D2_SWING_DAMAGE_LIKE_CPP)
    );
    assert_eq!(execution.effects_consumed, 1);
    assert_eq!(outcome.deferred_publication_like_cpp().len(), 1);
    assert!(
        victim_rx.try_recv().is_err(),
        "nothing was published to the victim while the guards were held"
    );

    // Every guard the adapter took is released before it returned, so the
    // delivery below cannot run under a map or persistence guard.
    assert!(
        respawn_db_mutation_order.try_lock().is_ok(),
        "the persistence-order gate is free after the mutation window"
    );
    assert!(
        canonical.try_lock().is_ok(),
        "the canonical map guard is free after the execution"
    );

    // Delivery is the caller's step and it runs after the adapter returned. It
    // uses the same tracked production helper the global legacy loop uses, so
    // the isolated path adds no session-directory access of its own.
    let batch = outcome.deferred_publication_like_cpp().to_vec();
    let delivery = deliver_creature_melee_damage_commands_like_cpp(&batch, &registry);
    assert_eq!(delivery.commands_seen, 1);
    assert_eq!(delivery.candidates_queued, 1);
    assert_eq!(delivery.send_failed, 0);
    let delivered = drain_durable_creature_runtime_commands_like_cpp(&registry, victim);
    assert_eq!(
        delivered.len(),
        1,
        "the one deferred publication reached the victim session's durable rail after release"
    );
    assert!(matches!(
        delivered.first(),
        Some(SessionCommand::ApplyCreatureMeleeDamageLikeCpp(_))
    ));
    assert!(
        victim_rx.try_recv().is_err(),
        "the general session rail is not the creature melee publication path"
    );

    // Re-running the adapter for the same transition is refused by the
    // single-owner claim and hands out no batch, so nothing is published twice.
    let repeated = run_isolated_admitted_creature_execution_for_tick_like_cpp(
        &plan,
        &canonical,
        &lease,
        F6_8D2_COORDINATOR_LIKE_CPP,
        Some(&respawn_db_mutation_order),
        &[(f6_8d2_key_like_cpp(), attacker)],
    );
    assert_eq!(
        repeated.refusal.map(|refusal| refusal.label_like_cpp()),
        Some("owner-lease")
    );
    assert!(repeated.deferred_publication_like_cpp().is_empty());
    assert!(drain_durable_creature_runtime_commands_like_cpp(&registry, victim).is_empty());
}

#[test]
fn isolated_admitted_execution_refuses_a_recreated_incarnation_like_cpp() {
    let canonical = f6_8d2_canonical_map_manager_like_cpp();
    let registry = PlayerRegistry::default();
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9002, 94_312);
    let victim = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9003, 94_313);
    for (guid, x) in [(attacker, 10.0_f32), (victim, 11.0)] {
        add_canonical_test_creature_on_map_like_cpp(
            &canonical,
            guid,
            f6_8d2_position_like_cpp(x),
            0,
            0,
            100,
        );
    }
    arm_admitted_attacker_like_cpp(&canonical, attacker, victim, F6_8D2_ATTACKER_SEED_LIKE_CPP);

    let (plan, admission) =
        admitted_tick_and_capture_like_cpp(&canonical, &[(f6_8d2_key_like_cpp(), attacker)]);
    assert_eq!(
        admission.objects.len(),
        1,
        "the admitted tick froze the selected creature"
    );
    let incarnation_n = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .map_incarnation_like_cpp(f6_8d2_key_like_cpp())
        .expect("the admitted map key has an incarnation");

    // The reviewer's falsifier at the wiring boundary: the same map key and the
    // same GUID are recreated as N+1 while the committed swing is still owed.
    assert!(
        canonical
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .destroy_map(0, 0),
        "a creature-only fixture map is evacuable"
    );
    for (guid, x) in [(attacker, 10.0_f32), (victim, 11.0)] {
        add_canonical_test_creature_on_map_like_cpp(
            &canonical,
            guid,
            f6_8d2_position_like_cpp(x),
            0,
            0,
            100,
        );
    }
    arm_admitted_attacker_like_cpp(&canonical, attacker, victim, F6_8D2_ATTACKER_SEED_LIKE_CPP);
    let incarnation_n_plus_one = canonical
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .map_incarnation_like_cpp(f6_8d2_key_like_cpp())
        .expect("the recreated map key has a new incarnation");
    assert_ne!(incarnation_n, incarnation_n_plus_one);

    let replacement_before = wiring_attacker_state_like_cpp(&canonical, attacker);
    let respawn_db_mutation_order: crate::SharedRespawnDbMutationOrderLikeCpp =
        Arc::new(Mutex::new(()));
    let lease = f6_8d2_lease_like_cpp();
    let outcome = run_isolated_admitted_creature_execution_for_tick_like_cpp(
        &plan,
        &canonical,
        &lease,
        F6_8D2_COORDINATOR_LIKE_CPP,
        Some(&respawn_db_mutation_order),
        &[(f6_8d2_key_like_cpp(), attacker)],
    );

    assert_eq!(
        outcome.refusal,
        Some(IsolatedCreatureExecutionRefusalLikeCpp::Admission(
            CreatureExecutionAdmissionLikeCpp::RefusedMapIncarnation {
                map_id: 0,
                instance_id: 0,
                expected: incarnation_n,
                current: Some(incarnation_n_plus_one),
            }
        )),
        "the recreated key is refused by the admission fence"
    );
    assert_eq!(
        outcome.refusal.map(|refusal| refusal.label_like_cpp()),
        Some("map-incarnation")
    );
    let execution = outcome
        .execution
        .as_ref()
        .expect("a refusal still reports its zeroed execution outcome");
    assert_eq!(execution.clock_advanced_ms, 0);
    assert_eq!(execution.due_casts, 0);
    assert_eq!(execution.swing_damage, 0);
    assert_eq!(execution.effects_consumed, 0);
    assert!(outcome.deferred_publication_like_cpp().is_empty());
    assert_eq!(
        wiring_attacker_state_like_cpp(&canonical, attacker),
        replacement_before,
        "the replacement keeps its clock, timers, due cast and health"
    );
    assert!(
        respawn_db_mutation_order.try_lock().is_ok(),
        "the persistence-order gate is released even on refusal"
    );

    // Delivering a refused transition publishes nothing.
    let batch = outcome.deferred_publication_like_cpp().to_vec();
    assert!(batch.is_empty());
    let delivery = deliver_creature_melee_damage_commands_like_cpp(&batch, &registry);
    assert_eq!(delivery.commands_seen, 0);
    assert_eq!(delivery.candidates_queued, 0);
}

#[test]
fn isolated_admitted_execution_refuses_a_plan_its_coordinator_does_not_await_like_cpp() {
    // The plan belongs to another coordinator: the canonical manager under test
    // never admitted this epoch, so the adapter must refuse before it reads a
    // single map incarnation.
    let other_coordinator = f6_8d2_canonical_map_manager_like_cpp();
    let plan = other_coordinator
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .begin_tick_like_cpp(1)
        .into_started()
        .expect("the fixture map update timer has passed");

    let canonical = f6_8d2_canonical_map_manager_like_cpp();
    let attacker = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9002, 94_322);
    let victim = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9003, 94_323);
    for (guid, x) in [(attacker, 10.0_f32), (victim, 11.0)] {
        add_canonical_test_creature_on_map_like_cpp(
            &canonical,
            guid,
            f6_8d2_position_like_cpp(x),
            0,
            0,
            100,
        );
    }
    arm_admitted_attacker_like_cpp(&canonical, attacker, victim, F6_8D2_ATTACKER_SEED_LIKE_CPP);
    let before = wiring_attacker_state_like_cpp(&canonical, attacker);

    let respawn_db_mutation_order: crate::SharedRespawnDbMutationOrderLikeCpp =
        Arc::new(Mutex::new(()));
    let lease = f6_8d2_lease_like_cpp();
    let outcome = run_isolated_admitted_creature_execution_for_tick_like_cpp(
        &plan,
        &canonical,
        &lease,
        F6_8D2_COORDINATOR_LIKE_CPP,
        Some(&respawn_db_mutation_order),
        &[(f6_8d2_key_like_cpp(), attacker)],
    );

    assert_eq!(
        outcome.refusal,
        Some(IsolatedCreatureExecutionRefusalLikeCpp::SessionBarrier {
            expected_epoch: plan.epoch_like_cpp(),
            current: wow_map::MapTickCoordinationStateLikeCpp::Idle,
        }),
        "the adapter refuses before it touches any map"
    );
    assert_eq!(
        outcome.refusal.map(|refusal| refusal.label_like_cpp()),
        Some("session-barrier")
    );
    assert_eq!(
        outcome.captured_maps, 0,
        "the barrier refusal reads no map incarnation at all"
    );
    assert_eq!(outcome.captured_objects, 0);
    assert!(outcome.execution.is_none());
    assert!(outcome.deferred_publication_like_cpp().is_empty());
    assert!(
        !outcome.mutation_window_guarded,
        "the persistence-order gate is not taken for a refused plan"
    );
    assert_eq!(wiring_attacker_state_like_cpp(&canonical, attacker), before);
    assert!(
        lease
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .claim_like_cpp(
                wow_world::session::CreatureExecutionTransitionLikeCpp {
                    coordinator_id: F6_8D2_COORDINATOR_LIKE_CPP,
                    tick_epoch: plan.epoch_like_cpp(),
                    map_id: 0,
                    instance_id: 0,
                    incarnation: 0,
                    creature_guid: attacker,
                },
                wow_world::session::CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
            ),
        "a refused plan claims no transition"
    );
}

#[test]
fn creature_spell_plan_skips_invisible_observer_but_reaches_victim_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let victim_guid = ObjectGuid::create_player(1, 82);
    let invisible_observer_guid = ObjectGuid::create_player(1, 83);
    let (victim_info, _victim_command_rx) =
        make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    let (invisible_observer_info, _observer_command_rx) =
        make_registry_player_like_cpp(571, 0, Position::new(250.0, 0.0, 0.0, 0.0), true);
    // Both viewers already have the caster at client; only range separates
    // them here.
    victim_info
        .client_visible_guids_like_cpp
        .insert(make_source_guid());
    invisible_observer_info
        .client_visible_guids_like_cpp
        .insert(make_source_guid());
    registry.register_or_replace(victim_guid, victim_info, Default::default());
    registry.register_or_replace(
        invisible_observer_guid,
        invisible_observer_info,
        Default::default(),
    );

    let (plan, start_bytes, basic_go_bytes, _full_go_bytes) =
        make_creature_spell_runtime_plan_like_cpp(victim_guid);
    let plan_delivery = deliver_runtime_plan_like_cpp(&plan, &registry);
    assert_eq!(plan_delivery.events_seen, 1);
    assert_eq!(plan_delivery.candidates_seen, 2);
    assert_eq!(plan_delivery.candidates_queued, 1);
    assert_eq!(plan_delivery.candidates_skipped_distance, 1);

    assert!(
        drain_durable_creature_runtime_commands_like_cpp(&registry, invisible_observer_guid)
            .is_empty(),
        "out-of-range observer must not receive START or GO"
    );

    let victim_commands = drain_durable_creature_runtime_commands_like_cpp(&registry, victim_guid);
    let [SessionCommand::SendCreatureSpellCastIfVisibleLikeCpp(cast)] = victim_commands.as_slice()
    else {
        panic!("victim must retain one atomic START+GO command: {victim_commands:?}");
    };
    assert_eq!(cast.start_packet_bytes, start_bytes);
    assert_eq!(cast.go_packet_bytes, basic_go_bytes);
}
/// C++ selects recipients inside `SendSpellGo` from each viewer's
/// `HaveAtClient`, so a viewer that does not have the caster at client when
/// the cast resolves never gets a command — becoming visible afterwards
/// cannot deliver the older cast.
#[test]
fn creature_spell_plan_commits_have_at_client_at_resolution_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let victim_guid = ObjectGuid::create_player(1, 84);
    let unaware_guid = ObjectGuid::create_player(1, 85);
    let (victim_info, _victim_command_rx) =
        make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    let (unaware_info, _unaware_command_rx) =
        make_registry_player_like_cpp(571, 0, Position::new(25.0, 0.0, 0.0, 0.0), true);
    victim_info
        .client_visible_guids_like_cpp
        .insert(make_source_guid());
    let unaware_visibility = unaware_info.client_visible_guids_like_cpp.clone();
    registry.register_or_replace(victim_guid, victim_info, Default::default());
    registry.register_or_replace(unaware_guid, unaware_info, Default::default());

    let (plan, _start_bytes, _basic_go_bytes, _full_go_bytes) =
        make_creature_spell_runtime_plan_like_cpp(victim_guid);
    let plan_delivery = deliver_runtime_plan_like_cpp(&plan, &registry);

    assert_eq!(plan_delivery.candidates_seen, 2);
    assert_eq!(plan_delivery.candidates_queued, 1);
    assert_eq!(plan_delivery.candidates_skipped_not_visible, 1);
    assert_eq!(plan_delivery.candidates_skipped_distance, 0);

    // The caster becoming visible after the cast resolved must not conjure a
    // command that was never committed.
    unaware_visibility.insert(make_source_guid());
    assert!(
        drain_durable_creature_runtime_commands_like_cpp(&registry, unaware_guid).is_empty(),
        "a viewer that was not selected at commit time receives nothing"
    );
    assert_eq!(
        drain_durable_creature_runtime_commands_like_cpp(&registry, victim_guid).len(),
        1
    );
}
/// (6) MapBroadcastVisible: enqueues all players on the same map/instance
/// regardless of distance, but respects map/instance/in_world.
/// C++ anchor: WorldObject::SendMessageToSet map-wide broadcast path.
#[test]
fn map_broadcast_visible_ignores_distance_but_respects_map_instance_in_world_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();

    // In range player — correct map/instance.
    let in_guid = ObjectGuid::create_player(1, 10);
    let (in_info, in_rx) =
        make_registry_player_like_cpp(571, 0, Position::new(9999.0, 9999.0, 0.0, 0.0), true);
    registry.register_or_replace(in_guid, in_info, Default::default());

    // Wrong map.
    let wrong_map_guid = ObjectGuid::create_player(1, 11);
    let (wrong_map_info, wrong_map_rx) =
        make_registry_player_like_cpp(530, 0, Position::ZERO, true);
    registry.register_or_replace(wrong_map_guid, wrong_map_info, Default::default());

    // Not in world.
    let no_world_guid = ObjectGuid::create_player(1, 12);
    let (no_world_info, no_world_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, false);
    registry.register_or_replace(no_world_guid, no_world_info, Default::default());

    let event = wow_world::runtime_plan::RuntimeEvent {
        source_guid: make_source_guid(),
        recipients: wow_world::runtime_plan::RecipientRule::MapBroadcastVisible {
            map_id: 571,
            instance_id: 0,
        },
        packet_bytes: vec![0xCC],
    };
    let plan = wow_world::runtime_plan::RuntimePlan {
        events: vec![event],
    };
    let summary = deliver_runtime_plan_like_cpp(&plan, &registry);

    assert_eq!(summary.candidates_queued, 1);
    assert!(in_rx.try_recv().is_ok(), "valid player got command");
    assert!(wrong_map_rx.try_recv().is_err(), "wrong-map excluded");
    assert!(no_world_rx.try_recv().is_err(), "not-in-world excluded");
}
/// (7) ExplicitPlayer: command sent to exactly one GUID, no other sessions.
/// C++ anchor: WorldObject::SendMessageToSet explicit receiver path.
#[test]
fn explicit_player_routes_only_to_target_guid_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let target_guid = ObjectGuid::create_player(1, 20);
    let other_guid = ObjectGuid::create_player(1, 21);
    let (target_info, target_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    let (other_info, other_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    registry.register_or_replace(target_guid, target_info, Default::default());
    registry.register_or_replace(other_guid, other_info, Default::default());

    let event = wow_world::runtime_plan::RuntimeEvent {
        source_guid: make_source_guid(),
        recipients: wow_world::runtime_plan::RecipientRule::ExplicitPlayer(target_guid),
        packet_bytes: vec![0xDD],
    };
    let plan = wow_world::runtime_plan::RuntimePlan {
        events: vec![event],
    };
    let summary = deliver_runtime_plan_like_cpp(&plan, &registry);

    assert_eq!(summary.candidates_queued, 1);
    assert!(target_rx.try_recv().is_ok(), "target received command");
    assert!(other_rx.try_recv().is_err(), "other session NOT notified");
}
#[test]
fn runtime_directory_delivery_rejects_replaced_recipient_generation() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let guid = ObjectGuid::create_player(1, 22);
    let (first_info, first_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    registry.register_or_replace(guid, first_info, Default::default());
    let stale = registry.runtime_recipient(guid).expect("first recipient");

    let (second_info, second_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    let current = registry.register_or_replace(guid, second_info, Default::default());
    let command = SessionCommand::KickLikeCpp(wow_world::session::mailbox::KickLikeCppCommand {
        reason: "stale runtime delivery".to_string(),
    });

    assert_eq!(
        registry.try_send_current_command(stale.registration, command),
        Err(wow_world::session::directory::PlayerDirectorySendError::StaleRegistration)
    );
    assert!(first_rx.try_recv().is_err());
    assert!(second_rx.try_recv().is_err());

    registry
        .try_send_current_command(
            current,
            SessionCommand::KickLikeCpp(wow_world::session::mailbox::KickLikeCppCommand {
                reason: "current runtime delivery".to_string(),
            }),
        )
        .expect("current recipient remains addressable");
    assert!(second_rx.try_recv().is_ok());
}
/// (8) SelfOnly: NO broadcast global; increments self_only_skipped counter.
/// Guarantees SelfOnly events are not distributed to any registry session.
/// C++ anchor: WorldObject::SendMessageToSet — self-send path bypasses
/// MessageDistDeliverer entirely.
#[test]
fn self_only_does_not_broadcast_to_any_session_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    // Even with a matching player in registry, SelfOnly must NOT deliver.
    let guid = ObjectGuid::create_player(1, 30);
    let (info, command_rx) = make_registry_player_like_cpp(571, 0, Position::ZERO, true);
    registry.register_or_replace(guid, info, Default::default());

    let event = wow_world::runtime_plan::RuntimeEvent {
        source_guid: make_source_guid(),
        recipients: wow_world::runtime_plan::RecipientRule::SelfOnly,
        packet_bytes: vec![0xEE],
    };
    let plan = wow_world::runtime_plan::RuntimePlan {
        events: vec![event],
    };
    let summary = deliver_runtime_plan_like_cpp(&plan, &registry);

    assert_eq!(summary.self_only_skipped, 1, "must count skipped SelfOnly");
    assert_eq!(
        summary.candidates_queued, 0,
        "must NOT broadcast to registry"
    );
    assert_eq!(summary.candidates_seen, 0, "no candidates should be seen");
    assert!(
        command_rx.try_recv().is_err(),
        "session must NOT receive command"
    );
}
/// (9) try_send on a full channel increments send_failed and does NOT block.
/// Backpressure requirement from Slice 4A.1b spec.
#[test]
fn full_command_channel_increments_send_failed_and_does_not_block_like_cpp() {
    let registry = PlayerRegistry::with_canonical_player_fixtures_like_cpp();
    let guid = ObjectGuid::create_player(1, 40);

    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(1);
    // Drop the receiver so try_send returns Err::Disconnected immediately.
    let (command_tx, command_rx) = flume::bounded::<SessionCommand>(1);
    drop(command_rx);

    let mut info = player_registration_fixture_like_cpp(send_tx, command_tx, "Full");
    info.placement.map_id = 571;
    info.placement.instance_id = 0;
    info.placement.is_in_world = true;
    info.placement.position = Position::ZERO;
    registry.register_or_replace(guid, info, Default::default());

    let event = make_nearby_visible_event_like_cpp(571, 0, Position::ZERO, 1000.0, false);
    let plan = wow_world::runtime_plan::RuntimePlan {
        events: vec![event],
    };
    let summary = deliver_runtime_plan_like_cpp(&plan, &registry);

    assert_eq!(
        summary.send_failed, 1,
        "disconnected channel counted as send_failed"
    );
    assert_eq!(summary.candidates_queued, 0);
}

#[test]
fn vmap_indoor_check_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("vmap.enableIndoorCheck = 1\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_VMAP_INDOOR_CHECK",
        false
    ));
}
#[test]
fn cast_unstuck_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("CastUnstuck = 0\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(!world_config_bool(&configs, "CONFIG_CAST_UNSTUCK", true));
}
#[test]
fn player_start_explored_and_reputation_use_cpp_world_config_keys() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str(
        "PlayerStart.MapsExplored = 1\nPlayerStart.AllReputation = 1\n",
    )
    .expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_START_ALL_EXPLORED",
        false
    ));
    assert!(world_config_bool(&configs, "CONFIG_START_ALL_REP", false));
}
#[test]
fn instance_ignore_raid_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("Instance.IgnoreRaid = 1\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_INSTANCE_IGNORE_RAID",
        false
    ));
}
#[test]
fn instance_ignore_level_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("Instance.IgnoreLevel = 1\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_INSTANCE_IGNORE_LEVEL",
        false
    ));
}
#[test]
fn account_instances_per_hour_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("AccountInstancesPerHour = 7\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert_eq!(
        world_config_u32(&configs, "CONFIG_MAX_INSTANCES_PER_HOUR", 5),
        7
    );
}

#[test]
fn quest_status_cleaner_policy_keeps_only_source_proven_modes() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");

    // CharacterDatabaseCleaner.cpp:30-62 returns before reading flags when disabled.
    wow_config::load_config_from_str("CleanCharacterDB = 0\nPersistentCharacterCleanFlags = 16\n")
        .expect("config should load");
    assert_eq!(
        quest_status_keep_abandoned_like_cpp(&wow_config::load_world_config_values()),
        Some(true)
    );

    // The cleaner post-mask `flags &= configuredPersistentFlags` clears the
    // Source QUESTSTATUS bit (Player.cpp:20146) when the configured mask omits it.
    wow_config::load_config_from_str("CleanCharacterDB = 1\nPersistentCharacterCleanFlags = 0\n")
        .expect("config should load");
    assert_eq!(
        quest_status_keep_abandoned_like_cpp(&wow_config::load_world_config_values()),
        Some(true)
    );

    // A mask that preserves QUESTSTATUS depends on the missing world_variable
    // cleaner state and must remain unresolved here.
    wow_config::load_config_from_str("CleanCharacterDB = 1\nPersistentCharacterCleanFlags = 16\n")
        .expect("config should load");
    assert_eq!(
        quest_status_keep_abandoned_like_cpp(&wow_config::load_world_config_values()),
        None
    );
}

#[test]
fn chat_fake_message_preventing_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("ChatFakeMessagePreventing = 1\n")
        .expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_CHAT_FAKE_MESSAGE_PREVENTING",
        false
    ));
}
#[test]
fn party_raid_warnings_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("PartyRaidWarnings = 1\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_CHAT_PARTY_RAID_WARNINGS",
        false
    ));
}
#[test]
fn party_invite_configs_use_cpp_world_config_keys() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("").expect("empty config should load");
    let defaults = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &defaults,
        "CONFIG_ALLOW_TWO_SIDE_INTERACTION_AUCTION",
        false
    ));

    wow_config::load_config_from_str(
        "GM.AllowInvite = 1\n\
         AllowTwoSide.Interaction.Group = 1\n\
         AllowTwoSide.Interaction.Auction = 0\n\
         PartyLevelReq = 12\n",
    )
    .expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(&configs, "CONFIG_ALLOW_GM_GROUP", false));
    assert!(world_config_bool(
        &configs,
        "CONFIG_ALLOW_TWO_SIDE_INTERACTION_GROUP",
        false
    ));
    assert!(!world_config_bool(
        &configs,
        "CONFIG_ALLOW_TWO_SIDE_INTERACTION_AUCTION",
        true
    ));
    assert_eq!(world_config_u32(&configs, "CONFIG_PARTY_LEVEL_REQ", 1), 12);
}

#[test]
fn stats_limits_use_cpp_world_config_keys_like_cpp() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("").expect("config should load");

    // C++ `World.cpp:1664-1668` defaults: disabled, every cap at 95.
    let configs = wow_config::load_world_config_values();
    let defaults = crate::stats_limits_like_cpp(&configs);
    assert_eq!(defaults, wow_data::StatsLimitsLikeCpp::default());

    wow_config::load_config_from_str(
        "Stats.Limits.Enable = 1\nStats.Limits.Dodge = 40\nStats.Limits.Parry = 50\n\
         Stats.Limits.Block = 60\nStats.Limits.Crit = 70\n",
    )
    .expect("config should load");
    let configs = wow_config::load_world_config_values();
    assert_eq!(
        crate::stats_limits_like_cpp(&configs),
        wow_data::StatsLimitsLikeCpp {
            enabled: true,
            dodge: 40.0,
            parry: 50.0,
            block: 60.0,
            crit: 70.0,
        }
    );
}

#[test]
fn quest_ignore_raid_uses_cpp_world_config_key() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    wow_config::load_config_from_str("Quests.IgnoreRaid = 1\n").expect("config should load");

    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_QUEST_IGNORE_RAID",
        false
    ));
}

#[test]
fn quest_tracker_uses_cpp_world_config_key_and_default() {
    let _guard = TEST_LOCK.lock().expect("test lock poisoned");
    let configs = wow_config::load_world_config_values();
    assert!(!world_config_bool(
        &configs,
        "CONFIG_QUEST_ENABLE_QUEST_TRACKER",
        false
    ));

    wow_config::load_config_from_str("Quests.EnableQuestTracker = 1\n")
        .expect("config should load");
    let configs = wow_config::load_world_config_values();
    assert!(world_config_bool(
        &configs,
        "CONFIG_QUEST_ENABLE_QUEST_TRACKER",
        false
    ));
}
