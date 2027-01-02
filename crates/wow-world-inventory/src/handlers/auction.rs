// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Auction house command handlers.
//!
//! C++ source of truth: `AuctionHouseHandler.cpp` plus the represented
//! `AuctionMgr` boundary these handlers currently observe. The family owns the
//! packet bodies, the auctioneer interaction gate and the represented request
//! records; the World session only builds the borrowed inventory + hub context
//! (#1263 F5).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tracing::{debug, info, warn};
use wow_constants::auction::AuctionMailTypeLikeCpp;
use wow_constants::mail::{
    MAIL_DAY_SECS_LIKE_CPP, MAIL_LIST_MAX_DISPLAY_LIKE_CPP, mail_message_type, mail_state,
};
use wow_constants::unit::NPCFlags1;
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{MAX_MONEY_AMOUNT, Player, PlayerMailRecord};
use wow_handler::HandlerFuture;
use wow_packet::ClientPacket;
use wow_packet::WorldPacket;
use wow_packet::packets::auction::{
    AuctionListBiddedItemsResult, AuctionListItemsResult, AuctionListOwnedItemsResult,
    AuctionListPendingSalesResult,
};
use wow_packet::packets::item::ItemInstance;
use wow_packet::packets::mail::{MailAttachedItem, MailListEntry};
use wow_packet::packets::misc::{
    AuctionListBidderItemsRequest, AuctionListItems, AuctionListItemsRequest,
    AuctionListOwnerItemsRequest, AuctionListPendingSalesRequest, AuctionPlaceBid,
    AuctionRemoveItem, AuctionReplicateItems, AuctionSellItem, AuctionableTokenSell,
    AuctionableTokenSellAtMarketPrice, CommerceTokenGetLog, CommerceTokenGetLogResponse,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::{HubMut, PacketPublicationAccessLikeCpp};
use wow_world_lifecycle::ExclusivePlayerMoneyPersistenceLikeCpp;

use crate::state::InventoryState;
#[cfg(any(test, feature = "test-fixtures"))]
use crate::{RepresentedAuctionPlaceBidLikeCpp, RepresentedAuctionReplicateRequestLikeCpp};
use crate::{RepresentedAuctionRemoveItemLikeCpp, RepresentedAuctionSellItemLikeCpp};

const SILVER_LIKE_CPP: u64 = 100;
const MIN_AUCTION_TIME_MINUTES_LIKE_CPP: u32 = 12 * 60;
const SHORT_AUCTION_TIME_MINUTES_LIKE_CPP: u32 = MIN_AUCTION_TIME_MINUTES_LIKE_CPP;
const MEDIUM_AUCTION_TIME_MINUTES_LIKE_CPP: u32 = 2 * MIN_AUCTION_TIME_MINUTES_LIKE_CPP;
const LONG_AUCTION_TIME_MINUTES_LIKE_CPP: u32 = 4 * MIN_AUCTION_TIME_MINUTES_LIKE_CPP;

/// Borrowed inputs of one auction handler invocation.
pub struct AuctionHandlerCxLikeCpp<'a> {
    pub(super) inventory: &'a mut InventoryState,
    pub(super) hub: HubMut<'a>,
}

impl<'a> AuctionHandlerCxLikeCpp<'a> {
    pub fn new(inventory: &'a mut InventoryState, hub: HubMut<'a>) -> Self {
        Self { inventory, hub }
    }

