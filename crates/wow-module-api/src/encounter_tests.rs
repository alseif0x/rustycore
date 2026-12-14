// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused tests for `#583` M2 host runtime lifecycle disposal, encounter
//! read-after-action, partial effects before failed summon, synchronous
//! `JustSummoned` callback reentry without live mutable borrows, stale outer
//! CAS rejection, timer/reset/despawn cleanup, and two modules sharing an
//! encounter scope.

use std::sync::Arc;

use crate::{
    EncounterActionError, EncounterCommittedEffect, EncounterHost, EncounterId, ExecutorKind,
    MAX_ENCOUNTER_ACTIONS_PER_STEP, MAX_ENCOUNTER_REENTRY_DEPTH, ModuleDescriptor, ModuleHooks,
    ModuleId, ModuleRegistry, ModuleStateError, ModuleVersion, ObjectGuid, PlayerHook,
    PlayerLoginModule, PlayerLoginSnapshot, PlayerLogoutSnapshot, PlayerModule, RewardAdmission,
    RewardReceiptKey, ScopedEffects, StateFormatVersion, StateKey, StateLifecycleEvent,
    StatePortabilityError, StateScope, StateValue, WorldShutdownSnapshot,
};

fn desc(id: &str) -> ModuleDescriptor {
    ModuleDescriptor::new(
        id,
        ModuleVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        id,
    )
    .expect("valid test descriptor")
}

struct NoopLoginAndLogout;

impl PlayerLoginModule for NoopLoginAndLogout {
    fn on_player_login(&self, _snapshot: &PlayerLoginSnapshot, _effects: &mut ScopedEffects<'_>) {}
}

impl PlayerModule for NoopLoginAndLogout {
    fn enabled_hooks(&self) -> &'static [PlayerHook] {
        &[PlayerHook::Logout]
    }
}

#[test]
fn encounter_read_after_action_reentry_and_stale_outer_cas_rejection() {
    let registry = ModuleRegistry::new();
    let host = EncounterHost::new(Arc::clone(registry.runtime()));
    let module = ModuleId::new("boss.anomalus").unwrap();
    let encounter = EncounterId {
        map_id: 576,
        instance_id: 1,
        encounter_id: 26763,
    };
    let phase_key = StateKey::new("rift.phase").unwrap();
    let rifts_key = StateKey::new("rifts.summoned").unwrap();

    let mut step = host.begin_step(&module, encounter);
    let r1 = step
        .compare_and_set_state(phase_key.clone(), None, StateValue::U64(1))
        .unwrap();
    // Read-after-action observes the write immediately.
    assert_eq!(
        step.get_state_versioned(&phase_key),
        Ok(Some((r1, StateValue::U64(1))))
    );

    // Emit partial text effect, then summon creature whose synchronous JustSummoned
    // callback re-enters EncounterStepContext with NO live mutable borrow held.
    step.emit_text("Chaos Rift opening!").unwrap();
    let summon_stamp = step
        .summon_creature(26918, true, |nested, stamp| {
            assert_eq!(nested.reentry_depth(), 1);
            // Nested callback reads outer phase state, mutates it to phase 2, and records summon count.
            assert_eq!(nested.get_state(&phase_key)?, Some(StateValue::U64(1)));
            let r2 =
                nested.compare_and_set_state(phase_key.clone(), Some(r1), StateValue::U64(2))?;
            assert!(r2 > r1);
            nested.set_state(rifts_key.clone(), StateValue::U64(stamp.incarnation))?;
            Ok(())
        })
        .unwrap();

    // Outer caller immediately observes the nested mutation (read-after-action).
    let (current_rev, current_val) = step
        .get_state_versioned(&phase_key)
        .unwrap()
        .expect("phase state present");
    assert_eq!(current_val, StateValue::U64(2));
    assert!(current_rev > r1);
    assert_eq!(
        step.get_state(&rifts_key),
        Ok(Some(StateValue::U64(summon_stamp.incarnation)))
    );

    // Stale outer write using r1 fails closed without overwriting nested value 2.
    assert_eq!(
        step.compare_and_set_state(phase_key.clone(), Some(r1), StateValue::U64(99)),
        Err(EncounterActionError::State(
            ModuleStateError::StaleRevision {
                expected: r1,
                actual: current_rev,
            }
        ))
    );
    assert_eq!(step.get_state(&phase_key), Ok(Some(StateValue::U64(2))));
}

