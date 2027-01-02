// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live Auction House sell-item validation and execution (`CMSG_AUCTION_SELL_ITEM`).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Handlers/AuctionHouseHandler.cpp:879-955` (`WorldSession::HandleAuctionSellItem`)
//! - `Entities/Item/Item.cpp:927-950` (`Item::CanBeTraded`)

use std::sync::Arc;

use wow_constants::auction::{
    AuctionCommandLikeCpp, AuctionResultLikeCpp, calculate_item_auction_deposit_like_cpp,
};
use wow_constants::{InventoryResult, ItemBondingType, ItemClass, ItemFlags};
use wow_core::ObjectGuid;
use wow_entities::{
    INVENTORY_SLOT_BAG_0, Item, ItemObjectUpdateLikeCpp, ItemStorageTemplate, Player, is_bag_pos,
};
use wow_packet::packets::misc::AuctionSellItem;
use wow_packet::packets::update::UpdateObject;
use wow_world_core::auction::AuctionHouseMgrLikeCpp;
use wow_world_lifecycle::PlayerMoneyCommitCancellationFenceLikeCpp;

use crate::handlers::auction::AuctionHandlerCxLikeCpp;

/// Validates an item before listing it on the Auction House, matching C++
/// `WorldSession::HandleAuctionSellItem` (`AuctionHouseHandler.cpp:879-910`)
/// and `Item::CanBeTraded` (`Item.cpp:927-950`):
/// - rejects missing items, `use_count == 0`, or `use_count > item.count()`,
/// - rejects items already listed in `AuctionHouseMgr` (`GetAItem`),
/// - rejects equipped gear and equipped bags (`IsBagPos`),
/// - rejects non-empty bags (`IsNotEmptyBag`),
/// - rejects soulbound, refundable, loot-generated, conjured, account-bound,
///   quest, and limited-duration (`expiration != 0`) items,
/// - calculates deposit against `sell_price * use_count`.
pub(crate) fn validate_auction_sell_item_like_cpp(
    player: &Player,
    item_guid: ObjectGuid,
    use_count: u32,
    house_id: u32,
    runtime_minutes: u32,
    already_in_auction: bool,
    template_lookup: impl FnOnce(u32) -> Option<ItemStorageTemplate>,
) -> Result<(u64, Item, u64), (AuctionResultLikeCpp, i32)> {
    let Some(item) = player
        .inventory_runtime_like_cpp()
        .item_objects()
        .get(&item_guid)
        .cloned()
    else {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::ItemNotFound as i32,
        ));
    };
    if already_in_auction {
        return Err((AuctionResultLikeCpp::DatabaseError, 0));
    }
    if use_count == 0 || use_count > item.count() {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::ItemNotFound as i32,
        ));
    }
    if item.is_equipped() {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::CantSwap as i32,
        ));
    }
    let is_non_empty_bag = player.inventory().bags.iter().flatten().any(|bag| {
        bag.bag_guid == item_guid
            && bag.slots[..usize::from(bag.bag_size)]
                .iter()
                .any(Option::is_some)
    }) || player
        .inventory_runtime_like_cpp()
        .item_objects()
        .values()
        .any(|other| other.object().guid() != item_guid && other.container_guid() == item_guid);
    if is_non_empty_bag {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::DestroyNonemptyBag as i32,
        ));
    }
    if item.bag_slot() == INVENTORY_SLOT_BAG_0 && is_bag_pos(item.position()) {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::CantSwap as i32,
        ));
    }
    if item.loot_generated() || item.is_soul_bound() || item.is_refundable() {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::TradeBoundItem as i32,
        ));
    }
    if item.data().expiration != 0 {
        return Err((AuctionResultLikeCpp::DatabaseError, 0));
    }
    let template = template_lookup(item.object().entry());
    if let Some(t) = template
        && (t.flags.contains(ItemFlags::CONJURED)
            || t.is_bound_account_wide()
            || t.bonding == ItemBondingType::Quest
            || t.class_id == ItemClass::Quest)
    {
        return Err((
            AuctionResultLikeCpp::Inventory,
            InventoryResult::TradeBoundItem as i32,
        ));
    }
    let stack_sell_price = template
        .map_or(0, |t| u64::from(t.sell_price))
        .saturating_mul(u64::from(use_count));
    let deposit =
        calculate_item_auction_deposit_like_cpp(house_id, stack_sell_price, runtime_minutes);
    Ok((player.money(), item, deposit))
}

