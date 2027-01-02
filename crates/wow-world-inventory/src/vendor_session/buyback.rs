// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Vendor buyback transaction and post-commit publication.

use tracing::{debug, warn};
use wow_constants::{BuyResult, InventoryResult, SellResult};
use wow_core::ObjectGuid;
use wow_entities::{
    BUYBACK_SLOT_START, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END, INVENTORY_SLOT_BAG_START,
    ItemObjectUpdateLikeCpp, NULL_BAG, NULL_SLOT, PlayerInventoryItem as InventoryItem,
    item_can_go_into_bag,
};
use wow_packet::packets::misc::BuyBackItem;

use super::VendorSessionHostLikeCpp;

/// Handle CMSG_BUY_BACK_ITEM — player buys back an item from a vendor.
///
/// C++ ref: `WorldSession::HandleBuybackItem`.
pub async fn handle_buy_back_item_with_generator_like_cpp<H: VendorSessionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    buyback: BuyBackItem,
) {
    use wow_packet::packets::update::UpdateObject;

    debug!(
        "BuyBackItem: slot={} from vendor {:?}",
        buyback.slot, buyback.vendor_guid
    );

    let player_guid = match host.player_guid() {
        Some(g) => g,
        None => return,
    };
    let map_id = host.core().player_map_id_like_cpp();
    if host
        .core_mut()
        .mutate_world_creature(buyback.vendor_guid, |_| ())
        .is_none()
    {
        host.core()
            .send_sell_error(SellResult::CantFindVendor, None, ObjectGuid::EMPTY);
        return;
    }

    let Ok(buyback_slot) = u8::try_from(buyback.slot) else {
        host.core()
            .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
        return;
    };
    if !wow_entities::is_buyback_slot(buyback_slot) {
        host.core()
            .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
        return;
    }

    let Some(buyback_items) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_buyback_items_like_cpp(hub)
    }) else {
        return;
    };
    let buyback_item = match buyback_items.get(&buyback_slot).cloned() {
        Some(item) => item,
        None => {
            host.core()
                .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
            return;
        }
    };
    let Some(runtime_item) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, buyback_item.guid)
    }) else {
        host.core()
            .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
        return;
    };

    let buyback_index = (buyback_slot - BUYBACK_SLOT_START) as usize;
    let Some(buyback_price) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_buyback_price_like_cpp(hub)
    }) else {
        return;
    };
    let price = u64::from(buyback_price[buyback_index]);
    let Some(admission_money) = host.resolved_player_money_like_cpp() else {
        return;
    };
    if admission_money < price {
        host.core().send_buy_error(
            BuyResult::NotEnoughtMoney,
            Some(buyback.vendor_guid),
            buyback_item.entry_id,
        );
        return;
    }

    let (store_result, _, _) = match host.plan_store_new_direct_inventory_item_at(
        buyback_item.entry_id,
        runtime_item.count(),
        NULL_BAG,
        NULL_SLOT,
    ) {
        Some(plan) => plan,
        None => {
            host.core()
                .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
            return;
        }
    };
    if store_result != InventoryResult::Ok {
        host.core()
            .send_equip_error(store_result, Some(buyback_item.guid), None, 0, 0);
        return;
    }

    let vendor_trade_port = match host.lifecycle().vendor_trade_persistence_port_like_cpp() {
        Some(port) => port,
        None => return,
    };
    let Some(money_persistence) = host
        .begin_exclusive_player_money_persistence_like_cpp()
        .await
    else {
        return;
    };
    // Re-validate buyback slot, runtime item, price, money, and destination plan
    // after acquiring the exclusive persistence guard to prevent TOCTOU races
    // across `.await` (D-H12).
    let Some(buyback_items) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_buyback_items_like_cpp(hub)
    }) else {
        return;
    };
    let buyback_item = match buyback_items.get(&buyback_slot).cloned() {
        Some(item) if item.guid == buyback_item.guid && item.db_guid == buyback_item.db_guid => {
            item
        }
        _ => {
            host.core()
                .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
            return;
        }
    };
    let Some(runtime_item) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_inventory_item_object_like_cpp(hub, buyback_item.guid)
    }) else {
        host.core()
            .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
        return;
    };
    let Some(buyback_price) = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_buyback_price_like_cpp(hub)
    }) else {
        return;
    };
    let price = u64::from(buyback_price[buyback_index]);
    let Some(old_gold) = host.resolved_player_money_like_cpp() else {
        return;
    };
    let Some(new_gold) = old_gold.checked_sub(price) else {
        host.core().send_buy_error(
            BuyResult::NotEnoughtMoney,
            Some(buyback.vendor_guid),
            buyback_item.entry_id,
        );
        return;
    };
    let (store_result, store_dest, _) = match host.plan_store_new_direct_inventory_item_at(
        buyback_item.entry_id,
        runtime_item.count(),
        NULL_BAG,
        NULL_SLOT,
    ) {
        Some(plan) => plan,
        None => {
            host.core()
                .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
            return;
        }
    };
    if store_result != InventoryResult::Ok {
        host.core()
            .send_equip_error(store_result, Some(buyback_item.guid), None, 0, 0);
        return;
    }

    let item_template = host
        .hub_ref()
        .catalogs
        .item_storage_template(buyback_item.entry_id);
    let mut existing_updates = Vec::new();
    let mut persistence_destinations = Vec::new();
    let mut moved_dest: Option<(u8, u8, ObjectGuid)> = None;
    let mut moved_count = 0u32;
    for dest in &store_dest {
        let bag = (dest.pos >> 8) as u8;
        let slot = (dest.pos & 0x00FF) as u8;
        let (bag_db_guid, contained_in) = if bag == INVENTORY_SLOT_BAG_0 {
            (0u64, player_guid)
        } else if (INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END).contains(&bag) {
            let resolved_bag = {
                let (state, hub) = host.split_inventory_ref();
                state
                    .resolved_inventory_item_like_cpp(hub, bag)
                    .and_then(|bag_item| {
                        let bag_template = hub.catalogs.item_storage_template(bag_item.entry_id)?;
                        if slot >= bag_template.container_slots {
                            return None;
                        }
                        if let Some(proto) = item_template.as_ref()
                            && !item_can_go_into_bag(proto, &bag_template)
                        {
                            return None;
                        }
                        Some((bag_item.db_guid, bag_item.guid))
                    })
            };
            let Some(resolved) = resolved_bag else {
                host.core().send_equip_error(
                    InventoryResult::WrongBagType,
                    Some(buyback_item.guid),
                    None,
                    0,
                    0,
                );
                return;
            };
            resolved
        } else {
            host.core().send_equip_error(
                InventoryResult::WrongBagType,
                Some(buyback_item.guid),
                None,
                0,
                0,
            );
            return;
        };

        if let Some(inv_item) = {
            let (state, hub) = host.split_inventory_ref();
            state.get_inventory_item_by_pos(hub, bag, slot)
        } {
            let Some(existing_item) = ({
                let (state, hub) = host.split_inventory_ref();
                state.resolved_inventory_item_object_like_cpp(hub, inv_item.guid)
            }) else {
                host.core()
                    .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
                return;
            };
            let new_count = existing_item.count().saturating_add(dest.count);
            existing_updates.push((slot, inv_item.guid, new_count));
            persistence_destinations.push(
                wow_persistence::VendorBuybackDestinationPersistenceLikeCpp::Merge {
                    item_guid: inv_item.db_guid,
                    new_count,
                },
            );
        } else {
            if moved_dest.is_some() {
                host.core().send_equip_error(
                    InventoryResult::NoSlotAvailable,
                    Some(buyback_item.guid),
                    None,
                    0,
                    0,
                );
                return;
            }
            persistence_destinations.push(
                wow_persistence::VendorBuybackDestinationPersistenceLikeCpp::Move {
                    bag_guid: bag_db_guid,
                    inventory_slot: slot,
                    item_guid: buyback_item.db_guid,
                    new_count: (runtime_item.count() != dest.count).then_some(dest.count),
                },
            );
            moved_dest = Some((bag, slot, contained_in));
            moved_count = dest.count;
        }
    }

    let persistence_request = wow_persistence::VendorTradePersistenceRequestLikeCpp::Buyback(
        wow_persistence::VendorBuybackPersistenceLikeCpp {
            player_guid: player_guid.counter() as u64,
            money_before: old_gold,
            money_after: new_gold,
            destinations: persistence_destinations,
            delete_source_item_guid: moved_dest.is_none().then_some(buyback_item.db_guid),
        },
    );
    let Some(money_persistence) = host
        .await_exclusive_player_money_transaction_outcome_like_cpp(
            money_persistence,
            vendor_trade_port.persist_vendor_trade_like_cpp(persistence_request),
            old_gold,
            new_gold,
            "vendor buyback purchase",
        )
        .await
    else {
        warn!("BuyBackItem: transaction did not commit");
        host.core()
            .send_buy_error(BuyResult::CantFindItem, Some(buyback.vendor_guid), 0);
        return;
    };

    // The same COMMIT moved the buyback item (or merged/deleted it) and
    // charged the player. Mirror that entire durable state before the
    // guard can reopen admission or this future can be cancelled.
    if !host.stage_player_money_change_like_cpp(old_gold, new_gold) {
        host.core_mut()
            .kick("canonical Player money owner became unavailable after vendor buyback COMMIT");
        return;
    }
    {
        let (state, mut hub) = host.split_inventory_mut();
        state.remove_buyback_item_like_cpp(&mut hub, buyback_slot)
    };
    {
        let (s, mut h) = host.split_inventory_mut();
        s.clear_buyback_slot_metadata_like_cpp(&mut h, buyback_slot)
    };
    let current_slot_occupied = ({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_buyback_items_like_cpp(hub)
    })
    .zip({
        let (state, hub) = host.split_inventory_ref();
        state.resolved_current_buyback_slot_like_cpp(hub)
    })
    .is_some_and(|(items, slot)| items.contains_key(&slot));
    if current_slot_occupied {
        {
            let (s, mut h) = host.split_inventory_mut();
            s.set_current_buyback_slot_like_cpp(&mut h, buyback_slot)
        };
    }

    for &(_, item_guid, new_count) in &existing_updates {
        let _ = {
            let (state, mut hub) = host.split_inventory_mut();
            state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                item_guid,
                &[wow_entities::ItemObjectUpdateLikeCpp::SetCount(new_count)],
            )
        };
    }

    let mut inv_slot_changes = vec![(buyback_slot, ObjectGuid::EMPTY)];
    if let Some((bag, slot, contained_in)) = moved_dest {
        if bag == INVENTORY_SLOT_BAG_0 {
            host.insert_inventory_item_like_cpp(
                slot,
                InventoryItem {
                    guid: buyback_item.guid,
                    entry_id: buyback_item.entry_id,
                    db_guid: buyback_item.db_guid,
                    inventory_type: buyback_item.inventory_type,
                },
            );
            {
                let (state, mut hub) = host.split_inventory_mut();
                state.set_inventory_item_object_slot(&mut hub, buyback_item.guid, slot)
            };
            let _ = {
                let (state, mut hub) = host.split_inventory_mut();
                state.apply_inventory_item_object_updates_like_cpp(
                    &mut hub,
                    buyback_item.guid,
                    &[ItemObjectUpdateLikeCpp::SetCount(moved_count)],
                )
            };
            inv_slot_changes.push((slot, buyback_item.guid));
        } else {
            let (state, mut hub) = host.split_inventory_mut();
            let _ = state.apply_inventory_item_object_updates_like_cpp(
                &mut hub,
                buyback_item.guid,
                &[
                    ItemObjectUpdateLikeCpp::SetContainedIn(contained_in),
                    ItemObjectUpdateLikeCpp::SetContainerGuidAndSlot(contained_in, bag),
                    ItemObjectUpdateLikeCpp::SetSlot(slot),
                    ItemObjectUpdateLikeCpp::SetCount(moved_count),
                ],
            );
            let _ = hub.core.mutate_canonical_player_like_cpp(|player| {
                let _ = player.store_bag_item(bag, slot, buyback_item.guid);
            });
        }
    } else {
        {
            let (state, mut hub) = host.split_inventory_mut();
            state.remove_inventory_item_object(&mut hub, buyback_item.guid)
        };
    }
    drop(money_persistence);

    host.drain_represented_quest_objective_progress_with_generator_like_cpp(item_guid_generator)
        .await;

    for &(_, item_guid, new_count) in &existing_updates {
        host.send_packet(&UpdateObject::item_stack_count_update(
            item_guid, map_id, new_count,
        ));
    }
    if moved_dest.is_some() && moved_count != runtime_item.count() {
        host.send_packet(&UpdateObject::item_stack_count_update(
            buyback_item.guid,
            map_id,
            moved_count,
        ));
    }
    host.send_player_values_update_from_entity_bridge(
        &inv_slot_changes,
        &[],
        &[],
        &[(buyback_slot, 0, 0)],
        Some(new_gold),
    );
    if let Some((bag, slot, _)) = moved_dest
        && bag != INVENTORY_SLOT_BAG_0
    {
        let (state, hub) = host.split_inventory_ref();
        state.send_bag_slot_values_update_like_cpp(hub, bag, slot);
    }
}
