// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.227 end-to-end integration tests:
//! 1. Live `ChannelMgr` MariaDB persistence (`ChannelMgr::LoadFromDB` / `SaveToDB`),
//!    COMMIT-fenced flush/retry, `0x` hex ban-list bug-fix contract (`Channel.cpp:80`),
//!    preserved empty custom channels, and `CHAR_UPD_CHANNEL_USAGE` throttling.
//! 2. GM `.channel set ownership <channel> <on|off>` (`RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP = 465`),
//!    Admin-only RBAC gate, COMMIT-fenced DB persistence, and live ownership toggle.
//! 3. Guild, Officer, and Channel addon message routing (`ChatHandler.cpp:507-563`,
//!    `Guild::BroadcastAddonToGuild`, `Channel::AddonSay`), including rank rights,
//!    `IsAddonRegistered` sender self-delivery, ignore filtering (with moderator bypass),
//!    `ChannelGUID` vs case-insensitive `namePart` lookup, `ChannelGUID` wire flag on
//!    `SMSG_CHAT`, and `ChannelNotify(MUTED)` rejection.
//! 4. `CMSG_SEND_TEXT_EMOTE` -> `CriteriaTypeLikeCpp::DoEmote (54)` exact-asset
//!    achievement evaluation (`ChatHandler.cpp:718`, `CriteriaHandler.cpp:1561-1564`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    EmotesStore, EmotesTextEntry, EmotesTextStore, MapEntry, MapStore, RBAC_GROUP_ADMINISTRATOR,
    RBAC_GROUP_GAMEMASTER, RBAC_PERM_COMMAND_CHANNEL, RBAC_PERM_COMMAND_CHANNEL_SET,
    RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP, RbacCatalogLikeCpp,
};
use wow_entities::Player;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_persistence::{
    ChannelPersistenceOutcomeLikeCpp, ChannelPersistencePortLikeCpp, ChannelUsagePersistKeyLikeCpp,
    CustomChannelPersistRowLikeCpp, PersistenceFutureLikeCpp,
};
use wow_social::channel::{
    CPP_TEAM_ALLIANCE_LIKE_CPP, ChannelPlayerActionLikeCpp, ChannelRegistry, channel_member_flags,
    chat_notify, encode_channel_banned_list_like_cpp,
};
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world::{flush_due_custom_channels_like_cpp, hydrate_startup_custom_channels_like_cpp};
use wow_world_core::channel_persistence::install_global_channel_persistence_port_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SendAddonIfRegisteredLikeCppCommand, SessionCommand,
};
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, SessionHubHostLikeCpp,
};
use wow_world_social::{
    ChatHandlerCxLikeCpp, ChatModuleHookPortLikeCpp, LANG_ADDON_LIKE_CPP,
    LANG_ADDON_LOGGED_LIKE_CPP, SessionSocialLimits,
};
use wow_world_test_support::map_objects::shared_map_manager;

struct NoopChatHooks;
impl ChatModuleHookPortLikeCpp for NoopChatHooks {}

#[derive(Default)]
struct InMemoryChannelPort {
    seed_rows: Mutex<Vec<CustomChannelPersistRowLikeCpp>>,
    fail_writes: AtomicBool,
    purged_max_ages: Mutex<Vec<u32>>,
    deleted_keys: Mutex<Vec<ChannelUsagePersistKeyLikeCpp>>,
    saved_upserts: Mutex<Vec<CustomChannelPersistRowLikeCpp>>,
    saved_usage: Mutex<Vec<ChannelUsagePersistKeyLikeCpp>>,
    ownership_updates: Mutex<Vec<(String, bool)>>,
}

impl ChannelPersistencePortLikeCpp for InMemoryChannelPort {
    fn purge_old_channels_like_cpp(
        &self,
        max_age_secs: u32,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        self.purged_max_ages.lock().unwrap().push(max_age_secs);
        Box::pin(async { ChannelPersistenceOutcomeLikeCpp::Committed })
    }

    fn load_custom_channels_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CustomChannelPersistRowLikeCpp>, String>> {
        let rows = self.seed_rows.lock().unwrap().clone();
        Box::pin(async move { Ok(rows) })
    }