impl<'a> AuctionHandlerCxLikeCpp<'a> {
    pub(in crate::handlers) async fn execute_live_auction_sell_like_cpp(
        &mut self,
        mgr: Arc<AuctionHouseMgrLikeCpp>,
        house_id: u32,
        packet: &AuctionSellItem,
    ) {
        let Some(owner_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(sale_item) = packet.items.first().copied() else {
            return;
        };
        let Ok(money_guard) = self
            .begin_exclusive_auction_money_persistence_like_cpp(owner_guid)
            .await
        else {
            return;
        };

        // Validate item on canonical Player before persistence.
        let already_in_auction = mgr.has_item_guid_like_cpp(sale_item.guid);
        let validated = self.hub.shared().core.with_owned_player_like_cpp(|player| {
            validate_auction_sell_item_like_cpp(
                player,
                sale_item.guid,
                sale_item.use_count,
                house_id,
                packet.runtime,
                already_in_auction,
                |entry| self.hub.shared().catalogs.item_storage_template(entry),
            )
        });

        let (owner_money, item, deposit) = match validated {
            Some(Ok(tuple)) => tuple,
            Some(Err((err_code, bag_err))) => {
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::SellItem,
                    err_code,
                    bag_err,
                );
                return;
            }
            None => return,
        };

        let owner_account_id = self.hub.shared().core.account_id;
        let split_remaining = item.count().saturating_sub(sale_item.use_count);
        let split_payload = if split_remaining == 0 {
            None
        } else {
            let mut new_item_guid: Option<ObjectGuid> = None;
            #[cfg(any(test, feature = "test-fixtures"))]
            if let Some(generator) = self
                .hub
                .shared()
                .core
                .item_guid_generator_like_cpp
                .as_deref()
            {
                new_item_guid = self
                    .hub
                    .shared()
                    .core
                    .allocate_item_instance_guids_with_generator_like_cpp(generator, 1)
                    .and_then(|mut allocated| allocated.pop())
                    .map(|(_, guid)| guid);
            }
            let new_item_guid = new_item_guid
                .or_else(|| mgr.allocate_split_item_guid_like_cpp(owner_guid.realm_id()));
            let Some(new_item_guid) = new_item_guid else {
                drop(money_guard);
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::SellItem,
                    AuctionResultLikeCpp::DatabaseError,
                    0,
                );
                return;
            };
            let cloned_item =
                item.clone_item_for_store(new_item_guid, Some(owner_guid), sale_item.use_count);
            let charges = crate::persistence::item_spell_charges_db_string(
                &cloned_item.data().spell_charges,
                self.hub
                    .shared()
                    .catalogs
                    .item_effect_count_like_cpp(item.object().entry()),
            );
            let enchantments = self
                .inventory
                .inventory_remove_enchantment_persistence_like_cpp(
                    self.hub.shared(),
                    sale_item.guid,
                    false,
                )
                .map(|(enc, _)| enc)
                .unwrap_or_default();
            Some((cloned_item, charges, enchantments))
        };

        let mut cancel_fence = money_guard.as_ref().map(|(tracker, _)| {
            PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(tracker))
        });
        let sell_outcome = if let Some((cloned_item, charges, enchantments)) = split_payload {
            mgr.sell_split_item_checked_like_cpp(
                house_id,
                owner_guid,
                owner_account_id,
                owner_money,
                sale_item.guid,
                split_remaining,
                cloned_item,
                charges,
                enchantments,
                packet.min_bid,
                packet.buyout_price,
                deposit,
                packet.runtime,
            )
            .await
        } else {
            mgr.sell_item_checked_like_cpp(
                house_id,
                owner_guid,
                owner_account_id,
                owner_money,
                item,
                packet.min_bid,
                packet.buyout_price,
                deposit,
                packet.runtime,
            )
            .await
        };
        if let Some(fence) = cancel_fence.as_mut() {
            fence.disarm_like_cpp();
        }

        match sell_outcome {
            Ok((auction_id, owner_money_after)) => {
                if split_remaining == 0 {
                    let removed = self
                        .hub
                        .core
                        .with_owned_player_mut_like_cpp(|player| {
                            let taken = player.trade_take_item_like_cpp(sale_item.guid);
                            player.set_money(owner_money_after);
                            taken.map(|t| (sale_item.guid, t.bag, t.slot))
                        })
                        .flatten();
                    drop(money_guard);
                    self.publish_money_and_removed_item_like_cpp(removed, Some(owner_money_after));
                } else {
                    self.hub.core.with_owned_player_mut_like_cpp(|player| {
                        let _ = player
                            .inventory_runtime_mut_like_cpp()
                            .apply_item_object_updates_like_cpp(
                                sale_item.guid,
                                &[ItemObjectUpdateLikeCpp::SetCount(split_remaining)],
                            );
                        player.set_money(owner_money_after);
                    });
                    drop(money_guard);
                    let map_id = self.hub.shared().core.player_map_id_like_cpp();
                    self.publication_like_cpp().send_packet(
                        &UpdateObject::item_stack_count_update(
                            sale_item.guid,
                            map_id,
                            split_remaining,
                        ),
                    );
                    self.publish_money_and_removed_item_like_cpp(None, Some(owner_money_after));
                }
                self.send_auction_command_result_like_cpp(
                    auction_id,
                    AuctionCommandLikeCpp::SellItem,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err((err_code, commit_outcome_unknown)) => {
                if commit_outcome_unknown {
                    self.quarantine_indeterminate_auction_money_like_cpp(
                        money_guard.as_ref().map(|(tracker, _)| tracker),
                        "auction sell COMMIT outcome is unknown; relog required before another money mutation",
                    );
                }
                drop(money_guard);
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::SellItem,
                    err_code,
                    0,
                );
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../unit_tests/auction_sell_w3_6_tests.rs"]
mod auction_sell_w3_6_tests;
