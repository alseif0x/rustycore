// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.204 integration tests: Live `CalendarMgr`, MariaDB Persistence Port,
//! all 14 live `CalendarHandler.cpp` opcodes, `CONNECTION_TYPE_REALM` fanout,
//! live `InstanceLockMgr` raid lockouts, startup hydration, COMMIT fences, and
//! 30-day periodic stale-event pruning.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

#[path = "live_calendar_mgr_and_persistence_p2_204/mocks.rs"]
mod mocks;
use mocks::{
    MockCalendarPersistencePort, NoopArenaPort, NoopGuildAchPort, NoopGuildPort, NoopQuestResetPort,
};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{GameTime, ObjectGuid, Position, pack_session_wow_time};
use wow_entities::Player;
use wow_instances::{CharacterInstanceLockRow, InstanceLockMgr};
use wow_map::{ManagedMapKind, MapKey};
use wow_packet::WorldPacket;
use wow_persistence::{
    CalendarEventPersistRowLikeCpp, CalendarInvitePersistRowLikeCpp,
    CalendarPersistenceOutcomeLikeCpp, CalendarPersistencePortLikeCpp,
    LoadedCalendarSnapshotLikeCpp,
};
use wow_social::calendar::{
    CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP, CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP,
    CALENDAR_ERROR_EVENT_LOCKED_LIKE_CPP, CALENDAR_ERROR_EVENTS_EXCEEDED_LIKE_CPP,
    CALENDAR_ERROR_GUILD_PLAYER_NOT_IN_GUILD_LIKE_CPP, CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP,
    CALENDAR_ERROR_INTERNAL_LIKE_CPP, CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP,
    CALENDAR_ERROR_NOT_ALLIED_LIKE_CPP, CALENDAR_ERROR_PLAYER_NOT_FOUND_LIKE_CPP,
    CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP, CALENDAR_FLAG_INVITES_LOCKED_LIKE_CPP,
    CALENDAR_MAX_EVENTS_LIKE_CPP, CALENDAR_OLD_EVENTS_DELETION_SECS_LIKE_CPP,
    CALENDAR_RANK_MODERATOR_LIKE_CPP, CALENDAR_RANK_OWNER_LIKE_CPP, CALENDAR_RANK_PLAYER_LIKE_CPP,
    CALENDAR_SENDTYPE_ADD_LIKE_CPP, CALENDAR_SENDTYPE_COPY_LIKE_CPP,
    CALENDAR_SENDTYPE_GET_LIKE_CPP, CALENDAR_STATUS_ACCEPTED_LIKE_CPP,
    CALENDAR_STATUS_CONFIRMED_LIKE_CPP, CALENDAR_STATUS_INVITED_LIKE_CPP,
    CALENDAR_STATUS_SIGNED_UP_LIKE_CPP, CALENDAR_STATUS_TENTATIVE_LIKE_CPP,
    CalendarRegistryLikeCpp,
};
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
};
use wow_world::{build_periodic_quest_reset_hook_like_cpp, hydrate_startup_social_state_like_cpp};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_test_support::map_objects::shared_map_manager;

