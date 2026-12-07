// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live Auction House runtime execution for [`AuctionHandlerCxLikeCpp`] (#39).
//!
//! Executes sell, bid/buyout, cancel, list-owner, list-bidder, replicate, and
//! list-items against [`AuctionHouseMgrLikeCpp`] with commit-before-apply
//! persistence, canonical `Player` inventory/money publication, and `#37` Mail
//! settlement.

use std::sync::Arc;

use wow_constants::auction::{
    AUCTION_HOUSE_SHARED_ID_LIKE_CPP, AUCTION_SILVER_LIKE_CPP, AuctionCommandLikeCpp,
    AuctionResultLikeCpp, calculate_item_auction_deposit_like_cpp,
};
use wow_constants::unit::NPCFlags1;
use wow_constants::{InventoryResult, ItemFlags};
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{INVENTORY_SLOT_BAG_0, Player};
use wow_packet::WorldPacket;
use wow_packet::packets::auction::{
    AuctionCommandResult, AuctionListBiddedItemsResult, AuctionListOwnedItemsResult,
};
use wow_packet::packets::misc::{
    AuctionPlaceBid, AuctionRemoveItem, AuctionReplicateItems, AuctionSellItem,
};
use wow_packet::packets::update::UpdateObject;
use wow_world_core::auction::{
    AuctionDirectPacketLikeCpp, AuctionHouseMgrLikeCpp, AuctionMailDeliveryLikeCpp,
};
use wow_world_core::session::directory::{
    deliver_online_mail_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};

use super::auction::AuctionHandlerCxLikeCpp;

const EQUIPMENT_SLOT_END_LIKE_CPP: u8 = 19;

impl<'a> AuctionHandlerCxLikeCpp<'a> {
    pub(super) fn auction_house_mgr_like_cpp(&self) -> Option<Arc<AuctionHouseMgrLikeCpp>> {
        self.hub
            .shared()
            .core
            .directory
            .auction_house
            .as_ref()
            .map(Arc::clone)
    }

    pub(super) fn send_auction_command_result_like_cpp(
        &self,
        auction_id: u32,
        command: AuctionCommandLikeCpp,
        error_code: AuctionResultLikeCpp,
        bag_result: i32,
    ) {
        self.publication_like_cpp()
            .send_packet(&AuctionCommandResult {
                auction_id: auction_id as i32,
                command: command as i32,
                error_code: error_code as i32,
                bag_result,
                guid: ObjectGuid::EMPTY,
                min_increment: 0,
                money: 0,
                desired_delay: 0,
            });
    }

    fn deliver_settlement_like_cpp(
        &self,
        mails: Vec<AuctionMailDeliveryLikeCpp>,
        notifications: Vec<AuctionDirectPacketLikeCpp>,
    ) {
        let core = self.hub.shared().core;
        for mail in mails {
            let _ = deliver_online_mail_from_core_like_cpp(
                core,
                mail.receiver_guid,
                mail.record,
                mail.items,
                mail.notify_delay_secs,
            );
        }
        for notif in notifications {
            let _ = send_online_packet_from_core_like_cpp(core, notif.receiver_guid, notif.bytes);
        }
    }

    fn publish_money_and_removed_item_like_cpp(
        &self,
        removed: Option<(ObjectGuid, u8, u8)>,
        coinage: Option<u64>,
    ) {
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        let publication = self.publication_like_cpp();

        let mut inv_slot_changes = Vec::new();
        let mut visible_item_changes = Vec::new();
        let mut bag_slot_changes = Vec::new();
        if let Some((guid, bag, slot)) = removed {
            publication.send_packet(&UpdateObject::destroy_objects(vec![guid], map_id));
            if bag == INVENTORY_SLOT_BAG_0 {
                inv_slot_changes.push((slot, ObjectGuid::EMPTY));
                if slot < EQUIPMENT_SLOT_END_LIKE_CPP {
                    visible_item_changes.push((slot, 0i32, 0u16, 0u16));
                }
            } else {
                bag_slot_changes.push((bag, slot));
            }
        }

        let access = self.hub.shared().core.owned_inventory_access_like_cpp();
        self.inventory
            .send_player_values_update_from_entity_bridge_with_access_like_cpp(
                &access,
                &publication,
                self.hub.shared().catalogs.items.store.as_ref(),
                self.hub.shared().catalogs.items.stats_store.as_ref(),
                &inv_slot_changes,
                &visible_item_changes,
                &[],
                &[],
                coinage,
            );
        for (bag, slot) in bag_slot_changes {
            self.inventory
                .send_bag_slot_values_update_like_cpp(self.hub.shared(), bag, slot);
        }
    }

