//! World socket read/write loop regression scenarios, part 1 of 1.
//!
//! Moved out of the world_socket.rs root under #658; every test is unchanged.

use super::*;

#[tokio::test]
async fn session_channels_preserve_capacity_and_socket_pairing() {
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listener_addr = listener.local_addr().unwrap();
    let connect = TcpStream::connect(listener_addr);
    let (accepted, connected) = tokio::join!(listener.accept(), connect);
    let (server_stream, client_addr) = accepted.unwrap();
    let client_stream = connected.unwrap();

    let mut socket = WorldSocket::new(server_stream, client_addr);
    let (packet_rx, send_tx, write_fence) = socket.create_session_channels();

    assert_eq!(packet_rx.capacity(), Some(256));
    assert_eq!(send_tx.capacity(), Some(256));

    let inbound = [0x34, 0x12, 0xAB];
    socket
        .session_tx
        .as_ref()
        .expect("socket packet sender")
        .send(WorldPacket::from_bytes(&inbound))
        .unwrap();
    assert_eq!(packet_rx.recv_async().await.unwrap().data(), inbound);

    let outbound = vec![0x78, 0x56, 0xCD];
    send_tx.send(outbound.clone()).unwrap();
    assert_eq!(
        socket
            .send_rx
            .as_ref()
            .expect("socket send receiver")
            .recv_async()
            .await
            .unwrap(),
        outbound
    );

    let fence_wait = {
        let write_fence = write_fence.clone();
        let send_tx = send_tx.clone();
        tokio::spawn(async move {
            write_fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_millis(250))
                .await
        })
    };
    let marker = socket
        .send_rx
        .as_ref()
        .expect("socket send receiver")
        .recv_async()
        .await
        .unwrap();
    assert!(
        socket
            .send_write_fence_like_cpp
            .acknowledge_marker_like_cpp(&marker)
    );
    assert_eq!(
        fence_wait.await.unwrap(),
        SocketWriteFenceWaitResultLikeCpp::Written
    );

    drop(client_stream);
}

#[tokio::test]
async fn split_for_io_preserves_socket_compressor_history_like_cpp() {
    use flate2::{Decompress, FlushDecompress};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listener_addr = listener.local_addr().unwrap();
    let connect = TcpStream::connect(listener_addr);
    let (accepted, connected) = tokio::join!(listener.accept(), connect);
    let (server_stream, client_addr) = accepted.unwrap();
    let client_stream = connected.unwrap();

    let mut socket = WorldSocket::new(server_stream, client_addr);
    let first_opcode = 0x25E0_u16.to_le_bytes();
    let first_payload = vec![0xA5; compression::COMPRESSION_THRESHOLD + 257];
    let first = socket
        .compressor
        .compress_packet(&first_opcode, &first_payload);
    let second_opcode = 0x2724_u16.to_le_bytes();
    let second_payload = vec![0xA5; compression::COMPRESSION_THRESHOLD + 513];

    let mut uninterrupted = compression::PacketCompressor::new();
    let expected_first = uninterrupted.compress_packet(&first_opcode, &first_payload);
    let expected_second = uninterrupted.compress_packet(&second_opcode, &second_payload);
    assert_eq!(first, expected_first);

    socket.set_encrypt_key([0x42; 16]);
    let (_packet_rx, send_tx, _write_fence) = socket.create_session_channels();
    let (_reader, mut writer) = socket.split_for_io(send_tx);

    let second = writer
        .compressor
        .compress_packet(&second_opcode, &second_payload);
    assert_eq!(
        second, expected_second,
        "split_for_io must transfer the socket's existing deflate stream"
    );

    let mut inflater = Decompress::new(false);
    for (index, (packet, opcode, payload)) in [
        (&first, first_opcode, &first_payload),
        (&second, second_opcode, &second_payload),
    ]
    .into_iter()
    .enumerate()
    {
        let expected_size = i32::from_le_bytes(packet[0..4].try_into().unwrap()) as usize;
        let mut output = vec![0_u8; expected_size + 256];
        let base_out = inflater.total_out() as usize;
        inflater
            .decompress(&packet[12..], &mut output, FlushDecompress::Sync)
            .unwrap_or_else(|error| panic!("packet {index} failed persistent inflate: {error}"));
        let produced = inflater.total_out() as usize - base_out;
        output.truncate(produced);

        assert_eq!(produced, expected_size, "packet {index} decoded size");
        assert_eq!(&output[..2], &opcode, "packet {index} decoded opcode");
        assert_eq!(&output[2..], payload, "packet {index} decoded payload");
    }

    drop(client_stream);
}

