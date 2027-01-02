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

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use wow_constants::auction::{
    AUCTION_SILVER_LIKE_CPP, AuctionCommandLikeCpp, AuctionResultLikeCpp,
    calculate_auction_min_increment_like_cpp, calculate_item_auction_deposit_like_cpp,
};
use wow_constants::{InventoryResult, ItemFlags};
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{INVENTORY_SLOT_BAG_0, Item, Player, PlayerSkillLoadState};
use wow_packet::packets::auction::{
    AuctionBucketKey, AuctionCommandResult, AuctionItem, AuctionListBiddedItemsResult,
    AuctionListItemsResult, AuctionListOwnedItemsResult,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::mail::{MailItemEnchantData, MailItemGemData};
use wow_packet::packets::misc::{
    AuctionListBidderItemsRequest, AuctionListItemsRequest, AuctionListSortCriterion,
    AuctionPlaceBid, AuctionRemoveItem, AuctionReplicateItems, AuctionSellItem,
};
use wow_packet::packets::update::UpdateObject;
use wow_world_core::auction::{
    AuctionDirectPacketLikeCpp, AuctionHouseMgrLikeCpp, AuctionMailDeliveryLikeCpp,
    AuctionPostingLikeCpp,
};
use wow_world_core::catalogs::item::ItemCatalogsLikeCpp;
use wow_world_core::session::directory::{
    deliver_online_mail_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_lifecycle::PlayerMoneyCommitCancellationFenceLikeCpp;

use super::auction::AuctionHandlerCxLikeCpp;
#[cfg(test)]
use super::auction::build_pending_sales_result_like_cpp;

const EQUIPMENT_SLOT_END_LIKE_CPP: u8 = 19;
const AUCTION_LIST_PAGE_SIZE_LIKE_CPP: usize = 50;
const AUCTION_BROWSE_DESIRED_DELAY_MS_LIKE_CPP: u32 = 150;
const INVTYPE_CHEST_LIKE_CPP: u8 = 5;
const INVTYPE_ROBE_LIKE_CPP: u8 = 20;

const AUCTION_SORT_MINLEVEL_LIKE_CPP: u8 = 0;
const AUCTION_SORT_RARITY_LIKE_CPP: u8 = 1;
const AUCTION_SORT_BUYOUT_LIKE_CPP: u8 = 2;
const AUCTION_SORT_TIMELEFT_LIKE_CPP: u8 = 3;
const AUCTION_SORT_ITEM_NAME_LIKE_CPP: u8 = 5;
const AUCTION_SORT_MINBIDBUY_LIKE_CPP: u8 = 6;
const AUCTION_SORT_OWNER_LIKE_CPP: u8 = 7;
const AUCTION_SORT_BID_LIKE_CPP: u8 = 8;
const AUCTION_SORT_STACK_LIKE_CPP: u8 = 9;
const AUCTION_SORT_UNIT_BUYOUT_LIKE_CPP: u8 = 10;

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
        let Ok(money_guard) = self
            .begin_exclusive_auction_money_persistence_like_cpp(owner_guid)
            .await
        else {
            return;
        };

        // Validate item on canonical Player before persistence.
        let validated = self.hub.shared().core.with_owned_player_like_cpp(|player| {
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
        let mut cancel_fence = money_guard.as_ref().map(|(tracker, _)| {
            PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(tracker))
        });
        match mgr
            .sell_item_checked_like_cpp(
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
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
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
                self.send_auction_command_result_like_cpp(
                    auction_id,
                    AuctionCommandLikeCpp::SellItem,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err((err_code, commit_outcome_unknown)) => {
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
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
        let Ok(money_guard) = self
            .begin_exclusive_auction_money_persistence_like_cpp(bidder_guid)
            .await
        else {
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
        let auction_id = packet.auction_id as u32;
        let already_quarantined = mgr.is_auction_quarantined_like_cpp(auction_id);
        let mut cancel_fence = money_guard.as_ref().map(|(tracker, _)| {
            PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(tracker))
        });

        match mgr
            .place_bid_like_cpp(
                house_id,
                auction_id,
                bidder_guid,
                bidder_account_id,
                bidder_money,
                packet.bid_amount,
            )
            .await
        {
            Ok(outcome) => {
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
                self.hub.core.with_owned_player_mut_like_cpp(|player| {
                    player.set_money(outcome.bidder_money_after);
                });
                drop(money_guard);
                self.publish_money_and_removed_item_like_cpp(
                    None,
                    Some(outcome.bidder_money_after),
                );
                self.deliver_settlement_like_cpp(outcome.mails, outcome.notifications);
                self.send_auction_command_result_like_cpp(
                    outcome.auction_id,
                    AuctionCommandLikeCpp::PlaceBid,
                    AuctionResultLikeCpp::Ok,
                    0,
                );
            }
            Err(err_code) => {
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
                if !already_quarantined && mgr.is_auction_quarantined_like_cpp(auction_id) {
                    self.quarantine_indeterminate_auction_money_like_cpp(
                        money_guard.as_ref().map(|(tracker, _)| tracker),
                        "auction bid/buyout COMMIT outcome is unknown; relog required before another money mutation",
                    );
                }
                drop(money_guard);
                self.send_auction_command_result_like_cpp(
                    auction_id,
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
        let Ok(money_guard) = self
            .begin_exclusive_auction_money_persistence_like_cpp(owner_guid)
            .await
        else {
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
        let auction_id = packet.auction_id as u32;
        let already_quarantined = mgr.is_auction_quarantined_like_cpp(auction_id);
        let mut cancel_fence = money_guard.as_ref().map(|(tracker, _)| {
            PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(tracker))
        });

        match mgr
            .cancel_auction_like_cpp(house_id, auction_id, owner_guid, owner_money)
            .await
        {
            Ok(outcome) => {
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
                if let Some(money_after) = outcome.owner_money_after {
                    self.hub.core.with_owned_player_mut_like_cpp(|player| {
                        player.set_money(money_after);
                    });
                }
                drop(money_guard);
                if let Some(money_after) = outcome.owner_money_after {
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
                if let Some(fence) = cancel_fence.as_mut() {
                    fence.disarm_like_cpp();
                }
                if !already_quarantined && mgr.is_auction_quarantined_like_cpp(auction_id) {
                    self.quarantine_indeterminate_auction_money_like_cpp(
                        money_guard.as_ref().map(|(tracker, _)| tracker),
                        "auction cancel COMMIT outcome is unknown; relog required before another money mutation",
                    );
                }
                drop(money_guard);
                self.send_auction_command_result_like_cpp(
                    0,
                    AuctionCommandLikeCpp::Cancel,
                    err_code,
                    0,
                );
            }
        }
    }

    pub(super) fn send_live_owner_items_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
        offset: u32,
    ) {
        let Some(owner_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let all = mgr.build_owner_items_like_cpp(house_id, owner_guid, now);
        let resp = paginate_owner_items_like_cpp(all, offset);
        self.publication_like_cpp().send_packet_realm(&resp);
    }

    pub(super) fn send_live_bidder_items_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
        req: &AuctionListBidderItemsRequest,
    ) {
        let Some(bidder_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let resp = build_bidder_items_with_outbids_like_cpp(mgr, house_id, bidder_guid, req, now);
        self.publication_like_cpp().send_packet_realm(&resp);
    }

    pub(super) fn send_live_replicate_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
        packet: &AuctionReplicateItems,
    ) {
        let now = GameTime::now().as_secs() as i64;
        let resp = mgr.build_replicate_response_like_cpp(house_id, now, packet.count);
        self.publication_like_cpp().send_packet_realm(&resp);
    }

    pub(super) fn send_live_list_items_like_cpp(
        &self,
        mgr: &AuctionHouseMgrLikeCpp,
        house_id: u32,
        req: &AuctionListItemsRequest,
    ) {
        let now = GameTime::now().as_secs() as i64;
        let all_items = mgr
            .build_replicate_response_like_cpp(house_id, now, u32::MAX)
            .items;
        let usable_ctx = if req.only_usable {
            self.hub
                .shared()
                .core
                .with_owned_player_like_cpp(extract_usable_player_context_like_cpp)
        } else {
            None
        };
        let resp = filter_sort_page_browse_items_like_cpp(
            all_items,
            &self.hub.shared().catalogs.items,
            req,
            usable_ctx.as_ref(),
            Some(AUCTION_LIST_PAGE_SIZE_LIKE_CPP),
        );
        self.publication_like_cpp().send_packet_realm(&resp);
    }
}

/// Resolved item catalog metadata used for `CMSG_AUCTION_LIST_ITEMS` filtering & sorting.
#[derive(Debug, Clone, Default)]
pub(crate) struct AuctionItemBrowseMetaLikeCpp {
    pub name: String,
    pub quality: i32,
    pub required_level: u8,
    pub item_level: u16,
    pub item_class: Option<i32>,
    pub item_subclass: Option<i32>,
    pub inventory_type: Option<u8>,
    pub allowable_class: i32,
    pub allowable_race: i64,
    pub required_skill: u16,
    pub required_skill_rank: u16,
    pub required_ability: u32,
}

/// Snapshot of canonical player capabilities used when `only_usable == true`.
#[derive(Debug, Clone, Default)]
pub(crate) struct AuctionUsablePlayerContextLikeCpp {
    pub level: u8,
    pub class: u8,
    pub race: u8,
    pub skills: HashMap<u16, u16>,
    pub known_spells: HashSet<i32>,
}

pub(crate) fn extract_usable_player_context_like_cpp(
    player: &Player,
) -> AuctionUsablePlayerContextLikeCpp {
    let skills = player
        .skill_records_like_cpp()
        .iter()
        .filter(|row| row.state != PlayerSkillLoadState::Deleted)
        .filter_map(|row| {
            u16::try_from(row.skill_line_id)
                .ok()
                .map(|id| (id, row.current_value))
        })
        .collect();
    let known_spells = player
        .spell_runtime_like_cpp()
        .known_spells_like_cpp()
        .iter()
        .copied()
        .collect();
    AuctionUsablePlayerContextLikeCpp {
        level: player.level_like_cpp(),
        class: player.class_like_cpp(),
        race: player.race_like_cpp(),
        skills,
        known_spells,
    }
}

pub(crate) fn resolve_item_browse_meta_like_cpp(
    catalogs: &ItemCatalogsLikeCpp,
    item_id: u32,
) -> AuctionItemBrowseMetaLikeCpp {
    let mut meta = AuctionItemBrowseMetaLikeCpp {
        allowable_class: -1,
        allowable_race: -1,
        ..Default::default()
    };

    if let Some(basic) = catalogs.store.as_deref().and_then(|s| s.get(item_id)) {
        meta.item_class = Some(i32::from(basic.class_id));
        meta.item_subclass = Some(i32::from(basic.subclass_id));
        if basic.inventory_type >= 0 {
            meta.inventory_type = Some(basic.inventory_type as u8);
        }
    }

    if let Some(search) = catalogs
        .search_name_store
        .as_deref()
        .and_then(|s| s.get(item_id))
    {
        meta.name = search.display.clone();
        meta.quality = i32::from(search.overall_quality_id);
        meta.required_level = search.required_level.max(0) as u8;
        meta.item_level = search.item_level;
        meta.allowable_class = search.allowable_class;
        meta.allowable_race = search.allowable_race;
        meta.required_skill = search.required_skill;
        meta.required_skill_rank = search.required_skill_rank;
        meta.required_ability = search.required_ability;
    }

    if let Some(stats_store) = catalogs.stats_store.as_deref() {
        if let Some(browse) = stats_store.browse_entry(item_id) {
            if meta.name.is_empty() {
                meta.name = browse.display.clone();
            }
            if meta.required_level == 0 && browse.required_level > 0 {
                meta.required_level = browse.required_level as u8;
            }
            if meta.allowable_race == -1 && browse.allowable_race != -1 {
                meta.allowable_race = browse.allowable_race;
            }
            if meta.required_ability == 0 && browse.required_ability != 0 {
                meta.required_ability = browse.required_ability;
            }
        }
        if let Some(sparse) = stats_store.sparse_template(item_id) {
            if meta.inventory_type.is_none() && sparse.inventory_type >= 0 {
                meta.inventory_type = Some(sparse.inventory_type as u8);
            }
            if meta.allowable_class == -1 && sparse.allowable_class > 0 {
                meta.allowable_class = i32::from(sparse.allowable_class);
            }
        }
        if let Some(rp) = stats_store.random_property_template(item_id) {
            if meta.quality == 0 && rp.quality > 0 {
                meta.quality = i32::from(rp.quality);
            }
            if meta.item_level == 0 {
                meta.item_level = rp.item_level;
            }
            if meta.inventory_type.is_none() && rp.inventory_type >= 0 {
                meta.inventory_type = Some(rp.inventory_type as u8);
            }
        }
        if let Some(socket) = stats_store.socket_template(item_id)
            && meta.required_skill == 0
        {
            meta.required_skill = socket.required_skill_id;
            meta.required_skill_rank = socket.required_skill_rank;
        }
    }

    meta
}

pub(crate) fn item_is_usable_by_player_like_cpp(
    meta: &AuctionItemBrowseMetaLikeCpp,
    player: &AuctionUsablePlayerContextLikeCpp,
) -> bool {
    if meta.required_level > 0 && player.level < meta.required_level {
        return false;
    }
    if meta.allowable_class > 0 && player.class > 0 {
        let mask = 1i32.checked_shl(u32::from(player.class - 1)).unwrap_or(0);
        if (meta.allowable_class & mask) == 0 {
            return false;
        }
    }
    if meta.allowable_race > 0 && player.race > 0 {
        let mask = 1i64.checked_shl(u32::from(player.race - 1)).unwrap_or(0);
        if (meta.allowable_race & mask) == 0 {
            return false;
        }
    }
    if meta.required_skill > 0
        && player
            .skills
            .get(&meta.required_skill)
            .copied()
            .unwrap_or(0)
            < meta.required_skill_rank
    {
        return false;
    }
    meta.required_ability == 0
        || player
            .known_spells
            .contains(&(meta.required_ability as i32))
}

pub(crate) fn item_matches_browse_filter_like_cpp(
    meta: &AuctionItemBrowseMetaLikeCpp,
    req: &AuctionListItemsRequest,
    usable_ctx: Option<&AuctionUsablePlayerContextLikeCpp>,
) -> bool {
    if (req.min_level != 0 && meta.required_level < req.min_level)
        || (req.max_level != 0 && meta.required_level > req.max_level)
        || (req.quality >= 0 && meta.quality < req.quality)
    {
        return false;
    }
    if !req.name.is_empty() {
        let needle = req.name.to_lowercase();
        let haystack = meta.name.to_lowercase();
        let name_ok = if req.exact_match {
            haystack == needle
        } else {
            haystack.contains(&needle)
        };
        if !name_ok {
            return false;
        }
    }
    if !req.class_filters.is_empty() {
        let matched_class = req.class_filters.iter().any(|cf| {
            meta.item_class == Some(cf.item_class)
                && (cf.sub_class_filters.is_empty()
                    || cf.sub_class_filters.iter().any(|sf| {
                        (sf.item_subclass < 0 || meta.item_subclass == Some(sf.item_subclass))
                            && (sf.inv_type_mask == 0
                                || meta.inventory_type.is_some_and(|inv| {
                                    (inv < 64 && (sf.inv_type_mask & (1u64 << inv)) != 0)
                                        || (inv == INVTYPE_ROBE_LIKE_CPP
                                            && (sf.inv_type_mask
                                                & (1u64 << INVTYPE_CHEST_LIKE_CPP))
                                                != 0)
                                }))
                    }))
        });
        if !matched_class {
            return false;
        }
    }
    if req.only_usable
        && let Some(player) = usable_ctx
        && !item_is_usable_by_player_like_cpp(meta, player)
    {
        return false;
    }
    true
}

fn effective_bid_price(item: &AuctionItem) -> u64 {
    item.bid_amount.or(item.min_bid).unwrap_or(0)
}

fn unit_buyout_price(item: &AuctionItem) -> u64 {
    item.buyout_price.unwrap_or(0) / u64::from(item.count.max(1) as u32)
}

pub(crate) fn compare_auction_items_like_cpp(
    lhs: &(AuctionItem, AuctionItemBrowseMetaLikeCpp),
    rhs: &(AuctionItem, AuctionItemBrowseMetaLikeCpp),
    sorts: &[AuctionListSortCriterion],
) -> Ordering {
    for criterion in sorts {
        let mut ord = match criterion.column {
            AUCTION_SORT_MINLEVEL_LIKE_CPP => lhs
                .1
                .required_level
                .cmp(&rhs.1.required_level)
                .then_with(|| lhs.1.item_level.cmp(&rhs.1.item_level)),
            AUCTION_SORT_RARITY_LIKE_CPP => lhs.1.quality.cmp(&rhs.1.quality),
            AUCTION_SORT_BUYOUT_LIKE_CPP => lhs
                .0
                .buyout_price
                .unwrap_or(0)
                .cmp(&rhs.0.buyout_price.unwrap_or(0)),
            AUCTION_SORT_TIMELEFT_LIKE_CPP => lhs.0.duration_left.cmp(&rhs.0.duration_left),
            AUCTION_SORT_ITEM_NAME_LIKE_CPP => {
                lhs.1.name.to_lowercase().cmp(&rhs.1.name.to_lowercase())
            }
            AUCTION_SORT_MINBIDBUY_LIKE_CPP | AUCTION_SORT_BID_LIKE_CPP => {
                effective_bid_price(&lhs.0).cmp(&effective_bid_price(&rhs.0))
            }
            AUCTION_SORT_OWNER_LIKE_CPP => lhs.0.owner.counter().cmp(&rhs.0.owner.counter()),
            AUCTION_SORT_STACK_LIKE_CPP => lhs.0.count.cmp(&rhs.0.count),
            AUCTION_SORT_UNIT_BUYOUT_LIKE_CPP => {
                unit_buyout_price(&lhs.0).cmp(&unit_buyout_price(&rhs.0))
            }
            _ => Ordering::Equal,
        };
        if criterion.reverse {
            ord = ord.reverse();
        }
        if ord != Ordering::Equal {
            return ord;
        }
    }
    lhs.0.auction_id.cmp(&rhs.0.auction_id)
}

pub(crate) fn filter_sort_page_browse_items_like_cpp(
    items: Vec<AuctionItem>,
    catalogs: &ItemCatalogsLikeCpp,
    req: &AuctionListItemsRequest,
    usable_ctx: Option<&AuctionUsablePlayerContextLikeCpp>,
    page_limit: Option<usize>,
) -> AuctionListItemsResult {
    let mut matched: Vec<(AuctionItem, AuctionItemBrowseMetaLikeCpp)> = items
        .into_iter()
        .filter_map(|item| {
            let item_id = item
                .item
                .as_ref()
                .map_or(0, |inst| inst.item_id.max(0) as u32);
            let meta = resolve_item_browse_meta_like_cpp(catalogs, item_id);
            item_matches_browse_filter_like_cpp(&meta, req, usable_ctx).then_some((item, meta))
        })
        .collect();
    let sorts = req.sorts();
    matched.sort_by(|lhs, rhs| compare_auction_items_like_cpp(lhs, rhs, &sorts));

    let total_count = matched.len() as u32;
    let start = (req.offset as usize).min(matched.len());
    let end = match page_limit {
        Some(limit) => start.saturating_add(limit).min(matched.len()),
        None => matched.len(),
    };
    let page_items = matched
        .into_iter()
        .skip(start)
        .take(end - start)
        .map(|(item, _)| item)
        .collect();

    AuctionListItemsResult {
        items: page_items,
        total_count,
        desired_delay: AUCTION_BROWSE_DESIRED_DELAY_MS_LIKE_CPP,
        only_usable: req.only_usable,
        has_more_results: end < total_count as usize,
        ..Default::default()
    }
}

pub(crate) fn paginate_owner_items_like_cpp(
    all: Vec<AuctionItem>,
    offset: u32,
) -> AuctionListOwnedItemsResult {
    let total_count = all.len() as u32;
    AuctionListOwnedItemsResult {
        items: all.into_iter().skip(offset as usize).collect(),
        total_count,
        desired_delay: 0,
    }
}

pub(super) fn item_wire_parts_like_cpp(
    item: &Item,
    fallback_entry: u32,
) -> (ItemInstance, Vec<MailItemEnchantData>, Vec<MailItemGemData>) {
    let data = item.data();
    let enchants = data
        .enchantments
        .iter()
        .enumerate()
        .filter(|(_, e)| e.id != 0)
        .map(|(slot, e)| MailItemEnchantData {
            id: e.id,
            expiration: e.duration,
            charges: i32::from(e.charges),
            slot: slot as u8,
        })
        .collect();
    let gems = data
        .gems
        .iter()
        .enumerate()
        .filter(|(_, g)| g.item_id != 0)
        .map(|(slot, g)| MailItemGemData {
            slot: slot as u8,
            item: ItemInstance {
                item_id: g.item_id as i32,
                ..Default::default()
            },
        })
        .collect();
    let entry = if item.object().entry() != 0 {
        item.object().entry()
    } else {
        fallback_entry
    };
    let instance = ItemInstance {
        item_id: entry as i32,
        random_properties_seed: data.property_seed,
        random_properties_id: data.random_properties_id,
        item_bonus: None,
        modifications: wow_packet::packets::item::ItemModList::default(),
    };
    (instance, enchants, gems)
}

fn posting_to_bidder_auction_item_like_cpp(
    posting: &AuctionPostingLikeCpp,
    now: i64,
) -> AuctionItem {
    let data = posting.item.data();
    let (instance, enchantments, gems) = item_wire_parts_like_cpp(&posting.item, 0);
    let has_bid = !posting.bidder.is_empty() && posting.bid_amount > 0;
    AuctionItem {
        item: Some(instance),
        count: posting.item.count() as i32,
        charges: data.spell_charges[0],
        flags: 0,
        auction_id: posting.id as i32,
        owner: posting.owner,
        min_bid: (posting.min_bid > 0).then_some(posting.min_bid),
        min_increment: has_bid
            .then(|| calculate_auction_min_increment_like_cpp(posting.bid_amount)),
        buyout_price: (posting.buyout_or_unit_price > 0).then_some(posting.buyout_or_unit_price),
        unit_price: None,
        duration_left: (posting.end_time - now).max(0) as i32,
        delete_reason: 0,
        censor_server_side_info: false,
        censor_bid_info: false,
        item_guid: posting.item.object().guid(),
        owner_account_id: ObjectGuid::EMPTY,
        end_time: posting.end_time as i32,
        bidder: has_bid.then_some(posting.bidder),
        bid_amount: has_bid.then_some(posting.bid_amount),
        enchantments,
        gems,
        auction_bucket_key: Some(AuctionBucketKey {
            item_id: posting.item.object().entry(),
            ..Default::default()
        }),
        creator: (!data.creator.is_empty()).then_some(data.creator),
    }
}

pub(crate) fn build_bidder_items_with_outbids_like_cpp(
    mgr: &AuctionHouseMgrLikeCpp,
    house_id: u32,
    bidder_guid: ObjectGuid,
    req: &AuctionListBidderItemsRequest,
    now: i64,
) -> AuctionListBiddedItemsResult {
    let mut items = mgr.build_bidder_items_like_cpp(house_id, bidder_guid, now);
    let mut seen: HashSet<i32> = items.iter().map(|it| it.auction_id).collect();
    for &outbid_id in &req.outbid_ids {
        if !seen.contains(&(outbid_id as i32))
            && let Some(posting) = mgr.get_auction_like_cpp(house_id, outbid_id)
        {
            seen.insert(posting.id as i32);
            items.push(posting_to_bidder_auction_item_like_cpp(&posting, now));
        }
    }
    let total_count = items.len() as u32;
    AuctionListBiddedItemsResult {
        items: items.into_iter().skip(req.offset as usize).collect(),
        total_count,
        desired_delay: 0,
    }
}

#[cfg(test)]
#[path = "../../unit_tests/auction_list_54261_tests.rs"]
mod auction_list_54261_tests;
