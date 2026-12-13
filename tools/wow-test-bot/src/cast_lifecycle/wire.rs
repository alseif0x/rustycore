//! Exact request builders and logical packet trace for the scripted runner.

use super::*;

mod decode;
pub(super) use self::decode::{
    Cursor, decode_event, parse_loot_coin_removed, parse_loot_money_notify, parse_loot_release,
    write_msb_bits,
};

pub(super) fn build_action_packet(action: &Action) -> (u16, Vec<u8>) {
    match action {
        Action::ReleaseSpirit { check_instance } => {
            let mut body = [0u8; 1];
            write_msb_bits(&mut body, 0, 1, u32::from(*check_instance));
            (CMSG_RELEASE_SPIRIT, body.to_vec())
        }
        Action::ReclaimCorpse { corpse } => (CMSG_RECLAIM_CORPSE, corpse.packed()),
        Action::SpiritHealerActivate { healer } => match healer {
            CreatureTarget::Guid(healer) => (CMSG_SPIRIT_HEALER_ACTIVATE, healer.packed()),
            CreatureTarget::Observed(_) => {
                unreachable!("observed creature targets must resolve before packet building")
            }
        },
        Action::ResurrectResponse { offerer, response } => {
            let mut body = offerer.packed();
            body.extend(response.to_le_bytes());
            (CMSG_RESURRECT_RESPONSE, body)
        }
        Action::SelfRes { spell_id } => (CMSG_SELF_RES, spell_id.to_le_bytes().to_vec()),
        Action::AttackSwing { target } => match target {
            CreatureTarget::Guid(target) => (CMSG_ATTACK_SWING, target.packed()),
            CreatureTarget::Observed(_) => {
                unreachable!("observed creature targets must resolve before packet building")
            }
        },
        Action::AttackStop => (CMSG_ATTACK_STOP, Vec::new()),
        Action::LogoutRequest { idle_logout } => {
            (CMSG_LOGOUT_REQUEST, vec![u8::from(*idle_logout)])
        }
        Action::LogoutCancel {} => (CMSG_LOGOUT_CANCEL, Vec::new()),
        Action::ResetInstances {} => (CMSG_RESET_INSTANCES, Vec::new()),
        Action::SetDifficultyId { difficulty_id } => {
            (CMSG_SET_DIFFICULTY_ID, difficulty_id.to_le_bytes().to_vec())
        }
        Action::SetDungeonDifficulty { difficulty_id } => (
            CMSG_SET_DUNGEON_DIFFICULTY,
            difficulty_id.to_le_bytes().to_vec(),
        ),
        _ => unreachable!("only typed non-cast actions use this builder"),
    }
}

pub(super) fn build_realm_action_packet(action: &Action) -> Result<(u16, Vec<u8>)> {
    match action {
        Action::RequestRaidInfo {} => Ok((CMSG_REQUEST_RAID_INFO, Vec::new())),
        Action::QueryPlayerNames { players } => {
            let count =
                u32::try_from(players.len()).context("query_player_names count must fit u32")?;
            let mut body = Vec::with_capacity(4 + players.len() * 18);
            body.extend(count.to_le_bytes());
            for player in players {
                body.extend(player.packed());
            }
            Ok((CMSG_QUERY_PLAYER_NAMES, body))
        }
        Action::InstanceLockResponse { accept } => Ok((
            CMSG_INSTANCE_LOCK_RESPONSE,
            vec![if *accept { 0x80 } else { 0 }],
        )),
        Action::PartyInvite { name, target } => Ok((
            CMSG_PARTY_INVITE,
            crate::loot_race::build_party_invite(name, target.low, target.high)?,
        )),
        Action::PartyInviteResponse { accept } => Ok((
            CMSG_PARTY_INVITE_RESPONSE,
            vec![if *accept { 0x40 } else { 0x00 }],
        )),
        // LeaveGroup::Read always reads the presence bit for the optional party index.
        Action::LeaveGroup {} => Ok((CMSG_LEAVE_GROUP, vec![0])),
        _ => unreachable!("only typed realm actions use this builder"),
    }
}

