// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `CMSG_WORLD_PORT_RESPONSE` (#1363 slice 13a; moved from the World
//! `handlers/travel/travel.rs`).

use tracing::{info, warn};
use wow_world_core::session::SessionState;
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_lifecycle::PlayerSaveOutcomeLikeCpp;

use wow_world_entities::PlayerTeleportHostLikeCpp;

use super::WorldportHostLikeCpp;
use super::completion::{
    WorldportNativeOutcome, begin_worldport_post_add_like_cpp, finish_worldport_after_ack,
};
use super::recovery::{recover_rejected_worldport_like_cpp, recovery_worldport_ack_ready_like_cpp};
use super::self_create::prepare_player_self_create_for_teleport_like_cpp;

/// C++ `Map::SendInitSelf` (Map.cpp:1826), invoked by `Map::AddPlayerToMap(initPlayer=true)`
/// on a non-seamless far teleport (HandleMoveWorldportAck -> AddPlayerToMap, Map.cpp:427-463).
/// Re-sends the player's OWN object (ActivePlayer create block) together with physical
/// Item/Bag CREATE blocks (`Player.cpp:3586-3608`), live canonical visible items
/// (transmog/enchant visuals), live display ID, and canonical effective combat stats.
/// None means unavailable Player projection; Some reports channel acceptance only.
/// A rejected send must not suppress the remaining native worldport effects.
pub async fn send_player_self_create_for_teleport_like_cpp<H: WorldportHostLikeCpp>(
    host: &mut H,
    trait_node_entries: &wow_data::trait_tree::TraitNodeEntryStore,
) -> Option<bool> {
    let _ = trait_node_entries; // Compatibility until the caller's catalog contract is narrowed.
    let Some(player_pkt) = prepare_player_self_create_for_teleport_like_cpp(host) else {
        return None;
    };
    let sent = host.send_packet(&player_pkt);
    info!(
        account = host.core().account_id,
        map = player_pkt.map_id,
        accepted = sent,
        "[FAR_TELEPORT] prepared SendInitSelf (player ActivePlayer create) for destination map"
    );
    Some(sent)
}
/// CMSG_WORLD_PORT_RESPONSE — client confirms it has loaded the new map.
/// Admission anchor: C++ `WorldSession::HandleMoveWorldportAck` in MovementHandler.cpp.
/// Sent after SMSG_NEW_WORLD (which is emitted from handle_suspend_token_response).
/// We respond with SMSG_RESUME_TOKEN and replay the after-add init.