    pub(super) fn publication_like_cpp(&self) -> PacketPublicationAccessLikeCpp<'_> {
        self.hub.shared().core.packet_publication_access_like_cpp()
    }

    pub(super) async fn begin_exclusive_auction_money_persistence_like_cpp(
        &mut self,
        player_guid: ObjectGuid,
    ) -> Result<
        Option<(
            Arc<DurableLootMoneyPersistenceTrackerLikeCpp>,
            ExclusivePlayerMoneyPersistenceLikeCpp,
        )>,
        (),
    > {
        let Some(tracker) = self
            .hub
            .shared()
            .core
            .player_registry
            .as_ref()
            .and_then(|registry| registry.player_money_persistence_tracker_like_cpp(player_guid))
        else {
            return Ok(None);
        };
        let save_fence = tracker.close_admission_for_save_like_cpp();
        tracker.wait_until_idle_like_cpp().await;
        for completion in tracker.pending_completions_like_cpp() {
            if completion
                .applied
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            let applied = self
                .hub
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    let old_money = player.money();
                    let new_money = old_money
                        .checked_add(completion.durable_applied_amount)
                        .filter(|money| *money <= MAX_MONEY_AMOUNT)
                        .unwrap_or(old_money);
                    player.set_money(new_money);
                })
                .is_some();
            if !applied {
                self.hub.core.kick(
                    "canonical Player money owner is unavailable during durable reconciliation",
                );
                return Err(());
            }
        }
        if tracker.is_indeterminate_like_cpp() {
            self.hub
                .core
                .kick("loot-money COMMIT outcome is unknown; skipping absolute money mutation");
            return Err(());
        }
        let mutation_lock = tracker.lock_money_mutation_like_cpp().await;
        Ok(Some((
            tracker,
            ExclusivePlayerMoneyPersistenceLikeCpp::new(save_fence, mutation_lock),
        )))
    }

    pub(super) fn quarantine_indeterminate_auction_money_like_cpp(
        &mut self,
        tracker: Option<&Arc<DurableLootMoneyPersistenceTrackerLikeCpp>>,
        reason: &str,
    ) {
        if let Some(tracker) = tracker {
            tracker.mark_indeterminate_like_cpp();
        }
        self.hub.core.kick(reason);
    }

    /// CMSG_AUCTION_HELLO_REQUEST — open the auctioneer window.
    pub async fn handle_auction_hello_request(&mut self, mut pkt: wow_packet::WorldPacket) {
        use wow_packet::packets::misc::AuctionHelloResponse;
        let Ok(guid) = pkt.read_packed_guid() else {
            return;
        };
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(guid, NPCFlags1::AUCTIONEER.bits(), 0)
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?guid,
                "AuctionHelloRequest rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };
        let auction_house_id = self
            .hub
            .shared()
            .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
        info!(
            "AuctionHelloRequest from {:?} account {}",
            guid,
            self.hub.shared().core.account_id
        );
        self.publication_like_cpp()
            .send_packet(&AuctionHelloResponse::open(guid, auction_house_id));
    }

    pub async fn handle_auction_list_bidder_items(&mut self, mut pkt: wow_packet::WorldPacket) {
        let req = match AuctionListBidderItemsRequest::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "AuctionListBidderItems parse failed: {error}"
                );
                return;
            }
        };
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                req.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?req.auctioneer,
                "AuctionListBidderItems rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };
        let house_id = self
            .hub
            .shared()
            .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            self.send_live_bidder_items_like_cpp(&mgr, house_id, &req);
            return;
        }
        self.publication_like_cpp()
            .send_packet_realm(&AuctionListBiddedItemsResult::default());
    }

    /// Legacy unit-struct entrypoint kept for existing silent-stub tests.
    ///
    /// Live `3.4.3.54261` `CMSG_AUCTION_LIST_ITEMS` (`0x34CD`) packets dispatch
    /// through [`Self::handle_auction_list_items_request`].
    pub async fn handle_auction_list_items(&mut self, _packet: AuctionListItems) {}

    /// Exact `3.4.3.54261` `CMSG_AUCTION_LIST_ITEMS` (`0x34CD`) handler.
    pub async fn handle_auction_list_items_request(&mut self, packet: AuctionListItemsRequest) {
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                packet.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?packet.auctioneer,
                "AuctionListItems rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };
        let house_id = self
            .hub
            .shared()
            .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            self.send_live_list_items_like_cpp(&mgr, house_id, &packet);
            return;
        }
        self.publication_like_cpp()
            .send_packet_realm(&AuctionListItemsResult {
                only_usable: packet.only_usable,
                ..Default::default()
            });
    }

    pub async fn handle_auction_place_bid(&mut self, packet: AuctionPlaceBid) {
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                packet.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?packet.auctioneer,
                auction_id = packet.auction_id,
                "AuctionPlaceBid rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };

        #[cfg(any(test, feature = "test-fixtures"))]
        self.inventory
            .record_represented_auction_place_bid_like_cpp(RepresentedAuctionPlaceBidLikeCpp {
                auctioneer: packet.auctioneer,
                auction_id: packet.auction_id,
                bid_amount: packet.bid_amount,
                tainted_by_present: packet.tainted_by.is_some(),
                copper_rejected: packet.bid_amount % SILVER_LIKE_CPP != 0,
            });

        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            let house_id = self
                .hub
                .shared()
                .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
            self.execute_live_auction_place_bid_like_cpp(mgr, house_id, &packet)
                .await;
        }
    }

    pub async fn handle_auction_remove_item(&mut self, packet: AuctionRemoveItem) {
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                packet.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?packet.auctioneer,
                auction_id = packet.auction_id,
                "AuctionRemoveItem rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };

        self.inventory
            .record_represented_auction_remove_item_like_cpp(RepresentedAuctionRemoveItemLikeCpp {
                auctioneer: packet.auctioneer,
                auction_id: packet.auction_id,
                tainted_by_present: packet.tainted_by.is_some(),
            });

        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            let house_id = self
                .hub
                .shared()
                .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
            self.execute_live_auction_remove_item_like_cpp(mgr, house_id, &packet)
                .await;
        }
    }

    pub async fn handle_auction_sell_item(&mut self, packet: AuctionSellItem) {
        let first_item = packet.items.first().copied();
        let item_list_rejected = packet.items.len() != 1;
        let use_count_rejected = packet.items.len() == 1
            && first_item
                .map(|item| item.use_count != 1)
                .unwrap_or_default();
        let no_price_rejected = packet.min_bid == 0 && packet.buyout_price == 0;
        let max_money_rejected =
            packet.min_bid > MAX_MONEY_AMOUNT || packet.buyout_price > MAX_MONEY_AMOUNT;
        let copper_rejected =
            packet.min_bid % SILVER_LIKE_CPP != 0 || packet.buyout_price % SILVER_LIKE_CPP != 0;

        let mut represented = RepresentedAuctionSellItemLikeCpp {
            auctioneer: packet.auctioneer,
            item_guid: first_item.map(|item| item.guid),
            item_use_count: first_item.map(|item| item.use_count),
            min_bid: packet.min_bid,
            buyout_price: packet.buyout_price,
            runtime_minutes: packet.runtime,
            tainted_by_present: packet.tainted_by.is_some(),
            item_list_rejected,
            use_count_rejected,
            no_price_rejected,
            max_money_rejected,
            copper_rejected,
            auctioneer_accepted: false,
            runtime_rejected: false,
        };

        if item_list_rejected
            || use_count_rejected
            || no_price_rejected
            || max_money_rejected
            || copper_rejected
        {
            self.inventory
                .record_represented_auction_sell_item_like_cpp(represented);
            return;
        }

        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                packet.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?packet.auctioneer,
                runtime = packet.runtime,
                "AuctionSellItem rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };
        represented.auctioneer_accepted = true;

        represented.runtime_rejected = !matches!(
            packet.runtime,
            SHORT_AUCTION_TIME_MINUTES_LIKE_CPP
                | MEDIUM_AUCTION_TIME_MINUTES_LIKE_CPP
                | LONG_AUCTION_TIME_MINUTES_LIKE_CPP
        );
        let runtime_ok = !represented.runtime_rejected;
        self.inventory
            .record_represented_auction_sell_item_like_cpp(represented);

        if runtime_ok && let Some(mgr) = self.auction_house_mgr_like_cpp() {
            let house_id = self
                .hub
                .shared()
                .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
            self.execute_live_auction_sell_like_cpp(mgr, house_id, &packet)
                .await;
        }
    }

    pub async fn handle_auction_replicate_items(&mut self, packet: AuctionReplicateItems) {
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                packet.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?packet.auctioneer,
                "AuctionReplicateItems rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };

        #[cfg(any(test, feature = "test-fixtures"))]
        self.inventory
            .record_represented_auction_replicate_request_like_cpp(
                RepresentedAuctionReplicateRequestLikeCpp {
                    auctioneer: packet.auctioneer,
                    change_number_global: packet.change_number_global,
                    change_number_cursor: packet.change_number_cursor,
                    change_number_tombstone: packet.change_number_tombstone,
                    count: packet.count,
                    tainted_by_present: packet.tainted_by.is_some(),
                },
            );

        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            let house_id = self
                .hub
                .shared()
                .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
            self.send_live_replicate_like_cpp(&mgr, house_id, &packet);
        }
    }

    pub async fn handle_auction_list_owner_items(&mut self, mut pkt: wow_packet::WorldPacket) {
        let req = match AuctionListOwnerItemsRequest::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                // Preserve compatibility with legacy single-GUID test payloads that write only
                // the packed auctioneer GUID with zero trailing bytes.
                pkt.reset_read();
                match pkt.read_packed_guid() {
                    Ok(auctioneer) if pkt.remaining() == 0 => AuctionListOwnerItemsRequest {
                        auctioneer,
                        offset: 0,
                        tainted_by: None,
                    },
                    _ => {
                        warn!(
                            account = self.hub.shared().core.account_id,
                            "AuctionListOwnerItems parse failed: {error}"
                        );
                        return;
                    }
                }
            }
        };
        let Some(auctioneer) = self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                req.auctioneer,
                NPCFlags1::AUCTIONEER.bits(),
                0,
            )
        else {
            debug!(
                account = self.hub.shared().core.account_id,
                auctioneer = ?req.auctioneer,
                "AuctionListOwnerItems rejected: auctioneer missing, invalid, hostile/dead, out of range, or lacks AUCTIONEER flag"
            );
            return;
        };
        let house_id = self
            .hub
            .shared()
            .auction_house_id_for_faction_template_like_cpp(auctioneer.faction_template_id);
        if let Some(mgr) = self.auction_house_mgr_like_cpp() {
            self.send_live_owner_items_like_cpp(&mgr, house_id, req.offset);
            return;
        }
        self.publication_like_cpp()
            .send_packet_realm(&AuctionListOwnedItemsResult::default());
    }

    pub async fn handle_auction_list_pending_sales(&mut self, mut pkt: wow_packet::WorldPacket) {
        if let Err(error) = AuctionListPendingSalesRequest::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "AuctionListPendingSales parse failed: {error}"
            );
            return;
        }
        let now = GameTime::now().as_secs() as i64;
        let resp = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| build_pending_sales_result_like_cpp(player, now))
            .unwrap_or_default();
        self.publication_like_cpp().send_packet_realm(&resp);
    }

    pub async fn handle_auctionable_token_sell(&mut self, mut pkt: wow_packet::WorldPacket) {
        if let Err(error) = AuctionableTokenSell::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "AuctionableTokenSell parse failed: {error}"
            );
        }
    }

    pub async fn handle_auctionable_token_sell_at_market_price(
        &mut self,
        mut pkt: wow_packet::WorldPacket,
    ) {
        if let Err(error) = AuctionableTokenSellAtMarketPrice::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "AuctionableTokenSellAtMarketPrice parse failed: {error}"
            );
        }
    }

    pub async fn handle_commerce_token_get_log(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match CommerceTokenGetLog::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "CommerceTokenGetLog parse failed: {error}"
                );
                return;
            }
        };

        // C++ has a TODO here and returns TOKEN_RESULT_SUCCESS with an empty
        // auctionable-token list while echoing the request integer.
        self.publication_like_cpp()
            .send_packet(&CommerceTokenGetLogResponse::success_empty(request.unk_int));
    }
}

