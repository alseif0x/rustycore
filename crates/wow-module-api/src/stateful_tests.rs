// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for `#583` M0 stateful module contracts, executor
//! portability, incarnation fencing, lifecycle disposal, idempotent reward
//! receipts, and pre-decision XP policy composition.

use std::sync::Arc;

use crate::{
    ExecutorKind, HookFamily, IncarnationStamp, MAX_STATE_VALUE_BYTES, MAX_XP_FLAT_BONUS,
    MAX_XP_MULTIPLIER_PERCENT, ModuleDescriptor, ModuleHooks, ModuleId, ModuleRegistrationError,
    ModuleRegistry, ModuleStateError, ModuleStateStore, ModuleVersion, ObjectGuid, RewardAdmission,
    RewardReceiptKey, RewardReceiptLedger, RewardReceiptStatus, StateFormatVersion, StateKey,
    StateLifecycleEvent, StatePortabilityError, StateScope, StateValue, XpGainSnapshot,
    XpGainSource, XpPolicyConflict, XpPolicyContribution, XpPolicyModule, XpPolicyTraceEntry,
    validate_state_portability,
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

struct FixedXpPolicy {
    contribution: XpPolicyContribution,
    exclusive: bool,
}

impl XpPolicyModule for FixedXpPolicy {
    fn is_exclusive_xp_policy(&self) -> bool {
        self.exclusive
    }

    fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        self.contribution
    }
}

struct PanickingXpPolicy;

impl XpPolicyModule for PanickingXpPolicy {
    fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        panic!("simulated xp policy bug");
    }
}

#[test]
fn state_portability_allows_portable_executor_switch_and_rejects_incompatible_ones() {
    let id = ModuleId::new("sample.stateful").unwrap();
    let v1_portable = StateFormatVersion {
        major: 1,
        minor: 0,
        portable: true,
    };
    let v1_minor_up_portable = StateFormatVersion {
        major: 1,
        minor: 2,
        portable: true,
    };
    let v1_bound = StateFormatVersion {
        major: 1,
        minor: 0,
        portable: false,
    };
    let v2_portable = StateFormatVersion {
        major: 2,
        minor: 0,
        portable: true,
    };

    // Portable Native <-> Wasm with same major and non-regressing minor succeeds.
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            v1_portable,
            ExecutorKind::Wasm,
            v1_minor_up_portable,
        ),
        Ok(())
    );
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Wasm,
            v1_portable,
            ExecutorKind::Native,
            v1_portable,
        ),
        Ok(())
    );
    // Same executor with executor-bound format succeeds.
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            v1_bound,
            ExecutorKind::Native,
            v1_bound,
        ),
        Ok(())
    );

    // Switching executor when either side is non-portable fails closed.
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            v1_bound,
            ExecutorKind::Wasm,
            v1_portable,
        ),
        Err(StatePortabilityError::UnsupportedExecutorSwitch {
            module_id: id.clone(),
            from: ExecutorKind::Native,
            to: ExecutorKind::Wasm,
        })
    );

    // Major version mismatch and minor downgrade fail closed.
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            v1_portable,
            ExecutorKind::Native,
            v2_portable,
        ),
        Err(StatePortabilityError::IncompatibleStateVersion {
            module_id: id.clone(),
            stored: v1_portable,
            declared: v2_portable,
        })
    );
    assert_eq!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            v1_minor_up_portable,
            ExecutorKind::Native,
            v1_portable,
        ),
        Err(StatePortabilityError::IncompatibleStateVersion {
            module_id: id,
            stored: v1_minor_up_portable,
            declared: v1_portable,
        })
    );
}