#[tokio::test]
async fn write_fence_acknowledges_only_after_prior_fifo_packet_like_cpp() {
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, send_rx) = flume::bounded::<Vec<u8>>(4);
    let prior_packet = vec![0x23, 0x26, 0xAA];
    send_tx.send(prior_packet.clone()).unwrap();

    let wait_fence = {
        let fence = fence.clone();
        let send_tx = send_tx.clone();
        tokio::spawn(async move {
            fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_millis(250))
                .await
        })
    };

    assert_eq!(send_rx.recv_async().await.unwrap(), prior_packet);
    let marker = send_rx.recv_async().await.unwrap();
    assert!(SocketWriteFenceLikeCpp::marker_id_like_cpp(&marker).is_some());
    assert!(!wait_fence.is_finished());
    assert!(fence.acknowledge_marker_like_cpp(&marker));
    assert_eq!(
        wait_fence.await.unwrap(),
        SocketWriteFenceWaitResultLikeCpp::Written
    );
}

#[tokio::test]
async fn write_fence_waits_for_acknowledgement_within_caller_bound_like_cpp() {
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, send_rx) = flume::bounded::<Vec<u8>>(2);
    let wait_fence = {
        let fence = fence.clone();
        tokio::spawn(async move {
            fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_secs(1))
                .await
        })
    };

    let marker = send_rx.recv_async().await.unwrap();
    assert!(SocketWriteFenceLikeCpp::marker_id_like_cpp(&marker).is_some());
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!wait_fence.is_finished());
    assert!(fence.acknowledge_marker_like_cpp(&marker));
    assert_eq!(
        wait_fence.await.unwrap(),
        SocketWriteFenceWaitResultLikeCpp::Written
    );
}

#[tokio::test]
async fn write_fence_fails_when_physical_writer_closes_like_cpp() {
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, send_rx) = flume::bounded::<Vec<u8>>(1);
    let wait_fence = {
        let fence = fence.clone();
        let send_tx = send_tx.clone();
        tokio::spawn(async move {
            fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_secs(1))
                .await
        })
    };

    let marker = send_rx.recv_async().await.unwrap();
    assert!(SocketWriteFenceLikeCpp::marker_id_like_cpp(&marker).is_some());
    fence.close_writer_like_cpp();
    assert_eq!(
        wait_fence.await.unwrap(),
        SocketWriteFenceWaitResultLikeCpp::WriterClosed
    );
    assert!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    );

    assert_eq!(
        fence
            .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_secs(1))
            .await,
        SocketWriteFenceWaitResultLikeCpp::WriterClosed
    );
}

#[tokio::test]
async fn write_fence_reports_configured_stalled_writer_timeout_like_cpp() {
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(1);

    assert_eq!(
        fence
            .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_millis(20),)
            .await,
        SocketWriteFenceWaitResultLikeCpp::TimedOut
    );
    assert!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    );
}

#[tokio::test]
async fn cancelled_write_fence_removes_pending_acknowledgement_like_cpp() {
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, _send_rx) = flume::bounded::<Vec<u8>>(1);
    send_tx.send(vec![0x23, 0x26, 0xAA]).unwrap();

    let wait_fence = {
        let fence = fence.clone();
        let send_tx = send_tx.clone();
        tokio::spawn(async move {
            fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_secs(30))
                .await
        })
    };

    for _ in 0..100 {
        if !fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
        {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len(),
        1
    );

    wait_fence.abort();
    assert!(wait_fence.await.unwrap_err().is_cancelled());
    assert!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    );
}