    pub(super) async fn execute_live_auction_sell_like_cpp(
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

        // Validate item on canonical Player before persistence.
        let validated = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let Some(item) = player
                    .inventory_runtime_like_cpp()
                    .item_objects()
                    .get(&sale_item.guid)
                    .cloned()
                else {
                    return Err((
                        AuctionResultLikeCpp::Inventory,
                        InventoryResult::ItemNotFound as i32,
                    ));
                };
                if item.is_equipped() {
                    return Err((
                        AuctionResultLikeCpp::Inventory,
                        InventoryResult::CantSwap as i32,
                    ));
                }
                if item.is_soul_bound() {
                    return Err((
                        AuctionResultLikeCpp::Inventory,
                        InventoryResult::TradeBoundItem as i32,
                    ));
                }
                if let Some(bag) = player
                    .inventory()
                    .bags
                    .get(usize::from(item.slot()))
                    .and_then(Option::as_ref)
                    && item.bag_slot() == INVENTORY_SLOT_BAG_0
                    && bag.bag_guid == sale_item.guid
                    && bag.slots[..usize::from(bag.bag_size)]
                        .iter()
                        .any(Option::is_some)
                {
                    return Err((
                        AuctionResultLikeCpp::Inventory,
                        InventoryResult::DestroyNonemptyBag as i32,
                    ));
                }
                let template = self
                    .hub
                    .shared()
                    .catalogs
                    .item_storage_template(item.object().entry());
                if template.is_some_and(|t| t.flags.contains(ItemFlags::CONJURED)) {
                    return Err((
                        AuctionResultLikeCpp::Inventory,
                        InventoryResult::TradeBoundItem as i32,
                    ));
                }
                let sell_price = template.map_or(0, |t| u64::from(t.sell_price));
                let deposit =
                    calculate_item_auction_deposit_like_cpp(house_id, sell_price, packet.runtime);
                Ok((player.money(), item, deposit))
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
        match mgr
            .sell_item_like_cpp(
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
        {
            Ok((auction_id, owner_money_after)) => {
                let removed = self
                    .hub
                    .core
                    .with_owned_player_mut_like_cpp(|player| {
                        let taken = player.trade_take_item_like_cpp(sale_item.guid);
                        player.set_money(owner_money_after);
                        taken.map(|t| (sale_item.guid, t.bag, t.slot))
                    })
                    .flatten();
                self.publish_money_and_removed_item_like_cpp(removed, Some(owner_money_after));
                self.send_auction_command_result_like_cpp(
                    auction_id,
                    AuctionCommandLikeCpp::SellItem,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err(err_code) => {
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::SellItem,
                    err_code,
                    0,
                );
            }
        }
    }

    pub(super) async fn execute_live_auction_place_bid_like_cpp(
        &mut self,
        mgr: Arc<AuctionHouseMgrLikeCpp>,
        house_id: u32,
        packet: &AuctionPlaceBid,
    ) {
        if packet.bid_amount == 0 || packet.bid_amount % AUCTION_SILVER_LIKE_CPP != 0 {
            self.send_auction_command_result_like_cpp(
                packet.auction_id as u32,
                AuctionCommandLikeCpp::PlaceBid,
                AuctionResultLikeCpp::BidIncrement,
                0,
            );
            return;
        }
        let Some(bidder_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(bidder_money) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(Player::money)
        else {
            return;
        };
        let bidder_account_id = self.hub.shared().core.account_id;

        match mgr
            .place_bid_like_cpp(
                house_id,
                packet.auction_id as u32,
                bidder_guid,
                bidder_account_id,
                bidder_money,
                packet.bid_amount,
            )
            .await
        {
            Ok(outcome) => {
                self.hub.core.with_owned_player_mut_like_cpp(|player| {
                    player.set_money(outcome.bidder_money_after);
                });
                self.publish_money_and_removed_item_like_cpp(None, Some(outcome.bidder_money_after));
                self.deliver_settlement_like_cpp(outcome.mails, outcome.notifications);
                self.send_auction_command_result_like_cpp(
                    outcome.auction_id,
                    AuctionCommandLikeCpp::PlaceBid,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err(err_code) => {
                self.send_auction_command_result_like_cpp(
                    packet.auction_id as u32,
                    AuctionCommandLikeCpp::PlaceBid,
                    err_code,
                    0,
                );
            }
        }
    }

    pub(super) async fn execute_live_auction_remove_item_like_cpp(
        &mut self,
        mgr: Arc<AuctionHouseMgrLikeCpp>,
        house_id: u32,
        packet: &AuctionRemoveItem,
    ) {
        let Some(owner_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(owner_money) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(Player::money)
        else {
            return;
        };

        match mgr
            .cancel_auction_like_cpp(house_id, packet.auction_id as u32, owner_guid, owner_money)
            .await
        {
            Ok(outcome) => {
                if let Some(money_after) = outcome.owner_money_after {
                    self.hub.core.with_owned_player_mut_like_cpp(|player| {
                        player.set_money(money_after);
                    });
                    self.publish_money_and_removed_item_like_cpp(None, Some(money_after));
                }
                self.deliver_settlement_like_cpp(outcome.mails, Vec::new());
                self.send_auction_command_result_like_cpp(
                    outcome.auction_id,
                    AuctionCommandLikeCpp::Cancel,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err(err_code) => {
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::Cancel,
                    err_code,
                    0,
                );
            }
        }
    }

    pub(super) fn resolve_house_id_from_packet_like_cpp(&self, pkt: &mut WorldPacket) -> u32 {
        if let Ok(guid) = pkt.read_packed_guid()
            && let Some(auctioneer) = self
                .hub
                .shared()
                .represented_npc_can_interact_with_like_cpp(guid, NPCFlags1::AUCTIONEER.bits(), 0)
        {
            return self
                .hub
                .shared()
                .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
        }
        AUCTION_HOUSE_SHARED_ID_LIKE_CPP
    }

    pub(super) fn send_live_owner_items_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
    ) {
        let Some(owner_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let items = mgr.build_owner_items_like_cpp(house_id, owner_guid, now);
        self.publication_like_cpp()
            .send_packet(&AuctionListOwnedItemsResult {
                items,
                sold_items: Vec::new(),
                desired_delay: 0,
                has_more_results: false,
            });
    }

    pub(super) fn send_live_bidder_items_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
    ) {
        let Some(bidder_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let items = mgr.build_bidder_items_like_cpp(house_id, bidder_guid, now);
        self.publication_like_cpp()
            .send_packet(&AuctionListBiddedItemsResult {
                items,
                desired_delay: 0,
                has_more_results: false,
            });
    }

    pub(super) fn send_live_replicate_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
        packet: &AuctionReplicateItems,
    ) {
        let now = GameTime::now().as_secs() as i64;
        let resp = mgr.build_replicate_response_like_cpp(house_id, now, packet.count);
        self.publication_like_cpp().send_packet(&resp);
    }

    pub(super) fn send_live_list_items_like_cpp(&self, mgr: &AuctionHouseMgrLikeCpp) {
        let now = GameTime::now().as_secs() as i64;
        let resp = mgr.build_list_items_result_like_cpp(AUCTION_HOUSE_SHARED_ID_LIKE_CPP, now);
        self.publication_like_cpp().send_packet(&resp);
    }
}