#[test]
fn state_store_enforces_incarnation_fencing_isolation_and_bounds() {
    let mut store = ModuleStateStore::new();
    let mod_a = ModuleId::new("mod.alpha").unwrap();
    let mod_b = ModuleId::new("mod.beta").unwrap();
    let key = StateKey::new("streak.count").unwrap();
    let guid = ObjectGuid::create_player(1, 42);
    let inc1 = IncarnationStamp {
        guid,
        incarnation: 1,
    };
    let inc2 = IncarnationStamp {
        guid,
        incarnation: 2,
    };

    // Unregistered incarnation fails closed.
    assert_eq!(
        store.set(
            &mod_a,
            StateScope::Incarnation(inc1),
            key.clone(),
            StateValue::U64(1),
        ),
        Err(ModuleStateError::StaleIncarnation {
            guid,
            expected: None,
            actual: 1,
        })
    );

    store.register_incarnation(inc1).unwrap();
    store
        .set(
            &mod_a,
            StateScope::Incarnation(inc1),
            key.clone(),
            StateValue::U64(7),
        )
        .unwrap();
    // Module namespaces are strictly isolated.
    assert_eq!(
        store.get(&mod_b, &StateScope::Incarnation(inc1), &key),
        Ok(None)
    );
    assert_eq!(
        store.get(&mod_a, &StateScope::Incarnation(inc1), &key),
        Ok(Some(&StateValue::U64(7)))
    );

    // Payload exceeding MAX_STATE_VALUE_BYTES fails closed.
    assert_eq!(
        store.set(
            &mod_a,
            StateScope::Incarnation(inc1),
            StateKey::new("blob").unwrap(),
            StateValue::Bytes(vec![0u8; MAX_STATE_VALUE_BYTES + 1]),
        ),
        Err(ModuleStateError::PayloadTooLarge {
            len: MAX_STATE_VALUE_BYTES + 1,
            limit: MAX_STATE_VALUE_BYTES,
        })
    );

    // Advancing incarnation disposes inc1 state and rejects stale inc1 access or re-registration.
    store.register_incarnation(inc2).unwrap();
    assert_eq!(
        store.get(&mod_a, &StateScope::Incarnation(inc1), &key),
        Err(ModuleStateError::StaleIncarnation {
            guid,
            expected: Some(2),
            actual: 1,
        })
    );
    assert_eq!(
        store.register_incarnation(inc1),
        Err(ModuleStateError::StaleIncarnation {
            guid,
            expected: Some(2),
            actual: 1,
        })
    );
    assert_eq!(
        store.get(&mod_a, &StateScope::Incarnation(inc2), &key),
        Ok(None)
    );

    // After despawn, neither inc2 access nor resurrecting inc2 succeeds.
    store.apply_lifecycle_event(StateLifecycleEvent::EntityDespawn(guid));
    assert_eq!(
        store.register_incarnation(inc2),
        Err(ModuleStateError::StaleIncarnation {
            guid,
            expected: Some(2),
            actual: 2,
        })
    );
    assert_eq!(
        store.get(&mod_a, &StateScope::Incarnation(inc2), &key),
        Err(ModuleStateError::StaleIncarnation {
            guid,
            expected: None,
            actual: 2,
        })
    );
}