#[tokio::test]
async fn cancelled_after_marker_dequeued_still_consumes_marker_without_null_opcode_write_like_cpp()
{
    let fence = SocketWriteFenceLikeCpp::default();
    let (send_tx, send_rx) = flume::bounded::<Vec<u8>>(1);
    let wait_fence = {
        let fence = fence.clone();
        let send_tx = send_tx.clone();
        tokio::spawn(async move {
            fence
                .wait_for_prior_packets_written_like_cpp(&send_tx, Duration::from_secs(30))
                .await
        })
    };

    // The writer has already dequeued the internal marker. Cancellation
    // now removes only the pending oneshot; it cannot remove this byte
    // sequence from the writer's local variable.
    let marker = send_rx.recv_async().await.unwrap();
    assert!(SocketWriteFenceLikeCpp::marker_id_like_cpp(&marker).is_some());
    assert_eq!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len(),
        1
    );
    wait_fence.abort();
    assert!(wait_fence.await.unwrap_err().is_cancelled());
    assert!(
        fence
            .state
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    );

    // This is the exact first branch in `SocketWriter::run`: marker
    // recognition is independent of whether an acknowledgement sender is
    // still pending, so the bytes are consumed by `continue` and can
    // never reach `write_encrypted` as NULL_OPCODE.
    let mut bytes_passed_to_writer = Vec::new();
    if !fence.acknowledge_marker_like_cpp(&marker) {
        bytes_passed_to_writer.push(marker);
    }
    assert!(bytes_passed_to_writer.is_empty());
}

#[test]
fn hex_conversion() {
    let bytes = hex_to_bytes("DEADBEEF").unwrap();
    assert_eq!(bytes, vec![0xDE, 0xAD, 0xBE, 0xEF]);
}

#[test]
fn hex_empty() {
    let bytes = hex_to_bytes("").unwrap();
    assert!(bytes.is_empty());
}

#[test]
fn hex_odd_length_non_ascii_and_invalid_digits_return_none_without_panicking() {
    assert_eq!(hex_to_bytes("A"), None);
    assert_eq!(hex_to_bytes("ABC"), None);
    assert_eq!(hex_to_bytes("éé"), None);
    assert_eq!(hex_to_bytes("DEAD😀"), None);
    assert_eq!(hex_to_bytes("ZZZZ"), None);
}

#[test]
fn sign_encryption_produces_64_bytes() {
    let key = [0x42u8; 16];
    let sig = sign_enable_encryption(&key, true);
    assert_eq!(sig.len(), 64);

    // Same inputs should produce same signature (Ed25519 is deterministic)
    let sig2 = sign_enable_encryption(&key, true);
    assert_eq!(sig, sig2);
}

#[test]
fn sign_encryption_differs_with_enabled_flag() {
    let key = [0x42u8; 16];
    let sig_on = sign_enable_encryption(&key, true);
    let sig_off = sign_enable_encryption(&key, false);
    assert_ne!(sig_on, sig_off);
}

#[test]
fn connection_init_strings() {
    assert_eq!(SERVER_CONNECTION_INIT.len(), 53);
    assert_eq!(CLIENT_CONNECTION_INIT.len(), 53);
    assert!(SERVER_CONNECTION_INIT.ends_with(b"\n"));
    assert!(CLIENT_CONNECTION_INIT.ends_with(b"\n"));
}

#[test]
fn seeds_are_16_bytes() {
    assert_eq!(AUTH_CHECK_SEED.len(), 16);
    assert_eq!(SESSION_KEY_SEED.len(), 16);
    assert_eq!(CONTINUED_SESSION_SEED.len(), 16);
    assert_eq!(ENCRYPTION_KEY_SEED.len(), 16);
    assert_eq!(ENABLE_ENCRYPTION_SEED.len(), 16);
    assert_eq!(ENABLE_ENCRYPTION_CONTEXT.len(), 16);
}