#[test]
fn failed_summon_preserves_prior_partial_effects_like_boss_anomalus() {
    let registry = ModuleRegistry::new();
    let host = EncounterHost::new(Arc::clone(registry.runtime()));
    let module = ModuleId::new("boss.anomalus").unwrap();
    let encounter = EncounterId {
        map_id: 576,
        instance_id: 2,
        encounter_id: 26763,
    };
    let shield_key = StateKey::new("rift.shield").unwrap();

    let mut step = host.begin_step(&module, encounter);
    step.set_state(shield_key.clone(), StateValue::Bool(true))
        .unwrap();
    step.emit_text("Anomalus shields himself!").unwrap();

    let err = step
        .summon_creature(26918, false, |_nested, _stamp| {
            unreachable!("failed summon must never invoke JustSummoned")
        })
        .unwrap_err();
    assert_eq!(
        err,
        EncounterActionError::SummonFailed {
            entry: 26918,
            reason: "map refused creature summon",
        }
    );

    // Partial state and text emitted before the failed summon remain committed.
    assert_eq!(
        step.get_state(&shield_key),
        Ok(Some(StateValue::Bool(true)))
    );
    assert_eq!(
        host.committed_effects(),
        vec![EncounterCommittedEffect::Text {
            module_id: module,
            encounter,
            text: "Anomalus shields himself!".to_owned(),
        }]
    );
}

#[test]
fn encounter_timers_reset_despawn_and_two_modules_sharing_scope_stay_isolated() {
    let registry = ModuleRegistry::new();
    let host = EncounterHost::new(Arc::clone(registry.runtime()));
    let mod_a = ModuleId::new("encounter.alpha").unwrap();
    let mod_b = ModuleId::new("encounter.beta").unwrap();
    let encounter = EncounterId {
        map_id: 576,
        instance_id: 7,
        encounter_id: 26763,
    };
    let key = StateKey::new("counter").unwrap();

    {
        let mut step_a = host.begin_step(&mod_a, encounter);
        step_a.set_state(key.clone(), StateValue::U64(10)).unwrap();
        step_a.schedule_timer("alpha_tick", 500).unwrap();
        step_a.schedule_timer("alpha_enrage", 5_000).unwrap();
    }
    {
        let mut step_b = host.begin_step(&mod_b, encounter);
        step_b.set_state(key.clone(), StateValue::U64(20)).unwrap();
        step_b.schedule_timer("beta_pulse", 500).unwrap();
        // Module B cannot see Module A's value under the same key.
        assert_eq!(step_b.get_state(&key), Ok(Some(StateValue::U64(20))));
    }
    assert_eq!(
        host.begin_step(&mod_a, encounter).get_state(&key),
        Ok(Some(StateValue::U64(10)))
    );

    // Advance 500 ms -> both 500 ms timers fire in deterministic order; enrage stays pending.
    let due = host.advance_time_ms(500);
    assert_eq!(due.len(), 2);
    assert_eq!(due[0].tag, "alpha_tick");
    assert_eq!(due[1].tag, "beta_pulse");
    assert_eq!(host.pending_timer_count(), 1);

    // Resetting the encounter clears both modules' encounter state AND cancels pending timers.
    let (removed_state, cancelled_timers) = host.reset_encounter(encounter);
    assert_eq!(removed_state, 2);
    assert_eq!(cancelled_timers, 1);
    assert_eq!(host.pending_timer_count(), 0);
    assert_eq!(host.begin_step(&mod_a, encounter).get_state(&key), Ok(None));
    assert_eq!(host.begin_step(&mod_b, encounter).get_state(&key), Ok(None));
}