#[test]
fn state_store_disposes_ephemeral_scopes_while_preserving_durable_state() {
    let mut store = ModuleStateStore::new();
    let module = ModuleId::new("mod.encounters").unwrap();
    let key = StateKey::new("flag").unwrap();
    let player_guid = ObjectGuid::create_player(1, 99);
    let inc = IncarnationStamp {
        guid: player_guid,
        incarnation: 5,
    };
    store.register_incarnation(inc).unwrap();

    let inc_scope = StateScope::Incarnation(inc);
    let enc_scope = StateScope::Encounter {
        map_id: 533,
        instance_id: 12,
        encounter_id: 1107,
    };
    let map_scope = StateScope::MapInstance {
        map_id: 533,
        instance_id: 12,
    };
    let char_scope = StateScope::Character(99);
    let acct_scope = StateScope::Account(7);

    for scope in [inc_scope, enc_scope, map_scope, char_scope, acct_scope] {
        store
            .set(&module, scope, key.clone(), StateValue::Bool(true))
            .unwrap();
    }
    assert_eq!(store.len(), 5);

    // EncounterReset clears only matching Encounter scope.
    let removed = store.apply_lifecycle_event(StateLifecycleEvent::EncounterReset {
        map_id: 533,
        instance_id: 12,
        encounter_id: 1107,
    });
    assert_eq!(removed, 1);
    assert_eq!(store.get(&module, &enc_scope, &key), Ok(None));
    assert_eq!(
        store.get(&module, &map_scope, &key),
        Ok(Some(&StateValue::Bool(true)))
    );

    // PlayerTransfer clears Incarnation scope but retains MapInstance, Character, Account.
    let removed = store.apply_lifecycle_event(StateLifecycleEvent::PlayerTransfer(player_guid));
    assert_eq!(removed, 1);
    assert_eq!(
        store.get(&module, &char_scope, &key),
        Ok(Some(&StateValue::Bool(true)))
    );

    // MapInstanceDestroyed clears MapInstance (and any remaining encounters in that instance).
    let removed = store.apply_lifecycle_event(StateLifecycleEvent::MapInstanceDestroyed {
        map_id: 533,
        instance_id: 12,
    });
    assert_eq!(removed, 1);
    assert_eq!(store.get(&module, &map_scope, &key), Ok(None));

    // ServerShutdown keeps durable Character and Account state intact.
    let removed = store.apply_lifecycle_event(StateLifecycleEvent::ServerShutdown);
    assert_eq!(removed, 0);
    assert_eq!(store.len(), 2);
    assert_eq!(
        store.get(&module, &char_scope, &key),
        Ok(Some(&StateValue::Bool(true)))
    );
    assert_eq!(
        store.get(&module, &acct_scope, &key),
        Ok(Some(&StateValue::Bool(true)))
    );
}

#[test]
fn reward_receipt_ledger_suppresses_duplicates_fences_unknown_commit_and_allows_rollback_retry() {
    let mut ledger = RewardReceiptLedger::new();
    let key = RewardReceiptKey {
        module_id: ModuleId::new("mod.bounty").unwrap(),
        character_guid: 500,
        operation_id: "kill:12345".to_owned(),
    };

    assert_eq!(ledger.begin(key.clone()), RewardAdmission::Admitted);
    assert_eq!(
        ledger.status(&key),
        Some(RewardReceiptStatus::PendingOrUnknown)
    );

    // In-flight or unknown COMMIT fails closed instead of granting twice.
    assert_eq!(
        ledger.begin(key.clone()),
        RewardAdmission::FencedPendingOrUnknown
    );

    // Confirmed rollback makes the same key cleanly retryable.
    ledger.mark_rolled_back(&key);
    assert_eq!(ledger.status(&key), Some(RewardReceiptStatus::RolledBack));
    assert_eq!(ledger.begin(key.clone()), RewardAdmission::Admitted);

    // Confirmed commit suppresses all future retries.
    ledger.mark_committed(&key);
    assert_eq!(ledger.status(&key), Some(RewardReceiptStatus::Committed));
    assert_eq!(ledger.begin(key), RewardAdmission::AlreadyCommitted);
}

#[test]
fn registry_rejects_duplicate_ids_across_executors_and_conflicting_exclusive_xp_policies() {
    let mut registry = ModuleRegistry::new();
    let policy_a = Arc::new(FixedXpPolicy {
        contribution: XpPolicyContribution::MultiplyPercent(150),
        exclusive: true,
    });
    let policy_b = Arc::new(FixedXpPolicy {
        contribution: XpPolicyContribution::MultiplyPercent(200),
        exclusive: true,
    });

    registry
        .register_module(
            desc("xp.primary"),
            ModuleHooks::new()
                .executor(ExecutorKind::Native)
                .xp_policy(policy_a.clone()),
        )
        .unwrap();
    assert_eq!(
        registry.executor_of(&ModuleId::new("xp.primary").unwrap()),
        Some(ExecutorKind::Native)
    );

    // Duplicate ModuleId rejected even if the second registration targets Wasm.
    assert_eq!(
        registry.register_module(
            desc("xp.primary"),
            ModuleHooks::new()
                .executor(ExecutorKind::Wasm)
                .xp_policy(Arc::new(FixedXpPolicy {
                    contribution: XpPolicyContribution::Pass,
                    exclusive: false,
                })),
        ),
        Err(ModuleRegistrationError::DuplicateId {
            id: "xp.primary".to_owned(),
        })
    );

    // Second exclusive XP policy fails closed at registration before startup completes.
    assert_eq!(
        registry.register_module(
            desc("xp.secondary"),
            ModuleHooks::new()
                .executor(ExecutorKind::Wasm)
                .xp_policy(policy_b),
        ),
        Err(ModuleRegistrationError::ExclusivePolicyConflict {
            family: HookFamily::XpPolicy,
            existing: "xp.primary".to_owned(),
            incoming: "xp.secondary".to_owned(),
        })
    );
}