pub async fn handle_world_port_response_with_catalogs_like_cpp<H: WorldportHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    player_grid_loader: &wow_world_core::session::map_admission::PlayerGridLoadResolverLikeCpp,
    graveyards: Option<&wow_data::GraveyardStore>,
    trait_node_entries: &wow_data::trait_tree::TraitNodeEntryStore,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    _pkt: wow_packet::WorldPacket,
) {
    use wow_packet::packets::misc::ResumeToken;

    if host.state() == SessionState::Disconnecting || !recovery_worldport_ack_ready_like_cpp(host) {
        return;
    }
    if !host.hub_ref().represented_far_teleport_pending_like_cpp() {
        warn!(
            "WorldPortResponse from account {} but far teleport semaphore is not set",
            host.core().account_id
        );
        return;
    }
    let Some((new_map, new_pos)) = PlayerTeleportHostLikeCpp::pending_teleport_like_cpp(host)
    else {
        warn!(
            "WorldPortResponse from account {} but no pending teleport",
            host.core().account_id
        );
        return;
    };
    // C++ MovementHandler.cpp:90-134 does not continue successful entry
    // after failed admission/add. Retain the pending transfer until the
    // same Player is attached; recovery must not save destination coordinates
    // paired with the old map or publish a false LoggedIn transition.
    if !wow_world_instances::try_attach_worldport_destination_with_grid_load_like_cpp(
        host,
        new_map,
        new_pos,
        player_grid_loader,
    ) {
        warn!(
            account = host.core().account_id,
            "WorldPortResponse could not attach its Player; transfer remains pending"
        );
        recover_rejected_worldport_like_cpp(host).await;
        return;
    }
    host.hub_mut()
        .set_represented_far_teleport_pending_like_cpp(false);
    if !host.set_pending_teleport_like_cpp(None) {
        return;
    }
    if !wow_world_entities::mark_player_resurrection_teleport_completed(host) {
        host.core_mut()
            .kick("worldport resurrection continuation lost its Player owner");
        return;
    }

    info!(
        account = host.core().account_id,
        "WorldPortResponse: completing teleport to map {} ({:.2}, {:.2}, {:.2})",
        new_map,
        new_pos.x,
        new_pos.y,
        new_pos.z
    );

    host.hub_ref().update_registry_position();

    // SMSG_NEW_WORLD was already sent from handle_suspend_token_response (C++ sends it in
    // HandleSuspendTokenResponse, BEFORE the client's worldport ack — MovementHandler.cpp:253);
    // it must NOT be resent here or the client never finishes loading. #NEXT.R8.ENTITIES.1229.

    // SMSG_RESUME_TOKEN — C++ HandleMoveWorldportAck sets SequenceIndex =
    // player->m_movementCounter (read here, before SendInitialPacketsBeforeAddToMap resets
    // it) and Reason = 1 for a non-seamless far teleport (MovementHandler.cpp:108-111).
    let Some(resume_seq) = host.hub_ref().movement_counter_like_cpp() else {
        host.core_mut()
            .kick("worldport lost its Player movement state");
        return;
    };
    host.send_packet(&ResumeToken {
        sequence_index: resume_seq,
        reason: 1,
    });
    info!(
        account = host.core().account_id,
        map = new_map,
        resume_seq,
        "[FAR_TELEPORT] worldport ack: sent ResumeToken(reason=1); NewWorld was sent at SuspendTokenResponse #NEXT.R8.ENTITIES.1229"
    );

    let Some(guid) = host.player_guid() else {
        host.core_mut().kick("worldport lost its Player identity");
        return;
    };
    let updateobject_trace_enabled = std::env::var_os("RUSTYCORE_UPDATEOBJECT_TRACE").is_some();

    // C++ `Player::SendInitialPacketsBeforeAddToMap` (`Player.cpp:23455-23590`):
    // replay non-seamless before-add packets from live canonical Player state
    // (movement counter reset, time sync, bind point, talents, spells/history/
    // charges, action buttons, reputations, currencies, equipment sets, time
    // speed, world server info, spell modifiers, initial setup, and finally
    // `SetMovedUnit` -> `SMSG_MOVE_SET_ACTIVE_MOVER`).
    host.hub_mut().reset_movement_counter_like_cpp();
    host.core_mut().reset_time_sync_like_cpp();
    host.core_mut().send_time_sync();
    if let Some(homebind) = wow_world_spell::represented_homebind_like_cpp(host) {
        host.send_packet(
            &crate::character_login_support::login_bind_point_update_like_cpp(
                crate::character_login_support::CharacterLoginLocationLikeCpp {
                    map_id: homebind.map_id,
                    bind_area_id: Some(homebind.area_id),
                    position: homebind.position,
                },
            ),
        );
    }
    if let Some(talent_data) = host.hub_ref().resolved_update_talent_data_packet_like_cpp() {
        host.send_packet(&talent_data);
    }
    let (known_spells, favorite_spells, spell_history_entries, spell_charge_entries) = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let now_ms = wow_world_core::session::unix_now_ms_like_cpp();
            let spell_rt = player.spell_runtime_like_cpp();
            let known: Vec<i32> = spell_rt.known_spells_like_cpp().to_vec();
            let favorites: Vec<i32> = spell_rt
                .favorite_known_spells_like_cpp()
                .iter()
                .copied()
                .collect();
            let history = &player.unit().subsystems().spells.history;
            let cooldowns = history
                .cooldowns
                .values()
                .filter_map(|cd| {
                    let rem = cd.cooldown_end_ms.saturating_sub(now_ms);
                    let cat_rem = cd.category_end_ms.saturating_sub(now_ms);
                    if rem == 0 && cat_rem == 0 && !cd.on_hold {
                        return None;
                    }
                    Some(wow_packet::packets::misc::SpellHistoryEntry {
                        spell_id: cd.spell_id,
                        item_id: cd.item_id,
                        category: cd.category_id,
                        recovery_time_ms: rem.min(i32::MAX as u64) as i32,
                        category_recovery_time_ms: cat_rem.min(i32::MAX as u64) as i32,
                        mod_rate: 1.0,
                        on_hold: cd.on_hold,
                    })
                })
                .collect::<Vec<_>>();
            let charges = history
                .charges
                .iter()
                .filter_map(|(&category, queue)| {
                    let consumed = u8::try_from(queue.len()).ok().filter(|&n| n > 0)?;
                    let next_ms = queue
                        .front()
                        .map(|entry| entry.recharge_end_ms.saturating_sub(now_ms))
                        .unwrap_or(0)
                        .min(u32::MAX as u64) as u32;
                    Some(wow_packet::packets::misc::SpellChargeEntry {
                        category,
                        next_recovery_time_ms: next_ms,
                        charge_mod_rate: 1.0,
                        consumed_charges: consumed,
                    })
                })
                .collect::<Vec<_>>();
            (known, favorites, cooldowns, charges)
        })
        .unwrap_or_default();
    host.send_packet(&wow_packet::packets::misc::SendKnownSpells {
        initial_login: true,
        known_spells,
        favorite_spells,
    });
    host.send_packet(&wow_packet::packets::misc::SendUnlearnSpells);
    host.send_packet(&wow_packet::packets::misc::SendSpellHistory {
        entries: spell_history_entries,
    });
    host.send_packet(&wow_packet::packets::misc::SendSpellCharges {
        entries: spell_charge_entries,
    });
    if let Some(action_buttons) = host
        .hub_ref()
        .represented_action_buttons_snapshot_like_cpp()
    {
        host.send_packet(&wow_packet::packets::misc::UpdateActionButtons {
            buttons: action_buttons.map(i64::from),
            reason: 0,
        });
    }
    if let Some(initialize_factions) = host.hub_mut().mutate_reputation_mgr_like_cpp(|mgr| {
        wow_world_core::session::initialize_factions_packet_like_cpp(mgr)
    }) {
        host.send_packet(&initialize_factions);
    }
    host.send_packet(&wow_packet::packets::misc::SetupCurrency::empty());
    if let Some(packet) = {
        let (state, hub) = host.split_inventory_ref();
        state.represented_load_equipment_set_packet_like_cpp(hub)
    } {
        host.send_packet(&packet);
    }
    host.send_packet(&wow_packet::packets::misc::LoginSetTimeSpeed::now());
    let world_server_info =
        crate::login_session::world_server_info_for_map_like_cpp(host.hub_ref(), new_map);
    host.send_packet(&world_server_info);
    host.send_raw_packet(&wow_packet::packets::misc::SetSpellModifier::flat_empty().to_bytes());
    host.send_raw_packet(&wow_packet::packets::misc::SetSpellModifier::pct_empty().to_bytes());
    host.send_packet(&wow_packet::packets::misc::InitialSetup::wotlk());
    host.set_player_moved_unit_guid_like_cpp(guid);
    host.send_packet(&wow_packet::packets::misc::MoveSetActiveMover { mover_guid: guid });
    if let Some(transport_guid) = host.hub_ref().player_transport_guid_like_cpp() {
        let _ = host
            .hub_ref()
            .reconcile_player_transport_membership_like_cpp(guid, Some(transport_guid));
    }
    wow_world_instances::start_raid_lock_on_map_entry(&mut host.hub_mut(), true);

    // C++ Map::AddPlayerToMap(initPlayer=true) -> SendInitSelf (Map.cpp:446): re-send the
    // player's OWN object (ActivePlayer create block) for the destination map. Without it
    // the client loads to 100% but never enters the world. #NEXT.R8.ENTITIES.1229.
    let Some(self_create_accepted) =
        send_player_self_create_for_teleport_like_cpp(host, trait_node_entries).await
    else {
        host.core_mut()
            .kick("worldport self CREATE has incomplete Player state");
        return;
    };
    // Wave P2.207 (`Map::SendInitTransports`, `Map.cpp:446`): reset client visible transport
    // set for the destination map and send all other live in-world transports on `new_map`.
    {
        crate::CharacterLoginHostLikeCpp::visibility_mut(host)
            .clear_client_visible_transports_like_cpp();
        if let Some(own_guid) = host.hub_ref().player_transport_guid_like_cpp() {
            crate::CharacterLoginHostLikeCpp::visibility_mut(host)
                .extend_client_visible_transports_like_cpp([own_guid]);
        }
        let mut init_plan = Box::new(wow_world_visibility::InitTransportsPlanLikeCpp::default());
        let now_ms = wow_world_core::session::game_time_ms_like_cpp();
        if crate::login_session::transport_restore::plan_live_map_init_transports_like_cpp(
            host,
            new_map as u16,
            now_ms,
            &mut init_plan,
        ) {
            let (vis, mut hub) = host.split_visibility_mut();
            vis.send_init_transports_like_cpp(&mut hub, new_map as u16, init_plan);
        }
    }
    if !begin_worldport_post_add_like_cpp(host, new_map, new_pos) {
        host.core_mut()
            .kick("worldport post-add operation could not retain its Player");
        return;
    }

    // AddPlayerToMap-equivalent: refresh nearby world objects at the new position.
    wow_world_entities::send_nearby_creatures_with_catalogs_like_cpp(
        host,
        creature_spawn_catalogs,
        new_map as u16,
        &new_pos,
        0,
    )
    .await;
    wow_world_entities::send_nearby_gameobjects(host, new_map as u16, &new_pos, 0).await;
    info!(
        account = host.core().account_id,
        map = new_map,
        visible = host.core().client_visible_guids_like_cpp.len(),
        "[FAR_TELEPORT] replayed before-add (MoveSetActiveMover + TimeSync) + refreshed \
         nearby objects; now sending after-add init"
    );

    // SendInitialPacketsAfterAddToMap: post-add phase shift, InitWorldStates resolved for
    // the destination map, the PhasingHandler::OnMapChange phase shift, CUF profiles, auras.
    if !crate::send_initial_packets_after_add_to_map_with_catalogs_like_cpp(
        host,
        creature_spawn_catalogs,
        guid,
        &new_pos,
        new_map as i32,
        updateobject_trace_enabled,
    )
    .await
    {
        host.core_mut()
            .kick("worldport initial aura publication unavailable");
        return;
    }

    let Some((zone_id, area_id)) = host.hub_ref().player_zone_area_like_cpp() else {
        return;
    };
    // MovementHandler.cpp:156-234 completes after-add initialization and
    // zone updates before pet recovery and ProcessDelayedOperations.
    // In particular, self CREATE must precede the delayed resurrection.
    let resurrection_catalogs = wow_world_entities::ResurrectionOperationCatalogs {
        item_guid_generator,
        creature_spawns: creature_spawn_catalogs,
        graveyards,
    };
    match finish_worldport_after_ack(host, resurrection_catalogs).await {
        WorldportNativeOutcome::Complete => {}
        WorldportNativeOutcome::TransferPending => return,
        WorldportNativeOutcome::Unavailable => {
            host.core_mut()
                .kick("worldport native completion unavailable");
            return;
        }
    }

    // Player.cpp:1494-1503: delayed resurrection precedes DELAYED_SAVE_PLAYER.
    // Do not replay the ACK or promote an unknown COMMIT back to LoggedIn.
    if let Some(outcome) = host
        .resume_deferred_player_save_with_generator_like_cpp(item_guid_generator)
        .await
    {
        // A known rollback preserves the existing SaveToDB failure policy:
        // keep dirty intent for the next scheduled save, without a hot retry.
        if !matches!(
            outcome,
            PlayerSaveOutcomeLikeCpp::Applied | PlayerSaveOutcomeLikeCpp::Failed
        ) {
            host.core_mut()
                .kick("worldport deferred save did not complete; retain native intent");
            return;
        }
        if host.state() == SessionState::Disconnecting {
            return;
        }
    }

    // Preserve server effects above even when output closes. Client readiness,
    // however, must not be reported after a failed terminal publication.
    let final_stat_accepted = host.send_stat_update();
    if !self_create_accepted || !final_stat_accepted {
        host.core_mut()
            .kick("worldport self CREATE delivery or final stat publication unavailable");
        return;
    }
    info!(
        account = host.core().account_id,
        map = new_map,
        zone = zone_id,
        area = area_id,
        resume_seq,
        "[FAR_TELEPORT] final stat packet accepted by output channel"
    );

    // Back to LoggedIn — handler dispatch resumes.
    host.set_state(SessionState::LoggedIn);
}