    fn delete_channels_like_cpp(
        &self,
        keys: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        self.deleted_keys.lock().unwrap().extend(keys);
        Box::pin(async { ChannelPersistenceOutcomeLikeCpp::Committed })
    }

    fn save_channel_batch_like_cpp(
        &self,
        upserts: Vec<CustomChannelPersistRowLikeCpp>,
        usage_updates: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        if self.fail_writes.load(Ordering::Relaxed) {
            return Box::pin(async {
                ChannelPersistenceOutcomeLikeCpp::PreCommitFailure("injected db error".into())
            });
        }
        self.saved_upserts.lock().unwrap().extend(upserts);
        self.saved_usage.lock().unwrap().extend(usage_updates);
        Box::pin(async { ChannelPersistenceOutcomeLikeCpp::Committed })
    }

    fn update_channel_ownership_like_cpp(
        &self,
        channel_name: String,
        ownership: bool,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        if self.fail_writes.load(Ordering::Relaxed) {
            return Box::pin(async {
                ChannelPersistenceOutcomeLikeCpp::PreCommitFailure("injected ownership fail".into())
            });
        }
        self.ownership_updates
            .lock()
            .unwrap()
            .push((channel_name, ownership));
        Box::pin(async { ChannelPersistenceOutcomeLikeCpp::Committed })
    }
}

struct SpawnedTestPlayer {
    session: WorldSession,
    inst_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
    cmd_rx: flume::Receiver<SessionCommand>,
    guid: ObjectGuid,
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    guilds: &Arc<GuildRegistry>,
    channels: &Arc<ChannelRegistry>,
    account_id: u32,
    security: u8,
    guid_counter: i64,
    name: &str,
) -> SpawnedTestPlayer {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };

    let (tx_inst, inst_rx) = flume::bounded(256);
    let (tx_realm, realm_rx) = flume::bounded(256);
    let (cmd_tx, cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.directory.channel_registry = Some(Arc::clone(channels));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        account_id,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    SpawnedTestPlayer {
        session,
        inst_rx,
        realm_rx,
        cmd_rx,
        guid,
    }
}

fn build_client_pkt(
    opcode: ClientOpcodes,
    write_body: impl FnOnce(&mut WorldPacket),
) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    write_body(&mut w);
    let mut raw = Vec::with_capacity(w.data().len());
    raw.extend_from_slice(&(opcode as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        let pkt = WorldPacket::from_bytes(&raw);
        let op = pkt.server_opcode();
        out.push((op, raw));
    }
    out
}

fn drain_addon_commands(
    rx: &flume::Receiver<SessionCommand>,
) -> Vec<SendAddonIfRegisteredLikeCppCommand> {
    let mut out = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        if let SessionCommand::SendAddonIfRegisteredLikeCpp(addon) = cmd {
            out.push(addon);
        }
    }
    out
}

fn encode_chat_addon_pkt(
    msg_type: ChatMsg,
    prefix: &str,
    text: &str,
    is_logged: bool,
) -> WorldPacket {
    build_client_pkt(ClientOpcodes::ChatAddonMessage, |pkt| {
        pkt.write_bits(prefix.len() as u32, 5);
        pkt.write_bits(text.len() as u32, 8);
        pkt.write_bit(is_logged);
        pkt.flush_bits();
        pkt.write_int32(msg_type as i32);
        pkt.write_string(prefix);
        pkt.write_string(text);
    })
}

fn encode_chat_addon_targeted_pkt(
    msg_type: ChatMsg,
    prefix: &str,
    text: &str,
    target: &str,
    channel_guid: ObjectGuid,
    is_logged: bool,
) -> WorldPacket {
    build_client_pkt(ClientOpcodes::ChatAddonMessage, |pkt| {
        pkt.write_bits(target.len() as u32, 9);
        pkt.write_bits(prefix.len() as u32, 5);
        pkt.write_bits(text.len() as u32, 8);
        pkt.write_bit(is_logged);
        pkt.flush_bits();
        pkt.write_int32(msg_type as i32);
        pkt.write_string(prefix);
        pkt.write_string(text);
        pkt.write_packed_guid(&channel_guid);
        pkt.write_string(target);
    })
}