#[test]
fn xp_policy_dispatch_orders_deterministically_clamps_traces_and_isolates_panics() {
    let mut registry = ModuleRegistry::new();
    // Register in reverse ModuleId order to prove dispatch uses deterministic ModuleId order.
    registry
        .register_module(
            desc("mod.z_flat"),
            ModuleHooks::new()
                .executor(ExecutorKind::Wasm)
                .xp_policy(Arc::new(FixedXpPolicy {
                    contribution: XpPolicyContribution::FlatBonus(MAX_XP_FLAT_BONUS + 500),
                    exclusive: false,
                })),
        )
        .unwrap();
    registry
        .register_module(
            desc("mod.b_panic"),
            ModuleHooks::new().xp_policy(Arc::new(PanickingXpPolicy)),
        )
        .unwrap();
    registry
        .register_module(
            desc("mod.a_mult"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::MultiplyPercent(
                    MAX_XP_MULTIPLIER_PERCENT + 250,
                ),
                exclusive: false,
            })),
        )
        .unwrap();

    assert!(registry.handles(HookFamily::XpPolicy));
    assert_eq!(
        registry.executor_of(&ModuleId::new("mod.z_flat").unwrap()),
        Some(ExecutorKind::Wasm)
    );

    let snapshot = XpGainSnapshot {
        player_guid: ObjectGuid::create_player(1, 10),
        level: 60,
        base_xp: 200,
        source: XpGainSource::Kill,
    };

    // First dispatch: mod.a_mult (clamped 1000% => 2000), mod.b_panic (caught + disabled),
    // mod.z_flat (clamped +1_000_000 => 1_002_000).
    let res = registry.dispatch_xp_gain_policy(&snapshot).unwrap();
    assert_eq!(res.base_xp, 200);
    assert_eq!(res.final_xp, 2_000 + MAX_XP_FLAT_BONUS as u32);
    assert_eq!(res.disabled, vec![ModuleId::new("mod.b_panic").unwrap()]);
    assert!(registry.is_disabled(&ModuleId::new("mod.b_panic").unwrap()));
    assert_eq!(
        res.trace,
        vec![
            XpPolicyTraceEntry {
                module_id: ModuleId::new("mod.a_mult").unwrap(),
                contribution: XpPolicyContribution::MultiplyPercent(MAX_XP_MULTIPLIER_PERCENT),
                resulting_xp: 2_000,
            },
            XpPolicyTraceEntry {
                module_id: ModuleId::new("mod.z_flat").unwrap(),
                contribution: XpPolicyContribution::FlatBonus(MAX_XP_FLAT_BONUS),
                resulting_xp: 2_000 + MAX_XP_FLAT_BONUS as u32,
            },
        ]
    );

    // Second dispatch skips already-disabled panicking module cleanly.
    let res2 = registry.dispatch_xp_gain_policy(&snapshot).unwrap();
    assert!(res2.disabled.is_empty());
    assert_eq!(res2.final_xp, res.final_xp);
}