pub(super) async fn send_traced_packet(
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    evidence: &mut Evidence,
    connection: Connection,
    action_index: Option<usize>,
    action: &str,
    opcode: u16,
    body: &[u8],
) -> Result<()> {
    let sent_sequence =
        record_send_attempt(evidence, connection, action_index, action, opcode, body);
    match send_encrypted_packet(stream, crypt, opcode, body).await {
        Ok(()) => {
            record_write_completed(evidence, sent_sequence);
            Ok(())
        }
        Err(error) => {
            record_write_failed(evidence, sent_sequence, &error.to_string());
            Err(error)
        }
    }
}

pub(super) fn record_send_attempt(
    evidence: &mut Evidence,
    connection: Connection,
    action_index: Option<usize>,
    action: &str,
    opcode: u16,
    body: &[u8],
) -> usize {
    let sent_sequence = evidence.sent_packets.len();
    let connection_sequence = take_connection_sequence(evidence, connection);
    let observation_sequence = evidence.trace.len();
    evidence.sent_packets.push(SentPacket {
        sequence: sent_sequence,
        observation_sequence,
        action_index,
        connection,
        connection_sequence,
        action: action.to_string(),
        opcode,
        bytes: body.len(),
        body_hex: hex::encode(body),
        body_sha256: format!("{:x}", Sha256::digest(body)),
        write_attempted: true,
        write_completed: false,
        write_error: None,
    });
    push_trace(
        evidence,
        TraceKind::SendAttempted,
        action_index,
        Some(action.to_string()),
        Some(connection),
        Some(connection_sequence),
        Some(opcode),
        Some(sent_sequence),
        None,
        Some(body.len()),
        false,
        None,
    );
    sent_sequence
}

pub(super) fn record_write_completed(evidence: &mut Evidence, sent_sequence: usize) {
    let sent = &mut evidence.sent_packets[sent_sequence];
    sent.write_completed = true;
    let (action_index, action, connection, connection_sequence, opcode, body_bytes) = (
        sent.action_index,
        sent.action.clone(),
        sent.connection,
        sent.connection_sequence,
        sent.opcode,
        sent.bytes,
    );
    push_trace(
        evidence,
        TraceKind::LocalWriteCompleted,
        action_index,
        Some(action),
        Some(connection),
        Some(connection_sequence),
        Some(opcode),
        Some(sent_sequence),
        None,
        Some(body_bytes),
        false,
        None,
    );
}

pub(super) fn record_write_failed(evidence: &mut Evidence, sent_sequence: usize, error: &str) {
    let sent = &mut evidence.sent_packets[sent_sequence];
    sent.write_error = Some(error.to_string());
    let (action_index, action, connection, connection_sequence, opcode, body_bytes) = (
        sent.action_index,
        sent.action.clone(),
        sent.connection,
        sent.connection_sequence,
        sent.opcode,
        sent.bytes,
    );
    push_trace(
        evidence,
        TraceKind::LocalWriteFailed,
        action_index,
        Some(action),
        Some(connection),
        Some(connection_sequence),
        Some(opcode),
        Some(sent_sequence),
        None,
        Some(body_bytes),
        false,
        Some(error.to_string()),
    );
}

pub(super) fn record_action_boundary(
    evidence: &mut Evidence,
    action_index: Option<usize>,
    action: &str,
    kind: TraceKind,
    detail: Option<String>,
) {
    push_trace(
        evidence,
        kind,
        action_index,
        Some(action.to_string()),
        None,
        None,
        None,
        None,
        None,
        None,
        false,
        detail,
    );
}

pub(super) fn record_socket_close(
    evidence: &mut Evidence,
    connection: Connection,
    error: Option<&std::io::Error>,
) {
    push_trace(
        evidence,
        TraceKind::LocalSocketClosed,
        None,
        Some("finish".to_string()),
        Some(connection),
        None,
        None,
        None,
        None,
        None,
        false,
        error.map(|error| error.to_string()),
    );
}

fn push_trace(
    evidence: &mut Evidence,
    kind: TraceKind,
    action_index: Option<usize>,
    action: Option<String>,
    connection: Option<Connection>,
    connection_sequence: Option<usize>,
    opcode: Option<u16>,
    sent_packet_sequence: Option<usize>,
    event_sequence: Option<usize>,
    body_bytes: Option<usize>,
    body_redacted: bool,
    detail: Option<String>,
) {
    let sequence = evidence.trace.len();
    evidence.trace.push(TraceEntry {
        sequence,
        kind,
        action_index,
        action,
        connection,
        connection_sequence,
        opcode,
        sent_packet_sequence,
        event_sequence,
        body_bytes,
        body_redacted,
        detail,
    });
}