#[allow(clippy::too_many_arguments)]
fn spawn_calendar_player(
    canonical: &SharedCanonicalMapManager,
    player_registry: &Arc<PlayerRegistry>,
    guild_registry: &Arc<GuildRegistry>,
    calendar_registry: &Arc<CalendarRegistryLikeCpp>,
    calendar_port: &Arc<MockCalendarPersistencePort>,
    instance_lock_mgr: Option<Arc<RwLock<InstanceLockMgr>>>,
    guid: ObjectGuid,
    name: &str,
    race: u8,
    level: u8,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let pos = Position::new(10.0, 10.0, 5.0, 0.0);
    let handle = {
        let mut guard = canonical.lock().unwrap();
        if guard.find_map(0, 0).is_none() {
            guard.create_map_entry(0, 0, 0, ManagedMapKind::World);
        }
        let mut p = Box::new(Player::new(Some(guid.counter() as u64), false));
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut().world_mut().set_name(name);
        p.unit_mut().set_race(race);
        p.unit_mut().set_class(1);
        p.unit_mut().set_level(level);
        p.unit_mut().set_death_state(DeathState::Alive);
        let h = guard.install_detached_player_like_cpp(p).unwrap();
        guard
            .attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (send_tx, send_rx) = flume::bounded(256);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut s = WorldSession::new(
        guid.counter() as u32,
        name.to_owned(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    s.set_canonical_map_manager(Arc::clone(canonical));
    s.set_player_registry(Arc::clone(player_registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut s);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.instance_lock_mgr = instance_lock_mgr;
        core.directory.guild_registry = Some(Arc::clone(guild_registry));
        core.directory.calendar_registry = Some(Arc::clone(calendar_registry));
        core.directory.calendar_persistence =
            Some(Arc::clone(calendar_port) as Arc<dyn CalendarPersistencePortLikeCpp>);
    }
    s.set_state(SessionState::LoggedIn);
    player_registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                guid.counter() as u32,
                0,
                0,
                race,
                1,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: send_tx,
            command_tx: s.session_command_tx(),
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
    (s, send_rx)
}

async fn dispatch_op(session: &mut WorldSession, op: ClientOpcodes, mut pkt: WorldPacket) {
    pkt.reset_read();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == op)
        .unwrap_or_else(|| panic!("missing handler for {op:?}"));
    let hc = SessionHandlerCatalogsLikeCpp::default();
    (entry.handler)(session, &hc, pkt).await;
}

fn drain_ops(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

fn build_add_event_pkt(
    event_type: u8,
    texture_id: i32,
    time_packed: u32,
    flags: u32,
    title: &str,
    description: &str,
    invites: &[(ObjectGuid, u8, u8)],
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint64(0); // club_id
    pkt.write_uint8(event_type);
    pkt.write_int32(texture_id);
    pkt.write_uint32(time_packed);
    pkt.write_uint32(flags);
    pkt.write_uint32(invites.len() as u32);
    pkt.write_bits(title.len() as u32, 8);
    pkt.write_bits(description.len() as u32, 11);
    pkt.flush_bits();
    for &(guid, status, moderator) in invites {
        pkt.write_packed_guid(&guid);
        pkt.write_uint8(status);
        pkt.write_uint8(moderator);
        pkt.write_bit(false);
        pkt.write_bit(false);
        pkt.write_bit(false);
        pkt.flush_bits();
    }
    pkt.write_string(title);
    pkt.write_string(description);
    pkt.write_uint32(100);
    pkt
}

fn build_invite_pkt(event_id: u64, creating: bool, is_sign_up: bool, name: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint64(event_id);
    pkt.write_uint64(0);
    pkt.write_uint64(0);
    pkt.write_bits(name.len() as u32, 9);
    pkt.write_bit(creating);
    pkt.write_bit(is_sign_up);
    pkt.flush_bits();
    pkt.write_string(name);
    pkt
}

#[tokio::test]
async fn calendar_full_event_invite_rsvp_status_mod_copy_remove_and_raid_lockouts_like_cpp() {
    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let guild_reg = Arc::new(GuildRegistry::new());
    let cal_reg = Arc::new(CalendarRegistryLikeCpp::new());
    let cal_port = MockCalendarPersistencePort::new(LoadedCalendarSnapshotLikeCpp::default());

    let owner = ObjectGuid::create_player(1, 204_101);
    let guest = ObjectGuid::create_player(1, 204_102);
    let horde = ObjectGuid::create_player(1, 204_103);

    // Seed live InstanceLockMgr with an active ICC 25H lockout for `owner`.
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));
    let now = GameTime::now().as_secs();
    {
        let mut mgr = lock_mgr.write().unwrap();
        let _ = mgr.load_from_rows_like_cpp(
            1,
            [],
            [CharacterInstanceLockRow {
                player_guid_counter: owner.counter() as u64,
                map_id: 631,
                lock_id: 1,
                difficulty_id: 4,
                instance_id: 99_001,
                expiry_time: now + 7_200,
                extended: false,
                completed_encounters_mask: 0x03,
                entrance_world_safe_loc_id: 0,
                data: String::new(),
            }],
            |_, _| None,
        );
    }

    let (mut s_owner, rx_owner) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        Some(Arc::clone(&lock_mgr)),
        owner,
        "Tirion",
        1,
        80,
    );
    let (mut s_guest, rx_guest) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        guest,
        "Bolvar",
        1,
        78,
    );
    let (_s_horde, _rx_horde) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        horde,
        "Garrosh",
        2,
        80,
    );

    // 1. Pre-create invite checks: unknown player, cross-faction, ignored, and valid online target.
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarInvite,
        build_invite_pkt(0, true, false, "Nobody"),
    )
    .await;
    let pkts = drain_ops(&rx_owner);
    assert_eq!(pkts[0].0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(pkts[0].1[3], CALENDAR_ERROR_PLAYER_NOT_FOUND_LIKE_CPP);

    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarInvite,
        build_invite_pkt(0, true, false, "Garrosh"),
    )
    .await;
    let pkts = drain_ops(&rx_owner);
    assert_eq!(pkts[0].0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(pkts[0].1[3], CALENDAR_ERROR_NOT_ALLIED_LIKE_CPP);

    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guest)
            .unwrap()
            .gameplay_state_mut()
            .social
            .ignore_guids
            .push(owner);
    }
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarInvite,
        build_invite_pkt(0, true, false, "Bolvar"),
    )
    .await;
    let pkts = drain_ops(&rx_owner);
    assert_eq!(pkts[0].0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(pkts[0].1[3], CALENDAR_ERROR_IGNORING_YOU_S_LIKE_CPP);
    {
        let mut guard = canonical.lock().unwrap();
        guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guest)
            .unwrap()
            .gameplay_state_mut()
            .social
            .ignore_guids
            .clear();
    }

    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarInvite,
        build_invite_pkt(0, true, false, "Bolvar"),
    )
    .await;
    let pkts = drain_ops(&rx_owner);
    assert_eq!(pkts[0].0, ServerOpcodes::CalendarInviteAdded as u16);

    // 2. CMSG_CALENDAR_ADD_EVENT with Owner + Guest invites.
    let future_packed = pack_session_wow_time(now as i64 + 86_400, 0);
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarAddEvent,
        build_add_event_pkt(
            0,
            -1,
            future_packed,
            0,
            "ICC 25 Heroic",
            "Bring potions",
            &[
                (
                    owner,
                    CALENDAR_STATUS_SIGNED_UP_LIKE_CPP,
                    CALENDAR_RANK_OWNER_LIKE_CPP,
                ),
                (
                    guest,
                    CALENDAR_STATUS_INVITED_LIKE_CPP,
                    CALENDAR_RANK_PLAYER_LIKE_CPP,
                ),
            ],
        ),
    )
    .await;

    let owner_pkts = drain_ops(&rx_owner);
    let guest_pkts = drain_ops(&rx_guest);
    let send_ev = owner_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CalendarSendEvent as u16)
        .expect("Owner receives CalendarSendEvent(ADD)");
    assert_eq!(send_ev.1[2], CALENDAR_SENDTYPE_ADD_LIKE_CPP);
    assert!(
        guest_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteAdded as u16)
    );
    assert!(
        guest_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteAlert as u16)
    );
    assert_eq!(cal_port.state.lock().unwrap().upserted_events, vec![1]);

    // 3. CMSG_CALENDAR_GET_NUM_PENDING & CMSG_CALENDAR_GET (verifying live RaidLockout!).
    dispatch_op(
        &mut s_guest,
        ClientOpcodes::CalendarGetNumPending,
        WorldPacket::new_empty(),
    )
    .await;
    let pending_bytes = drain_ops(&rx_guest).pop().unwrap().1;
    let mut pkt = WorldPacket::from_bytes(&pending_bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 1);

    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarGet,
        WorldPacket::new_empty(),
    )
    .await;
    let cal_bytes = drain_ops(&rx_owner).pop().unwrap().1;
    assert_eq!(
        u16::from_le_bytes([cal_bytes[0], cal_bytes[1]]),
        ServerOpcodes::CalendarSendCalendar as u16
    );
    let mut pkt = WorldPacket::from_bytes(&cal_bytes[2..]);
    let _server_time = pkt.read_uint32().unwrap();
    assert_eq!(pkt.read_uint32().unwrap(), 1); // invites
    assert_eq!(pkt.read_uint32().unwrap(), 1); // events
    assert_eq!(pkt.read_uint32().unwrap(), 1); // raid_lockouts
    assert_eq!(pkt.read_uint64().unwrap(), 99_001); // ICC instance_id
    assert_eq!(pkt.read_int32().unwrap(), 631); // ICC map_id
    assert_eq!(pkt.read_uint32().unwrap(), 4); // 25H difficulty
    assert!(pkt.read_int32().unwrap() > 0); // remaining time

    // 4. CMSG_CALENDAR_GET_EVENT returns full details (`send_type = GET`).
    let mut get_ev = WorldPacket::new_empty();
    get_ev.write_uint64(1);
    dispatch_op(&mut s_guest, ClientOpcodes::CalendarGetEvent, get_ev).await;
    let get_ev_pkt = drain_ops(&rx_guest).pop().unwrap();
    assert_eq!(get_ev_pkt.0, ServerOpcodes::CalendarSendEvent as u16);
    assert_eq!(get_ev_pkt.1[2], CALENDAR_SENDTYPE_GET_LIKE_CPP);

    // 5. CMSG_CALENDAR_UPDATE_EVENT locks event -> RSVP rejected with EVENT_LOCKED -> unlock -> RSVP ACCEPTED.
    let mut upd = WorldPacket::new_empty();
    upd.write_uint64(0);
    upd.write_uint64(1);
    upd.write_uint64(0);
    upd.write_uint8(0);
    upd.write_uint32(0);
    upd.write_uint32(future_packed);
    upd.write_uint32(CALENDAR_FLAG_INVITES_LOCKED_LIKE_CPP);
    upd.write_bits(6, 8);
    upd.write_bits(4, 11);
    upd.flush_bits();
    upd.write_string("Locked");
    upd.write_string("Test");
    upd.write_uint32(25);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarUpdateEvent, upd).await;
    assert!(
        drain_ops(&rx_owner)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarEventUpdatedAlert as u16)
    );
    assert!(
        drain_ops(&rx_guest)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarEventUpdatedAlert as u16)
    );

    let guest_invite_id = cal_reg
        .get_player_invites(guest)
        .first()
        .expect("guest invite")
        .invite_id;

    let mut rsvp_locked = WorldPacket::new_empty();
    rsvp_locked.write_uint64(1);
    rsvp_locked.write_uint64(guest_invite_id);
    rsvp_locked.write_uint8(CALENDAR_STATUS_ACCEPTED_LIKE_CPP);
    dispatch_op(&mut s_guest, ClientOpcodes::CalendarRsvp, rsvp_locked).await;
    let locked_err = drain_ops(&rx_guest).pop().unwrap();
    assert_eq!(locked_err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(locked_err.1[3], CALENDAR_ERROR_EVENT_LOCKED_LIKE_CPP);

    // Unlock event, RSVP ACCEPTED, then Owner sets STATUS=CONFIRMED and MODERATOR_STATUS=MODERATOR.
    let mut unlock = WorldPacket::new_empty();
    unlock.write_uint64(0);
    unlock.write_uint64(1);
    unlock.write_uint64(0);
    unlock.write_uint8(0);
    unlock.write_uint32(0);
    unlock.write_uint32(future_packed);
    unlock.write_uint32(0);
    unlock.write_bits(8, 8);
    unlock.write_bits(4, 11);
    unlock.flush_bits();
    unlock.write_string("Unlocked");
    unlock.write_string("Open");
    unlock.write_uint32(25);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarUpdateEvent, unlock).await;
    drain_ops(&rx_owner);
    drain_ops(&rx_guest);

    let mut rsvp_ok = WorldPacket::new_empty();
    rsvp_ok.write_uint64(1);
    rsvp_ok.write_uint64(guest_invite_id);
    rsvp_ok.write_uint8(CALENDAR_STATUS_ACCEPTED_LIKE_CPP);
    dispatch_op(&mut s_guest, ClientOpcodes::CalendarRsvp, rsvp_ok).await;
    let guest_rsvp_pkts = drain_ops(&rx_guest);
    assert!(
        guest_rsvp_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteStatus as u16)
    );
    assert!(
        guest_rsvp_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarClearPendingAction as u16)
    );
    assert!(
        drain_ops(&rx_owner)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteStatus as u16)
    );
    assert_eq!(cal_reg.get_player_num_pending(guest), 0);

    let mut status_pkt = WorldPacket::new_empty();
    status_pkt.write_packed_guid(&guest);
    status_pkt.write_uint64(1);
    status_pkt.write_uint64(guest_invite_id);
    status_pkt.write_uint64(0);
    status_pkt.write_uint8(CALENDAR_STATUS_CONFIRMED_LIKE_CPP);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarStatus, status_pkt).await;
    assert_eq!(
        cal_reg.get_invite(guest_invite_id).unwrap().status,
        CALENDAR_STATUS_CONFIRMED_LIKE_CPP
    );
    drain_ops(&rx_owner);
    drain_ops(&rx_guest);

    let mut mod_pkt = WorldPacket::new_empty();
    mod_pkt.write_packed_guid(&guest);
    mod_pkt.write_uint64(1);
    mod_pkt.write_uint64(guest_invite_id);
    mod_pkt.write_uint64(0);
    mod_pkt.write_uint8(CALENDAR_RANK_MODERATOR_LIKE_CPP);
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarModeratorStatus,
        mod_pkt,
    )
    .await;
    assert_eq!(
        cal_reg.get_invite(guest_invite_id).unwrap().rank,
        CALENDAR_RANK_MODERATOR_LIKE_CPP
    );
    assert!(
        drain_ops(&rx_guest)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarModeratorStatus as u16)
    );
    drain_ops(&rx_owner);

    // 6. CMSG_CALENDAR_COPY_EVENT copies event + invites (`send_type = COPY`).
    cal_reg.clear_cooldowns_for_tests_like_cpp();
    let mut copy_pkt = WorldPacket::new_empty();
    copy_pkt.write_uint64(1);
    copy_pkt.write_uint64(0);
    copy_pkt.write_uint64(0);
    copy_pkt.write_uint32(pack_session_wow_time(now as i64 + 172_800, 0));
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarCopyEvent, copy_pkt).await;
    let copy_pkts = drain_ops(&rx_owner);
    let copied = copy_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CalendarSendEvent as u16)
        .expect("CalendarSendEvent(COPY)");
    assert_eq!(copied.1[2], CALENDAR_SENDTYPE_COPY_LIKE_CPP);
    assert_eq!(cal_reg.get_event_invites(2).len(), 2);
    drain_ops(&rx_guest);

    // 7. CMSG_CALENDAR_REMOVE_INVITE rejects creator delete, then deletes Guest invite.
    let owner_invite_id = cal_reg.get_player_invites(owner)[0].invite_id;
    let mut del_creator = WorldPacket::new_empty();
    del_creator.write_packed_guid(&owner);
    del_creator.write_uint64(owner_invite_id);
    del_creator.write_uint64(0);
    del_creator.write_uint64(1);
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarRemoveInvite,
        del_creator,
    )
    .await;
    let err = drain_ops(&rx_owner).pop().unwrap();
    assert_eq!(err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(err.1[3], CALENDAR_ERROR_DELETE_CREATOR_FAILED_LIKE_CPP);

    let mut del_guest = WorldPacket::new_empty();
    del_guest.write_packed_guid(&guest);
    del_guest.write_uint64(guest_invite_id);
    del_guest.write_uint64(0);
    del_guest.write_uint64(1);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarRemoveInvite, del_guest).await;
    let guest_rem = drain_ops(&rx_guest);
    assert!(
        guest_rem
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteRemovedAlert as u16)
    );
    assert!(
        guest_rem
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarInviteRemoved as u16)
    );
    drain_ops(&rx_owner);

    // 8. CMSG_CALENDAR_REMOVE_EVENT deletes event & notifies relatives; follow-up GET_EVENT -> EVENT_INVALID.
    let mut rem_ev = WorldPacket::new_empty();
    rem_ev.write_uint64(1);
    rem_ev.write_uint64(0);
    rem_ev.write_uint64(0);
    rem_ev.write_uint32(0);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarRemoveEvent, rem_ev).await;
    assert!(
        drain_ops(&rx_owner)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarEventRemovedAlert as u16)
    );
    assert!(cal_reg.get_event(1).is_none());

    let mut get_missing = WorldPacket::new_empty();
    get_missing.write_uint64(1);
    dispatch_op(&mut s_owner, ClientOpcodes::CalendarGetEvent, get_missing).await;
    let missing_err = drain_ops(&rx_owner).pop().unwrap();
    assert_eq!(missing_err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(missing_err.1[3], CALENDAR_ERROR_EVENT_INVALID_LIKE_CPP);
}

