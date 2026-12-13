// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[tokio::test]
async fn repop_request_creates_saved_corpse_and_releases_to_graveyard_like_cpp() {
    let (mut session, send_rx, realm_rx, player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_301);
    set_death_timer_for_driver(&mut session, 12_345);
    session
        .core
        .with_owned_player_mut_like_cpp(|player| player.set_player_flag(0x0000_4000))
        .expect("canonical Player for OOB setup");

    handle_repop_request(&mut session, repop_request_packet(true)).await;

    // BuildPlayerRepop: ghost at 1 health, corpse on the map at the death spot.
    assert!(!player_is_alive(&session));
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    let player_flags = session
        .core
        .with_owned_player_like_cpp(|player| player.data().player_flags)
        .expect("canonical Player flags after repop");
    assert_eq!(player_flags & 0x0000_4000, 0, "RepopAtGraveyard clears OOB");
    assert_eq!(canonical_player_health_snapshot(&session), Some((1, 1_000)));
    assert!(current_corpse_guid_like_cpp(&session, player_guid).is_some());
    assert_eq!(
        wow_world_entities::player_corpse_location_like_cpp(&session),
        Some((571, Position::new(1.0, 2.0, 3.0, 0.0)))
    );
    assert_eq!(death_timer_from_driver(&session), 0);

    // Corpse::SaveToDB on a non-instanceable map; no prior corpse to delete.
    let saves = port.saves.lock().unwrap().clone();
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0].owner_guid, 4_301);
    assert_eq!(saves[0].map_id, 571);
    assert_eq!(
        (saves[0].pos_x, saves[0].pos_y, saves[0].pos_z),
        (1.0, 2.0, 3.0)
    );
    assert_eq!(saves[0].race, 1);
    assert_eq!(saves[0].corpse_type, 1);
    assert_eq!(
        saves[0].item_cache.split(' ').count(),
        wow_entities::CORPSE_ITEMS + 1
    );
    assert!(port.deletes.lock().unwrap().is_empty());

    // RepopAtGraveyard: near teleport to WorldSafeLocs 4, then DeathReleaseLoc.
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        1
    );
    // PreRessurect, the unconditional mirror stops, teleport's CancelCombat
    // and DeathReleaseLoc use realm; reclaim delay and teleport use instance.
    assert_eq!(
        sent_opcodes(&realm_rx),
        vec![
            ServerOpcodes::PreRessurect as u16,
            ServerOpcodes::CancelCombat as u16,
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::CancelCombat as u16,
            ServerOpcodes::DeathReleaseLoc as u16,
        ]
    );
    let opcodes = sent_opcodes(&send_rx);
    assert!(!opcodes.contains(&(ServerOpcodes::PreRessurect as u16)));
    assert!(!opcodes.contains(&(ServerOpcodes::DeathReleaseLoc as u16)));
    let reclaim_delay = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::CorpseReclaimDelay as u16)
        .expect("BuildPlayerRepop sends the reclaim delay");
    let teleport = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveTeleport as u16)
        .expect("RepopAtGraveyard teleports to the graveyard");
    assert!(reclaim_delay < teleport);
}

#[tokio::test]
async fn spawn_corpse_bones_deletes_rows_and_leaves_bones_like_cpp() {
    let (mut session, _send_rx, _realm_rx, player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_302);
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    let corpse_guid = current_corpse_guid_like_cpp(&session, player_guid).unwrap();
    let generators = s12::id_gens(&session);

    assert!(
        wow_world_entities::spawn_corpse_bones_like_cpp(
            &mut session,
            generators.item.as_ref(),
            false,
        )
        .await
    );

    assert!(current_corpse_guid_like_cpp(&session, player_guid).is_none());
    assert_eq!(
        wow_world_entities::player_corpse_location_like_cpp(&session),
        None
    );
    assert_eq!(*port.deletes.lock().unwrap(), vec![4_302]);
    let manager = crate::session::hub_ref(&session)
        .core
        .canonical_map_manager
        .clone()
        .unwrap();
    let manager = manager.lock().unwrap();
    let bones = manager
        .find_map(571, 0)
        .unwrap()
        .map()
        .get_typed_corpse(corpse_guid)
        .expect("bones keep the corpse counter on the same map");
    assert_eq!(bones.corpse_type(), wow_entities::CorpseType::Bones);
}