fn take_connection_sequence(evidence: &mut Evidence, connection: Connection) -> usize {
    let counter = match connection {
        Connection::Instance => &mut evidence.connection_sequences.instance,
        Connection::Realm => &mut evidence.connection_sequences.realm,
    };
    let sequence = *counter;
    *counter += 1;
    sequence
}

pub(super) fn record_observed_packet(
    evidence: &mut Evidence,
    connection: Connection,
    opcode: u16,
    payload: &[u8],
) -> Option<usize> {
    let connection_sequence = take_connection_sequence(evidence, connection);
    if matches!(
        opcode,
        REDACTED_SMSG_AUTH_CHALLENGE
            | REDACTED_SMSG_AUTH_FAILED
            | REDACTED_SMSG_AUTH_RESPONSE
            | REDACTED_SMSG_ENTER_ENCRYPTED_MODE
            | REDACTED_SMSG_CONNECT_TO
    ) {
        push_trace(
            evidence,
            TraceKind::PacketRedacted,
            None,
            Some("authentication_or_transfer_control".to_string()),
            Some(connection),
            Some(connection_sequence),
            Some(opcode),
            None,
            None,
            Some(payload.len()),
            true,
            Some("key-bearing control body omitted".to_string()),
        );
        return None;
    }

    let event_sequence = evidence.events.len();
    let observation_sequence = evidence.trace.len();
    let mut event = decode_event(event_sequence, connection, opcode, payload);
    event.connection_sequence = connection_sequence;
    event.observation_sequence = observation_sequence;
    push_trace(
        evidence,
        TraceKind::PacketObserved,
        None,
        None,
        Some(connection),
        Some(connection_sequence),
        Some(opcode),
        None,
        Some(event_sequence),
        Some(payload.len()),
        false,
        None,
    );
    correlate_event(evidence, &mut event);
    evidence.events.push(event);
    Some(event_sequence)
}

pub(super) fn build_cast_spell_payload(
    spell_id: i32,
    cast_id: Guid,
    target: Option<Guid>,
) -> Vec<u8> {
    let mut body = cast_id.packed();
    body.extend(0i32.to_le_bytes());
    body.extend(0i32.to_le_bytes());
    body.extend(spell_id.to_le_bytes());
    body.extend(0u32.to_le_bytes()); // SpellXSpellVisualID
    body.extend(0f32.to_le_bytes()); // MissileTrajectory.Pitch
    body.extend(0f32.to_le_bytes()); // MissileTrajectory.Speed
    body.extend(Guid { low: 0, high: 0 }.packed()); // CraftingNPC
    body.extend(0u32.to_le_bytes()); // OptionalCurrencies count
    body.extend(0u32.to_le_bytes()); // OptionalReagents count
    body.extend(0u32.to_le_bytes()); // RemovedModifications count
    body.extend([0u8; 2]); // SendCastFlags, movement, weights, crafting order

    // SpellTargetData: 28-bit flags, four option bits, 7-bit name length.
    // Corpse targets use TARGET_FLAG_CORPSE_ALLY (0x8000), ordinary targets
    // TARGET_FLAG_UNIT (0x2). SpellCastTargets::Write (Spell.cpp:178) puts
    // either GUID in Unit; both packed GUID fields exist even for no target.
    let mut target_header = [0u8; 5];
    if let Some(target) = target {
        let flags = if target.high >> 58 == 14 { 0x8000 } else { 0x2 };
        write_msb_bits(&mut target_header, 0, 28, flags);
    }
    body.extend(target_header);
    body.extend(target.unwrap_or(Guid { low: 0, high: 0 }).packed());
    body.extend(Guid { low: 0, high: 0 }.packed());
    body
}

pub(super) fn build_cancel_cast_payload(cast_id: Guid, spell_id: u32) -> Vec<u8> {
    let mut body = cast_id.packed();
    body.extend(spell_id.to_le_bytes());
    body
}

pub(super) fn build_cancel_queued_spell_payload() -> Vec<u8> {
    Vec::new()
}

/// Classic registers SMSG_LOGOUT_COMPLETE on the realm connection with an empty
/// body (`Opcodes.cpp`, `LogoutComplete::Write`).  A logout seen on the instance
/// socket, or carrying any payload, is a transport defect and never confirmation.
pub(super) fn logout_complete_route(
    connection: Connection,
    payload: &[u8],
) -> Result<&'static str> {
    if connection != Connection::Realm {
        bail!("LogoutComplete arrived on the instance connection instead of realm");
    }
    if !payload.is_empty() {
        bail!(
            "LogoutComplete must have an empty body, got {} byte(s)",
            payload.len()
        );
    }
    Ok("realm")
}