fn encode_chat_say_pkt(text: &str) -> WorldPacket {
    build_client_pkt(ClientOpcodes::ChatMessageSay, |pkt| {
        pkt.write_int32(7); // Common
        pkt.write_bits(text.len() as u32, 11);
        pkt.write_bit(false);
        pkt.flush_bits();
        pkt.write_bytes(text.as_bytes());
    })
}

fn encode_text_emote_pkt(target: ObjectGuid, emote_id: i32) -> WorldPacket {
    build_client_pkt(ClientOpcodes::SendTextEmote, |pkt| {
        pkt.write_packed_guid(&target);
        pkt.write_int32(emote_id);
        pkt.write_int32(0);
        pkt.write_uint32(0);
        pkt.write_int32(0);
    })
}

#[derive(Debug)]
struct DecodedChatPkt {
    slash_cmd: u8,
    language: u32,
    prefix: String,
    channel: String,
    text: String,
    channel_guid: Option<ObjectGuid>,
}

fn decode_smsg_chat(raw: &[u8]) -> DecodedChatPkt {
    let mut pkt = WorldPacket::from_bytes(raw);
    assert_eq!(pkt.server_opcode(), Some(ServerOpcodes::Chat));
    pkt.skip_opcode();
    let slash_cmd = pkt.read_uint8().unwrap();
    let language = pkt.read_uint32().unwrap();
    let _sender = pkt.read_packed_guid().unwrap();
    let _guild = pkt.read_packed_guid().unwrap();
    let _acct = pkt.read_packed_guid().unwrap();
    let _target = pkt.read_packed_guid().unwrap();
    let _tv = pkt.read_uint32().unwrap();
    let _sv = pkt.read_uint32().unwrap();
    let _ach = pkt.read_int32().unwrap();
    let _disp = pkt.read_float().unwrap();
    let _spell = pkt.read_int32().unwrap();

    let sender_len = pkt.read_bits(11).unwrap() as usize;
    let target_len = pkt.read_bits(11).unwrap() as usize;
    let prefix_len = pkt.read_bits(5).unwrap() as usize;
    let channel_len = pkt.read_bits(7).unwrap() as usize;
    let text_len = pkt.read_bits(12).unwrap() as usize;
    let _chat_flags = pkt.read_bits(15).unwrap();
    let _hide = pkt.read_bit().unwrap();
    let _fake = pkt.read_bit().unwrap();
    let has_unused_801 = pkt.read_bit().unwrap();
    let has_channel_guid = pkt.read_bit().unwrap();

    let _sender_name = pkt.read_string(sender_len).unwrap();
    let _target_name = pkt.read_string(target_len).unwrap();
    let prefix = pkt.read_string(prefix_len).unwrap();
    let channel = pkt.read_string(channel_len).unwrap();
    let text = pkt.read_string(text_len).unwrap();
    if has_unused_801 {
        let _ = pkt.read_uint32().unwrap();
    }
    let channel_guid = if has_channel_guid {
        Some(pkt.read_packed_guid().unwrap())
    } else {
        None
    };
    DecodedChatPkt {
        slash_cmd,
        language,
        prefix,
        channel,
        text,
        channel_guid,
    }
}