pub(crate) fn handle_auction_hello_request_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auction_hello_request(pkt)
            .await;
    })
}

pub(crate) fn handle_auction_list_bidder_items_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auction_list_bidder_items(pkt)
            .await;
    })
}

pub(crate) fn handle_auction_list_items_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AuctionListItemsRequest::read(&mut pkt) {
            Ok(value) => {
                session
                    .auction_handler_cx_like_cpp(catalogs)
                    .handle_auction_list_items_request(value)
                    .await;
            }
            Err(e) => warn!("Failed to read AuctionListItems: {e}"),
        }
    })
}

pub(crate) fn handle_auction_place_bid_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AuctionPlaceBid::read(&mut pkt) {
            Ok(value) => {
                session
                    .auction_handler_cx_like_cpp(catalogs)
                    .handle_auction_place_bid(value)
                    .await;
            }
            Err(e) => warn!("Failed to read AuctionPlaceBid: {e}"),
        }
    })
}

pub(crate) fn handle_auction_remove_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AuctionRemoveItem::read(&mut pkt) {
            Ok(value) => {
                session
                    .auction_handler_cx_like_cpp(catalogs)
                    .handle_auction_remove_item(value)
                    .await;
            }
            Err(e) => warn!("Failed to read AuctionRemoveItem: {e}"),
        }
    })
}