#[tokio::test]
async fn failed_bones_delete_disconnects_and_fences_immediate_resurrection() {
    let (mut session, send_rx, _realm_rx, player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_311);
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    assert_eq!(
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, player_guid, 0, 0),
        crate::session::MoveTeleportAckActionLikeCpp::Accepted
    );
    assert!(current_corpse_guid_like_cpp(&session, player_guid).is_some());

    let resurrecter = ObjectGuid::create_player(1, 4_312);
    port.fail_next_delete();
    assert!(set_rep_res_request(
        &mut session,
        wow_entities::PlayerResurrectionRequestLikeCpp {
            resurrecter,
            // TeleportTo rejects this map. C++ continues ResurrectUsingRequestData
            // at the current location when no teleport remains pending.
            map_id: 9_999,
            position: Position::new(11.0, 22.0, 33.0, 1.5),
            health: 450,
            mana: 120,
            aura: 0,
        }
    ));

    let _release_packets: Vec<_> = send_rx.try_iter().collect();
    handle_resurrect_response(&mut session, resurrect_response_packet(resurrecter, 0)).await;

    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert!(player_is_alive(&session));
    assert_eq!(session_player_health(&session), 450);
    assert_eq!(port.delete_requests(), vec![4_311]);
    assert_eq!(
        session.core.with_owned_player_like_cpp(|player| player
            .resurrection_state_like_cpp()
            .delayed_after_teleport
            .map(|continuation| continuation.phase)),
        Some(Some(wow_entities::PlayerResurrectionPhase::BonesInFlight)),
        "an unconfirmed delete retains the continuation"
    );
    assert!(
        session.core.player_handle_like_cpp.is_some(),
        "owner is retained"
    );
    assert_eq!(
        s14::save_player(&mut session).await,
        crate::session::PlayerSaveOutcomeLikeCpp::Deferred,
        "the canonical save fence blocks a full save before corpse deletion is confirmed"
    );

    // A duplicate client response cannot rerun corpse deletion or release the
    // retained owner after the partial native resurrection has made it alive.
    handle_resurrect_response(&mut session, resurrect_response_packet(resurrecter, 0)).await;
    assert_eq!(port.delete_requests(), vec![4_311]);
    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert!(session.core.player_handle_like_cpp.is_some());
}

#[tokio::test]
async fn failed_bones_delete_disconnects_from_near_teleport_ack() {
    let (mut session, _send_rx, _realm_rx, player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_313);
    session.set_map_store(crate::teleport_test_fixtures::world_maps([571]));
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    assert_eq!(
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, player_guid, 0, 0),
        crate::session::MoveTeleportAckActionLikeCpp::Accepted
    );

    let resurrecter = ObjectGuid::create_player(1, 4_314);
    port.fail_next_delete();
    assert!(set_rep_res_request(
        &mut session,
        wow_entities::PlayerResurrectionRequestLikeCpp {
            resurrecter,
            map_id: 571,
            position: Position::new(11.0, 22.0, 33.0, 1.5),
            health: 450,
            mana: 120,
            aura: 0,
        }
    ));
    handle_resurrect_response(&mut session, resurrect_response_packet(resurrecter, 0)).await;
    assert!(
        crate::session::hub_ref(&session)
            .player_teleport_state_snapshot_like_cpp()
            .is_some_and(|state| state.near_pending)
    );

    let catalogs = s14::handler_catalogs(&session);
    let registration = crate::session::registry::get_handler(ClientOpcodes::MoveTeleportAck)
        .expect("registered MoveTeleportAck handler");
    let mut ack = WorldPacket::new_empty();
    ack.write_packed_guid(&player_guid);
    ack.write_int32(0);
    ack.write_int32(0);
    (registration.handler)(&mut session, &catalogs, ack).await;

    assert_eq!(session.state(), crate::session::SessionState::Disconnecting);
    assert_eq!(port.delete_requests(), vec![4_313]);
    assert_eq!(
        session.core.with_owned_player_like_cpp(|player| player
            .resurrection_state_like_cpp()
            .delayed_after_teleport
            .map(|continuation| continuation.phase)),
        Some(Some(wow_entities::PlayerResurrectionPhase::BonesInFlight))
    );
    assert_eq!(
        s14::save_player(&mut session).await,
        crate::session::PlayerSaveOutcomeLikeCpp::Deferred
    );
    assert!(session.core.player_handle_like_cpp.is_some());
}

