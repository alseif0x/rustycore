// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[tokio::test]
async fn sickness_uses_configured_threshold_and_race_spell_even_without_visible_go() {
    for (case, level, configured_threshold, expected_remaining) in [
        (0, 10, None, None),
        (1, 11, None, Some(60_000)),
        (2, 19, None, Some(540_000)),
        (3, 20, None, Some(600_000)),
        (4, 14, Some(12), Some(180_000)),
    ] {
        let base = 43_300 + case * 10;
        let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(base).await;
        let _packet_peer = keep_recovery_input_open(&mut session);
        let healer = insert_healer(
            &session,
            base + 1,
            session_player_pos(&session).unwrap(),
            NPCFlags1::SPIRIT_HEALER.bits(),
        );
        set_loaded_identity(&mut session, 571, 1, 1, level, 0);
        if let Some(sickness_level) = configured_threshold {
            session.set_death_policy_like_cpp(wow_world_core::session::DeathPolicyLikeCpp {
                sickness_level,
                corpse_reclaim_delay_pve: false,
                ..Default::default()
            });
        }
        set_race_sickness_spell(&mut session, CUSTOM_SICKNESS_SPELL);
        install_sickness_data(&mut session, CUSTOM_SICKNESS_SPELL, None);
        let _ = drain_packets(&send_rx);

        spirit_healer_activate(&mut session, healer_packet(healer)).await;

        let aura = visible_sickness_aura(&session, CUSTOM_SICKNESS_SPELL);
        let player_vitals = session
            .core
            .with_owned_player_like_cpp(|player| {
                (
                    player.unit().death_state(),
                    player.unit().data().health,
                    player.unit().data().max_health,
                )
            })
            .expect("canonical Player after configured spirit-healer case");
        let packets = drain_packets(&send_rx);
        assert!(
            packets
                .iter()
                .all(|bytes| packet_opcode(bytes) != ServerOpcodes::SpellGo as u16),
            "a missing visual mapping and no client-log attributes suppress only SpellGo"
        );
        let immediate_updates = packets
            .iter()
            .filter(|bytes| packet_opcode(bytes) == ServerOpcodes::AuraUpdate as u16)
            .flat_map(|bytes| decode_sickness_auras(bytes))
            .filter(|aura| aura.spell_id == CUSTOM_SICKNESS_SPELL)
            .collect::<Vec<_>>();
        assert!(
            immediate_updates.is_empty(),
            "selected sickness waits for the actual Unit update"
        );
        if let Some(expected_remaining) = expected_remaining {
            assert_eq!(
                aura.len(),
                1,
                "configured race spell case {case}, vitals {player_vitals:?}"
            );
            assert_eq!(aura[0].effect_mask, 0x7);
            assert_eq!(aura[0].duration_total, 600_000);
            assert_eq!(aura[0].duration_remaining, expected_remaining);
            s14::update(&mut session, 0).await;
            let recovery_packets = drain_packets(&send_rx);
            assert!(
                recovery_packets
                    .iter()
                    .all(|bytes| packet_opcode(bytes) != ServerOpcodes::SpellGo as u16),
                "Recovery publishes the pending aura without adding a SpellGo"
            );
            let updates = recovery_packets
                .iter()
                .filter(|bytes| packet_opcode(bytes) == ServerOpcodes::AuraUpdate as u16)
                .flat_map(|bytes| decode_sickness_auras(bytes))
                .filter(|aura| aura.spell_id == CUSTOM_SICKNESS_SPELL)
                .collect::<Vec<_>>();
            assert_eq!(updates.len(), 1, "aura applies without SpellGo");
            assert_eq!(updates[0].visual_id, 0);
            assert_eq!(updates[0].duration_ms, Some(600_000));
            assert_eq!(
                updates[0].remaining_ms,
                Some(u32::try_from(expected_remaining).expect("positive aura duration"))
            );
        } else {
            assert!(
                aura.is_empty(),
                "level below configured threshold gets no aura"
            );
            assert!(
                immediate_updates.is_empty(),
                "below-threshold cast sends no AuraUpdate"
            );
        }
    }
}