pub(crate) fn handle_auction_sell_item_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AuctionSellItem::read(&mut pkt) {
            Ok(value) => {
                session
                    .auction_handler_cx_like_cpp(catalogs)
                    .handle_auction_sell_item(value)
                    .await;
            }
            Err(e) => warn!("Failed to read AuctionSellItem: {e}"),
        }
    })
}

pub(crate) fn handle_auction_replicate_items_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    mut pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        match AuctionReplicateItems::read(&mut pkt) {
            Ok(value) => {
                session
                    .auction_handler_cx_like_cpp(catalogs)
                    .handle_auction_replicate_items(value)
                    .await;
            }
            Err(e) => warn!("Failed to read AuctionReplicateItems: {e}"),
        }
    })
}

pub(crate) fn handle_auction_list_owner_items_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auction_list_owner_items(pkt)
            .await;
    })
}

pub(crate) fn handle_auction_list_pending_sales_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auction_list_pending_sales(pkt)
            .await;
    })
}

pub(crate) fn handle_auctionable_token_sell_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auctionable_token_sell(pkt)
            .await;
    })
}

pub(crate) fn handle_auctionable_token_sell_at_market_price_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_auctionable_token_sell_at_market_price(pkt)
            .await;
    })
}

pub(crate) fn handle_commerce_token_get_log_thunk<'a, S, C>(
    session: &'a mut S,
    catalogs: &'a C,
    pkt: WorldPacket,
) -> HandlerFuture<'a, ()>
where
    S: crate::handlers::InventoryHandlerHostLikeCpp<C> + Send,
    C: Sync,
{
    Box::pin(async move {
        session
            .auction_handler_cx_like_cpp(catalogs)
            .handle_commerce_token_get_log(pkt)
            .await;
    })
}