#[test]
fn private_key_is_32_bytes() {
    assert_eq!(ENTER_ENCRYPTED_MODE_PRIVATE_KEY.len(), 32);
}

#[test]
fn compression_threshold_uses_payload_len_like_cpp() {
    let packet_with_payload = |payload_len: usize| vec![0u8; 2 + payload_len];

    assert!(!should_compress_server_packet_like_cpp(
        &packet_with_payload(compression::COMPRESSION_THRESHOLD - 1)
    ));
    assert!(!should_compress_server_packet_like_cpp(
        &packet_with_payload(compression::COMPRESSION_THRESHOLD)
    ));
    assert!(should_compress_server_packet_like_cpp(
        &packet_with_payload(compression::COMPRESSION_THRESHOLD + 1)
    ));
}

#[test]
fn overspeed_ping_tracker_matches_cpp_threshold() {
    let mut tracker = OverspeedPingTrackerLikeCpp::default();
    let start = Instant::now();

    assert!(!tracker.record_ping(start, 2));
    assert!(!tracker.record_ping(start + Duration::from_secs(1), 2));
    assert!(!tracker.record_ping(start + Duration::from_secs(2), 2));
    assert!(tracker.record_ping(start + Duration::from_secs(3), 2));
}

#[test]
fn overspeed_ping_tracker_resets_after_cpp_window() {
    let mut tracker = OverspeedPingTrackerLikeCpp::default();
    let start = Instant::now();

    assert!(!tracker.record_ping(start, 2));
    assert!(!tracker.record_ping(start + Duration::from_secs(1), 2));
    assert!(!tracker.record_ping(start + Duration::from_secs(28), 2));
    assert!(!tracker.record_ping(start + Duration::from_secs(29), 2));
}

#[test]
fn overspeed_ping_tracker_can_be_disabled_like_cpp() {
    let mut tracker = OverspeedPingTrackerLikeCpp::default();
    let start = Instant::now();

    for offset in 0..10 {
        assert!(!tracker.record_ping(start + Duration::from_secs(offset), 0));
    }
}

#[test]
fn account_ip_lock_rejects_only_when_locked_ip_changes_like_cpp() {
    assert!(!account_ip_lock_rejects_like_cpp(
        false, "10.0.0.1", "10.0.0.2"
    ));
    assert!(!account_ip_lock_rejects_like_cpp(
        true, "10.0.0.1", "10.0.0.1"
    ));
    assert!(account_ip_lock_rejects_like_cpp(
        true, "10.0.0.1", "10.0.0.2"
    ));
}

#[test]
fn account_country_lock_rejects_like_cpp_world_auth() {
    assert!(!account_country_lock_rejects_like_cpp("", "es"));
    assert!(!account_country_lock_rejects_like_cpp("00", "es"));
    assert!(!account_country_lock_rejects_like_cpp("es", ""));
    assert!(!account_country_lock_rejects_like_cpp("es", "es"));
    assert!(account_country_lock_rejects_like_cpp("es", "fr"));
}

#[test]
fn activate_negative_mute_time_computes_future_unix_timestamp_like_cpp() {
    assert_eq!(activate_negative_mute_time_like_cpp(0, 1_750_000_000), None);
    assert_eq!(
        activate_negative_mute_time_like_cpp(1_750_000_500, 1_750_000_000),
        None
    );
    assert_eq!(
        activate_negative_mute_time_like_cpp(-300, 1_750_000_000),
        Some(1_750_000_300)
    );
}

