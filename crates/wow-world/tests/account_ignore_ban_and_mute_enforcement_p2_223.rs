// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.223 end-to-end integration tests:
//! 1. Lock-free `AccountMuteRegistry` immediate `.mute` & `.unmute` enforcement across
//!    online sessions (`SessionCore::can_speak_like_cpp`, Say chat rejection, `.unmute`
//!    overriding stale session-local `mute_time_like_cpp`).
//! 2. Account-level social ignore (`PlayerSocial::_ignoredAccounts`) login hydration,
//!    `AddIgnore` duplicate alt detection (`FriendsResult::IgnoreAlready`), multi-alt
//!    `DelIgnore` recomputation, and live cross-map `HasIgnore(guid, accountGuid)` enforcement
//!    across Guild invite, Guild & Officer chat, Channel invite & Channel say, Party invite
//!    in-memory fast-path, Duel, Calendar invite, and LFG queue compatibility.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{MapEntry, MapStore};
use wow_entities::Player;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::party::party_result;
use wow_packet::packets::social::FriendsResult;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, SocialAddCandidateLikeCpp,
    SocialAddCandidateLoadOutcomeLikeCpp, SocialContactListLoadOutcomeLikeCpp,
    SocialContactLoadRowLikeCpp, SocialPartyInviteLookupOutcomeLikeCpp,
    SocialPersistencePortLikeCpp, SocialRelationshipKindLikeCpp, SocialRelationshipStateLikeCpp,
};
use wow_social::calendar::{CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP, CalendarRegistryLikeCpp};
use wow_social::channel::{ChannelRegistry, chat_notify};
use wow_social::group::{GroupRegistry, PendingInvites};
use wow_social::guild::{GuildCommandError, GuildMemberSeed, GuildRegistry};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::account_mute_registry::{
    clear_live_account_mute_entry_like_cpp, set_live_account_mute_time_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_instances::lfg_manager::{
    LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
    LfgJoinOutcomeLikeCpp, LfgQueueManagerLikeCpp, LfgSocialIgnoreSnapshotLikeCpp,
};
use wow_world_social::{
    SOCIAL_FLAG_IGNORED_LIKE_CPP, hydrate_player_social_ignores_on_login_like_cpp,
    wow_account_guid_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

#[derive(Default)]
struct InMemorySocialPort {
    relations: Mutex<HashMap<(i64, i64), (u32, String)>>,
    candidates: Mutex<HashMap<String, SocialAddCandidateLikeCpp>>,
}

impl InMemorySocialPort {
    fn seed_candidate(&self, name: &str, c: SocialAddCandidateLikeCpp) {
        let key = wow_world_social::normalize_player_name_like_cpp(name)
            .unwrap_or_else(|| name.to_string());
        self.candidates.lock().unwrap().insert(key, c);
    }

    fn seed_relation(&self, owner: i64, target: i64, flags: u32) {
        self.relations
            .lock()
            .unwrap()
            .insert((owner, target), (flags, String::new()));
    }
}

impl SocialPersistencePortLikeCpp for InMemorySocialPort {
    fn load_contacts_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        flags: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialContactListLoadOutcomeLikeCpp> {
        let rows: Vec<SocialContactLoadRowLikeCpp> = {
            let rels = self.relations.lock().unwrap();
            let cands = self.candidates.lock().unwrap();
            rels.iter()
                .filter(|&(&(owner, _), &(f, _))| owner == player_guid && (f & flags) != 0)
                .map(|(&(_, target), (f, note))| {
                    let c = cands.values().find(|c| c.guid == target);
                    SocialContactLoadRowLikeCpp {
                        friend_guid: target,
                        account_id: c.map_or(0, |c| c.account_id),
                        type_flags: *f,
                        note: note.clone(),
                        class_id: 1,
                        level: 80,
                        zone_id: 1519,
                    }
                })
                .collect()
        };
        Box::pin(async move { SocialContactListLoadOutcomeLikeCpp::Loaded(rows) })
    }

    fn load_add_candidate_like_cpp<'a>(
        &'a self,
        normalized_name: String,
        _kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialAddCandidateLoadOutcomeLikeCpp> {
        let found = self
            .candidates
            .lock()
            .unwrap()
            .get(&normalized_name)
            .cloned();
        Box::pin(async move {
            match found {
                Some(c) => SocialAddCandidateLoadOutcomeLikeCpp::Found(c),
                None => SocialAddCandidateLoadOutcomeLikeCpp::NotFound,
            }
        })
    }

    fn load_relationship_state_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, SocialRelationshipStateLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let rels = self.relations.lock().unwrap();
        let already = rels
            .get(&(player_guid, target_guid))
            .is_some_and(|(f, _)| (f & bit) != 0);
        let count = rels
            .iter()
            .filter(|&(&(o, _), &(f, _))| o == player_guid && (f & bit) != 0)
            .count() as i64;
        Box::pin(async move {
            SocialRelationshipStateLikeCpp {
                already_present: already,
                relationship_count: count,
            }
        })
    }

    fn party_invite_target_ignores_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
        _: u32,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        // Deliberately returns false so PartyInvite proves canonical in-memory fast-path works!
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn party_invite_target_has_friend_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
    ) -> PersistenceFutureLikeCpp<'a, SocialPartyInviteLookupOutcomeLikeCpp> {
        Box::pin(async { SocialPartyInviteLookupOutcomeLikeCpp::Resolved(false) })
    }

    fn add_relationship_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
        note: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let mut rels = self.relations.lock().unwrap();
        let entry = rels
            .entry((player_guid, target_guid))
            .or_insert((0, String::new()));
        entry.0 |= bit;
        if kind == SocialRelationshipKindLikeCpp::Friend {
            entry.1 = note;
        }
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn remove_relationship_like_cpp<'a>(
        &'a self,
        player_guid: i64,
        target_guid: i64,
        kind: SocialRelationshipKindLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let bit = if kind == SocialRelationshipKindLikeCpp::Friend {
            1
        } else {
            2
        };
        let mut rels = self.relations.lock().unwrap();
        if let Some((f, _)) = rels.get_mut(&(player_guid, target_guid)) {
            *f &= !bit;
            if *f == 0 {
                rels.remove(&(player_guid, target_guid));
            }
        }
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn set_contact_note_like_cpp<'a>(
        &'a self,
        _: i64,
        _: i64,
        _: String,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    guilds: &Arc<GuildRegistry>,
    channels: &Arc<ChannelRegistry>,
    calendar: &Arc<CalendarRegistryLikeCpp>,
    groups: &Arc<GroupRegistry>,
    invites: &Arc<PendingInvites>,
    social_port: Option<&Arc<InMemorySocialPort>>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    map_id: u16,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(u32::from(map_id), 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        player
            .gameplay_state_mut()
            .world_local
            .set_zone_id_like_cpp(1519);
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(u32::from(map_id), 0).is_none() {
            g.create_world_map(u32::from(map_id), 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        0,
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
    session.set_group_registry(Arc::clone(groups), Arc::clone(invites));
    session.set_map_store(Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 571,
            instance_type: 0,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.directory.channel_registry = Some(Arc::clone(channels));
        core.directory.calendar_registry = Some(Arc::clone(calendar));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    if let Some(port) = social_port {
        CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
            .set_social_persistence_port_like_cpp(
                Arc::clone(port) as Arc<dyn SocialPersistencePortLikeCpp>
            );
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
                map_id,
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
    (session, rx_inst, rx_realm, guid)
}

async fn dispatch(session: &mut WorldSession, opcode: ClientOpcodes, pkt: WorldPacket) {
    let entries = registered_handler_entries_like_cpp();
    let entry = entries
        .into_iter()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &catalogs, pkt).await;
}

fn drain_all(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((
                u16::from_le_bytes([bytes[0], bytes[1]]),
                bytes[2..].to_vec(),
            ));
        }
    }
    out
}

fn chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7); // Common
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageSay as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn guild_or_officer_chat_packet(opcode: ClientOpcodes, text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7);
    w.write_bits(text.len() as u32, 11);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(opcode as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn channel_say_packet(channel: &str, text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7);
    w.write_packed_guid(&ObjectGuid::EMPTY);
    w.write_bits(channel.len() as u32, 9);
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(channel.as_bytes());
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageChannel as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn channel_invite_packet(channel: &str, target: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_bits(channel.len() as u32, 7);
    w.write_bits(target.len() as u32, 9);
    w.flush_bits();
    w.write_bytes(channel.as_bytes());
    w.write_bytes(target.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatChannelInvite as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn add_ignore_packet(name: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::FriendStatus);
    w.write_bits(name.len() as u32, 9);
    w.flush_bits();
    w.write_packed_guid(&ObjectGuid::EMPTY);
    w.write_bytes(name.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::AddIgnore as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn del_ignore_packet(guid: ObjectGuid) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::FriendStatus);
    w.write_packed_guid(&guid);
    w.write_uint32(0);
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::DelIgnore as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn guild_invite_packet(name: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::GuildCommandResult);
    w.write_bits(name.len() as u32, 9);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(name.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::GuildInviteByName as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn party_invite_packet(target_name: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::PartyCommandResult);
    w.write_bit(false);
    w.flush_bits();
    w.write_bits(target_name.len() as u32, 9);
    w.write_bits(0, 9);
    w.flush_bits();
    w.write_uint32(0);
    w.write_packed_guid(&ObjectGuid::EMPTY);
    w.write_bytes(target_name.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::PartyInvite as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn can_duel_packet(target_guid: ObjectGuid) -> WorldPacket {
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::CanDuel as u16).to_le_bytes());
    raw.extend_from_slice(&target_guid.to_raw_bytes());
    raw.push(0);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn calendar_invite_packet(event_id: u64, name: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::CalendarCommandResult);
    w.write_uint64(event_id);
    w.write_uint64(0);
    w.write_uint64(0);
    w.write_bits(name.len() as u32, 9);
    w.write_bit(false);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(name.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::CalendarInvite as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

#[tokio::test]
async fn live_account_mute_registry_enforces_immediate_mute_and_unmute_on_online_session() {
    let account_id = 922_301;
    clear_live_account_mute_entry_like_cpp(account_id);

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let channels = Arc::new(ChannelRegistry::new());
    let calendar = Arc::new(CalendarRegistryLikeCpp::new());
    let groups = Arc::new(GroupRegistry::new());
    let invites = Arc::new(PendingInvites::new());

    let (mut sess, _rx_inst, rx_realm, _guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &channels,
        &calendar,
        &groups,
        &invites,
        None,
        account_id,
        223_001,
        "MuteTester",
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );

    // 1. Initially unmuted: Say echoes SMSG_CHAT.
    assert!(SessionHubHostLikeCpp::core(&sess).can_speak_like_cpp());
    dispatch(
        &mut sess,
        ClientOpcodes::ChatMessageSay,
        chat_say_packet("hello"),
    )
    .await;
    let pkts = drain_all(&rx_realm);
    assert!(
        pkts.iter().any(|(op, _)| *op == ServerOpcodes::Chat as u16),
        "expected SMSG_CHAT while unmuted"
    );

    // 2. Live .mute pushes future timestamp into lock-free registry: immediate enforcement.
    let future_mute = unix_now() + 600;
    sess.set_mute_time_like_cpp(future_mute);
    set_live_account_mute_time_like_cpp(account_id, future_mute);
    assert!(!SessionHubHostLikeCpp::core(&sess).can_speak_like_cpp());
    assert!(
        SessionHubHostLikeCpp::core(&sess)
            .mute_time_remaining_secs_like_cpp()
            .is_some()
    );
    dispatch(
        &mut sess,
        ClientOpcodes::ChatMessageSay,
        chat_say_packet("blocked"),
    )
    .await;
    let pkts = drain_all(&rx_realm);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::PrintNotification as u16),
        "expected SMSG_PRINT_NOTIFICATION while muted"
    );
    assert!(
        !pkts.iter().any(|(op, _)| *op == ServerOpcodes::Chat as u16),
        "muted player must not broadcast SMSG_CHAT"
    );

    // 3. Live .unmute clears registry to 0: overrides stale session-local mute_time_like_cpp immediately!
    set_live_account_mute_time_like_cpp(account_id, 0);
    assert!(SessionHubHostLikeCpp::core(&sess).can_speak_like_cpp());
    dispatch(
        &mut sess,
        ClientOpcodes::ChatMessageSay,
        chat_say_packet("unmuted"),
    )
    .await;
    let pkts = drain_all(&rx_realm);
    assert!(
        pkts.iter().any(|(op, _)| *op == ServerOpcodes::Chat as u16),
        "unmuted player must immediately broadcast SMSG_CHAT"
    );

    clear_live_account_mute_entry_like_cpp(account_id);
}

#[tokio::test]
async fn account_level_ignore_hydrates_syncs_and_enforces_all_cpp_social_and_lfg_gates() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let channels = Arc::new(ChannelRegistry::new());
    let calendar = Arc::new(CalendarRegistryLikeCpp::new());
    let groups = Arc::new(GroupRegistry::new());
    let invites = Arc::new(PendingInvites::new());
    let social_port = Arc::new(InMemorySocialPort::default());

    let alice_acct = 922_310;
    let bob_acct = 922_311;
    let charlie_acct = 922_312;

    // Seed BobMain (1002) + BobAlt (1003) on the SAME account bob_acct!
    social_port.seed_candidate(
        "Bobmain",
        SocialAddCandidateLikeCpp {
            guid: 223_102,
            account_id: bob_acct,
            race: 1,
            class_id: 1,
            level: 80,
            zone_id: 1519,
        },
    );
    social_port.seed_candidate(
        "Bobalt",
        SocialAddCandidateLikeCpp {
            guid: 223_103,
            account_id: bob_acct,
            race: 1,
            class_id: 1,
            level: 80,
            zone_id: 1519,
        },
    );
    // Alice already has BobMain ignored in DB before login.
    social_port.seed_relation(223_101, 223_102, SOCIAL_FLAG_IGNORED_LIKE_CPP);

    // Place Alice on Map 571 (Northrend) and BobAlt + Charlie on Map 0 (Eastern Kingdoms)
    // to prove cross-map HasIgnore works for guild/channel/party/calendar!
    let (mut alice, alice_inst, alice_realm, alice_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &channels,
        &calendar,
        &groups,
        &invites,
        Some(&social_port),
        alice_acct,
        223_101,
        "Alice",
        571,
        Position::new(5800.0, 600.0, 650.0, 0.0),
    );
    let (mut bob_alt, bob_inst, bob_realm, bob_alt_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &channels,
        &calendar,
        &groups,
        &invites,
        None,
        bob_acct,
        223_103,
        "Bobalt",
        0,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let (_charlie, charlie_inst, charlie_realm, charlie_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &channels,
        &calendar,
        &groups,
        &invites,
        None,
        charlie_acct,
        223_104,
        "Charlie",
        0,
        Position::new(12.0, 10.0, 0.0, 0.0),
    );

    // 1. Login hydration populates Alice's _ignoredAccounts with bob_acct.
    let hydrated = hydrate_player_social_ignores_on_login_like_cpp(
        SessionHubHostLikeCpp::core(&alice),
        social_port.as_ref(),
        alice_guid,
    )
    .await;
    assert_eq!(hydrated, 1);
    assert!(
        wow_world_core::account_mute_registry::canonical_player_ignores_across_maps_like_cpp(
            SessionHubHostLikeCpp::core(&bob_alt),
            alice_guid,
            bob_alt_guid,
            wow_account_guid_like_cpp(bob_acct),
        ),
        "Alice ignoring BobMain must match BobAlt via _ignoredAccounts across maps"
    );

    // 2. AddIgnore on BobAlt (alt on already-ignored bob_acct) returns FriendsResult::IgnoreAlready!
    dispatch(
        &mut alice,
        ClientOpcodes::AddIgnore,
        add_ignore_packet("Bobalt"),
    )
    .await;
    let realm_pkts = drain_all(&alice_realm);
    let friend_status = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::FriendStatus as u16)
        .expect("expected SMSG_FRIEND_STATUS");
    assert_eq!(friend_status.1[0], FriendsResult::IgnoreAlready as u8);

    // 3. Guild Invite (Guild.cpp:1661): BobAlt invites Alice -> GuildCommandError::IgnoringYouS, Alice gets nothing.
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
    let _guild = guilds
        .create_guild(
            "IgnoreGuard",
            member_seed(bob_alt_guid, bob_acct, "Bobalt"),
            1_750_000_000,
        )
        .expect("create guild");
    let _ = guilds.invite_member(bob_alt_guid, charlie_guid, "Charlie", true, 1_750_000_000);
    let _ = guilds.accept_invite(member_seed(charlie_guid, charlie_acct, "Charlie"));
    let _ = guilds.assign_member_rank(bob_alt_guid, charlie_guid, 1, 1_750_000_000);
    dispatch(
        &mut bob_alt,
        ClientOpcodes::GuildInviteByName,
        guild_invite_packet("Alice"),
    )
    .await;
    let bob_realm_pkts = drain_all(&bob_realm);
    let cmd_res = bob_realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::GuildCommandResult as u16)
        .expect("expected SMSG_GUILD_COMMAND_RESULT");
    let err_code = u32::from_le_bytes([cmd_res.1[0], cmd_res.1[1], cmd_res.1[2], cmd_res.1[3]]);
    assert_eq!(err_code, GuildCommandError::IgnoringYouS as u32);
    assert!(
        !drain_all(&alice_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GuildInvite as u16),
        "ignoring Alice must not receive SMSG_GUILD_INVITE"
    );

    // 4. Guild & Officer Chat (Guild.cpp:2660, 2675): add Alice directly as Officer; BobAlt speaks ->
    //    Charlie receives both Guild & Officer chat, Alice receives NEITHER!
    let _ = guilds.invite_member(bob_alt_guid, alice_guid, "Alice", true, 1_750_000_000);
    let _ = guilds.accept_invite(member_seed(alice_guid, alice_acct, "Alice"));
    let _ = guilds.assign_member_rank(bob_alt_guid, alice_guid, 1, 1_750_000_000);
    dispatch(
        &mut bob_alt,
        ClientOpcodes::ChatMessageGuild,
        guild_or_officer_chat_packet(ClientOpcodes::ChatMessageGuild, "guild hi"),
    )
    .await;
    dispatch(
        &mut bob_alt,
        ClientOpcodes::ChatMessageOfficer,
        guild_or_officer_chat_packet(ClientOpcodes::ChatMessageOfficer, "officer hi"),
    )
    .await;
    let charlie_chats = drain_all(&charlie_inst)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::Chat as u16)
        .count();
    let alice_chats = drain_all(&alice_inst)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::Chat as u16)
        .count();
    assert_eq!(
        charlie_chats, 2,
        "Charlie should receive both guild & officer chat"
    );
    assert_eq!(
        alice_chats, 0,
        "Alice ignoring BobAlt's account must not receive guild/officer chat"
    );
    let _ = drain_all(&bob_inst);

    // 5. Channel Invite (Channel.cpp:826) & Channel Say (Channel.cpp:992):
    let _ = channels.join_channel_like_cpp(
        1,
        1,
        0,
        0,
        "GlobalTest",
        "",
        bob_alt_guid,
        "Bobalt".into(),
        0,
    );
    let _ = channels.join_channel_like_cpp(
        1,
        1,
        0,
        0,
        "GlobalTest",
        "",
        charlie_guid,
        "Charlie".into(),
        0,
    );
    dispatch(
        &mut bob_alt,
        ClientOpcodes::ChatChannelInvite,
        channel_invite_packet("GlobalTest", "Alice"),
    )
    .await;
    let bob_notify = drain_all(&bob_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::ChannelNotify as u16)
        .expect("inviter receives PLAYER_INVITED");
    assert_eq!(bob_notify.1[0] >> 2, chat_notify::PLAYER_INVITED);
    assert!(
        !drain_all(&alice_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ChannelNotify as u16),
        "ignoring Alice must not receive ChannelNotify::INVITE"
    );
    let _ =
        channels.join_channel_like_cpp(1, 1, 0, 0, "GlobalTest", "", alice_guid, "Alice".into(), 0);
    dispatch(
        &mut bob_alt,
        ClientOpcodes::ChatMessageChannel,
        channel_say_packet("GlobalTest", "channel hello"),
    )
    .await;
    assert!(
        drain_all(&charlie_inst)
            .into_iter()
            .chain(drain_all(&charlie_realm))
            .any(|(op, _)| op == ServerOpcodes::Chat as u16),
        "Charlie should receive channel chat"
    );
    assert!(
        !drain_all(&alice_inst)
            .into_iter()
            .chain(drain_all(&alice_realm))
            .any(|(op, _)| op == ServerOpcodes::Chat as u16),
        "Alice ignoring BobAlt's account must not receive channel chat"
    );

    // 6. Party Invite fast-path (GroupHandler.cpp:102): BobAlt has NO DB port, still gets IGNORING_YOU!
    dispatch(
        &mut bob_alt,
        ClientOpcodes::PartyInvite,
        party_invite_packet("Alice"),
    )
    .await;
    let party_res = drain_all(&bob_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::PartyCommandResult as u16)
        .expect("expected SMSG_PARTY_COMMAND_RESULT");
    let mut reader = WorldPacket::from_bytes(&{
        let mut v = (ServerOpcodes::PartyCommandResult as u16)
            .to_le_bytes()
            .to_vec();
        v.extend_from_slice(&party_res.1);
        v
    });
    reader.skip_opcode();
    let name_len = reader.read_bits(9).unwrap() as usize;
    let _cmd = reader.read_bits(4).unwrap();
    let result_code = reader.read_bits(6).unwrap();
    let _ = reader.read_uint32().unwrap();
    let _ = reader.read_string(name_len).unwrap();
    assert_eq!(result_code as u8, party_result::IGNORING_YOU);

    // 7. Calendar Invite (CalendarHandler.cpp:371): BobAlt invites Alice -> CALENDAR_ERROR_IGNORING_YOU_S!
    let now_ts = unix_now();
    let (ev, _) = calendar
        .create_event_like_cpp(
            bob_alt_guid,
            0,
            0,
            -1,
            now_ts + 3600,
            0,
            "Raid".into(),
            String::new(),
            Vec::new(),
            now_ts,
        )
        .expect("create calendar event");
    let ev_id = ev.event_id;
    dispatch(
        &mut bob_alt,
        ClientOpcodes::CalendarInvite,
        calendar_invite_packet(ev_id, "Alice"),
    )
    .await;
    let cal_res = drain_all(&bob_realm)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::CalendarCommandResult as u16)
        .expect("expected SMSG_CALENDAR_COMMAND_RESULT");
    assert_eq!(
        cal_res.1[1], CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP,
        "expected CALENDAR_ERROR_IGNORING_YOU_S"
    );

    // 8. Duel (SpellEffects.cpp:3195): relocate Alice onto Map 0 near BobAlt; BobAlt sends CanDuel ->
    //    no SMSG_DUEL_REQUESTED emitted because Alice ignores BobAlt's account!
    {
        let mut g = canonical.lock().unwrap();
        let h = SessionHubHostLikeCpp::core(&alice)
            .player_handle_like_cpp
            .unwrap();
        let _ = g.detach_player_like_cpp(h);
        g.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(11.0, 10.0, 0.0, 0.0))
            .unwrap();
    }
    let _ = drain_all(&bob_inst);
    let _ = drain_all(&alice_inst);
    dispatch(
        &mut bob_alt,
        ClientOpcodes::CanDuel,
        can_duel_packet(alice_guid),
    )
    .await;
    assert!(
        !drain_all(&alice_inst)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::DuelRequested as u16),
        "ignoring Alice must not receive SMSG_DUEL_REQUESTED from BobAlt"
    );

    // 9. DelIgnore removes BobMain and clears bob_acct from _ignoredAccounts!
    dispatch(
        &mut alice,
        ClientOpcodes::DelIgnore,
        del_ignore_packet(ObjectGuid::create_player(0, 223_102)),
    )
    .await;
    assert!(
        !wow_world_core::account_mute_registry::canonical_player_ignores_across_maps_like_cpp(
            SessionHubHostLikeCpp::core(&bob_alt),
            alice_guid,
            bob_alt_guid,
            wow_account_guid_like_cpp(bob_acct),
        ),
        "DelIgnore on last ignored character for bob_acct must clear _ignoredAccounts"
    );

    // 10. LFG Queue Compatibility (LFGQueue.cpp:460, LFGMgr.cpp:1987):
    //     Tank Alice ignores account bob_acct (BobAlt DPS). Queueing 5 players [Alice, Healer, BobAlt, D2, D3]
    //     must NOT form a proposal; adding non-ignored D4 immediately matches [Alice, Healer, D2, D3, D4]!
    let mut lfg = LfgQueueManagerLikeCpp::default();
    let healer_guid = ObjectGuid::create_player(0, 223_201);
    let d2_guid = ObjectGuid::create_player(0, 223_202);
    let d3_guid = ObjectGuid::create_player(0, 223_203);
    let d4_guid = ObjectGuid::create_player(0, 223_204);
    let mut snaps = HashMap::new();
    snaps.insert(
        alice_guid,
        LfgSocialIgnoreSnapshotLikeCpp {
            account_guid: wow_account_guid_like_cpp(alice_acct),
            ignored_guids: HashSet::new(),
            ignored_accounts: HashSet::from([wow_account_guid_like_cpp(bob_acct)]),
        },
    );
    snaps.insert(
        bob_alt_guid,
        LfgSocialIgnoreSnapshotLikeCpp {
            account_guid: wow_account_guid_like_cpp(bob_acct),
            ignored_guids: HashSet::new(),
            ignored_accounts: HashSet::new(),
        },
    );
    lfg.sync_social_ignore_snapshots_like_cpp(snaps);

    let now = 1_750_000_000;
    let _ = lfg.join_lfg(
        alice_guid,
        None,
        &[],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![262],
        now,
    );
    let _ = lfg.join_lfg(
        healer_guid,
        None,
        &[],
        LFG_ROLE_HEALER_LIKE_CPP,
        vec![262],
        now,
    );
    let _ = lfg.join_lfg(
        bob_alt_guid,
        None,
        &[],
        LFG_ROLE_DAMAGE_LIKE_CPP,
        vec![262],
        now,
    );
    let _ = lfg.join_lfg(d2_guid, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![262], now);
    let fifth = lfg.join_lfg(d3_guid, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![262], now);
    assert!(
        matches!(
            fifth,
            LfgJoinOutcomeLikeCpp::Queued {
                matched_proposal_id: None,
                ..
            }
        ),
        "LFG must NOT match Tank Alice with ignored-account BobAlt: {fifth:?}"
    );

    let sixth = lfg.join_lfg(d4_guid, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![262], now);
    let pid = match sixth {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(pid),
            ..
        } => pid,
        other => panic!("expected LFG match once non-ignored D4 joined, got {other:?}"),
    };
    let prop = lfg.get_proposal(pid).expect("proposal exists");
    let matched: HashSet<ObjectGuid> = prop.players.iter().map(|&(g, _, _)| g).collect();
    assert!(matched.contains(&alice_guid));
    assert!(matched.contains(&healer_guid));
    assert!(matched.contains(&d2_guid));
    assert!(matched.contains(&d3_guid));
    assert!(matched.contains(&d4_guid));
    assert!(!matched.contains(&bob_alt_guid));
}
