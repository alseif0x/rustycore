// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Startup runtime assembly helpers split out of `app.rs`.

use super::super::*;

pub(super) struct WorldListenersStartupLikeCpp {
    pub(super) realm_handle: tokio::task::JoinHandle<Result<()>>,
    pub(super) instance_handle: tokio::task::JoinHandle<Result<()>>,
    pub(super) realm_network_abort_handle: tokio::task::AbortHandle,
    pub(super) instance_network_abort_handle: tokio::task::AbortHandle,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn spawn_and_bind_world_listeners_like_cpp(
    realm_addr: SocketAddr,
    instance_addr: SocketAddr,
    instance_port: u16,
    max_expansion: u8,
    realm_id: u16,
    login_db: &Arc<LoginDatabase>,
    account_lookup: &Arc<dyn wow_network::world_socket::AccountLookup>,
    world_listener_policy: WorldListenerPolicyLikeCpp,
    session_resources: &Arc<SessionResources>,
    session_mgr: &Arc<SessionManager>,
    live_terrain: &Arc<wow_world::terrain::LiveTerrainHeights>,
    canonical_map_manager: &SharedCanonicalMapManager,
    canonical_spawn_metadata: &SharedCanonicalSpawnMetadataLikeCpp,
    active_session_registry: &Arc<ActiveWorldSessionRegistryLikeCpp>,
    world_runtime_state: &Arc<WorldRuntimeStateLikeCpp>,
    battle_pet_account_registry: &Arc<
        wow_world_core::battle_pet_account::BattlePetAccountRegistryLikeCpp,
    >,
    mmap_runtime_config: &MMapRuntimeConfigLikeCpp,
    mmap_pathfinder: &Option<Arc<WorldMMapPathfinderWorkerLikeCpp>>,
    creature_aggro_config: &wow_world::session::CreatureAggroConfigLikeCpp,
) -> Result<WorldListenersStartupLikeCpp> {
    let (realm_listener_ready_tx, realm_listener_ready_rx) = tokio::sync::oneshot::channel();
    let (instance_listener_ready_tx, instance_listener_ready_rx) = tokio::sync::oneshot::channel();
    // Spawn realm listener (existing world listener)
    let realm_handle = tokio::spawn({
        let lookup = Arc::clone(account_lookup);
        let listener_policy = world_listener_policy;
        let resources = Arc::clone(session_resources);
        let mgr = Arc::clone(session_mgr);
        let session_terrain = Arc::clone(live_terrain);
        let canonical_map = Arc::clone(canonical_map_manager);
        let spawn_metadata = Arc::clone(canonical_spawn_metadata);
        let active_sessions = Arc::clone(active_session_registry);
        let runtime_state = Arc::clone(world_runtime_state);
        let battle_pet_accounts = Arc::clone(battle_pet_account_registry);
        let port = instance_port;
        let mmap_config = mmap_runtime_config.clone();
        let mmap_pathfinder = mmap_pathfinder.clone();
        let session_aggro_config = creature_aggro_config.clone();
        async move {
            wow_network::start_world_listener(
                realm_addr,
                lookup,
                listener_policy,
                move |account, pkt_rx, send_tx, send_write_fence_like_cpp, socket_timeouts| {
                    let resources = Arc::clone(&resources);
                    let mgr = Arc::clone(&mgr);
                    let session_terrain = Arc::clone(&session_terrain);
                    let canonical_map = Arc::clone(&canonical_map);
                    let spawn_metadata = Arc::clone(&spawn_metadata);
                    let active_sessions = Arc::clone(&active_sessions);
                    let runtime_state = Arc::clone(&runtime_state);
                    let mmap_pathfinder = mmap_pathfinder.clone();
                    let session_aggro_config = session_aggro_config.clone();
                    let battle_pet_accounts = Arc::clone(&battle_pet_accounts);
                    create_session(
                        account,
                        pkt_rx,
                        send_tx,
                        send_write_fence_like_cpp,
                        socket_timeouts,
                        resources,
                        mgr,
                        session_terrain,
                        canonical_map,
                        spawn_metadata,
                        port,
                        max_expansion,
                        mmap_config.clone(),
                        mmap_pathfinder,
                        active_sessions,
                        session_aggro_config,
                        runtime_state,
                        battle_pet_accounts,
                    )
                },
                realm_listener_ready_tx,
            )
            .await
            .context("Realm listener error")
        }
    });
    // Spawn instance listener
    let instance_handle = tokio::spawn({
        let mgr = Arc::clone(session_mgr);
        async move {
            wow_network::start_instance_listener(instance_addr, mgr, instance_listener_ready_tx)
                .await
                .context("Instance listener error")
        }
    });
    let realm_network_abort_handle = realm_handle.abort_handle();
    let instance_network_abort_handle = instance_handle.abort_handle();
    let (realm_listener_ready, instance_listener_ready) =
        tokio::join!(realm_listener_ready_rx, instance_listener_ready_rx);
    let listener_start_error = match (realm_listener_ready, instance_listener_ready) {
        (Ok(Ok(())), Ok(Ok(()))) => None,
        (Ok(Err(error)), _) => Some(format!("realm listener bind failed: {error}")),
        (_, Ok(Err(error))) => Some(format!("instance listener bind failed: {error}")),
        (Err(error), _) => Some(format!("realm listener readiness task failed: {error}")),
        (_, Err(error)) => Some(format!("instance listener readiness task failed: {error}")),
    };
    if let Some(error) = listener_start_error {
        stop_world_network_like_cpp([
            ("realm", &realm_network_abort_handle),
            ("instance", &instance_network_abort_handle),
        ]);
        bail!(error);
    }
    // Match C++ startup: bind both world listeners successfully before
    // clearing the realm's offline flag, but still do so before DB writers and
    // map/runtime producers begin.
    if let Err(error) = set_realm_online(login_db, realm_id).await {
        stop_world_network_like_cpp([
            ("realm", &realm_network_abort_handle),
            ("instance", &instance_network_abort_handle),
        ]);
        return Err(error);
    }
    Ok(WorldListenersStartupLikeCpp {
        realm_handle,
        instance_handle,
        realm_network_abort_handle,
        instance_network_abort_handle,
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_mail_and_maintenance_loop_like_cpp(
    world_configs: &wow_config::WorldConfigSet,
    char_db: &Arc<CharacterDatabase>,
    canonical_map_manager: &SharedCanonicalMapManager,
    player_mail_persistence_port: &Arc<dyn wow_persistence::PlayerMailPersistencePortLikeCpp>,
    auction_house: &Arc<wow_world_core::auction::AuctionHouseMgrLikeCpp>,
    player_registry: &Arc<PlayerRegistry>,
    guild_registry: &Arc<wow_social::guild::GuildRegistry>,
    periodic_calendar_registry: Arc<wow_social::calendar::CalendarRegistryLikeCpp>,
    periodic_calendar_port: Arc<dyn wow_persistence::CalendarPersistencePortLikeCpp>,
    map_corpse_persistence_port: &Arc<dyn wow_persistence::MapCorpsePersistencePortLikeCpp>,
    channel_registry: &Arc<wow_social::channel::ChannelRegistry>,
    channel_persistence_port: &Arc<dyn wow_persistence::ChannelPersistencePortLikeCpp>,
) -> tokio::task::JoinHandle<()> {
    wow_world_core::auction_expiry::spawn_mail_and_auction_expiry_loop_like_cpp(
        Arc::clone(player_mail_persistence_port),
        Arc::clone(auction_house),
        Arc::clone(player_registry),
        world_config_u32(world_configs, "CleanOldMailsTime", 4),
        Some(
            wow_world::build_periodic_quest_reset_hook_with_all_maintenance_like_cpp(
                Arc::clone(canonical_map_manager),
                Arc::new(wow_database::MariaDbPeriodicQuestResetAdapterLikeCpp::new(
                    Arc::clone(char_db),
                )),
                world_config_u8(world_configs, "Quests.DailyResetHour", 3),
                world_config_u8(world_configs, "Quests.WeeklyResetWDay", 3),
                Some(Arc::clone(guild_registry)),
                Some(Arc::new(
                    wow_database::MariaDbGuildPersistenceAdapterLikeCpp::new(Arc::clone(char_db)),
                )),
                Some(Arc::new(
                    wow_database::MariaDbGuildAchievementAdapterLikeCpp::new(Arc::clone(char_db)),
                )),
                Some((periodic_calendar_registry, periodic_calendar_port)),
                Some(wow_world::PeriodicCorpseDecayConfigLikeCpp {
                    corpse_port: Arc::clone(map_corpse_persistence_port),
                    bones_world_enabled: world_config_bool(
                        world_configs,
                        "Death.Bones.World",
                        true,
                    ),
                    bones_bg_enabled: world_config_bool(
                        world_configs,
                        "Death.Bones.BattlegroundOrArena",
                        true,
                    ),
                }),
                Some(wow_world::PeriodicChannelSaveConfigLikeCpp {
                    channel_registry: Arc::clone(channel_registry),
                    channel_port: Arc::clone(channel_persistence_port),
                    save_interval_minutes: wow_config::get_value_default(
                        "PreserveCustomChannelInterval",
                        5u32,
                    ),
                }),
            ),
        ),
    )
}