async fn dispatch_with_catalogs(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .into_iter()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn channel_mgr_startup_hydration_and_commit_fenced_save_to_db_like_cpp() {
    let reg = ChannelRegistry::new();
    let port = InMemoryChannelPort::default();
    let banned_guid = ObjectGuid::create_player(1, 777);
    let alice = ObjectGuid::create_player(1, 101);
    let banned_hex = encode_channel_banned_list_like_cpp(&std::iter::once(banned_guid).collect());

    *port.seed_rows.lock().unwrap() = vec![
        CustomChannelPersistRowLikeCpp {
            name: "Raiders".into(),
            team: CPP_TEAM_ALLIANCE_LIKE_CPP,
            announce: false,
            ownership: false,
            password: "pw1".into(),
            banned_list: banned_hex,
        },
        CustomChannelPersistRowLikeCpp {
            name: "BadTeam".into(),
            team: 999,
            announce: true,
            ownership: true,
            password: String::new(),
            banned_list: String::new(),
        },
    ];

    // Disabled PreserveCustomChannels skips purge & load (`ChannelMgr.cpp:45-49`).
    let loaded_disabled =
        hydrate_startup_custom_channels_like_cpp(&reg, &port, 1, false, 14, false).await;
    assert_eq!(loaded_disabled, 0);
    assert!(port.purged_max_ages.lock().unwrap().is_empty());

    // Enabled PreserveCustomChannels purges `14 * 86400`, loads valid channel, deletes invalid team.
    let loaded = hydrate_startup_custom_channels_like_cpp(&reg, &port, 1, true, 14, false).await;
    assert_eq!(loaded, 1);
    assert_eq!(*port.purged_max_ages.lock().unwrap(), vec![14 * 86_400]);
    assert_eq!(
        *port.deleted_keys.lock().unwrap(),
        vec![ChannelUsagePersistKeyLikeCpp {
            name: "BadTeam".into(),
            team: 999
        }]
    );

    // Reloaded `0x...` hex ban entry blocks banned player (explicit fix over C++ Channel.cpp:80 typo).
    assert_eq!(
        reg.join_channel_like_cpp(1, 1, 0, 0, "Raiders", "pw1", banned_guid, "Bad".into(), 1)
            .unwrap_err(),
        chat_notify::BANNED
    );
    // Wrong password rejected.
    assert_eq!(
        reg.join_channel_like_cpp(1, 1, 0, 0, "Raiders", "wrong", alice, "Alice".into(), 1)
            .unwrap_err(),
        chat_notify::WRONG_PASSWORD
    );
    // Valid join succeeds with NO owner granted because `ownership == false`.
    let joined = reg
        .join_channel_like_cpp(1, 1, 0, 0, "Raiders", "pw1", alice, "Alice".into(), 1)
        .unwrap();
    assert!(!joined.announce);
    assert_eq!(joined.member_flags & channel_member_flags::OWNER, 0);

    // Create a brand-new custom channel "World", then leave so it is empty yet retained.
    let world_join = reg
        .join_channel_like_cpp(1, 1, 0, 0, "World", "", alice, "Alice".into(), 1)
        .unwrap();
    assert_ne!(world_join.member_flags & channel_member_flags::OWNER, 0);
    let _ = reg.leave_channel_like_cpp(1, "World", alice).unwrap();
    assert_eq!(reg.channel_ownership_like_cpp(1, "World"), Some(true));

    // COMMIT-fenced DB save failure keeps "World" dirty for retry.
    port.fail_writes.store(true, Ordering::Relaxed);
    let failed = flush_due_custom_channels_like_cpp(&reg, &port, 10_000, 5).await;
    assert!(!failed.committed);
    assert_eq!(failed.upserted_channels, 0);
    assert!(port.saved_upserts.lock().unwrap().is_empty());

    // Subsequent save succeeds: persists "World" (dirty) and "Raiders" (active usage).
    port.fail_writes.store(false, Ordering::Relaxed);
    let ok = flush_due_custom_channels_like_cpp(&reg, &port, 10_000, 5).await;
    assert!(ok.committed);
    assert_eq!(ok.upserted_channels, 1);
    assert_eq!(ok.usage_updated_channels, 1);
    {
        let upserts = port.saved_upserts.lock().unwrap();
        assert_eq!(upserts[0].name, "World");
        assert_eq!(upserts[0].team, CPP_TEAM_ALLIANCE_LIKE_CPP);
        assert!(upserts[0].ownership);
        let usages = port.saved_usage.lock().unwrap();
        assert_eq!(usages[0].name, "Raiders");
        assert_eq!(usages[0].team, CPP_TEAM_ALLIANCE_LIKE_CPP);
    }

    // Immediate back-to-back flush at same timestamp is a no-op (clean + throttled).
    let noop = flush_due_custom_channels_like_cpp(&reg, &port, 10_000, 5).await;
    assert!(!noop.committed);
    assert_eq!(noop.upserted_channels, 0);
    assert_eq!(noop.usage_updated_channels, 0);
}

#[tokio::test]
async fn gm_channel_set_ownership_rbac_and_commit_fence_like_cpp() {
    // Verify C++ RBAC hierarchy: 463/464/465 belong strictly to Administrator, not Gamemaster.
    let rbac = RbacCatalogLikeCpp::default_wotlk_like_cpp();
    let gm_perms = rbac.expand_permissions_like_cpp([RBAC_GROUP_GAMEMASTER]);
    let admin_perms = rbac.expand_permissions_like_cpp([RBAC_GROUP_ADMINISTRATOR]);
    assert!(!gm_perms.contains(&RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP));
    for perm in [
        RBAC_PERM_COMMAND_CHANNEL,
        RBAC_PERM_COMMAND_CHANNEL_SET,
        RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP,
    ] {
        assert!(admin_perms.contains(&perm));
    }

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let channels = Arc::new(ChannelRegistry::new());
    channels.set_preserve_custom_channels_like_cpp(true);

    let port = Arc::new(InMemoryChannelPort::default());
    install_global_channel_persistence_port_like_cpp(Some(port.clone()));

    let mut gm = spawn_player(
        &canonical, &registry, &guilds, &channels, 10, 2, 10, "GmUser",
    );
    let mut admin = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &channels,
        11,
        3,
        11,
        "AdminUser",
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    channels
        .join_channel_like_cpp(
            1,
            1,
            0,
            0,
            "TradeTest",
            "",
            admin.guid,
            "AdminUser".into(),
            1,
        )
        .unwrap();
    assert_eq!(
        channels.channel_ownership_like_cpp(1, "TradeTest"),
        Some(true)
    );

    // Security 2 (GM) lacks permission 465 -> live ownership stays true and DB untouched.
    dispatch_with_catalogs(
        &mut gm.session,
        &catalogs,
        ClientOpcodes::ChatMessageSay,
        encode_chat_say_pkt(".channel set ownership TradeTest off"),
    )
    .await;
    assert_eq!(
        channels.channel_ownership_like_cpp(1, "TradeTest"),
        Some(true)
    );
    assert!(port.ownership_updates.lock().unwrap().is_empty());

    // Security 3 (Admin) with injected DB failure -> COMMIT fence preserves live ownership = true.
    port.fail_writes.store(true, Ordering::Relaxed);
    dispatch_with_catalogs(
        &mut admin.session,
        &catalogs,
        ClientOpcodes::ChatMessageSay,
        encode_chat_say_pkt(".channel set ownership TradeTest off"),
    )
    .await;
    assert_eq!(
        channels.channel_ownership_like_cpp(1, "TradeTest"),
        Some(true)
    );

    // Security 3 (Admin) with DB commit -> updates DB + live channel ownership = false.
    port.fail_writes.store(false, Ordering::Relaxed);
    dispatch_with_catalogs(
        &mut admin.session,
        &catalogs,
        ClientOpcodes::ChatMessageSay,
        encode_chat_say_pkt(".channel set ownership TradeTest off"),
    )
    .await;
    assert_eq!(
        channels.channel_ownership_like_cpp(1, "TradeTest"),
        Some(false)
    );
    assert_eq!(
        *port.ownership_updates.lock().unwrap(),
        vec![("TradeTest".to_string(), false)]
    );

    // Leaving and rejoining preserved channel with ownership=false grants no OWNER flag.
    let _ = channels
        .leave_channel_like_cpp(1, "TradeTest", admin.guid)
        .unwrap();
    let rejoin = channels
        .join_channel_like_cpp(1, 1, 0, 0, "TradeTest", "", gm.guid, "GmUser".into(), 1)
        .unwrap();
    assert_eq!(rejoin.member_flags & channel_member_flags::OWNER, 0);

    install_global_channel_persistence_port_like_cpp(None);
}

#[tokio::test]
async fn guild_officer_and_channel_addon_routing_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let channels = Arc::new(ChannelRegistry::new());

    let mut leader = spawn_player(
        &canonical, &registry, &guilds, &channels, 20, 0, 20, "Leader",
    );
    let mut officer = spawn_player(
        &canonical, &registry, &guilds, &channels, 21, 0, 21, "Officer",
    );
    let mut regular = spawn_player(
        &canonical, &registry, &guilds, &channels, 22, 0, 22, "Regular",
    );

    let member_seed = |guid: ObjectGuid, account_id: u32, name: &str| GuildMemberSeed {
        guid,
        account_id,
        name: name.to_string(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 1519,
        online: true,
        now_unix: 1_750_000_000,
    };

    // Seed guild: Leader (rank 0), Officer (rank 1 = Officer, has OFFCHAT_LISTEN/SPEAK), Regular (rank 4 = Initiate).
    let _g = guilds
        .create_guild(
            "AddonGuild",
            member_seed(leader.guid, 20, "Leader"),
            1_750_000_000,
        )
        .unwrap();
    let _ = guilds.invite_member(leader.guid, officer.guid, "Officer", true, 1_750_000_000);
    let _ = guilds.accept_invite(member_seed(officer.guid, 21, "Officer"));
    let _ = guilds.assign_member_rank(leader.guid, officer.guid, 1, 1_750_000_000);
    let _ = guilds.invite_member(leader.guid, regular.guid, "Regular", true, 1_750_000_000);
    let _ = guilds.accept_invite(member_seed(regular.guid, 22, "Regular"));

    // Regular ignores Officer (used for both guild & channel ignore tests).
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let p = map.map_mut().get_typed_player_mut(regular.guid).unwrap();
        p.gameplay_state_mut()
            .social
            .ignore_guids
            .push(officer.guid);
    }

    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    // Officer sends logged Guild addon ("DBM" / "pull5").
    dispatch_with_catalogs(
        &mut officer.session,
        &catalogs,
        ClientOpcodes::ChatAddonMessage,
        encode_chat_addon_pkt(ChatMsg::Guild, "DBM", "pull5", true),
    )
    .await;

    // Officer self-delivers synchronously (filter disabled by default -> IsAddonRegistered == true).
    // C++ `Opcodes.cpp:1243`: `SMSG_CHAT` uses `CONNECTION_TYPE_REALM`.
    let officer_pkts = drain_packets(&officer.realm_rx);
    assert!(drain_packets(&officer.inst_rx).is_empty());
    assert_eq!(officer_pkts.len(), 1);
    let self_chat = decode_smsg_chat(&officer_pkts[0].1);
    assert_eq!(self_chat.slash_cmd, ChatMsg::Guild as u8);
    assert_eq!(self_chat.language, LANG_ADDON_LOGGED_LIKE_CPP);
    assert_eq!(self_chat.prefix, "DBM");
    assert_eq!(self_chat.text, "pull5");
    assert_eq!(self_chat.channel_guid, None);

    // Leader receives SendAddonIfRegisteredLikeCpp; Regular (ignoring Officer!) receives nothing.
    let leader_cmds = drain_addon_commands(&leader.cmd_rx);
    assert_eq!(leader_cmds.len(), 1);
    assert_eq!(leader_cmds[0].prefix, "DBM");
    assert!(drain_addon_commands(&regular.cmd_rx).is_empty());

    // Regular (rank 4, lacks OFFCHAT_SPEAK) cannot send Officer addon.
    dispatch_with_catalogs(
        &mut regular.session,
        &catalogs,
        ClientOpcodes::ChatAddonMessage,
        encode_chat_addon_pkt(ChatMsg::Officer, "OADD", "denied", false),
    )
    .await;
    assert!(drain_packets(&regular.realm_rx).is_empty());
    assert!(drain_packets(&regular.inst_rx).is_empty());
    assert!(drain_addon_commands(&leader.cmd_rx).is_empty());
    assert!(drain_addon_commands(&officer.cmd_rx).is_empty());

    // Leader sends Officer addon -> Officer receives LANG_ADDON, Regular (no OFFCHAT_LISTEN) does not.
    dispatch_with_catalogs(
        &mut leader.session,
        &catalogs,
        ClientOpcodes::ChatAddonMessage,
        encode_chat_addon_pkt(ChatMsg::Officer, "OADD", "ready", false),
    )
    .await;
    let leader_self = drain_packets(&leader.realm_rx);
    assert!(drain_packets(&leader.inst_rx).is_empty());
    assert_eq!(leader_self.len(), 1);
    let off_cmds = drain_addon_commands(&officer.cmd_rx);
    assert_eq!(off_cmds.len(), 1);
    let decoded_off = decode_smsg_chat(&off_cmds[0].packet_bytes);
    assert_eq!(decoded_off.slash_cmd, ChatMsg::Officer as u8);
    assert_eq!(decoded_off.language, LANG_ADDON_LIKE_CPP);
    assert_eq!(decoded_off.text, "ready");
    assert!(drain_addon_commands(&regular.cmd_rx).is_empty());

    // Channel addon routing: Leader (owner/mod), Officer, Regular join "RaidOps".
    let ch = channels
        .join_channel_like_cpp(1, 1, 0, 0, "RaidOps", "", leader.guid, "Leader".into(), 1)
        .unwrap();
    channels
        .join_channel_like_cpp(1, 1, 0, 0, "RaidOps", "", officer.guid, "Officer".into(), 1)
        .unwrap();
    channels
        .join_channel_like_cpp(1, 1, 0, 0, "RaidOps", "", regular.guid, "Regular".into(), 1)
        .unwrap();

    // Also make Regular ignore Leader to verify moderator bypass on Channel::AddonSay.
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let p = map.map_mut().get_typed_player_mut(regular.guid).unwrap();
        p.gameplay_state_mut().social.ignore_guids.push(leader.guid);
    }

    // Officer (non-mod) sends channel addon targeted by exact ChannelGUID -> Leader gets it with ChannelGUID, Regular ignores it.
    let policy = wow_world_core::session::ChatPolicyCatalogsLikeCpp::default();
    let mut officer_social = SessionSocialLimits::default();
    let mut leader_social = SessionSocialLimits::default();
    {
        let mut cx = ChatHandlerCxLikeCpp::new(
            SessionHubHostLikeCpp::hub_mut(&mut officer.session),
            &mut officer_social,
            &policy,
            &NoopChatHooks,
        );
        cx.handle_chat_addon_message_targeted_with_policy_like_cpp(encode_chat_addon_targeted_pkt(
            ChatMsg::Channel,
            "CHADD",
            "by-guid",
            "",
            ch.channel_guid,
            false,
        ))
        .await;
    }
    let _ = drain_packets(&officer.realm_rx);
    let _ = drain_packets(&officer.inst_rx);
    let leader_ch_cmds = drain_addon_commands(&leader.cmd_rx);
    assert_eq!(leader_ch_cmds.len(), 1);
    let ch_pkt = decode_smsg_chat(&leader_ch_cmds[0].packet_bytes);
    assert_eq!(ch_pkt.slash_cmd, ChatMsg::Channel as u8);
    assert_eq!(ch_pkt.channel, "RaidOps");
    assert_eq!(ch_pkt.text, "by-guid");
    assert_eq!(ch_pkt.channel_guid, Some(ch.channel_guid));
    assert!(drain_addon_commands(&regular.cmd_rx).is_empty());

    // Leader (moderator!) sends channel addon targeted by case-insensitive prefix "raid" -> bypasses Regular's ignore!
    {
        let mut cx = ChatHandlerCxLikeCpp::new(
            SessionHubHostLikeCpp::hub_mut(&mut leader.session),
            &mut leader_social,
            &policy,
            &NoopChatHooks,
        );
        cx.handle_chat_addon_message_targeted_with_policy_like_cpp(encode_chat_addon_targeted_pkt(
            ChatMsg::Channel,
            "CHADD",
            "mod-bypass",
            "raid",
            ObjectGuid::EMPTY,
            true,
        ))
        .await;
    }
    let _ = drain_packets(&leader.realm_rx);
    let _ = drain_packets(&leader.inst_rx);
    let _ = drain_addon_commands(&officer.cmd_rx);
    let reg_cmds = drain_addon_commands(&regular.cmd_rx);
    assert_eq!(reg_cmds.len(), 1);
    let mod_pkt = decode_smsg_chat(&reg_cmds[0].packet_bytes);
    assert_eq!(mod_pkt.language, LANG_ADDON_LOGGED_LIKE_CPP);
    assert_eq!(mod_pkt.text, "mod-bypass");
    assert_eq!(mod_pkt.channel_guid, Some(ch.channel_guid));

    // Mute Officer -> Channel::AddonSay rejects with ChannelNotify(MUTED) and zero broadcasts.
    channels
        .apply_player_command_like_cpp(
            1,
            "RaidOps",
            leader.guid,
            "Officer",
            ChannelPlayerActionLikeCpp::Mute,
        )
        .unwrap();
    {
        let mut cx = ChatHandlerCxLikeCpp::new(
            SessionHubHostLikeCpp::hub_mut(&mut officer.session),
            &mut officer_social,
            &policy,
            &NoopChatHooks,
        );
        cx.handle_chat_addon_message_targeted_with_policy_like_cpp(encode_chat_addon_targeted_pkt(
            ChatMsg::Channel,
            "CHADD",
            "muted-msg",
            "RaidOps",
            ObjectGuid::EMPTY,
            false,
        ))
        .await;
    }
    let muted_pkts = drain_packets(&officer.realm_rx);
    assert_eq!(muted_pkts.len(), 1);
    assert_eq!(muted_pkts[0].0, Some(ServerOpcodes::ChannelNotify));
    assert!(drain_addon_commands(&leader.cmd_rx).is_empty());

    // Sanity check ChatPkt::to_bytes_with_channel_guid_like_cpp direct serialization.
    let direct = ChatPkt {
        msg_type: ChatMsg::Channel,
        language: LANG_ADDON_LIKE_CPP,
        sender_guid: leader.guid,
        sender_name: "Leader".into(),
        target_guid: leader.guid,
        target_name: "Leader".into(),
        prefix: "P".into(),
        channel: "RaidOps".into(),
        text: "T".into(),
        virtual_realm: 1,
    }
    .to_bytes_with_channel_guid_like_cpp(ch.channel_guid);
    assert_eq!(
        decode_smsg_chat(&direct).channel_guid,
        Some(ch.channel_guid)
    );
}