#[tokio::test]
async fn second_repop_after_release_is_ignored_like_cpp() {
    let (mut session, _send_rx, _realm_rx, _player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_303);
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    handle_repop_request(&mut session, repop_request_packet(true)).await;

    assert_eq!(port.saves.lock().unwrap().len(), 1);
    assert_eq!(
        session.fixtures.combat.represented_repop_at_graveyard_count,
        1
    );
}

#[test]
fn corpse_reclaim_delay_follows_cpp_death_expire_steps_like_cpp() {
    use wow_world_core::session::DeathPolicyLikeCpp;
    use wow_world_entities::{
        corpse_reclaim_delay_secs_like_cpp, updated_death_expire_time_like_cpp,
    };
    let policy = DeathPolicyLikeCpp::default();
    let now = 1_000_000;

    // First death: expire = now + 5 min, delay 30 s.
    let first = updated_death_expire_time_like_cpp(false, 0, now, policy);
    assert_eq!(first, now + 300);
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(false, first, now, policy),
        30
    );
    // A second death 100 s later: one partial period left, so C++ extends to
    // two full steps from now (count = 200/300 + 1 = 1) and the delay is 60 s.
    let later = now + 100;
    let second = updated_death_expire_time_like_cpp(false, first, later, policy);
    assert_eq!(second, later + 600);
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(false, second, later, policy),
        60
    );
    // Dying again at once: count = 600/300 + 1 = 3 reaches MAX_DEATH_COUNT,
    // so the expire time caps at three steps and the delay at 120 s.
    let third = updated_death_expire_time_like_cpp(false, second, later, policy);
    assert_eq!(third, later + 900);
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(false, third, later, policy),
        120
    );
    assert_eq!(
        updated_death_expire_time_like_cpp(false, third, later, policy),
        later + 900
    );
    // Once the window has passed the delay drops back to the first step.
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(false, third, later + 900, policy),
        30
    );

    // PvE delay disabled: always 0 and the expire time does not move.
    let no_pve = DeathPolicyLikeCpp {
        corpse_reclaim_delay_pve: false,
        ..policy
    };
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(false, third, now, no_pve),
        0
    );
    assert_eq!(updated_death_expire_time_like_cpp(false, 7, now, no_pve), 7);
    // PvP delay disabled: always the first step.
    let no_pvp = DeathPolicyLikeCpp {
        corpse_reclaim_delay_pvp: false,
        ..policy
    };
    assert_eq!(
        corpse_reclaim_delay_secs_like_cpp(true, third, now, no_pvp),
        30
    );
}

#[test]
fn corpse_flags_and_item_cache_match_cpp_like_cpp() {
    assert_eq!(
        wow_world_entities::corpse_flags_like_cpp(0x01, false, false),
        0x04
    );
    assert_eq!(
        wow_world_entities::corpse_flags_like_cpp(0x04, true, false),
        0x60
    );
    assert_eq!(wow_world_entities::corpse_flags_like_cpp(0, true, true), 0);
    assert_eq!(
        wow_world_entities::corpse_item_cache_like_cpp(&[1, 0, 33]),
        "1 0 33 "
    );
}

