// Copyright (c) 2026 alseif0x
//! Wave 2 runtime stability and deadlock-prevention regression contracts.

#[test]
fn guid_allocator_reads_sel_max_guid_after_advisory_lock_as_u64_without_swallowing_errors() {
    let source = include_str!("../src/app/guid_allocators.rs");
    let lock_pos = source
        .find("ItemGuidAllocatorAdvisoryLockLikeCpp::acquire_like_cpp(")
        .expect("advisory lock acquisition must be present");
    let max_guid_pos = source
        .find("CharStatements::SEL_MAX_GUID")
        .expect("SEL_MAX_GUID query must be present");
    assert!(
        lock_pos < max_guid_pos,
        "SEL_MAX_GUID must execute after acquiring the CharacterDB advisory lock"
    );
    assert!(
        !source.contains("let max_val: u32"),
        "SEL_MAX_GUID must decode BIGINT UNSIGNED as u64, never u32"
    );
    assert!(
        !source.contains("Err(_) => 1i64"),
        "SEL_MAX_GUID must propagate DB errors instead of resetting counter to 1"
    );
}

#[test]
fn shutdown_supervision_selects_on_runtime_stop_and_finalization_never_kills_realm() {
    let shutdown = include_str!("../src/app/shutdown.rs");
    assert!(
        shutdown.contains("world_runtime_state.wait_until_stopped_like_cpp()"),
        "supervise_and_shutdown_like_cpp must select on WorldRuntimeState stop notification"
    );

    let finalization = include_str!("../src/session_factory/finalization.rs");
    let finalization_prod = finalization
        .split("\n#[cfg(test)]")
        .next()
        .expect("finalization.rs must have production code");
    assert!(
        !finalization_prod.contains("begin_shutdown_like_cpp"),
        "single-session finalization failure must not close realm-wide admission"
    );
    assert!(
        !finalization_prod.contains("request_session_stop_like_cpp"),
        "single-session finalization failure must not kick all online players"
    );
    assert!(
        !finalization_prod.contains("std::future::pending"),
        "single-session finalization failure must not park forever in pending()"
    );
}

#[test]
fn character_pool_and_shutdown_timeouts_prevent_starvation_and_premature_cancel() {
    let config = include_str!("../src/bootstrap/config.rs");
    assert!(
        config.contains("if name == \"Character\""),
        "Character database pool size must reserve headroom for lifetime advisory lock"
    );

    let process = include_str!("../src/process.rs");
    assert!(
        process.contains(
            "WORLD_SESSION_SHUTDOWN_DRAIN_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(5)"
        ),
        "shutdown drain timeout must be raised to at least 5s"
    );
    assert!(
        process.contains(
            "WORLD_SESSION_FINALIZE_STEP_TIMEOUT_LIKE_CPP: Duration = Duration::from_secs(15)"
        ),
        "shutdown finalize step timeout must be raised to at least 15s"
    );
}