pub(super) async fn collect_until(
    deadline: tokio::time::Instant,
    plan_deadline: tokio::time::Instant,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    controller: &mut Controller,
) -> Result<()> {
    collect_until_inner(
        deadline,
        stream,
        crypt,
        inflater,
        realm,
        controller,
        None,
        false,
        Some(plan_deadline),
    )
    .await
    .map(|_| ())
}

pub(super) async fn wait_for_server_disconnect(
    deadline: tokio::time::Instant,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    controller: &mut Controller,
) -> Result<()> {
    let mut disconnected = None;
    loop {
        let packet = next_packet(
            deadline,
            stream,
            crypt,
            inflater,
            realm,
            None,
            Some(&mut disconnected),
            None,
        )
        .await?;
        let Some((connection, opcode, payload)) = packet else {
            let connection = disconnected.context("timed out waiting for server disconnect")?;
            controller.evidence.server_disconnect_connection = Some(connection);
            controller.evidence.trace.push(TraceEntry {
                sequence: controller.evidence.trace.len(),
                kind: TraceKind::ServerSocketClosed,
                action_index: None,
                action: Some("server_disconnect_observed".to_string()),
                connection: Some(connection),
                connection_sequence: None,
                opcode: None,
                sent_packet_sequence: None,
                event_sequence: None,
                body_bytes: None,
                body_redacted: false,
                detail: Some("remote world socket reached frame-boundary EOF".to_string()),
            });
            return Ok(());
        };
        controller
            .observe_packet(
                connection == Connection::Instance,
                opcode,
                &payload,
                stream,
                crypt,
                realm,
            )
            .await?;
    }
}

/// WorldSession.cpp:676 sends realm LogoutComplete before :687 closes the
/// instance socket; their independent transports can deliver the EOF first.
pub(super) async fn collect_logout_until(
    deadline: tokio::time::Instant,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    controller: &mut Controller,
) -> Result<()> {
    if !controller.evidence.logout_request_completed || realm.is_none() {
        bail!("logout observation requires a completed request and a realm connection");
    }
    if collect_until_inner(
        deadline, stream, crypt, inflater, realm, controller, None, true, None,
    )
    .await?
    {
        Ok(())
    } else {
        bail!("timed out waiting for realm LogoutComplete");
    }
}

fn consume_next_raid_prompt(controller: &mut Controller) -> bool {
    let after = controller
        .evidence
        .sent_packets
        .iter()
        .rev()
        .find(|sent| sent.opcode == CMSG_INSTANCE_LOCK_RESPONSE)
        .map(|sent| sent.observation_sequence)
        .max(controller.last_waited_raid_prompt);
    let Some(event) = controller.evidence.events.iter().find(|event| {
        event.connection == Connection::Realm
            && event.opcode == SMSG_PENDING_RAID_LOCK
            && after.is_none_or(|seq| event.observation_sequence > seq)
    }) else {
        return false;
    };
    controller.last_waited_raid_prompt = Some(event.observation_sequence);
    true
}

pub(super) async fn wait_for_packet(
    deadline: tokio::time::Instant,
    connection: Connection,
    opcode: u16,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    controller: &mut Controller,
) -> Result<()> {
    // Login can deliver its raid prompt before the scripted actions begin.
    let waits_for_raid_prompt = connection == Connection::Realm && opcode == SMSG_PENDING_RAID_LOCK;
    if waits_for_raid_prompt && consume_next_raid_prompt(controller) {
        return Ok(());
    }
    if connection == Connection::Realm
        && opcode == SMSG_LOGOUT_COMPLETE
        && controller.evidence.logout_confirmed
        && controller.evidence.logout_route.as_deref() == Some("realm")
    {
        return Ok(());
    }
    let finishing_logout = connection == Connection::Realm
        && opcode == SMSG_LOGOUT_COMPLETE
        && controller.evidence.logout_request_completed;
    if collect_until_inner(
        deadline,
        stream,
        crypt,
        inflater,
        realm,
        controller,
        Some((connection, opcode)),
        finishing_logout,
        None,
    )
    .await?
    {
        if waits_for_raid_prompt && !consume_next_raid_prompt(controller) {
            bail!("received raid prompt was absent from the recorded realm events");
        }
        Ok(())
    } else {
        bail!(
            "timed out waiting for {connection:?} packet 0x{opcode:04X} before the action or plan deadline"
        );
    }
}