#[test]
fn encounter_enforces_reentry_depth_and_action_limits() {
    let registry = ModuleRegistry::new();
    let host = EncounterHost::new(Arc::clone(registry.runtime()));
    let module = ModuleId::new("mod.limits").unwrap();
    let encounter = EncounterId {
        map_id: 576,
        instance_id: 9,
        encounter_id: 1,
    };

    // Action budget enforcement.
    let mut step = host.begin_step(&module, encounter);
    for i in 0..MAX_ENCOUNTER_ACTIONS_PER_STEP {
        step.emit_text(format!("msg-{i}")).unwrap();
    }
    assert_eq!(
        step.emit_text("overflow"),
        Err(EncounterActionError::ActionLimitExceeded {
            limit: MAX_ENCOUNTER_ACTIONS_PER_STEP,
        })
    );

    // Reentry depth enforcement.
    fn recurse(
        step: &mut crate::EncounterStepContext<'_>,
        remaining: u8,
    ) -> Result<(), EncounterActionError> {
        step.summon_creature(1234, true, |nested, _| {
            if remaining == 0 {
                Ok(())
            } else {
                recurse(nested, remaining - 1)
            }
        })?;
        Ok(())
    }
    let mut deep_step = host.begin_step(&module, encounter);
    assert_eq!(
        recurse(&mut deep_step, MAX_ENCOUNTER_REENTRY_DEPTH + 1),
        Err(EncounterActionError::ReentryDepthExceeded {
            limit: MAX_ENCOUNTER_REENTRY_DEPTH,
        })
    );
}

#[test]
fn registry_runtime_host_drives_login_logout_shutdown_and_portability_gates() {
    let mut registry = ModuleRegistry::new();
    let module = Arc::new(NoopLoginAndLogout);
    registry
        .register_module(
            desc("mod.stateful"),
            ModuleHooks::new()
                .player_login(module.clone())
                .player(module),
        )
        .unwrap();

    let id = ModuleId::new("mod.stateful").unwrap();
    let key = StateKey::new("session.flag").unwrap();
    let player_guid = ObjectGuid::create_player(1, 555);
    let char_scope = StateScope::Character(555);

    // Portability gate records Native format and rejects non-portable switch to Wasm.
    let bound_v1 = StateFormatVersion {
        major: 1,
        minor: 0,
        portable: false,
    };
    registry
        .runtime()
        .activate_state_format(&id, ExecutorKind::Native, bound_v1)
        .unwrap();
    assert_eq!(
        registry
            .runtime()
            .activate_state_format(&id, ExecutorKind::Wasm, bound_v1),
        Err(StatePortabilityError::UnsupportedExecutorSwitch {
            module_id: id.clone(),
            from: ExecutorKind::Native,
            to: ExecutorKind::Wasm,
        })
    );

    // Login activates incarnation 1; store ephemeral + durable state.
    let _ = registry.dispatch_player_login_outcome(&PlayerLoginSnapshot {
        guid: player_guid,
        name: "Tester".to_owned(),
        race: 1,
        class: 1,
        level: 80,
        map_id: 576,
        first_login: false,
    });
    let inc1 = crate::IncarnationStamp {
        guid: player_guid,
        incarnation: 1,
    };
    registry
        .runtime()
        .set_state(
            &id,
            StateScope::Incarnation(inc1),
            key.clone(),
            StateValue::Bool(true),
        )
        .unwrap();
    registry
        .runtime()
        .set_state(&id, char_scope, key.clone(), StateValue::U64(42))
        .unwrap();

    // Reward receipt fence works through registry.runtime().
    let receipt = RewardReceiptKey {
        module_id: id.clone(),
        character_guid: 555,
        operation_id: "boss:26763:kill".to_owned(),
    };
    assert_eq!(
        registry.runtime().begin_reward_receipt(receipt.clone()),
        RewardAdmission::Admitted
    );
    registry.runtime().commit_reward_receipt(&receipt);
    assert_eq!(
        registry.runtime().begin_reward_receipt(receipt),
        RewardAdmission::AlreadyCommitted
    );

    // Logout automatically disposes ephemeral incarnation state while preserving durable Character state.
    let _ = registry.dispatch_player_logout(&PlayerLogoutSnapshot::new(
        player_guid,
        1,
        crate::LogoutReason::Disconnect,
    ));
    assert!(matches!(
        registry
            .runtime()
            .get_state(&id, &StateScope::Incarnation(inc1), &key),
        Err(ModuleStateError::StaleIncarnation { .. })
    ));
    assert_eq!(
        registry.runtime().get_state(&id, &char_scope, &key),
        Ok(Some(StateValue::U64(42)))
    );

    // World shutdown keeps durable Character state intact while clearing any remaining ephemeral scopes.
    let enc_scope = StateScope::Encounter {
        map_id: 576,
        instance_id: 1,
        encounter_id: 26763,
    };
    registry
        .runtime()
        .set_state(&id, enc_scope, key.clone(), StateValue::Bool(true))
        .unwrap();
    let _ = registry.dispatch_world_shutdown(&WorldShutdownSnapshot::new(0));
    assert_eq!(
        registry.runtime().get_state(&id, &enc_scope, &key),
        Ok(None)
    );
    assert_eq!(
        registry.runtime().get_state(&id, &char_scope, &key),
        Ok(Some(StateValue::U64(42)))
    );
    assert_eq!(
        registry.notify_lifecycle_event(StateLifecycleEvent::ServerShutdown),
        0
    );
}