fn sample_account_info(
    id: u32,
    is_locked_to_ip: bool,
    last_ip: &str,
    is_banned_account: bool,
    is_banned_bnet: bool,
    mute_time: i64,
) -> AccountInfo {
    AccountInfo {
        id,
        session_key_hex: "11".repeat(64),
        last_ip: last_ip.to_string(),
        is_locked_to_ip,
        lock_country: "00".to_string(),
        expansion: 2,
        mute_time,
        locale: "enUS".to_string(),
        recruiter: 0,
        is_a_recruiter: false,
        os: "Wn64".to_string(),
        timezone_offset: 0,
        battlenet_account_id: id,
        security: 0,
        instant_logout_permission: false,
        can_join_dungeon_finder: true,
        cannot_earn_achievements: false,
        is_banned_bnet,
        is_banned_account,
        win64_auth_seed: [0x22; 16],
        client_address: None,
        derived_session_key: Vec::new(),
    }
}

fn build_valid_auth_session(server_challenge: &[u8; 16], account: &AccountInfo) -> AuthSession {
    let local_challenge = [0x33u8; 16];
    let key_data = hex_to_bytes(&account.session_key_hex).unwrap();
    let digest_key_hash: [u8; 32] = {
        let mut hasher = Sha256::new();
        hasher.update(&key_data);
        hasher.update(&account.win64_auth_seed);
        hasher.finalize().into()
    };
    let mut hmac = HmacSha256::new(&digest_key_hash);
    hmac.update(&local_challenge);
    hmac.update(server_challenge);
    hmac.update(&AUTH_CHECK_SEED);
    let full = hmac.finalize();
    let mut digest = [0u8; 24];
    digest.copy_from_slice(&full[..24]);
    AuthSession {
        dos_response: 0,
        region_id: 1,
        battlegroup_id: 1,
        realm_id: 1,
        local_challenge,
        digest,
        use_ipv6: false,
        realm_join_ticket: format!("{}#1", account.id),
    }
}

fn write_unencrypted_auth_session_bytes(auth: &AuthSession) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&(ClientOpcodes::AuthSession as u16).to_le_bytes());
    payload.extend_from_slice(&auth.dos_response.to_le_bytes());
    payload.extend_from_slice(&auth.region_id.to_le_bytes());
    payload.extend_from_slice(&auth.battlegroup_id.to_le_bytes());
    payload.extend_from_slice(&auth.realm_id.to_le_bytes());
    payload.extend_from_slice(&auth.local_challenge);
    payload.extend_from_slice(&auth.digest);
    payload.push(u8::from(auth.use_ipv6));
    payload.extend_from_slice(&(auth.realm_join_ticket.len() as i32).to_le_bytes());
    payload.extend_from_slice(auth.realm_join_ticket.as_bytes());
    let header = PacketHeader::new(payload.len() as i32, [0u8; TAG_SIZE]);
    let mut frame = header.to_bytes().to_vec();
    frame.extend_from_slice(&payload);
    frame
}

async fn read_unencrypted_server_packet(client: &mut TcpStream) -> (u16, Vec<u8>) {
    let mut hdr = [0u8; HEADER_SIZE];
    client.read_exact(&mut hdr).await.unwrap();
    let parsed = PacketHeader::read(&hdr);
    let mut body = vec![0u8; parsed.size as usize];
    client.read_exact(&mut body).await.unwrap();
    let opcode = u16::from_le_bytes([body[0], body[1]]);
    (opcode, body[2..].to_vec())
}

