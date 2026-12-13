// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Deterministic trace of the real Session driver.
//!
//! Every case here drives the production `update`/`process_pending` pair and
//! asserts on the phase trace they record. Nothing reimplements the order.

use super::*;
use crate::handlers::test_support::session_helpers::{
    install_session_realm_packet_channel, set_session_packet_rx,
};

use crate::session::driver::MAX_PACKETS_PER_UPDATE;
use crate::session::driver::phases::SessionDriverPhaseLikeCpp as Phase;

mod queued_packets {
    //! Exercise the actual driver and dispatcher with a local test-only thunk.
    //! The thunk records entry, then suspends marker 1; no timers or real DB are used.
    use super::*;
    use std::future::Future;
    use std::task::{Context, Poll, Waker};

    static PROBE: crate::session::registry::PacketHandlerEntry =
        crate::session::registry::PacketHandlerEntry {
            opcode: ClientOpcodes::QueryTime,
            status: SessionStatus::Authed,
            processing: PacketProcessing::Inplace,
            handler_name: "queued_packet_probe",
            handler: |session, _catalogs, mut packet| {
                Box::pin(async move {
                    let marker = packet.read_uint32().unwrap();
                    session
                        .core
                        .driver
                        .time_synchronization
                        .clock_delta_queue
                        .push_back((i64::from(marker), 0));
                    if marker == 1 {
                        std::future::pending::<()>().await;
                    }
                })
            },
        };

    fn marked_packet(marker: u32) -> WorldPacket {
        let mut packet = WorldPacket::new_empty();
        packet.write_uint16(ClientOpcodes::QueryTime as u16);
        packet.write_uint32(marker);
        packet.flush_bits();
        packet.reset_read();
        packet
    }

    #[tokio::test]
    async fn cancelled_handler_preserves_unselected_packets_without_replaying_partial_effects() {
        let (mut session, _tx, _rx) = make_session();
        // Replace only this session's entry; the production inventory is untouched.
        let mut builder = crate::session::registry::WorldPacketHandlerRegistryBuilder::new();
        for entry in session
            .dispatch_table
            .iter()
            .copied()
            .filter(|entry| entry.opcode != ClientOpcodes::QueryTime)
        {
            builder
                .register(entry)
                .expect("the session registry has unique opcodes");
        }
        builder
            .register(PROBE)
            .expect("the probe replaces the existing QueryTime entry");
        session.dispatch_table = std::sync::Arc::new(builder.build());
        for marker in [1, 2, 3] {
            session
                .core
                .admission
                .pending_packets
                .push_back(marked_packet(marker));
        }
        let mut pass = Box::pin(s14::process_pending(&mut session));
        assert!(matches!(
            pass.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        ));
        drop(pass);
        assert_eq!(
            session
                .core
                .driver
                .time_synchronization
                .clock_delta_queue
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![(1, 0)]
        );
        assert_eq!(session.core.admission.pending_packets.len(), 2);
        assert_eq!(
            session
                .core
                .admission
                .pending_packets
                .front()
                .unwrap()
                .data(),
            marked_packet(2).data()
        );
        assert_eq!(
            session
                .core
                .admission
                .pending_packets
                .back()
                .unwrap()
                .data(),
            marked_packet(3).data()
        );

        s14::process_pending(&mut session).await;
        assert!(session.core.admission.pending_packets.is_empty());
        assert_eq!(
            session
                .core
                .driver
                .time_synchronization
                .clock_delta_queue
                .iter()
                .copied()
                .collect::<Vec<_>>(),
            vec![(1, 0), (2, 0), (3, 0)]
        );
    }

    #[tokio::test]
    async fn dropping_an_unpolled_pass_leaves_the_entire_queue_owned_by_session() {
        let (mut session, _tx, _rx) = make_session();
        session
            .core
            .admission
            .pending_packets
            .push_back(marked_packet(2));
        drop(s14::process_pending(&mut session));
        assert_eq!(session.core.admission.pending_packets.len(), 1);
        assert_eq!(
            session
                .core
                .admission
                .pending_packets
                .front()
                .unwrap()
                .data(),
            marked_packet(2).data()
        );
    }