#[tokio::test]
async fn calendar_guild_events_signup_community_invite_and_caps_like_cpp() {
    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let guild_reg = Arc::new(GuildRegistry::new());
    let cal_reg = Arc::new(CalendarRegistryLikeCpp::new());
    let cal_port = MockCalendarPersistencePort::new(LoadedCalendarSnapshotLikeCpp::default());

    let gm = ObjectGuid::create_player(1, 204_201);
    let member_hi = ObjectGuid::create_player(1, 204_202);
    let member_lo = ObjectGuid::create_player(1, 204_203);
    let outsider = ObjectGuid::create_player(1, 204_204);
    let now = GameTime::now().as_secs();

    let guild = guild_reg
        .create_guild(
            "Ashen Verdict",
            GuildMemberSeed {
                guid: gm,
                account_id: 1,
                name: "Darion".into(),
                level: 80,
                class_id: 6,
                race_id: 1,
                gender: 0,
                area_id: 0,
                online: true,
                now_unix: now,
            },
            now,
        )
        .unwrap();
    for (guid, name, level) in [
        (member_hi, "Thassarian", 80u8),
        (member_lo, "Koltira", 55u8),
    ] {
        guild_reg.invite_member(gm, guid, name, true, now).unwrap();
        let _ = guild_reg
            .accept_invite(GuildMemberSeed {
                guid,
                account_id: guid.counter() as u32,
                name: name.into(),
                level,
                class_id: 6,
                race_id: 1,
                gender: 0,
                area_id: 0,
                online: true,
                now_unix: now,
            })
            .unwrap();
    }

    let (mut s_gm, rx_gm) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        gm,
        "Darion",
        1,
        80,
    );
    let (mut s_hi, rx_hi) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        member_hi,
        "Thassarian",
        1,
        80,
    );
    let (mut s_out, rx_out) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        outsider,
        "Outsider",
        1,
        80,
    );

    // 1. CMSG_CALENDAR_COMMUNITY_INVITE filters level 70..=80, max_rank_order 9 (matches Thassarian, excludes self & level 55 Koltira).
    let mut ci = WorldPacket::new_empty();
    ci.write_uint64(guild.id);
    ci.write_uint8(70);
    ci.write_uint8(80);
    ci.write_uint8(9);
    dispatch_op(&mut s_gm, ClientOpcodes::CalendarCommunityInvite, ci).await;
    let ci_pkt = drain_ops(&rx_gm).pop().unwrap();
    assert_eq!(ci_pkt.0, ServerOpcodes::CalendarCommunityInvite as u16);
    let mut pkt = WorldPacket::from_bytes(&ci_pkt.1[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 1);
    assert_eq!(pkt.read_packed_guid().unwrap(), member_hi);
    assert_eq!(pkt.read_uint8().unwrap(), 80);

    // 2. Guild event creation + rejection of inviting own guild member + guild signup (signed_up vs non-member error).
    let future_packed = pack_session_wow_time(now as i64 + 86_400, 0);
    dispatch_op(
        &mut s_gm,
        ClientOpcodes::CalendarAddEvent,
        build_add_event_pkt(
            0,
            -1,
            future_packed,
            CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP,
            "Guild Ulduar",
            "Guild raid",
            &[],
        ),
    )
    .await;
    drain_ops(&rx_gm);
    drain_ops(&rx_hi);

    // Cannot directly invite own guildie to guild event -> NO_GUILD_INVITES (34).
    dispatch_op(
        &mut s_gm,
        ClientOpcodes::CalendarInvite,
        build_invite_pkt(1, false, false, "Thassarian"),
    )
    .await;
    let err = drain_ops(&rx_gm).pop().unwrap();
    assert_eq!(err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(err.1[3], CALENDAR_ERROR_NO_GUILD_INVITES_LIKE_CPP);

    // Outsider cannot sign up to guild event -> GUILD_PLAYER_NOT_IN_GUILD (9).
    let mut out_signup = WorldPacket::new_empty();
    out_signup.write_uint64(1);
    out_signup.write_uint64(guild.id);
    out_signup.write_bit(false);
    out_signup.flush_bits();
    dispatch_op(&mut s_out, ClientOpcodes::CalendarEventSignUp, out_signup).await;
    let err = drain_ops(&rx_out).pop().unwrap();
    assert_eq!(err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(err.1[3], CALENDAR_ERROR_GUILD_PLAYER_NOT_IN_GUILD_LIKE_CPP);

    // Guild member signs up tentatively -> TENTATIVE (8) + CalendarClearPendingAction.
    let mut hi_signup = WorldPacket::new_empty();
    hi_signup.write_uint64(1);
    hi_signup.write_uint64(guild.id);
    hi_signup.write_bit(true);
    hi_signup.flush_bits();
    dispatch_op(&mut s_hi, ClientOpcodes::CalendarEventSignUp, hi_signup).await;
    let hi_pkts = drain_ops(&rx_hi);
    assert!(
        hi_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CalendarClearPendingAction as u16)
    );
    assert_eq!(
        cal_reg.get_player_invites(member_hi)[0].status,
        CALENDAR_STATUS_TENTATIVE_LIKE_CPP
    );

    // 3. Enforce CALENDAR_MAX_EVENTS (30) personal cap.
    for i in 0..CALENDAR_MAX_EVENTS_LIKE_CPP {
        cal_reg.clear_cooldowns_for_tests_like_cpp();
        dispatch_op(
            &mut s_out,
            ClientOpcodes::CalendarAddEvent,
            build_add_event_pkt(0, -1, future_packed, 0, &format!("Ev{i}"), "", &[]),
        )
        .await;
    }
    drain_ops(&rx_out);
    cal_reg.clear_cooldowns_for_tests_like_cpp();
    dispatch_op(
        &mut s_out,
        ClientOpcodes::CalendarAddEvent,
        build_add_event_pkt(0, -1, future_packed, 0, "Overflow", "", &[]),
    )
    .await;
    let cap_err = drain_ops(&rx_out).pop().unwrap();
    assert_eq!(cap_err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(cap_err.1[3], CALENDAR_ERROR_EVENTS_EXCEEDED_LIKE_CPP);
}

#[tokio::test]
async fn calendar_startup_hydration_commit_fences_and_30_day_periodic_pruning_like_cpp() {
    let canonical = shared_map_manager();
    let player_reg = Arc::new(PlayerRegistry::default());
    let guild_reg = Arc::new(GuildRegistry::new());
    let cal_reg = Arc::new(CalendarRegistryLikeCpp::new());
    let owner = ObjectGuid::create_player(1, 204_301);
    let now = GameTime::now().as_secs() as i64;

    let guild = guild_reg
        .create_guild(
            "Silver Covenant",
            GuildMemberSeed {
                guid: owner,
                account_id: 1,
                name: "Vereesa".into(),
                level: 80,
                class_id: 3,
                race_id: 1,
                gender: 1,
                area_id: 0,
                online: true,
                now_unix: now as u64,
            },
            now as u64,
        )
        .unwrap();

    // Seed startup DB snapshot with IDs 1 (stale >30d) and 3 (guild event) -> gap ID 2 must be recycled!
    let stale_ts = now - CALENDAR_OLD_EVENTS_DELETION_SECS_LIKE_CPP - 3_600;
    let snapshot = LoadedCalendarSnapshotLikeCpp {
        events: vec![
            CalendarEventPersistRowLikeCpp {
                event_id: 1,
                owner_guid_low: 204_301,
                title: "Ancient Raid".into(),
                description: String::new(),
                event_type: 0,
                texture_id: -1,
                date_unix: stale_ts,
                flags: 0,
                lock_date_unix: 0,
            },
            CalendarEventPersistRowLikeCpp {
                event_id: 3,
                owner_guid_low: 204_301,
                title: "Guild Future".into(),
                description: String::new(),
                event_type: 0,
                texture_id: -1,
                date_unix: now + 86_400,
                flags: CALENDAR_FLAG_GUILD_EVENT_LIKE_CPP,
                lock_date_unix: 0,
            },
        ],
        invites: vec![CalendarInvitePersistRowLikeCpp {
            invite_id: 10,
            event_id: 1,
            invitee_guid_low: 204_301,
            sender_guid_low: 204_301,
            status: CALENDAR_STATUS_ACCEPTED_LIKE_CPP,
            response_time_unix: stale_ts,
            moderation_rank: CALENDAR_RANK_OWNER_LIKE_CPP,
            note: String::new(),
        }],
    };
    let cal_port = MockCalendarPersistencePort::new(snapshot);

    // 1. Startup hydration resolves guild_id from GuildRegistry and loads 2 events + 1 invite.
    let boot = hydrate_startup_social_state_like_cpp(
        &guild_reg,
        &NoopGuildPort,
        &NoopGuildAchPort,
        &NoopArenaPort,
        Some((cal_reg.as_ref(), cal_port.as_ref())),
        1,
    )
    .await;
    assert_eq!(boot.calendar_events_loaded, 2);
    assert_eq!(boot.calendar_invites_loaded, 1);
    assert_eq!(cal_reg.get_event(3).unwrap().guild_id, guild.id);

    let (mut s_owner, rx_owner) = spawn_calendar_player(
        &canonical,
        &player_reg,
        &guild_reg,
        &cal_reg,
        &cal_port,
        None,
        owner,
        "Vereesa",
        1,
        80,
    );
    let future_packed = pack_session_wow_time(now + 172_800, 0);

    // 2. PreCommitFailure rolls back newly created event and returns CALENDAR_ERROR_INTERNAL (8).
    cal_port.set_next_outcome(Some(CalendarPersistenceOutcomeLikeCpp::PreCommitFailure(
        "deadlock".into(),
    )));
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarAddEvent,
        build_add_event_pkt(0, -1, future_packed, 0, "Should Rollback", "", &[]),
    )
    .await;
    let err = drain_ops(&rx_owner).pop().unwrap();
    assert_eq!(err.0, ServerOpcodes::CalendarCommandResult as u16);
    assert_eq!(err.1[3], CALENDAR_ERROR_INTERNAL_LIKE_CPP);
    assert!(
        cal_reg.get_event(2).is_none(),
        "PreCommitFailure must roll back event ID 2"
    );

    // 3. UnknownCommit keeps committed memory state (fail-closed COMMIT fence) and reuses gap ID 2!
    cal_reg.clear_cooldowns_for_tests_like_cpp();
    cal_port.set_next_outcome(Some(CalendarPersistenceOutcomeLikeCpp::UnknownCommit(
        "lost connection after COMMIT".into(),
    )));
    dispatch_op(
        &mut s_owner,
        ClientOpcodes::CalendarAddEvent,
        build_add_event_pkt(0, -1, future_packed, 0, "Unknown Commit Kept", "", &[]),
    )
    .await;
    let kept = cal_reg
        .get_event(2)
        .expect("UnknownCommit must preserve event ID 2");
    assert_eq!(kept.title, "Unknown Commit Kept");
    drain_ops(&rx_owner);

    // 4. Periodic maintenance hook prunes stale >30-day event #1 + invite #10 in memory AND DB.
    let mut hook = build_periodic_quest_reset_hook_like_cpp(
        Arc::clone(&canonical),
        Arc::new(NoopQuestResetPort),
        3,
        3,
        Some(Arc::clone(&guild_reg)),
        None,
        Some((
            Arc::clone(&cal_reg),
            Arc::clone(&cal_port) as Arc<dyn CalendarPersistencePortLikeCpp>,
        )),
    );
    let _ = hook(now, vec![]).await;
    assert!(
        cal_reg.get_event(1).is_none(),
        "stale >30d event #1 must be pruned"
    );
    assert!(
        cal_reg.get_event(2).is_some(),
        "future event #2 must remain"
    );
    assert!(
        cal_reg.get_event(3).is_some(),
        "future event #3 must remain"
    );
    let store = cal_port.state.lock().unwrap();
    assert_eq!(store.deleted_events, vec![1]);
    assert_eq!(store.deleted_invites, vec![10]);
}