async fn collect_until_inner(
    deadline: tokio::time::Instant,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    controller: &mut Controller,
    match_packet: Option<(Connection, u16)>,
    finishing_logout: bool,
    frame_completion_limit: Option<tokio::time::Instant>,
) -> Result<bool> {
    let mut instance_closed = false;
    while tokio::time::Instant::now() < deadline {
        let tolerate_instance_eof = finishing_logout
            || (match_packet == Some((Connection::Instance, SMSG_LOGOUT_RESPONSE))
                && controller.evidence.logout_confirmed);
        let Some((connection, opcode, payload)) = next_packet(
            deadline,
            stream,
            crypt,
            inflater,
            realm,
            tolerate_instance_eof.then_some(&mut instance_closed),
            None,
            frame_completion_limit,
        )
        .await?
        else {
            break;
        };
        controller
            .observe_packet(
                connection == Connection::Instance,
                opcode,
                &payload,
                stream,
                crypt,
                realm,
            )
            .await?;
        if opcode == SMSG_LOGOUT_COMPLETE {
            if !controller.evidence.logout_request_completed {
                if let Some(event) = controller.evidence.events.last_mut() {
                    event.error = Some(
                        "LogoutComplete arrived before the scripted logout request".to_string(),
                    );
                }
                bail!("LogoutComplete arrived before the scripted logout request");
            }
            match logout_complete_route(connection, &payload) {
                Ok(route) => {
                    controller.evidence.logout_confirmed = true;
                    controller.evidence.logout_route = Some(route.to_string());
                }
                Err(error) => {
                    if let Some(event) = controller.evidence.events.last_mut() {
                        event.error.get_or_insert_with(|| error.to_string());
                    }
                    return Err(error);
                }
            }
            if match_packet == Some((connection, opcode)) {
                return Ok(true);
            }
            if let Some((wait_connection, wait_opcode)) = match_packet {
                if match_packet != Some((Connection::Instance, SMSG_LOGOUT_RESPONSE)) {
                    bail!(
                        "LogoutComplete arrived before wait_for_packet for {wait_connection:?} packet 0x{wait_opcode:04X}"
                    );
                }
            }
            if finishing_logout {
                return Ok(true);
            }
            if match_packet.is_some() {
                continue;
            }
            break;
        }
        if match_packet == Some((connection, opcode)) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) async fn drain_login_streams_with_controller(
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    result: &mut BotRunResult,
    controller: &mut Controller,
) -> Result<()> {
    if realm.is_none() {
        bail!("cast lifecycle login drain requires both sockets");
    }
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let mut quiet_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    loop {
        let read_deadline = quiet_deadline.min(deadline);
        let Some((connection, opcode, payload)) = next_packet(
            read_deadline,
            stream,
            crypt,
            inflater,
            realm,
            None,
            None,
            Some(deadline),
        )
        .await?
        else {
            if result.login_instance_object_update_seen {
                result.login_stream_drained = true;
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                bail!("login streams did not publish an instance object update");
            }
            quiet_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
            continue;
        };
        result.seen_opcodes.push(format!("0x{opcode:04X}"));
        if connection == Connection::Instance && opcode == SMSG_UPDATE_OBJECT {
            result.login_instance_object_update_seen = true;
        }
        if opcode == crate::chat_say::SMSG_CHAT {
            crate::chat_say::record(&payload, result);
        }
        controller
            .observe_packet(
                connection == Connection::Instance,
                opcode,
                &payload,
                stream,
                crypt,
                realm,
            )
            .await?;
        if opcode != SMSG_ON_MONSTER_MOVE {
            quiet_deadline = tokio::time::Instant::now() + Duration::from_secs(1);
        }
    }
}

async fn next_packet(
    deadline: tokio::time::Instant,
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    realm: &mut Option<EncryptedWorldConnection>,
    mut instance_closed: Option<&mut bool>,
    mut server_disconnect: Option<&mut Option<Connection>>,
    frame_completion_limit: Option<tokio::time::Instant>,
) -> Result<Option<(Connection, u16, Vec<u8>)>> {
    const PACKET_POLL_INTERVAL: Duration = Duration::from_millis(1);

    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        if let Some(disconnected) = server_disconnect.as_deref_mut() {
            if let Some(realm) = realm.as_mut() {
                match read_encrypted_packet_if_ready_for_disconnect(
                    &mut realm.stream,
                    &mut realm.crypt,
                    &mut realm.inflater,
                    remaining.min(PACKET_POLL_INTERVAL),
                    remaining,
                    "cast lifecycle realm packet",
                )
                .await?
                {
                    EncryptedPacketPoll::NotReady => {}
                    EncryptedPacketPoll::CleanEof => {
                        *disconnected = Some(Connection::Realm);
                        return Ok(None);
                    }
                    EncryptedPacketPoll::Packet((opcode, payload)) => {
                        return Ok(Some((Connection::Realm, opcode, payload)));
                    }
                }
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            match read_encrypted_packet_if_ready_for_disconnect(
                stream,
                crypt,
                inflater,
                remaining.min(PACKET_POLL_INTERVAL),
                remaining,
                "cast lifecycle instance packet",
            )
            .await?
            {
                EncryptedPacketPoll::NotReady => {}
                EncryptedPacketPoll::CleanEof => {
                    *disconnected = Some(Connection::Instance);
                    return Ok(None);
                }
                EncryptedPacketPoll::Packet((opcode, payload)) => {
                    return Ok(Some((Connection::Instance, opcode, payload)));
                }
            }
            continue;
        }
        if let Some(realm) = realm.as_mut() {
            if let Some((opcode, payload)) = read_lifecycle_frame(
                &mut realm.stream,
                &mut realm.crypt,
                &mut realm.inflater,
                deadline,
                frame_completion_limit,
                "cast lifecycle realm packet",
            )
            .await?
            {
                return Ok(Some((Connection::Realm, opcode, payload)));
            }
        }
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(None);
        }
        if let Some(closed) = instance_closed.as_deref_mut() {
            if *closed {
                continue;
            }
            // Tolerated logout waits accept frame-boundary EOF; malformed or
            // truncated encrypted frames still fail below.
            let mut byte = [0u8; 1];
            match tokio::time::timeout(remaining.min(PACKET_POLL_INTERVAL), stream.peek(&mut byte))
                .await
            {
                Err(_) => continue,
                Ok(Ok(0)) => {
                    *closed = true;
                    continue;
                }
                Ok(Ok(_)) => {}
                Ok(Err(error)) => bail!("cast lifecycle instance packet: peek failed: {error}"),
            }
        }
        if let Some((opcode, payload)) = read_lifecycle_frame(
            stream,
            crypt,
            inflater,
            deadline,
            frame_completion_limit,
            "cast lifecycle instance packet",
        )
        .await?
        {
            return Ok(Some((Connection::Instance, opcode, payload)));
        }
    }
}