#[test]
fn registry_encounter_host_shares_runtime_advances_on_world_tick_and_cleans_timers_on_lifecycle() {
    let registry = ModuleRegistry::new();
    let id = ModuleId::new("boss.anomalus").unwrap();
    let encounter = EncounterId {
        map_id: 576,
        instance_id: 7,
        encounter_id: 26763,
    };
    let phase_key = StateKey::new("phase").unwrap();

    // Registry's EncounterHost shares the exact same canonical ModuleRuntimeHost.
    assert!(Arc::ptr_eq(
        registry.runtime(),
        registry.encounter_host().runtime()
    ));

    let mut step = registry.encounter_host().begin_step(&id, encounter);
    step.compare_and_set_state(phase_key.clone(), None, StateValue::U64(1))
        .unwrap();
    let _t1 = step.schedule_timer("rift_phase", 500).unwrap();
    let _t2 = step.schedule_timer("enrage", 1_500).unwrap();
    assert_eq!(registry.encounter_host().pending_timer_count(), 2);
    assert_eq!(
        registry
            .runtime()
            .get_state(&id, &encounter.state_scope(), &phase_key),
        Ok(Some(StateValue::U64(1)))
    );

    // Production world.update tick advances EncounterHost clock and fires due timers.
    let _ = registry.dispatch_world_update_timed(&crate::WorldUpdateSnapshot::new(600, 1));
    assert_eq!(registry.encounter_host().now_ms(), 600);
    assert_eq!(registry.encounter_host().pending_timer_count(), 1);

    // EncounterReset lifecycle event disposes BOTH encounter state and remaining pending timers.
    let removed = registry.notify_lifecycle_event(StateLifecycleEvent::EncounterReset {
        map_id: encounter.map_id,
        instance_id: encounter.instance_id,
        encounter_id: encounter.encounter_id,
    });
    assert_eq!(removed, 1);
    assert_eq!(registry.encounter_host().pending_timer_count(), 0);
    assert_eq!(
        registry
            .runtime()
            .get_state(&id, &encounter.state_scope(), &phase_key),
        Ok(None)
    );

    // MapInstanceDestroyed also clears both state and timers in that map instance.
    let mut step2 = registry.encounter_host().begin_step(&id, encounter);
    step2
        .compare_and_set_state(phase_key.clone(), None, StateValue::U64(2))
        .unwrap();
    let _ = step2.schedule_timer("cleanup_check", 5_000).unwrap();
    let removed_inst = registry.notify_lifecycle_event(StateLifecycleEvent::MapInstanceDestroyed {
        map_id: 576,
        instance_id: 7,
    });
    assert_eq!(removed_inst, 1);
    assert_eq!(registry.encounter_host().pending_timer_count(), 0);
}