#[tokio::test]
async fn repop_in_dungeon_skips_corpse_save_and_revives_at_teleport_like_cpp() {
    let maps = Arc::new(wow_data::MapStore::from_entries([wow_data::MapEntry {
        id: 33,
        instance_type: wow_data::map::MAP_INSTANCE,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]));
    let (mut session, _send_rx, realm_rx, player_guid, port) =
        dead_player_session_on_map_like_cpp(4_304, maps);
    let save_port = crate::session::RecordingPlayerLifecyclePort::new(
        wow_persistence::PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    );
    session.set_player_lifecycle_port_like_cpp(save_port.clone());

    handle_repop_request(&mut session, repop_request_packet(true)).await;

    let handle = session
        .core
        .player_handle_like_cpp
        .expect("canonical Player handle remains installed through the dungeon teleport");
    let manager = session
        .core
        .canonical_map_manager
        .as_ref()
        .expect("canonical MapManager remains installed through the dungeon teleport")
        .clone();
    let before_ack = manager
        .lock()
        .expect("canonical MapManager")
        .player_active_residence_revision_like_cpp(handle)
        .expect("the dungeon Player is admitted to an active map before its near ACK");
    assert_eq!(before_ack.0.map_id, 33);
    assert_eq!(
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, player_guid, 0, 0),
        crate::session::MoveTeleportAckActionLikeCpp::Accepted
    );
    let after_ack = manager
        .lock()
        .expect("canonical MapManager")
        .player_active_residence_revision_like_cpp(handle)
        .expect("the ACK leaves the Player in its admitted active dungeon residence");
    assert_eq!(after_ack.0, before_ack.0);
    assert!(continue_resurrection_after_valid_teleport(&mut session).await);

    // CreateCorpse: "we do not need to save corpses for instances".
    assert!(port.saves.lock().unwrap().is_empty());
    // RepopAtGraveyard: a non-raid dungeon converts the corpse to bones and
    // teleports with TELE_REVIVE_AT_TELEPORT, reviving at 50 %.
    assert_eq!(*port.deletes.lock().unwrap(), vec![4_304]);
    assert_eq!(
        save_port.character_save_count(),
        1,
        "forced RepopAtGraveyard saves only after corpse deletion is confirmed"
    );
    assert_eq!(
        wow_world_entities::player_corpse_location_like_cpp(&session),
        None
    );
    assert!(player_is_alive(&session));
    assert_eq!(
        canonical_player_health_snapshot(&session),
        Some((500, 1_000))
    );
    let realm_packets = realm_rx.try_iter().collect::<Vec<_>>();
    assert_eq!(
        realm_packets,
        vec![
            wow_packet::ServerPacket::to_bytes(&wow_packet::packets::misc::PreRessurect {
                player_guid,
            }),
            wow_packet::packets::combat::CancelCombat.to_bytes(),
            wow_packet::packets::misc::StopMirrorTimer { timer: 0 }.to_bytes(),
            wow_packet::packets::misc::StopMirrorTimer { timer: 1 }.to_bytes(),
            wow_packet::packets::misc::StopMirrorTimer { timer: 2 }.to_bytes(),
            wow_packet::packets::misc::DeathReleaseLoc::cleared_like_cpp().to_bytes(),
            wow_packet::packets::combat::PowerUpdate {
                guid: player_guid,
                powers: vec![(0, wow_constants::PowerType::Mana as u8)],
            }
            .to_bytes(),
            wow_packet::packets::combat::CancelCombat.to_bytes(),
        ],
        "BuildPlayerRepop precedes ResurrectPlayer's cleared DeathReleaseLoc; no grave destination packet is emitted after revival"
    );
    assert_eq!(
        session.core.with_owned_player_like_cpp(|player| {
            player.resurrection_state_like_cpp().delayed_after_teleport
        }),
        Some(None),
        "forced Repop hands the confirmed corpse phase to the existing teleport revive owner"
    );
}