    #[tokio::test]
    async fn retained_packets_share_the_next_ingestion_budget_without_dropping_surplus() {
        let (mut session, _tx, _rx) = make_session();
        session
            .core
            .admission
            .pending_packets
            .push_back(marked_packet(2));
        session
            .core
            .admission
            .pending_packets
            .push_back(marked_packet(3));
        let (tx, rx) = flume::unbounded();
        set_session_packet_rx(&mut session, rx);
        for _ in 0..MAX_PACKETS_PER_UPDATE {
            tx.send(benign_packet()).unwrap();
        }
        assert_eq!(
            s14::update(&mut session, 0).await,
            MAX_PACKETS_PER_UPDATE - 2
        );
        assert_eq!(
            session.core.admission.pending_packets.len(),
            MAX_PACKETS_PER_UPDATE
        );
        assert_eq!(tx.len(), 2);
        assert_eq!(s14::update(&mut session, 0).await, 0);
        assert_eq!(tx.len(), 2);
        assert_eq!(
            session
                .core
                .admission
                .pending_packets
                .front()
                .unwrap()
                .data(),
            marked_packet(2).data()
        );
    }
}

/// A cheap packet the AntiDOS gate never throttles.
fn benign_packet() -> WorldPacket {
    let mut packet = WorldPacket::new_empty();
    packet.write_uint16(ClientOpcodes::QueryTime as u16);
    packet.flush_bits();
    packet.reset_read();
    packet
}

async fn one_pass(session: &mut WorldSession, diff_ms: u32) -> usize {
    s11::reset_driver_phase_trace_like_cpp(session);
    let processed = s14::update(session, diff_ms).await;
    s14::process_pending(session).await;
    processed
}

/// The frozen order of a pass with nothing to do and no logged-in player.
#[tokio::test]
async fn empty_pass_records_the_frozen_session_phase_order_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();

    let processed = one_pass(&mut session, 0).await;

    assert_eq!(processed, 0);
    assert_eq!(
        s11::driver_phase_trace_like_cpp(&session),
        &[
            Phase::DrainPrimaryPackets,
            Phase::DrainRealmPackets,
            Phase::ConnectionTimeout,
            Phase::FlushPacketSpoofBan,
            Phase::SessionCommands,
            Phase::ReconcileGroupState,
            Phase::CreatureKills,
            Phase::PollInstanceLink,
            Phase::PendingCreatureSpawn,
            Phase::DispatchQueuedPackets,
            Phase::CharacterRenameCallbacks,
        ]
    );
}

/// Sustained load keeps the same order and dispatches within the same pass.
#[tokio::test]
async fn sustained_load_keeps_the_phase_order_and_dispatches_in_the_same_pass_like_cpp() {
    let (mut session, pkt_tx, _send_rx) = make_session();
    for _ in 0..3 {
        pkt_tx.send(benign_packet()).unwrap();
    }

    let processed = one_pass(&mut session, 0).await;

    assert_eq!(processed, 3);
    let trace = s11::driver_phase_trace_like_cpp(&session);
    assert_eq!(trace.first(), Some(&Phase::DrainPrimaryPackets));
    assert_eq!(trace.last(), Some(&Phase::CharacterRenameCallbacks));
    // Ingestion strictly precedes dispatch: a packet read this pass is
    // dispatched this pass, never before it was read.
    let ingest = trace
        .iter()
        .position(|phase| *phase == Phase::DrainPrimaryPackets)
        .expect("ingestion phase");
    let dispatch = trace
        .iter()
        .position(|phase| *phase == Phase::DispatchQueuedPackets)
        .expect("dispatch phase");
    assert!(ingest < dispatch);
    assert!(session.core.admission.pending_packets.is_empty());
}

