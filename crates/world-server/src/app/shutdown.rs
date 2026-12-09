use super::super::*;

pub(super) struct ShutdownSupervisionHandlesLikeCpp {
    pub world_runtime_state: Arc<WorldRuntimeStateLikeCpp>,
    pub login_db: Arc<LoginDatabase>,
    pub char_db: Arc<CharacterDatabase>,
    pub realm_id: u16,
    pub world_module_hooks: module_hooks::WorldModuleHooksLikeCpp,
    pub realm_list_update_handle: Option<tokio::task::JoinHandle<()>>,
    pub item_guid_allocator_advisory_lock: ItemGuidAllocatorAdvisoryLockLikeCpp,
    pub battle_pet_account_registry: Arc<BattlePetAccountRegistryLikeCpp>,
    pub active_session_registry: Arc<ActiveWorldSessionRegistryLikeCpp>,
    pub game_event_quest_complete_handle: tokio::task::JoinHandle<()>,
    pub realm_handle: tokio::task::JoinHandle<Result<()>>,
    pub instance_handle: tokio::task::JoinHandle<Result<()>>,
    pub realm_network_abort_handle: tokio::task::AbortHandle,
    pub instance_network_abort_handle: tokio::task::AbortHandle,
    pub respawn_db_producer_stop: Arc<AtomicBool>,
    pub respawn_db_writer_tx: RespawnDbWriterSenderLikeCpp,
    pub respawn_db_writer_handle: tokio::task::JoinHandle<()>,
    pub map_update_handle: tokio::task::JoinHandle<()>,
    pub ready_check_tick_handle: tokio::task::JoinHandle<()>,
    pub db_keepalive_handle: Option<tokio::task::JoinHandle<()>>,
    pub mail_auction_expiry_handle: tokio::task::JoinHandle<()>,
}