#[tokio::test]
async fn repop_of_just_died_player_runs_kill_player_first_like_cpp() {
    let (mut session, send_rx, _realm_rx, _player_guid, _port) =
        dead_player_session_on_map_with_optional_port(
            4_305,
            crate::teleport_test_fixtures::world_maps([571]),
            true,
            64,
        );
    // One FIFO exposes the native cross-operation order without a socket race.
    // Hold the complete merged operation until its ordered assertions drain it.
    let own_output = session.core.send_tx().clone();
    install_session_realm_send_channel(&mut session, own_output);
    let _ = crate::session::hub_ref(&session)
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .unit_mut()
                .set_death_state(wow_constants::DeathState::JustDied);
        });

    handle_repop_request(&mut session, repop_request_packet(true)).await;

    // KillPlayer and BuildPlayerRepop each send SMSG_CORPSE_RECLAIM_DELAY.
    let packets = send_rx.try_iter().collect::<Vec<_>>();
    let opcodes = packets
        .iter()
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .collect::<Vec<_>>();
    assert_eq!(
        opcodes
            .iter()
            .filter(|opcode| **opcode == ServerOpcodes::CorpseReclaimDelay as u16)
            .count(),
        2
    );
    let root = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveRoot as u16)
        .expect("KillPlayer roots before changing JUST_DIED to CORPSE");
    let water_walk = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveSetWaterWalk as u16)
        .expect("BuildPlayerRepop enables water walking after health becomes one");
    let unroot = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveUnroot as u16)
        .expect("BuildPlayerRepop unroots when logout and stun guards allow it");
    assert!(root < water_walk && water_walk < unroot);
    assert_eq!(
        &opcodes[root + 1..root + 5],
        &[
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::StopMirrorTimer as u16,
            ServerOpcodes::CancelCombat as u16,
        ],
        "root precedes mirror stops and CORPSE's native CombatStop"
    );
    let release_delay = opcodes
        .iter()
        .rposition(|opcode| *opcode == ServerOpcodes::CorpseReclaimDelay as u16)
        .expect("BuildPlayerRepop reclaim delay");
    assert_eq!(
        &opcodes[release_delay + 1..release_delay + 4],
        &[ServerOpcodes::StopMirrorTimer as u16; 3],
        "BuildPlayerRepop stops mirror timers after reclaim delay and ghost-time reset"
    );
    let mirror_timers = packets
        .iter()
        .filter_map(|bytes| {
            let mut packet = WorldPacket::from_bytes(bytes);
            (packet.read_uint16().unwrap() == ServerOpcodes::StopMirrorTimer as u16).then(|| {
                let timer = packet.read_int32().expect("int32 mirror timer type");
                assert!(packet.is_empty());
                timer
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(mirror_timers, [0, 1, 2, 0, 1, 2]);
    assert!(
        crate::session::hub_ref(&session)
            .player_movement_flags_like_cpp()
            .contains(wow_constants::MovementFlag::WATER_WALK)
    );
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
}

#[tokio::test]
async fn repop_does_not_unroot_while_logging_out_or_stunned() {
    for (index, player_logout, timed_logout, stunned) in [
        (0i64, true, false, false),
        (1i64, false, true, false),
        (2i64, false, false, true),
    ] {
        let (mut session, send_rx, _realm_rx, _player_guid, _port) =
            dead_player_session_with_graveyard_like_cpp(4_307 + index);
        session.core.with_owned_player_mut_like_cpp(|player| {
            player
                .unit_mut()
                .set_death_state(wow_constants::DeathState::JustDied);
            if stunned {
                player
                    .unit_mut()
                    .add_unit_state(wow_constants::UnitState::STUNNED.bits());
            }
        });
        if player_logout {
            set_player_logout(&mut session, true);
        }
        if timed_logout {
            session.lifecycle.set_logout_start_time_like_cpp(1);
        }

        handle_repop_request(&mut session, repop_request_packet(true)).await;

        let movement_flags = crate::session::hub_ref(&session).player_movement_flags_like_cpp();
        assert!(movement_flags.contains(wow_constants::MovementFlag::ROOT));
        assert!(movement_flags.contains(wow_constants::MovementFlag::WATER_WALK));
        assert!(!sent_opcodes(&send_rx).contains(&(ServerOpcodes::MoveUnroot as u16)));
    }
}

pub(super) fn set_death_timer_for_driver(session: &mut WorldSession, remaining_ms: u32) {
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player
                .resurrection_state_mut_like_cpp()
                .death_timer_remaining_ms = remaining_ms;
        })
        .expect("canonical Player owner");
}

pub(super) fn death_timer_from_driver(session: &WorldSession) -> u32 {
    session
        .core
        .with_owned_player_like_cpp(|player| {
            player
                .resurrection_state_like_cpp()
                .death_timer_remaining_ms
        })
        .expect("canonical Player owner")
}

/// A released ghost (corpse at (1, 2, 3) on 571) with the PvE reclaim delay
/// disabled so the reclaim is admitted at once.
pub(in crate::handlers::entities::tests) async fn released_ghost_without_reclaim_delay_like_cpp(
    guid_counter: i64,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    Arc<RecordingCorpsePortLikeCpp>,
) {
    let (mut session, send_rx, realm_rx, _player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(guid_counter);
    session.set_player_lifecycle_port_like_cpp(crate::session::RecordingPlayerLifecyclePort::new(
        wow_persistence::PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    ));
    session.set_death_policy_like_cpp(wow_world_core::session::DeathPolicyLikeCpp {
        corpse_reclaim_delay_pve: false,
        ..Default::default()
    });
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    while send_rx.try_recv().is_ok() {}
    while realm_rx.try_recv().is_ok() {}
    (session, send_rx, realm_rx, port)
}

#[tokio::test]
async fn reclaim_corpse_in_range_resurrects_half_and_spawns_bones_like_cpp() {
    let (mut session, send_rx, realm_rx, port) =
        released_ghost_without_reclaim_delay_like_cpp(4_401).await;
    let player_guid = session.player_guid().unwrap();
    let corpse_guid = current_corpse_guid_like_cpp(&session, player_guid).unwrap();
    // The ghost walks back to its corpse.
    set_player_pos(&mut session, Position::new(10.0, 2.0, 3.0, 0.0));
    let save_port = crate::session::RecordingPlayerLifecyclePort::new(
        wow_persistence::PersistenceOutcomeLikeCpp::Applied { rows: 1 },
    );
    session.set_player_lifecycle_port_like_cpp(save_port.clone());
    // C++ ResurrectPlayer forces the water-walking bit on before
    // SetWaterWalking(false), so land-walk must publish even with no bit set.
    session.core.with_owned_player_mut_like_cpp(|player| {
        let mut flags = player.unit().movement_flags_like_cpp();
        flags.remove(wow_constants::MovementFlag::WATER_WALK);
        player.unit_mut().set_movement_flags_like_cpp(flags);
    });
    set_death_timer_for_driver(&mut session, 12_345);

    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;

    // ResurrectPlayer(0.5f): alive, ghost cleared, half health.
    assert!(player_is_alive(&session));
    assert!(!crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    assert_eq!(
        canonical_player_health_snapshot(&session),
        Some((500, 1_000))
    );
    assert_eq!(death_timer_from_driver(&session), 0);
    // Native SetPower publishes supported zero mana after the realm release location.
    assert_eq!(
        realm_rx.try_iter().collect::<Vec<_>>(),
        vec![
            wow_packet::packets::misc::DeathReleaseLoc::cleared_like_cpp().to_bytes(),
            wow_packet::packets::combat::PowerUpdate {
                guid: player_guid,
                powers: vec![(0, wow_constants::PowerType::Mana as u8)],
            }
            .to_bytes(),
        ]
    );
    let opcodes = sent_opcodes(&send_rx);
    let land_walk = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveSetLandWalk as u16)
        .expect("ResurrectPlayer forces the land-walk status packet");
    let unroot = opcodes
        .iter()
        .position(|opcode| *opcode == ServerOpcodes::MoveUnroot as u16)
        .expect("ResurrectPlayer unroots after changing to land-walk");
    assert!(land_walk < unroot);
    assert!(
        !crate::session::hub_ref(&session)
            .player_movement_flags_like_cpp()
            .contains(wow_constants::MovementFlag::WATER_WALK)
    );
    // SpawnCorpseBones: corpse rows deleted, bones keep the corpse counter.
    assert_eq!(*port.deletes.lock().unwrap(), vec![4_401]);
    assert_eq!(save_port.character_save_count(), 1);
    assert!(current_corpse_guid_like_cpp(&session, player_guid).is_none());
    assert_eq!(
        wow_world_entities::player_corpse_location_like_cpp(&session),
        None
    );
}

#[tokio::test]
async fn reclaim_corpse_out_of_range_is_ignored_like_cpp() {
    let (mut session, send_rx, realm_rx, port) =
        released_ghost_without_reclaim_delay_like_cpp(4_402).await;
    let player_guid = session.player_guid().unwrap();
    let corpse_guid = current_corpse_guid_like_cpp(&session, player_guid).unwrap();
    // CORPSE_RECLAIM_RADIUS 39 plus the combat reaches: 60 yards is too far.
    set_player_pos(&mut session, Position::new(61.0, 2.0, 3.0, 0.0));

    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;

    assert!(!player_is_alive(&session));
    assert!(crate::session::hub_ref(&session).player_has_ghost_flag_like_cpp());
    assert!(port.deletes.lock().unwrap().is_empty());
    assert!(sent_opcodes(&send_rx).is_empty());
    assert!(sent_opcodes(&realm_rx).is_empty());
}

#[tokio::test]
async fn reclaim_corpse_before_reclaim_delay_is_ignored_like_cpp() {
    let (mut session, _send_rx, _realm_rx, _player_guid, port) =
        dead_player_session_with_graveyard_like_cpp(4_403);
    // Default policy: Death.CorpseReclaimDelay.PvE = true, so the first death
    // waits 30 s after the release.
    handle_repop_request(&mut session, repop_request_packet(true)).await;
    let player_guid = session.player_guid().unwrap();
    let corpse_guid = current_corpse_guid_like_cpp(&session, player_guid).unwrap();
    set_player_pos(&mut session, Position::new(1.0, 2.0, 3.0, 0.0));

    handle_reclaim_corpse(&mut session, reclaim_corpse_packet(corpse_guid)).await;

    assert!(!player_is_alive(&session));
    assert!(port.deletes.lock().unwrap().is_empty());
}
