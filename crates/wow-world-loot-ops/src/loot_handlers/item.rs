// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Loot handler family: `CMSG_LOOT_ITEM`
//! (C++ `WorldSession::HandleAutostoreLootItemOpcode`).

use super::*;

/// CMSG_LOOT_ITEM — player clicks to take a specific item from the loot.
///
/// C++ `WorldSession::HandleAutostoreLootItemOpcode`
/// (`Handlers/LootHandler.cpp:77`, registered `Opcodes.cpp:586` as
/// `STATUS_LOGGEDIN`/`PROCESS_THREADUNSAFE`). The body keeps its original
/// parse, gates, order, log strings and packets; only the access path changed.
pub(super) async fn handle_loot_item_with_generator_like_cpp<H, C>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    mut pkt: WorldPacket,
) where
    H: LootHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    let req = match LootItemPkt::read(&mut pkt) {
        Ok(r) => r,
        Err(e) => {
            warn!("Bad LootItem: {e}");
            return;
        }
    };

    let player_guid = match host.loot_unit_hub_ref_like_cpp().core.player_guid() {
        Some(g) => g,
        None => return,
    };

    let mut taken_items: Vec<(ObjectGuid, ObjectGuid, u8, u32, u32, bool)> = Vec::new();
    // #1444 H4: what `player.loot_item` reports, recorded only when a module
    // wants it and raised after the loot notifications below.
    let loot_item_hook_wanted = host.loot_item_hook_wanted_like_cpp();
    let mut looted_for_hook: Vec<crate::LootItemHookEventLikeCpp> = Vec::new();
    let mut canonical_loot_sync: Vec<ObjectGuid> = Vec::new();

    for loot_req in &req.requests {
        let Some(owner_guid) = host
            .loot_unit_loot_ref_like_cpp()
            .active_loot_owner_for_loot_object_like_cpp(loot_req.object)
        else {
            host.loot_unit_hub_ref_like_cpp()
                .core
                .send_packet(&SLootRelease {
                    loot_obj: ObjectGuid::EMPTY,
                    owner: player_guid,
                });
            continue;
        };

        if owner_guid.is_game_object()
            && !host.loot_item_gameobject_can_autostore_like_cpp(owner_guid, player_guid)
        {
            host.loot_unit_hub_ref_like_cpp()
                .core
                .send_packet(&SLootRelease {
                    loot_obj: owner_guid,
                    owner: player_guid,
                });
            continue;
        }

        if owner_guid.is_creature_or_vehicle() {
            let Some(creature_position) =
                host.loot_item_represented_creature_position_like_cpp(owner_guid)
            else {
                host.loot_unit_loot_ref_like_cpp().send_loot_error_like_cpp(
                    host.loot_unit_hub_ref_like_cpp(),
                    loot_req.object,
                    owner_guid,
                    LOOT_ERROR_NO_LOOT_LIKE_CPP,
                );
                continue;
            };

            if host
                .loot_unit_hub_ref_like_cpp()
                .player_position_like_cpp()
                .is_some_and(|player| !player.is_within_dist(&creature_position, 30.0))
            {
                host.loot_unit_loot_ref_like_cpp().send_loot_error_like_cpp(
                    host.loot_unit_hub_ref_like_cpp(),
                    loot_req.object,
                    owner_guid,
                    LOOT_ERROR_TOO_FAR_LIKE_CPP,
                );
                continue;
            }
        }

        let owned_authority =
            host.master_loot_prepare_owned_authority_outcome_like_cpp(owner_guid, player_guid);
        let authority = match &owned_authority {
            OwnedLootAuthorityLookupOutcomeLikeCpp::Found(authority)
                if authority
                    .snapshot_for_player_like_cpp(player_guid)
                    .is_some() =>
            {
                Some(authority.clone())
            }
            _ => None,
        };
        // Only a readable "absent" answer may still fall back to the local
        // fixture; an unreadable designated owner always refuses.
        if authority.is_none()
            && (owner_guid.is_creature_or_vehicle() || owner_guid.is_game_object())
            && (!matches!(
                owned_authority,
                OwnedLootAuthorityLookupOutcomeLikeCpp::Absent
            ) || !host.master_loot_local_fixture_allowed_like_cpp())
        {
            host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                InventoryResult::LootGone,
                None,
                None,
                0,
                0,
            );
            continue;
        }
        if let Some(authority) = authority.as_ref() {
            if !host
                .loot_unit_loot_ref_like_cpp()
                .represented_active_loot_generation_matches_like_cpp(
                    host.loot_unit_hub_ref_like_cpp(),
                    owner_guid,
                    authority,
                )
            {
                host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                    InventoryResult::LootGone,
                    None,
                    None,
                    0,
                    0,
                );
                continue;
            }
            let _ = host.master_loot_reconcile_loot_cache_like_cpp(owner_guid, player_guid);
        }
        host.loot_unit_loot_mut_like_cpp()
            .ensure_represented_player_looting_like_cpp(owner_guid, player_guid);

        let Some((cached_entry, dungeon_encounter_id)) = host
            .loot_unit_loot_ref_like_cpp()
            .cached_loot_for_owner_like_cpp(owner_guid)
            .and_then(|loot| {
                loot.items
                    .iter()
                    .find(|entry| {
                        entry.loot_list_id == loot_req.loot_list_id
                            && !loot_item_is_looted_for_player_like_cpp(loot, entry, player_guid)
                    })
                    .cloned()
                    .map(|entry| (entry, loot.dungeon_encounter_id))
            })
        else {
            host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                InventoryResult::LootGone,
                None,
                None,
                0,
                0,
            );
            continue;
        };

        if !cached_entry.has_allowed_looter_like_cpp(player_guid) {
            host.loot_unit_hub_ref_like_cpp()
                .core
                .send_packet(&LootReleaseAll);
            continue;
        }

        if cached_entry.flags.blocked {
            host.loot_unit_hub_ref_like_cpp()
                .core
                .send_packet(&LootReleaseAll);
            continue;
        }

        if !cached_entry.roll_winner_allows_like_cpp(player_guid) {
            host.loot_unit_hub_ref_like_cpp()
                .core
                .send_packet(&LootReleaseAll);
            continue;
        }

        let (entry, claim) = if let Some(authority) = authority {
            let Some(expected_generation) = host
                .loot_unit_loot_ref_like_cpp()
                .active_loot_view_generation_like_cpp(owner_guid)
                .copied()
            else {
                host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                    InventoryResult::LootGone,
                    None,
                    None,
                    0,
                    0,
                );
                continue;
            };
            let claim = match authority
                .reserve_item_for_generation_like_cpp(
                    player_guid,
                    loot_req.loot_list_id,
                    expected_generation,
                )
                .await
            {
                Ok(claim) => claim,
                Err(_) => {
                    let _ = host.master_loot_reconcile_loot_cache_like_cpp(owner_guid, player_guid);
                    host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                        InventoryResult::LootGone,
                        None,
                        None,
                        0,
                        0,
                    );
                    continue;
                }
            };
            if !host
                .loot_unit_loot_ref_like_cpp()
                .represented_active_loot_claim_generation_matches_like_cpp(owner_guid, &claim)
            {
                claim.rollback_like_cpp();
                host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                    InventoryResult::LootGone,
                    None,
                    None,
                    0,
                    0,
                );
                continue;
            }
            let LootClaimPayload::Item(entry) = claim.payload_like_cpp() else {
                claim.rollback_like_cpp();
                host.loot_unit_hub_ref_like_cpp().core.send_equip_error(
                    InventoryResult::LootGone,
                    None,
                    None,
                    0,
                    0,
                );
                continue;
            };
            (entry.clone(), Some(claim))
        } else {
            (cached_entry, None)
        };

        let stored = if let Some(claim) = claim.as_ref() {
            host.master_loot_store_claimed_direct_item_like_cpp(
                item_guid_generator,
                &entry,
                dungeon_encounter_id,
                owner_guid,
                loot_req.object,
                claim,
            )
            .await
        } else {
            host.master_loot_store_direct_item_like_cpp(
                item_guid_generator,
                &entry,
                dungeon_encounter_id,
                owner_guid,
            )
            .await
        };
        if !stored {
            continue;
        }
        if loot_item_hook_wanted {
            looted_for_hook.push(crate::LootItemHookEventLikeCpp {
                guid: player_guid,
                item_id: entry.item_id,
                count: entry.quantity,
                loot_source: owner_guid,
            });
        }

        if owner_guid.is_item() {
            // The detached worker published this exact durable removal to
            // the session tracker before its JoinHandle completed. Apply
            // it here on the normal path; logout/disconnect and the
            // session tick drain the same completion after cancellation.
            host.loot_item_apply_pending_durable_completions_like_cpp(item_guid_generator)
                .await;
            debug!(
                account = host.loot_unit_hub_ref_like_cpp().core.account_id,
                item = entry.item_id,
                quantity = entry.quantity,
                "Looted item"
            );
            continue;
        }

        if claim.is_some() {
            debug!(
                account = host.loot_unit_hub_ref_like_cpp().core.account_id,
                item = entry.item_id,
                quantity = entry.quantity,
                "Looted item"
            );
            continue;
        }

        if let Some(loot) = host
            .loot_unit_loot_mut_like_cpp()
            .cached_loot_for_owner_mut_like_cpp(owner_guid)
        {
            if let Some(entry) = loot
                .items
                .iter()
                .find(|entry| entry.loot_list_id == loot_req.loot_list_id)
                .cloned()
            {
                mark_loot_item_looted_for_player_like_cpp(loot, loot_req.loot_list_id, player_guid);
                taken_items.push((
                    owner_guid,
                    loot_req.object,
                    entry.loot_list_id,
                    entry.item_id,
                    entry.quantity,
                    entry.flags.freeforall,
                ));
                canonical_loot_sync.push(owner_guid);
            }
        }
    }

    canonical_loot_sync.sort_by_key(|guid| (guid.high_value(), guid.low_value()));
    canonical_loot_sync.dedup();
    for owner_guid in canonical_loot_sync {
        host.loot_item_refresh_owner_canonical_summary_like_cpp(owner_guid, player_guid);
    }

    for (owner_guid, loot_obj, list_id, item_id, quantity, freeforall) in taken_items {
        if freeforall {
            let removed = LootRemoved {
                owner: owner_guid,
                loot_obj,
                loot_list_id: list_id,
            };
            host.loot_unit_hub_ref_like_cpp().core.send_packet(&removed);
        } else {
            host.loot_item_notify_item_removed_like_cpp(owner_guid, list_id);
        }
        debug!(
            account = host.loot_unit_hub_ref_like_cpp().core.account_id,
            item = item_id,
            quantity,
            "Looted item"
        );
    }

    // AzerothCore `Player::StoreLootItem` ends with `OnPlayerLootItem`
    // (`Player.cpp:13918`), after the item is stored and its removal is
    // notified. Every stored item of this request is durable here.
    for event in &looted_for_hook {
        host.loot_item_hook_like_cpp(event);
    }

    // C++ `WorldSession::HandleAutostoreLootItemOpcode` (`LootHandler.cpp:139`):
    // `Unit::ProcSkillsAndAuras(player, nullptr, PROC_FLAG_LOOTED, ...)`.
    host.trigger_looted_proc_with_generator_like_cpp(item_guid_generator)
        .await;
}