async fn read_lifecycle_frame(
    stream: &mut TcpStream,
    crypt: &mut WorldCrypt,
    inflater: &mut ServerPacketInflater,
    admission_deadline: tokio::time::Instant,
    completion_limit: Option<tokio::time::Instant>,
    context: &str,
) -> Result<Option<(u16, Vec<u8>)>> {
    let poll_until = admission_deadline.min(tokio::time::Instant::now() + Duration::from_millis(1));
    let mut peek = [0u8; 1];
    match tokio::time::timeout_at(poll_until, stream.peek(&mut peek)).await {
        Err(_) => return Ok(None),
        Ok(Ok(0)) => bail!("{context}: connection closed"),
        Ok(Ok(_)) => {}
        Ok(Err(error)) => return Err(anyhow!("{context}: peek failed: {error}")),
    }
    let now = tokio::time::Instant::now();
    if now >= admission_deadline {
        return Ok(None);
    }
    // An ordinary wait or login quiet period can end between TCP fragments.
    // Once admitted, finish the frame within the transport and plan deadlines.
    let frame_deadline = completion_limit.map_or(admission_deadline, |hard_deadline| {
        hard_deadline.min(now + Duration::from_secs(5))
    });
    let packet = tokio::time::timeout_at(
        frame_deadline,
        read_encrypted_packet(stream, crypt, inflater),
    )
    .await
    .map_err(|_| anyhow!("{context}: encrypted frame read timed out"))??;
    Ok(Some(packet))
}