#[tokio::test]
async fn handle_auth_session_sends_auth_response_error_for_banned_and_ip_locked_accounts() {
    use tokio::net::TcpListener;

    for (label, account, expected_code) in [
        (
            "account_banned",
            sample_account_info(101, false, "127.0.0.1", true, false, 0),
            ERROR_GAME_ACCOUNT_BANNED_LIKE_CPP,
        ),
        (
            "bnet_banned",
            sample_account_info(102, false, "127.0.0.1", false, true, 0),
            ERROR_GAME_ACCOUNT_BANNED_LIKE_CPP,
        ),
        (
            "ip_locked_mismatch",
            sample_account_info(103, true, "203.0.113.5", false, false, 0),
            ERROR_RISK_ACCOUNT_LOCKED_LIKE_CPP,
        ),
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (accepted, connected) = tokio::join!(listener.accept(), TcpStream::connect(addr));
        let (server_stream, client_addr) = accepted.unwrap();
        let mut client_stream = connected.unwrap();

        let mut socket = WorldSocket::new(server_stream, client_addr);
        let auth = build_valid_auth_session(socket.server_challenge(), &account);
        let err = socket
            .handle_auth_session(&auth, &account)
            .await
            .expect_err(label);
        assert!(
            matches!(err, WorldSocketError::AuthFailed(_)),
            "{label}: unexpected error {err:?}"
        );

        let (opcode, payload) = read_unencrypted_server_packet(&mut client_stream).await;
        assert_eq!(
            opcode,
            ServerOpcodes::AuthResponse as u16,
            "{label}: expected SMSG_AUTH_RESPONSE"
        );
        let result_code = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
        assert_eq!(
            result_code, expected_code,
            "{label}: wrong AuthResponse result"
        );
        assert_eq!(payload[4], 0, "{label}: no success/wait bits expected");
    }
}

#[tokio::test]
async fn authenticate_activates_negative_mutetime_and_invokes_lookup_persistence() {
    use tokio::net::TcpListener;

    struct MockMuteActivationLookup {
        account: AccountInfo,
        persisted: Mutex<Vec<(u32, i64)>>,
    }

    impl AccountLookup for MockMuteActivationLookup {
        fn lookup_account(
            &self,
            _realm_join_ticket: &str,
        ) -> Pin<Box<dyn Future<Output = Option<AccountInfo>> + Send + '_>> {
            let acc = self.account.clone();
            Box::pin(async move { Some(acc) })
        }

        fn persist_activated_mute_time_like_cpp(
            &self,
            account_id: u32,
            activated_mute_time: i64,
        ) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
            self.persisted
                .lock()
                .unwrap()
                .push((account_id, activated_mute_time));
            Box::pin(async {})
        }
    }

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (accepted, connected) = tokio::join!(listener.accept(), TcpStream::connect(addr));
    let (server_stream, client_addr) = accepted.unwrap();
    let mut client_stream = connected.unwrap();

    let account = sample_account_info(204, false, "127.0.0.1", false, false, -240);
    let lookup = MockMuteActivationLookup {
        account: account.clone(),
        persisted: Mutex::new(Vec::new()),
    };

    let mut socket = WorldSocket::new(server_stream, client_addr);
    let auth = build_valid_auth_session(socket.server_challenge(), &account);
    let auth_frame = write_unencrypted_auth_session_bytes(&auth);

    let ack_payload = (ClientOpcodes::EnterEncryptedModeAck as u16).to_le_bytes();
    let ack_hdr = PacketHeader::new(ack_payload.len() as i32, [0u8; TAG_SIZE]);
    let mut ack_frame = ack_hdr.to_bytes().to_vec();
    ack_frame.extend_from_slice(&ack_payload);

    let client_task = tokio::spawn(async move {
        client_stream.write_all(&auth_frame).await.unwrap();
        client_stream.flush().await.unwrap();
        let (opcode, _payload) = read_unencrypted_server_packet(&mut client_stream).await;
        assert_eq!(opcode, ServerOpcodes::EnterEncryptedMode as u16);
        client_stream.write_all(&ack_frame).await.unwrap();
        client_stream.flush().await.unwrap();
    });

    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    socket.authenticate(&lookup).await.unwrap();
    client_task.await.unwrap();

    let persisted = lookup.persisted.lock().unwrap().clone();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].0, 204);
    assert!(
        persisted[0].1 >= before + 240,
        "activated mutetime {} should be >= {}",
        persisted[0].1,
        before + 240
    );
    assert_eq!(socket.account_info().unwrap().mute_time, persisted[0].1);
}