#[test]
fn xp_policy_dispatch_rejects_conflicting_runtime_exclusive_overrides() {
    let mut registry = ModuleRegistry::new();
    registry
        .register_module(
            desc("mod.first"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::ExclusiveOverride(500),
                exclusive: false,
            })),
        )
        .unwrap();
    registry
        .register_module(
            desc("mod.second"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::ExclusiveOverride(900),
                exclusive: false,
            })),
        )
        .unwrap();

    let snapshot = XpGainSnapshot {
        player_guid: ObjectGuid::create_player(1, 11),
        level: 70,
        base_xp: 100,
        source: XpGainSource::Quest,
    };

    assert_eq!(
        registry.dispatch_xp_gain_policy(&snapshot),
        Err(XpPolicyConflict {
            first_module: ModuleId::new("mod.first").unwrap(),
            second_module: ModuleId::new("mod.second").unwrap(),
        })
    );
}

#[test]
fn state_store_compare_and_set_rejects_stale_outer_write_after_nested_mutation() {
    let mut store = ModuleStateStore::new();
    let module = ModuleId::new("mod.encounter").unwrap();
    let scope = StateScope::Encounter {
        map_id: 576,
        instance_id: 4,
        encounter_id: 26763,
    };
    let key = StateKey::new("phase.counter").unwrap();

    // Initial insert via CAS expects absent key (None).
    let r1 = store
        .compare_and_set(&module, scope, key.clone(), None, StateValue::U64(1))
        .unwrap();
    assert_eq!(
        store.get_versioned(&module, &scope, &key),
        Ok(Some((r1, &StateValue::U64(1))))
    );

    // Outer callback reads r1, then a nested callback mutates the key to 2 (r2).
    let r2 = store
        .compare_and_set(&module, scope, key.clone(), Some(r1), StateValue::U64(2))
        .unwrap();
    assert!(r2 > r1);

    // Stale outer callback tries to write using r1 -> rejected without overwriting 2.
    assert_eq!(
        store.compare_and_set(&module, scope, key.clone(), Some(r1), StateValue::U64(99)),
        Err(ModuleStateError::StaleRevision {
            expected: r1,
            actual: r2,
        })
    );
    assert_eq!(
        store.get_versioned(&module, &scope, &key),
        Ok(Some((r2, &StateValue::U64(2))))
    );
}