#[tokio::test]
async fn text_emote_triggers_do_emote_achievement_criteria_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let channels = Arc::new(ChannelRegistry::new());

    let mut actor = spawn_player(
        &canonical, &registry, &guilds, &channels, 30, 0, 30, "Emoter",
    );

    let mut crit_cat = CriteriaTreeCatalogLikeCpp::new();
    crit_cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 7701,
        criteria_type: CriteriaTypeLikeCpp::DoEmote,
        asset: 101,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    crit_cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 8801,
        parent_id: 0,
        criteria_id: Some(7701),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(9901),
    });
    SessionHubHostLikeCpp::core_mut(&mut actor.session)
        .directory
        .criteria_tree_catalog = Some(Arc::new(crit_cat));

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.emotes_text = Arc::new(EmotesTextStore::from_entries([
        EmotesTextEntry {
            id: 101,
            name: "WAVE".into(),
            emote_id: 3,
        },
        EmotesTextEntry {
            id: 102,
            name: "BOW".into(),
            emote_id: 4,
        },
    ]));
    catalogs.emotes = Arc::new(EmotesStore::from_entries([]));

    // Non-matching emote asset 102 does NOT award DoEmote(101).
    dispatch_with_catalogs(
        &mut actor.session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        encode_text_emote_pkt(ObjectGuid::EMPTY, 102),
    )
    .await;
    let first_ops: Vec<Option<ServerOpcodes>> = drain_packets(&actor.inst_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(first_ops.contains(&Some(ServerOpcodes::TextEmote)));
    assert!(!first_ops.contains(&Some(ServerOpcodes::AchievementEarned)));

    // Exact matching emote asset 101 triggers CriteriaUpdate + AchievementEarned(9901).
    dispatch_with_catalogs(
        &mut actor.session,
        &catalogs,
        ClientOpcodes::SendTextEmote,
        encode_text_emote_pkt(ObjectGuid::EMPTY, 101),
    )
    .await;
    let second_ops: Vec<Option<ServerOpcodes>> = drain_packets(&actor.inst_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(second_ops.contains(&Some(ServerOpcodes::TextEmote)));
    assert!(second_ops.contains(&Some(ServerOpcodes::CriteriaUpdate)));
    assert!(second_ops.contains(&Some(ServerOpcodes::AchievementEarned)));

    let has_ach = {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        map.map()
            .get_typed_player(actor.guid)
            .unwrap()
            .gameplay_state()
            .achievements
            .iter()
            .any(|a| a.achievement_id == 9901)
    };
    assert!(has_ach);
}
