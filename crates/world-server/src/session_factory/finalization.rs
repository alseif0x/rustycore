//! Whole-operation completion policy and fail-stop retention.
use super::*;

pub(super) fn completed_session_finalization(
    report: &Option<wow_world::FinalizationReport>,
) -> bool {
    finalization_disposition_can_release(report.as_ref().map(|report| report.disposition))
}

fn finalization_disposition_can_release(
    disposition: Option<wow_world::FinalizationDisposition>,
) -> bool {
    disposition == Some(wow_world::FinalizationDisposition::Complete)
}

/// Quarantine only the affected account session when finalization does not
/// reach `Complete`, leaving the rest of the realm running cleanly.
fn quarantine_unresolved_session(
    active_session_registry: &ActiveWorldSessionRegistryLikeCpp,
    world_runtime_state: &WorldRuntimeStateLikeCpp,
    account_id: u32,
    pending_finalization: Option<wow_world::session::mailbox::PendingWorldPhaseFinalizationLikeCpp>,
) {
    active_session_registry.quarantine_account_like_cpp(account_id);
    if active_session_registry.is_shutting_down_like_cpp() {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
    }
    if let Some(pending) = pending_finalization {
        let _ = pending.permit.interrupt_after_start_like_cpp();
    }
}

/// Test-only no-catalog finalization boundary. The production task uses the
/// catalog-bearing sibling; this wrapper keeps fail-stop lifecycle tests terse.
#[cfg(test)]
pub(super) async fn finalize_owned_world_session_like_cpp(
    session: WorldSession,
    outcome: WorldSessionRunOutcomeLikeCpp,
    account_id: u32,
    active_session_registration: ActiveWorldSessionRegistrationGuardLikeCpp,
    world_runtime_state: &WorldRuntimeStateLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    step_timeout: Duration,
) {
    finalize_owned_world_session_inner(
        session,
        outcome,
        account_id,
        active_session_registration,
        world_runtime_state,
        item_guid_generator,
        None,
        step_timeout,
    )
    .await;
}

pub(super) async fn finalize_owned_world_session_with_resurrection_catalogs(
    session: WorldSession,
    outcome: WorldSessionRunOutcomeLikeCpp,
    account_id: u32,
    active_session_registration: ActiveWorldSessionRegistrationGuardLikeCpp,
    world_runtime_state: &WorldRuntimeStateLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    resurrection_catalogs: wow_world_application::ResurrectionOperationCatalogs<'_>,
    step_timeout: Duration,
) {
    finalize_owned_world_session_inner(
        session,
        outcome,
        account_id,
        active_session_registration,
        world_runtime_state,
        item_guid_generator,
        Some(resurrection_catalogs),
        step_timeout,
    )
    .await;
}

async fn finalize_owned_world_session_inner(
    mut session: WorldSession,
    outcome: WorldSessionRunOutcomeLikeCpp,
    account_id: u32,
    active_session_registration: ActiveWorldSessionRegistrationGuardLikeCpp,
    world_runtime_state: &WorldRuntimeStateLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    resurrection_catalogs: Option<wow_world_application::ResurrectionOperationCatalogs<'_>>,
    step_timeout: Duration,
) {
    let pending_finalization = match outcome {
        WorldSessionRunOutcomeLikeCpp::FinalizeWorldPass(pending) => Some(pending),
        WorldSessionRunOutcomeLikeCpp::ForceCancelled => {
            tracing::error!(
                account_id,
                "Force-cancelled world session after shutdown grace period"
            );
            None
        }
        WorldSessionRunOutcomeLikeCpp::Finished => None,
    };
    let active_session_registry = Arc::clone(&active_session_registration.registry);
    let shutting_down = active_session_registry.is_shutting_down_like_cpp();
    let rename_drain = session.finish_character_rename_callbacks_like_cpp();
    let rename_finished = if shutting_down {
        run_world_session_shutdown_finalize_step_like_cpp(
            world_runtime_state,
            step_timeout,
            rename_drain,
        )
        .await
            == Some(true)
    } else {
        tokio::time::timeout(step_timeout, rename_drain)
            .await
            .unwrap_or(false)
    };
    let report = if rename_finished {
        let step = finalize_session(&mut session, item_guid_generator, resurrection_catalogs);
        let attempt = if shutting_down {
            run_world_session_shutdown_finalize_step_like_cpp(
                world_runtime_state,
                step_timeout,
                step,
            )
            .await
        } else {
            tokio::time::timeout(step_timeout, step).await.ok()
        };
        attempt.or_else(|| session.interrupt_finalization_like_cpp())
    } else {
        None
    };
    if !rename_finished || !completed_session_finalization(&report) {
        tracing::error!(
            account_id,
            rename_finished,
            ?report,
            "Finalization unresolved; quarantining account session without stopping realm"
        );
        quarantine_unresolved_session(
            &active_session_registry,
            world_runtime_state,
            account_id,
            pending_finalization,
        );
        return;
    }
    drop(session);
    drop(active_session_registration);
    if let Some(pending) = pending_finalization {
        pending.complete_like_cpp();
    }
}

fn finalize_session<'a>(
    session: &'a mut WorldSession,
    item_guid_generator: &'a wow_core::ObjectGuidGenerator,
    resurrection_catalogs: Option<wow_world_application::ResurrectionOperationCatalogs<'a>>,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = wow_world::FinalizationReport> + Send + 'a>>
{
    // One allocation per finalization keeps the complete gameplay call tree
    // out of the supervisor's future layout; cancellation still owns this
    // exact Session borrow and its outstanding persistence work.
    Box::pin(async move {
        match resurrection_catalogs {
            Some(catalogs) => {
                wow_world_application::finalize_session_with_resurrection_catalogs(
                    session,
                    wow_world::FinalizationMode::Disconnect,
                    item_guid_generator,
                    catalogs,
                )
                .await
            }
            None => {
                session
                    .finalize_session_with_generator_like_cpp(
                        wow_world::FinalizationMode::Disconnect,
                        item_guid_generator,
                    )
                    .await
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_world::FinalizationDisposition;

    #[test]
    fn shutdown_finalization_requires_whole_operation_completion() {
        assert!(finalization_disposition_can_release(Some(
            FinalizationDisposition::Complete
        )));
        for disposition in [
            None,
            Some(FinalizationDisposition::InProgress),
            Some(FinalizationDisposition::RetainAndEscalate),
        ] {
            assert!(!finalization_disposition_can_release(disposition));
        }
        assert!(!completed_session_finalization(&None));
    }

    #[tokio::test]
    async fn shutdown_timeout_does_not_authorize_independent_cleanup() {
        let runtime = WorldRuntimeStateLikeCpp::new();
        let result = run_world_session_shutdown_finalize_step_like_cpp(
            &runtime,
            Duration::from_millis(1),
            std::future::pending::<wow_world::FinalizationReport>(),
        )
        .await;
        assert!(!completed_session_finalization(&result));
        assert_eq!(runtime.get_exit_code_like_cpp(), ERROR_EXIT_CODE_LIKE_CPP);
        runtime.wait_until_stopped_like_cpp().await;
    }
}