#[tokio::test]
async fn healer_uses_cached_corpse_graveyard_without_corpse_object() {
    let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(43_501).await;
    let owner = session.player_guid().unwrap();
    // Without terrain, z <= -500 bypasses default graveyard 4 and exercises
    // the linked closest-graveyard lookup at safe location 5.
    let corpse_position = Position::new(1.0, 2.0, -600.0, 0.0);
    let corpse_guid = corpse::current_corpse_guid_like_cpp(&session, owner).unwrap();
    let manager = crate::session::hub_ref(&session)
        .core
        .canonical_map_manager
        .clone()
        .unwrap();
    manager
        .lock()
        .unwrap()
        .find_map_mut(571, 0)
        .unwrap()
        .map_mut()
        .remove_map_object(corpse_guid)
        .expect("map corpse removed while location remains cached");
    assert!(corpse::current_corpse_guid_like_cpp(&session, owner).is_none());
    session
        .core
        .with_owned_player_mut_like_cpp(|player| {
            player.resurrection_state_mut_like_cpp().corpse_location = Some((571, corpse_position));
        })
        .expect("canonical Player resurrection state");
    assert_eq!(
        wow_world_entities::player_corpse_location_like_cpp(&session),
        Some((571, corpse_position))
    );

    let maps = crate::session::hub_ref(&session)
        .catalogs
        .maps
        .store
        .clone()
        .expect("map store");
    let (safe_locs, _) = wow_data::WorldSafeLocStore::from_rows_like_cpp(
        [
            wow_data::WorldSafeLocRow {
                id: wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP,
                map_id: 571,
                x: 50.0,
                y: 60.0,
                z: 70.0,
                facing_degrees: 0.0,
            },
            wow_data::WorldSafeLocRow {
                id: 5,
                map_id: 571,
                x: corpse_position.x,
                y: corpse_position.y,
                z: corpse_position.z,
                facing_degrees: 0.0,
            },
        ],
        &maps,
    );
    session.set_world_safe_loc_store_like_cpp(Arc::new(safe_locs));
    let (graveyards, _) = graveyard_store_with_links(
        0,
        [wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP, 5],
        [],
    );
    session.set_graveyard_store(graveyards.clone());

    let corpse_graveyard = wow_world_entities::closest_graveyard_like_cpp(
        &mut session,
        graveyards.as_ref(),
        571,
        corpse_position,
    );
    assert_eq!(corpse_graveyard, Some(5));
    let ghost_position = session_player_pos(&session).unwrap();
    let ghost_map = u32::from(
        crate::session::hub_ref(&session)
            .core
            .player_map_id_like_cpp(),
    );
    let ghost_graveyard = wow_world_entities::closest_graveyard_like_cpp(
        &mut session,
        graveyards.as_ref(),
        ghost_map,
        ghost_position,
    );
    assert_eq!(
        ghost_graveyard,
        Some(wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP)
    );

    let corpse_map = maps.get(571).copied().expect("corpse map is available");
    assert!(corpse_position.is_valid_map_coord_like_cpp());
    assert!(!corpse_map.is_battleground_or_arena());
    assert!(session.core.expansion >= corpse_map.expansion_like_cpp());
    assert!(
        !wow_world_entities::PlayerTeleportHostLikeCpp::is_map_disabled_for_player_like_cpp(
            &session, 571
        )
    );
    assert_eq!(session.core.state, crate::session::SessionState::LoggedIn);
    let teleport_state = crate::session::hub_ref(&session)
        .player_teleport_state_snapshot_like_cpp()
        .expect("canonical teleport state");
    assert_ne!(
        teleport_state.recovery,
        wow_entities::PlayerTransferRecovery::Terminal
    );
    assert!(!teleport_state.near_pending);
    assert!(!teleport_state.far_pending);
    assert!(!teleport_state.can_delay);
    assert_eq!(
        crate::session::hub_ref(&session)
            .core
            .current_canonical_player_map_key_like_cpp()
            .map(|key| key.map_id),
        Some(571)
    );
    let healer = insert_healer(
        &session,
        43_502,
        session_player_pos(&session).unwrap(),
        NPCFlags1::SPIRIT_HEALER.bits(),
    );
    let _ = drain_packets(&send_rx);

    spirit_healer_activate(&mut session, healer_packet(healer)).await;

    let teleport_state = crate::session::hub_ref(&session)
        .player_teleport_state_snapshot_like_cpp()
        .expect("canonical teleport state");
    assert!(teleport_state.near_pending);
    assert_eq!(
        teleport_state.near_destination,
        Some((571, corpse_position)),
        "same-map teleport relocates to the cached corpse graveyard without a corpse object"
    );
    let movement_packets = drain_packets(&send_rx);
    let teleport_packet = movement_packets
        .iter()
        .find(|bytes| packet_opcode(bytes) == ServerOpcodes::MoveTeleport as u16)
        .expect("same-map near teleport packet");
    let ack_index = i32::try_from(move_teleport_sequence_index(teleport_packet))
        .expect("MoveTeleport sequence index fits ACK field");
    assert_eq!(
        wow_world_entities::handle_move_teleport_ack_like_cpp(&mut session, owner, ack_index, 0,),
        wow_world_core::session::movement_protocol::MoveTeleportAckActionLikeCpp::Accepted
    );
    assert_eq!(session_player_pos(&session), Some(corpse_position));
    let acknowledged_teleport = crate::session::hub_ref(&session)
        .player_teleport_state_snapshot_like_cpp()
        .expect("canonical teleport state after healer graveyard ACK");
    assert!(!acknowledged_teleport.near_pending);
    assert!(corpse::current_corpse_guid_like_cpp(&session, owner).is_none());
}