fn is_pending_auction_sale_mail_like_cpp(mail: &PlayerMailRecord, now: i64) -> bool {
    if mail.state == mail_state::MAIL_STATE_DELETED
        || mail.message_type != mail_message_type::MAIL_AUCTION
        || (mail.deliver_time as i64) <= now
    {
        return false;
    }
    let sold_tag = mail
        .subject
        .split(':')
        .nth(2)
        .and_then(|s| s.parse::<i32>().ok());
    matches!(
        sold_tag,
        Some(tag)
            if tag == AuctionMailTypeLikeCpp::Sold as i32
                || tag == AuctionMailTypeLikeCpp::Invoice as i32
    ) || (mail.money > 0 && mail.items.is_empty())
}

fn clamp_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

pub(crate) fn build_pending_sales_result_like_cpp(
    player: &Player,
    now: i64,
) -> AuctionListPendingSalesResult {
    let mut total_num_records: u32 = 0;
    let mut mails = Vec::new();
    for mail in player.mails_like_cpp() {
        if !is_pending_auction_sale_mail_like_cpp(mail, now) {
            continue;
        }
        total_num_records = total_num_records.saturating_add(1);
        if mails.len() >= MAIL_LIST_MAX_DISPLAY_LIKE_CPP {
            continue;
        }
        let attachments = mail
            .items
            .iter()
            .enumerate()
            .map(|(pos, rec)| {
                if let Some(item) = player.mail_item_like_cpp(rec.item_guid) {
                    let (inst, enchants, gems) =
                        super::auction_ops::item_wire_parts_like_cpp(item, rec.item_entry);
                    let data = item.data();
                    MailAttachedItem {
                        position: pos as u8,
                        attach_id: item.object().guid().counter() as u64,
                        item: inst,
                        count: item.count() as i32,
                        charges: data.spell_charges[0],
                        max_durability: data.max_durability,
                        durability: data.durability as i32,
                        unlocked: !item.is_locked(),
                        enchants,
                        gems,
                    }
                } else {
                    MailAttachedItem {
                        position: pos as u8,
                        attach_id: rec.item_guid,
                        item: ItemInstance {
                            item_id: rec.item_entry as i32,
                            ..Default::default()
                        },
                        count: 1,
                        unlocked: true,
                        ..Default::default()
                    }
                }
            })
            .collect();
        let days_left =
            (mail.deliver_time as i64 - now).max(0) as f32 / (MAIL_DAY_SECS_LIKE_CPP as f32);
        mails.push(MailListEntry {
            mail_id: mail.mail_id,
            sender_type: mail.message_type,
            sender_character: ObjectGuid::EMPTY,
            alt_sender_id: mail.sender as u32,
            cod: mail.cod,
            stationery_id: mail.stationery_id,
            sent_money: mail.money,
            flags: mail.checked_flags as i32,
            days_left,
            mail_template_id: mail.template_id.unwrap_or(0) as i32,
            subject: clamp_utf8_bytes(&mail.subject, 255),
            body: clamp_utf8_bytes(&mail.body, 8191),
            attachments,
        });
    }
    AuctionListPendingSalesResult {
        mails,
        total_num_records,
    }
}