#[test]
fn registry_atomic_hot_reload_swaps_generation_recovers_panics_and_preserves_state() {
    let mut registry = ModuleRegistry::new();
    let id = ModuleId::new("mod.hot").unwrap();
    let other_id = ModuleId::new("mod.other_excl").unwrap();

    // Register initial panicking module at generation 1.
    registry
        .register_module(
            desc("mod.hot"),
            ModuleHooks::new()
                .executor(ExecutorKind::Wasm)
                .xp_policy(Arc::new(PanickingXpPolicy)),
        )
        .unwrap();
    assert_eq!(registry.generation_of(&id), Some(1));

    // Persist state before reload to prove reload/unload keeps runtime state intact.
    let scope = StateScope::Character(42);
    let key = StateKey::new("reloads.survive").unwrap();
    registry
        .runtime()
        .set_state(&id, scope, key.clone(), StateValue::U64(777))
        .unwrap();

    let snapshot = XpGainSnapshot {
        player_guid: ObjectGuid::create_player(1, 42),
        level: 80,
        base_xp: 100,
        source: XpGainSource::Kill,
    };

    // First dispatch traps/panics -> module disabled.
    let first = registry.dispatch_xp_gain_policy(&snapshot).unwrap();
    assert_eq!(first.disabled, vec![id.clone()]);
    assert!(registry.is_disabled(&id));

    // Replacing unknown id fails with NotFound without touching existing modules.
    assert_eq!(
        registry.replace_module(
            desc("mod.missing"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::FlatBonus(10),
                exclusive: false,
            })),
        ),
        Err(ModuleRegistrationError::NotFound {
            id: "mod.missing".to_owned(),
        })
    );

    // Replacing with empty hooks fails closed and leaves generation 1 unchanged.
    assert_eq!(
        registry.replace_module(desc("mod.hot"), ModuleHooks::new()),
        Err(ModuleRegistrationError::NoHooks {
            id: "mod.hot".to_owned(),
        })
    );
    assert_eq!(registry.generation_of(&id), Some(1));
    assert!(registry.is_disabled(&id));

    // Register a separate exclusive owner so conflict checks on hot-replace are verified.
    registry
        .register_module(
            desc("mod.other_excl"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::ExclusiveOverride(500),
                exclusive: true,
            })),
        )
        .unwrap();
    assert_eq!(
        registry.replace_module(
            desc("mod.hot"),
            ModuleHooks::new().xp_policy(Arc::new(FixedXpPolicy {
                contribution: XpPolicyContribution::ExclusiveOverride(900),
                exclusive: true,
            })),
        ),
        Err(ModuleRegistrationError::ExclusivePolicyConflict {
            family: HookFamily::XpPolicy,
            existing: "mod.other_excl".to_owned(),
            incoming: "mod.hot".to_owned(),
        })
    );
    assert!(registry.unload_module(&other_id));

    // Healthy atomic hot-replace: generation 1 -> 2, executor switches to DynamicNative,
    // panic-disabled flag clears, and subsequent dispatches apply new behavior immediately.
    let gen2 = registry
        .replace_module(
            desc("mod.hot"),
            ModuleHooks::new()
                .executor(ExecutorKind::DynamicNative)
                .xp_policy(Arc::new(FixedXpPolicy {
                    contribution: XpPolicyContribution::FlatBonus(55),
                    exclusive: true,
                })),
        )
        .unwrap();
    assert_eq!(gen2, 2);
    assert_eq!(registry.generation_of(&id), Some(2));
    assert_eq!(registry.executor_of(&id), Some(ExecutorKind::DynamicNative));
    assert!(!registry.is_disabled(&id));

    // An exclusive owner can replace itself atomically without self-conflict.
    let gen3 = registry
        .replace_module(
            desc("mod.hot"),
            ModuleHooks::new()
                .executor(ExecutorKind::DynamicNative)
                .xp_policy(Arc::new(FixedXpPolicy {
                    contribution: XpPolicyContribution::FlatBonus(80),
                    exclusive: true,
                })),
        )
        .unwrap();
    assert_eq!(gen3, 3);
    let after = registry.dispatch_xp_gain_policy(&snapshot).unwrap();
    assert_eq!(after.final_xp, 180);

    // Unloading removes callbacks cleanly while preserving runtime state ("disable is not purge").
    assert!(registry.unload_module(&id));
    assert!(!registry.unload_module(&id));
    assert!(registry.is_empty());
    assert_eq!(
        registry.runtime().get_state(&id, &scope, &key),
        Ok(Some(StateValue::U64(777)))
    );

    // Upsert re-registers cleanly at generation 1.
    let gen_new = registry
        .upsert_module(
            desc("mod.hot"),
            ModuleHooks::new()
                .executor(ExecutorKind::Wasm)
                .xp_policy(Arc::new(FixedXpPolicy {
                    contribution: XpPolicyContribution::MultiplyPercent(200),
                    exclusive: false,
                })),
        )
        .unwrap();
    assert_eq!(gen_new, 1);
    assert_eq!(
        registry
            .dispatch_xp_gain_policy(&snapshot)
            .unwrap()
            .final_xp,
        200
    );

    // State portability enforces portable=true across Native <-> DynamicNative <-> Wasm.
    let bound = StateFormatVersion {
        major: 1,
        minor: 0,
        portable: false,
    };
    let portable = StateFormatVersion {
        major: 1,
        minor: 0,
        portable: true,
    };
    assert!(
        validate_state_portability(
            &id,
            ExecutorKind::Native,
            bound,
            ExecutorKind::DynamicNative,
            bound
        )
        .is_err()
    );
    assert!(
        validate_state_portability(
            &id,
            ExecutorKind::Wasm,
            portable,
            ExecutorKind::DynamicNative,
            portable
        )
        .is_ok()
    );
}