pub(super) async fn supervise_and_shutdown_like_cpp(
    handles: ShutdownSupervisionHandlesLikeCpp,
) -> Result<ExitCode> {
    let ShutdownSupervisionHandlesLikeCpp {
        world_runtime_state,
        login_db,
        char_db,
        realm_id,
        world_module_hooks,
        realm_list_update_handle,
        mut item_guid_allocator_advisory_lock,
        battle_pet_account_registry,
        active_session_registry,
        game_event_quest_complete_handle,
        mut realm_handle,
        mut instance_handle,
        realm_network_abort_handle,
        instance_network_abort_handle,
        respawn_db_producer_stop,
        respawn_db_writer_tx,
        mut respawn_db_writer_handle,
        mut map_update_handle,
        mut ready_check_tick_handle,
        db_keepalive_handle,
        mail_auction_expiry_handle,
    } = handles;

    let mut map_update_finished = false;
    let mut respawn_db_writer_finished = false;

    // Wait for shutdown signal or a supervised background task failure.
    tokio::select! {
        _ = shutdown_signal() => {
            world_runtime_state.stop_now_like_cpp(SHUTDOWN_EXIT_CODE_LIKE_CPP);
            info!("Shutdown signal received, stopping...");
        }
        result = &mut realm_handle => {
            match result {
                Ok(Ok(())) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Realm listener stopped unexpectedly");
                }
                Ok(Err(e)) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("{e:#}");
                }
                Err(e) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Realm listener task failed: {e}");
                }
            }
        }
        result = &mut instance_handle => {
            match result {
                Ok(Ok(())) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Instance listener stopped unexpectedly");
                }
                Ok(Err(e)) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("{e:#}");
                }
                Err(e) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Instance listener task failed: {e}");
                }
            }
        }
        result = &mut map_update_handle => {
            map_update_finished = true;
            match result {
                Ok(()) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Map update task stopped unexpectedly");
                }
                Err(e) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Map update task failed: {e}");
                }
            }
        }
        result = &mut ready_check_tick_handle => {
            match result {
                Ok(()) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Ready-check tick task stopped unexpectedly");
                }
                Err(e) => {
                    world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
                    tracing::error!("Ready-check tick task failed: {e}");
                }
            }
        }
        result = &mut respawn_db_writer_handle => {
            respawn_db_writer_finished = true;
            world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
            match result {
                Ok(()) => {
                    tracing::error!("Shared respawn DB writer stopped unexpectedly");
                }
                Err(e) => {
                    tracing::error!("Shared respawn DB writer task failed: {e}");
                }
            }
        }
        result = item_guid_allocator_advisory_lock.wait_until_lost_like_cpp() => {
            world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
            match result {
                Ok(()) => tracing::error!(
                    "Item GUID allocator advisory-lock monitor stopped unexpectedly"
                ),
                Err(error) => tracing::error!(
                    %error,
                    "Item GUID allocator advisory lock was lost; stopping before another GUID allocation"
                ),
            }
        }
    }

    // Close registration under the same mutex used by `try_register`. An
    // in-flight authenticated connection is therefore either already in the
    // KickAll snapshot or rejected, while C++ KickAll -> UpdateSessions ->
    // StopNetwork ordering remains intact.
    active_session_registry.begin_shutdown_like_cpp();
    let kick_summary = kick_all_sessions_like_cpp(&active_session_registry);
    info!(
        sessions_seen = kick_summary.sessions_seen,
        queued = kick_summary.queued,
        failed = kick_summary.send_failed,
        "Queued World::KickAll-style shutdown kicks"
    );
    if kick_summary.send_failed > 0 {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
        tracing::error!(
            failed = kick_summary.send_failed,
            "World::KickAll shutdown delivery failed; forcing terminal error status"
        );
    }
    let flush_summary = update_sessions_shutdown_flush_once_like_cpp(
        &active_session_registry,
        1,
        WORLD_SESSION_SHUTDOWN_FLUSH_TIMEOUT_LIKE_CPP,
    )
    .await;
    info!(
        sessions_seen = flush_summary.sessions_seen,
        queued = flush_summary.queued,
        failed = flush_summary.send_failed,
        acked = flush_summary.acked,
        ack_failed = flush_summary.ack_failed,
        ack_timeout = flush_summary.ack_timeout,
        disconnecting = flush_summary.disconnecting,
        "Ran World::UpdateSessions(1)-style shutdown flush"
    );
    if flush_summary.send_failed > 0
        || flush_summary.ack_failed > 0
        || flush_summary.ack_timeout > 0
    {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
        tracing::error!(
            send_failed = flush_summary.send_failed,
            ack_failed = flush_summary.ack_failed,
            ack_timeout = flush_summary.ack_timeout,
            "World::UpdateSessions shutdown flush was incomplete; forcing terminal error status"
        );
    }
    let network_stop_summary = stop_world_network_like_cpp([
        ("realm", &realm_network_abort_handle),
        ("instance", &instance_network_abort_handle),
    ]);
    info!(
        listeners = network_stop_summary.listeners,
        "Stopped world network listeners like C++ WorldSocketMgr::StopNetwork"
    );
    // Any session that could not receive/ack the explicit commands now sees
    // this cooperative stop at its next update boundary. Registration has
    // already been closed, so the registry can only drain from this point.
    active_session_registry.request_session_stop_like_cpp();
    let sessions_drained = active_session_registry
        .wait_until_empty_like_cpp(WORLD_SESSION_SHUTDOWN_DRAIN_TIMEOUT_LIKE_CPP)
        .await;
    info!(
        drained = sessions_drained,
        remaining = active_session_registry.len_like_cpp(),
        "Waited for task-owned sessions to unregister after shutdown flush"
    );
    if !sessions_drained {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
        let cancelled = active_session_registry.cancel_all_sessions_like_cpp();
        tracing::error!(
            remaining = active_session_registry.len_like_cpp(),
            cancelled,
            "World-session shutdown grace period expired; force-cancelling registered session futures"
        );
        let forced_sessions_drained = active_session_registry
            .wait_until_empty_like_cpp(WORLD_SESSION_FORCE_CANCEL_TIMEOUT_LIKE_CPP)
            .await;
        if !forced_sessions_drained {
            tracing::error!(
                remaining = active_session_registry.len_like_cpp(),
                timeout_ms = WORLD_SESSION_FORCE_CANCEL_TIMEOUT_LIKE_CPP.as_millis(),
                "Force-cancelled world sessions did not unregister before terminal timeout"
            );
        }
    }

    let battle_pet_operations_drained = battle_pet_account_registry
        .drain_like_cpp(WORLD_SESSION_SHUTDOWN_DRAIN_TIMEOUT_LIKE_CPP)
        .await;
    info!(
        drained = battle_pet_operations_drained,
        "Waited for cancellation-safe battle-pet persistence workers"
    );
    if !battle_pet_operations_drained {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
        tracing::error!(
            timeout_ms = WORLD_SESSION_SHUTDOWN_DRAIN_TIMEOUT_LIKE_CPP.as_millis(),
            "Battle-pet persistence workers did not drain before the shutdown deadline"
        );
    }

    // Quiesce sessions before closing respawn persistence. Each enabled
    // producer observes this flag on its next interval, performs one final
    // tick to consume state such as `save_respawn_requested`, then returns.
    respawn_db_producer_stop.store(true, Ordering::Release);
    let map_update_stopped = stop_respawn_db_producer_like_cpp(
        "canonical-map-update",
        &mut map_update_handle,
        map_update_finished,
    )
    .await;
    if !map_update_stopped {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
    }

    // Close the producer-visible mailbox explicitly after both producers have
    // stopped. This makes existing backoff immediately due, rejects any late
    // submission from an aborted blocking tick, and lets the writer drain the
    // latest retained operation for every spawn key.
    respawn_db_writer_tx.close_like_cpp();
    drop(respawn_db_writer_tx);

    // A bounded writer retry failure is explicit and makes shutdown non-zero
    // instead of silently losing acknowledged persistence work. The writer
    // has already been draining concurrently during the session flush.
    if !drain_respawn_db_writer_like_cpp(&mut respawn_db_writer_handle, respawn_db_writer_finished)
        .await
    {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
    }

    game_event_quest_complete_handle.abort();
    mail_auction_expiry_handle.abort();
    if let Some(db_keepalive_handle) = db_keepalive_handle {
        db_keepalive_handle.abort();
    }
    if let Some(realm_list_update_handle) = realm_list_update_handle {
        realm_list_update_handle.abort();
    }

    if let Err(e) = clear_online_accounts_like_cpp(&login_db, char_db.as_ref(), realm_id).await {
        tracing::error!("Failed to clear online account state for realm {realm_id}: {e}");
    }

    let shutdown_script_summary = wow_script::lifecycle::on_shutdown_like_cpp();
    world_module_hooks.shutdown_like_cpp(world_runtime_state.get_exit_code_like_cpp());
    info!(
        callbacks = shutdown_script_summary.callbacks,
        "Ran ScriptMgr::OnShutdown-style lifecycle hooks"
    );

    if let Err(e) = set_realm_offline(&login_db, realm_id).await {
        tracing::error!("Failed to mark realm {realm_id} offline: {e}");
    }

    if let Err(error) = item_guid_allocator_advisory_lock.release_like_cpp().await {
        world_runtime_state.stop_now_like_cpp(ERROR_EXIT_CODE_LIKE_CPP);
        tracing::error!(%error, "Failed to release item GUID allocator advisory lock");
    }
    info!(
        exit_code = world_runtime_state.get_exit_code_like_cpp(),
        "World server stopped."
    );
    Ok(process_exit_code_like_cpp(
        world_runtime_state.get_exit_code_like_cpp(),
    ))
}