/// Bounded progress: one pass never ingests more than the shared budget, and
/// the surplus is left for the next pass rather than dropped.
#[tokio::test]
async fn ingestion_stops_at_the_shared_budget_like_cpp() {
    let (mut session, _bounded_tx, _send_rx) = make_session();
    // `make_session` wires a bounded(100) channel, which is exactly the
    // budget: overfilling it would block the test, not the driver. Install an
    // unbounded primary channel so the bound under test is the driver's.
    let (pkt_tx, pkt_rx) = flume::unbounded();
    set_session_packet_rx(&mut session, pkt_rx);
    let surplus = 7;
    for _ in 0..MAX_PACKETS_PER_UPDATE + surplus {
        pkt_tx.send(benign_packet()).unwrap();
    }

    s11::reset_driver_phase_trace_like_cpp(&mut session);
    let processed = s14::update(&mut session, 0).await;

    assert_eq!(processed, MAX_PACKETS_PER_UPDATE);
    assert_eq!(
        session.core.admission.pending_packets.len(),
        MAX_PACKETS_PER_UPDATE
    );
    assert_eq!(pkt_tx.len(), surplus);
}

/// The realm channel does not get its own budget: a saturated primary channel
/// leaves nothing for the realm drain in the same pass.
#[tokio::test]
async fn realm_and_primary_ingestion_share_one_budget_like_cpp() {
    let (mut session, _bounded_tx, _send_rx) = make_session();
    let (pkt_tx, pkt_rx) = flume::unbounded();
    set_session_packet_rx(&mut session, pkt_rx);
    let (realm_tx, realm_rx) = flume::unbounded();
    install_session_realm_packet_channel(&mut session, realm_rx);
    for _ in 0..MAX_PACKETS_PER_UPDATE {
        pkt_tx.send(benign_packet()).unwrap();
    }
    realm_tx.send(benign_packet()).unwrap();

    let processed = s14::update(&mut session, 0).await;

    assert_eq!(processed, MAX_PACKETS_PER_UPDATE);
    assert_eq!(realm_tx.len(), 1, "realm packet waits for the next pass");
}

/// Timeout: an expired idle deadline ends the session from inside the pass.
#[tokio::test]
async fn expired_idle_deadline_marks_the_session_disconnecting_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    assert!(!session.is_disconnecting());
    session.core.admission.socket_timeout_deadline_like_cpp =
        Instant::now() - Duration::from_secs(1);

    s11::reset_driver_phase_trace_like_cpp(&mut session);
    s14::update(&mut session, 0).await;

    assert!(s11::driver_phase_trace_like_cpp(&session).contains(&Phase::ConnectionTimeout));
    assert!(session.is_disconnecting());
}

/// Routing error / shutdown: a dropped sender ends the pass and the session.
#[tokio::test]
async fn disconnected_primary_channel_marks_the_session_disconnecting_like_cpp() {
    let (mut session, pkt_tx, _send_rx) = make_session();
    drop(pkt_tx);

    let processed = one_pass(&mut session, 0).await;

    assert_eq!(processed, 0);
    assert!(session.is_disconnecting());
}

/// No double tick: each pass records the sequence exactly once, and a second
/// pass repeats it rather than compounding it.
#[tokio::test]
async fn each_pass_records_the_phase_sequence_exactly_once_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();

    one_pass(&mut session, 0).await;
    let first = s11::driver_phase_trace_like_cpp(&session).to_vec();
    one_pass(&mut session, 0).await;
    let second = s11::driver_phase_trace_like_cpp(&session).to_vec();

    assert_eq!(first, second);
    for phase in &first {
        assert_eq!(
            first.iter().filter(|recorded| *recorded == phase).count(),
            1,
            "{phase:?} ran more than once in a single pass"
        );
    }
}