#[tokio::test]
async fn healer_skips_teleport_when_graveyard_matches_or_corpse_location_is_missing() {
    for (case, corpse_location) in [(0, true), (1, false)] {
        let base = 43_600 + case * 10;
        let (mut session, send_rx, _realm_rx, _port) = logged_in_released_ghost(base).await;
        let owner = session.player_guid().unwrap();
        if corpse_location {
            let position = session_player_pos(&session).unwrap();
            let corpse_guid = corpse::current_corpse_guid_like_cpp(&session, owner).unwrap();
            let manager = crate::session::hub_ref(&session)
                .core
                .canonical_map_manager
                .clone()
                .unwrap();
            manager
                .lock()
                .unwrap()
                .find_map_mut(571, 0)
                .unwrap()
                .map_mut()
                .remove_map_object(corpse_guid)
                .expect("remove corpse map object");
            session
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    player.resurrection_state_mut_like_cpp().corpse_location =
                        Some((571, position));
                })
                .expect("canonical Player resurrection state");
        } else {
            session
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    player.resurrection_state_mut_like_cpp().corpse_location = None;
                })
                .expect("canonical Player resurrection state");
        }
        let (graveyards, _) =
            graveyard_store_with_links(0, [wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP], []);
        session.set_graveyard_store(graveyards.clone());
        let ghost_position = session_player_pos(&session).unwrap();
        let ghost_map = u32::from(
            crate::session::hub_ref(&session)
                .core
                .player_map_id_like_cpp(),
        );
        assert_eq!(
            wow_world_entities::closest_graveyard_like_cpp(
                &mut session,
                graveyards.as_ref(),
                ghost_map,
                ghost_position,
            ),
            Some(wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP)
        );
        if corpse_location {
            let (corpse_map, corpse_position) =
                wow_world_entities::player_corpse_location_like_cpp(&session).unwrap();
            assert_eq!(
                wow_world_entities::closest_graveyard_like_cpp(
                    &mut session,
                    graveyards.as_ref(),
                    corpse_map,
                    corpse_position,
                ),
                Some(wow_data::ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP)
            );
        }
        let healer = insert_healer(
            &session,
            base + 1,
            session_player_pos(&session).unwrap(),
            NPCFlags1::SPIRIT_HEALER.bits(),
        );
        let _ = drain_packets(&send_rx);

        spirit_healer_activate(&mut session, healer_packet(healer)).await;

        assert_eq!(pending_teleport(&session), None);
        let teleport_state = crate::session::hub_ref(&session)
            .player_teleport_state_snapshot_like_cpp()
            .expect("canonical teleport state after same-graveyard/no-corpse activation");
        assert!(!teleport_state.near_pending);
        assert!(
            drain_packets(&send_rx)
                .iter()
                .all(|bytes| packet_opcode(bytes) != ServerOpcodes::MoveTeleport as u16)
        );
    }
}
