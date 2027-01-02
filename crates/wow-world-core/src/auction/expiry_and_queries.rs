// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Auction expiry, query/list builders, and auction mail formatting helpers.

use super::*;

impl AuctionHouseMgrLikeCpp {
    /// Expire all due auctions (`end_time <= now`) across all 4 houses
    /// (`AuctionHouseMgr::Update`), settling won/sold or expired mails.
    pub async fn expire_due_auctions_like_cpp(&self, now: i64) -> Vec<AuctionExpireOutcomeLikeCpp> {
        let due: Vec<(u32, u32)> = {
            let Ok(guard) = self.state.lock() else {
                return Vec::new();
            };
            let mut out = Vec::new();
            for (&house_id, auctions) in &guard.houses {
                for (&auction_id, posting) in auctions {
                    if posting.end_time <= now
                        && !guard.in_flight.contains(&auction_id)
                        && !guard.quarantined.contains(&auction_id)
                    {
                        out.push((house_id, auction_id));
                    }
                }
            }
            out
        };

        let mut settled = Vec::new();
        for (house_id, auction_id) in due {
            let Ok(_in_flight) = self.try_acquire_in_flight(auction_id) else {
                continue;
            };
            let Some(auction) = self.get_auction_like_cpp(house_id, auction_id) else {
                continue;
            };
            if auction.end_time > now {
                continue;
            }

            let had_bidder = !auction.bidder.is_empty() && auction.bid_amount > 0;
            let mut mails = Vec::new();
            let mut notifications = Vec::new();

            let Ok(item_mail_id) = self.allocate_mail_id().await else {
                continue;
            };

            let (item_mail_row, sold_mail_row, new_item_owner_guid) = if had_bidder {
                let Ok(sold_mail_id) = self.allocate_mail_id().await else {
                    continue;
                };
                let cut = calculate_auction_house_cut_like_cpp(house_id, auction.bid_amount);
                let profit = auction
                    .bid_amount
                    .saturating_add(auction.deposit)
                    .saturating_sub(cut);

                let mut won_item = auction.item.clone();
                won_item.set_owner_guid(auction.bidder);
                won_item.set_contained_in(auction.bidder);

                let (won_row, won_delivery) = build_auction_mail_pair_like_cpp(
                    item_mail_id,
                    house_id,
                    auction.bidder,
                    build_item_auction_mail_subject_like_cpp(AuctionMailTypeLikeCpp::Won, &auction),
                    build_auction_won_mail_body_like_cpp(
                        auction.owner,
                        auction.bid_amount,
                        auction.buyout_or_unit_price,
                    ),
                    0,
                    vec![won_item],
                    now,
                    0,
                );
                let (sold_row, sold_delivery) = build_auction_mail_pair_like_cpp(
                    sold_mail_id,
                    house_id,
                    auction.owner,
                    build_item_auction_mail_subject_like_cpp(
                        AuctionMailTypeLikeCpp::Sold,
                        &auction,
                    ),
                    build_auction_sold_mail_body_like_cpp(
                        auction.bidder,
                        auction.bid_amount,
                        auction.buyout_or_unit_price,
                        auction.deposit,
                        cut,
                    ),
                    profit,
                    Vec::new(),
                    now,
                    self.mail_delivery_delay_secs,
                );
                mails.push(won_delivery);
                mails.push(sold_delivery);
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.bidder,
                    bytes: AuctionWonNotification {
                        info: AuctionBidderNotification {
                            auction_house_id: house_id as i32,
                            auction_id: auction.id as i32,
                            bidder: auction.bidder,
                            item: item_instance_from_item(&auction.item),
                        },
                    }
                    .to_bytes(),
                });
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.owner,
                    bytes: AuctionClosedNotification {
                        info: AuctionOwnerNotification {
                            auction_id: auction.id as i32,
                            bid_amount: auction.bid_amount,
                            item: item_instance_from_item(&auction.item),
                        },
                        proceeds_mail_delay: self.mail_delivery_delay_secs as f32,
                        sold: true,
                    }
                    .to_bytes(),
                });
                (
                    won_row,
                    Some(sold_row),
                    Some(auction.bidder.counter() as u64),
                )
            } else {
                let mut expired_item = auction.item.clone();
                expired_item.set_owner_guid(auction.owner);
                expired_item.set_contained_in(auction.owner);
                let (exp_row, exp_delivery) = build_auction_mail_pair_like_cpp(
                    item_mail_id,
                    house_id,
                    auction.owner,
                    build_item_auction_mail_subject_like_cpp(
                        AuctionMailTypeLikeCpp::Expired,
                        &auction,
                    ),
                    String::new(),
                    0,
                    vec![expired_item],
                    now,
                    0,
                );
                mails.push(exp_delivery);
                notifications.push(AuctionDirectPacketLikeCpp {
                    receiver_guid: auction.owner,
                    bytes: AuctionClosedNotification {
                        info: AuctionOwnerNotification {
                            auction_id: auction.id as i32,
                            bid_amount: 0,
                            item: item_instance_from_item(&auction.item),
                        },
                        proceeds_mail_delay: 0.0,
                        sold: false,
                    }
                    .to_bytes(),
                });
                (exp_row, None, None)
            };

            if let Some(ref port) = self.persistence {
                let req = AuctionExpirePersistenceRequestLikeCpp {
                    auction_id,
                    item_guid: auction.item.object().guid().counter() as u64,
                    new_item_owner_guid,
                    item_mail: item_mail_row,
                    sold_mail: sold_mail_row,
                };
                match port.persist_auction_expire_like_cpp(req).await {
                    AuctionPersistenceOutcomeLikeCpp::Committed => {}
                    AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack { .. } => {
                        continue;
                    }
                    AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { .. } => {
                        self.quarantine_auction_like_cpp(auction_id);
                        continue;
                    }
                }
            }

            if let Ok(mut guard) = self.state.lock() {
                if let Some(h) = guard.houses.get_mut(&house_id) {
                    h.remove(&auction_id);
                }
                guard.replication_counter = guard.replication_counter.wrapping_add(1);
            }

            settled.push(AuctionExpireOutcomeLikeCpp {
                auction_id,
                had_bidder,
                mails,
                notifications,
            });
        }
        settled
    }

    /// Build `AuctionItem` list for `CMSG_AUCTION_LIST_OWNER_ITEMS`.
    #[must_use]
    pub fn build_owner_items_like_cpp(
        &self,
        house_id: u32,
        owner: ObjectGuid,
        now: i64,
    ) -> Vec<AuctionItem> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| p.owner == owner)
                    .map(|p| posting_to_auction_item(p, now, false))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Build `AuctionItem` list for `CMSG_AUCTION_LIST_BIDDER_ITEMS`.
    #[must_use]
    pub fn build_bidder_items_like_cpp(
        &self,
        house_id: u32,
        bidder: ObjectGuid,
        now: i64,
    ) -> Vec<AuctionItem> {
        let Ok(guard) = self.state.lock() else {
            return Vec::new();
        };
        guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| p.bidder == bidder || p.bidder_history.contains(&bidder))
                    .map(|p| posting_to_auction_item(p, now, false))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Build `AuctionReplicateResponse` for `CMSG_AUCTION_REPLICATE_ITEMS`.
    #[must_use]
    pub fn build_replicate_response_like_cpp(
        &self,
        house_id: u32,
        now: i64,
        max_count: u32,
    ) -> AuctionReplicateResponse {
        let Ok(guard) = self.state.lock() else {
            return AuctionReplicateResponse::default();
        };
        let limit = if max_count == 0 {
            500
        } else {
            max_count as usize
        };
        let items: Vec<AuctionItem> = guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| !guard.quarantined.contains(&p.id))
                    .take(limit)
                    .map(|p| posting_to_auction_item(p, now, true))
                    .collect()
            })
            .unwrap_or_default();
        AuctionReplicateResponse {
            result: 0,
            desired_delay: 300,
            change_number_global: guard.replication_counter,
            change_number_cursor: guard.replication_counter,
            change_number_tombstone: 0,
            items,
        }
    }

    /// Build `AuctionListItemsResult` for all listings in one house.
    #[must_use]
    pub fn build_list_items_result_like_cpp(
        &self,
        house_id: u32,
        now: i64,
    ) -> AuctionListItemsResult {
        let Ok(guard) = self.state.lock() else {
            return AuctionListItemsResult::default();
        };
        let items: Vec<AuctionItem> = guard
            .houses
            .get(&house_id)
            .map(|h| {
                h.values()
                    .filter(|p| !guard.quarantined.contains(&p.id))
                    .take(50)
                    .map(|p| posting_to_auction_item(p, now, true))
                    .collect()
            })
            .unwrap_or_default();
        let total_count = guard.houses.get(&house_id).map_or(0, |h| {
            h.values()
                .filter(|p| !guard.quarantined.contains(&p.id))
                .count() as u32
        });
        AuctionListItemsResult {
            total_count,
            desired_delay: 150,
            has_more_results: total_count as usize > items.len(),
            items,
            ..Default::default()
        }
    }
}

/// C++ `AuctionHouseMgr::BuildItemAuctionMailSubject` (`AuctionHouseMgr.cpp:447-475`).
#[must_use]
pub fn build_item_auction_mail_subject_like_cpp(
    mail_type: AuctionMailTypeLikeCpp,
    auction: &AuctionPostingLikeCpp,
) -> String {
    format!(
        "{}:0:{}:{}:{}:0:0:0:0:0:{}",
        auction.item.object().entry(),
        mail_type as i32,
        auction.id,
        auction.item.count(),
        auction.item.data().context as u32
    )
}

/// C++ `AuctionHouseMgr::BuildAuctionWonMailBody` (`AuctionHouseMgr.cpp:477-480`).
#[must_use]
pub fn build_auction_won_mail_body_like_cpp(
    owner_guid: ObjectGuid,
    bid: u64,
    buyout: u64,
) -> String {
    format!("{}:{}:{}:0", owner_guid.counter(), bid, buyout)
}

/// C++ `AuctionHouseMgr::BuildAuctionSoldMailBody` (`AuctionHouseMgr.cpp:482-485`).
#[must_use]
pub fn build_auction_sold_mail_body_like_cpp(
    bidder_guid: ObjectGuid,
    bid: u64,
    buyout: u64,
    deposit: u64,
    consignment: u64,
) -> String {
    format!(
        "{}:{}:{}:{}:{}:0",
        bidder_guid.counter(),
        bid,
        buyout,
        deposit,
        consignment
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_auction_mail_pair_like_cpp(
    mail_id: u64,
    house_id: u32,
    receiver_guid: ObjectGuid,
    subject: String,
    body: String,
    money: u64,
    items: Vec<Item>,
    now: i64,
    deliver_delay_secs: u64,
) -> (MailInsertRowLikeCpp, AuctionMailDeliveryLikeCpp) {
    let deliver_time = now.saturating_add(deliver_delay_secs as i64);
    let expire_time = deliver_time.saturating_add(MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP as i64);
    let checked = mail_check_mask::MAIL_CHECK_MASK_COPIED
        | if body.is_empty() {
            0
        } else {
            mail_check_mask::MAIL_CHECK_MASK_HAS_BODY
        };
    let receiver_low = receiver_guid.counter() as u64;
    let row = MailInsertRowLikeCpp {
        mail_id,
        message_type: mail_message_type::MAIL_AUCTION,
        stationery: mail_stationery::MAIL_STATIONERY_AUCTION as i8,
        mail_template_id: 0,
        sender: u64::from(house_id),
        receiver: receiver_low,
        subject: subject.clone(),
        body: body.clone(),
        has_items: !items.is_empty(),
        expire_time,
        deliver_time,
        money,
        cod: 0,
        checked: checked as u8,
    };
    let item_records = items
        .iter()
        .map(|it| PlayerMailItemRecord {
            item_guid: it.object().guid().counter() as u64,
            item_entry: it.object().entry(),
        })
        .collect();
    let record = PlayerMailRecord {
        mail_id,
        message_type: mail_message_type::MAIL_AUCTION,
        sender: u64::from(house_id),
        receiver: receiver_low,
        template_id: None,
        deliver_time: deliver_time.max(0) as u64,
        expire_time: expire_time.max(0) as u64,
        checked_flags: checked,
        stationery_id: mail_stationery::MAIL_STATIONERY_AUCTION,
        subject,
        body,
        money,
        cod: 0,
        items: item_records,
        state: mail_state::MAIL_STATE_UNCHANGED,
    };
    (
        row,
        AuctionMailDeliveryLikeCpp {
            receiver_guid,
            record,
            items,
            notify_delay_secs: deliver_delay_secs as f32,
        },
    )
}

pub(super) fn item_instance_from_item(item: &Item) -> ItemInstance {
    let data = item.data();
    ItemInstance {
        item_id: item.object().entry() as i32,
        random_properties_seed: data.property_seed,
        random_properties_id: data.random_properties_id,
        item_bonus: None,
        modifications: wow_packet::packets::item::ItemModList::default(),
    }
}

pub(super) fn posting_to_auction_item(
    posting: &AuctionPostingLikeCpp,
    now: i64,
    censor_server_side: bool,
) -> AuctionItem {
    let data = posting.item.data();
    let enchantments = data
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
    let duration_left = (posting.end_time - now).max(0) as i32;
    let has_bid = !posting.bidder.is_empty() && posting.bid_amount > 0;
    AuctionItem {
        item: Some(item_instance_from_item(&posting.item)),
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
        duration_left,
        delete_reason: 0,
        censor_server_side_info: censor_server_side,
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
            item_level: 0,
            battle_pet_species_id: None,
            suffix_item_name_description_id: None,
        }),
        creator: (!data.creator.is_empty()).then_some(data.creator),
    }
}

#[cfg(test)]
mod quarantine_tests {
    use super::*;
    use std::sync::atomic::AtomicU8;
    use wow_persistence::{LoadedAuctionRowLikeCpp, PersistenceFutureLikeCpp};

    const OUTCOME_COMMIT: u8 = 0;
    const OUTCOME_ROLLBACK: u8 = 1;
    const OUTCOME_UNKNOWN: u8 = 2;

    struct ScriptedAuctionPort {
        next_auction: AtomicU32,
        next_mail: AtomicU64,
        mode: AtomicU8,
        bid_calls: AtomicU32,
        buyout_calls: AtomicU32,
        cancel_calls: AtomicU32,
        expire_calls: AtomicU32,
    }

    impl ScriptedAuctionPort {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                next_auction: AtomicU32::new(100),
                next_mail: AtomicU64::new(500),
                mode: AtomicU8::new(OUTCOME_COMMIT),
                bid_calls: AtomicU32::new(0),
                buyout_calls: AtomicU32::new(0),
                cancel_calls: AtomicU32::new(0),
                expire_calls: AtomicU32::new(0),
            })
        }

        fn outcome(&self) -> AuctionPersistenceOutcomeLikeCpp {
            match self.mode.load(Ordering::SeqCst) {
                OUTCOME_ROLLBACK => AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: "injected rollback".into(),
                },
                OUTCOME_UNKNOWN => AuctionPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: "injected unknown commit".into(),
                },
                _ => AuctionPersistenceOutcomeLikeCpp::Committed,
            }
        }
    }

    impl AuctionHousePersistencePortLikeCpp for ScriptedAuctionPort {
        fn next_auction_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u32, String>> {
            let id = self.next_auction.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(id) })
        }
        fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
            let id = self.next_mail.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move { Ok(id) })
        }
        fn load_auctions_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, Result<Vec<LoadedAuctionRowLikeCpp>, String>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn persist_auction_sell_like_cpp(
            &self,
            _: AuctionSellPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
            let outcome = self.outcome();
            Box::pin(async move { outcome })
        }
        fn persist_auction_bid_like_cpp(
            &self,
            _: AuctionBidPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
            self.bid_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.outcome();
            Box::pin(async move { outcome })
        }
        fn persist_auction_buyout_like_cpp(
            &self,
            _: AuctionBuyoutPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
            self.buyout_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.outcome();
            Box::pin(async move { outcome })
        }
        fn persist_auction_cancel_like_cpp(
            &self,
            _: AuctionCancelPersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
            self.cancel_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.outcome();
            Box::pin(async move { outcome })
        }
        fn persist_auction_expire_like_cpp(
            &self,
            _: AuctionExpirePersistenceRequestLikeCpp,
        ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
            self.expire_calls.fetch_add(1, Ordering::SeqCst);
            let outcome = self.outcome();
            Box::pin(async move { outcome })
        }
    }

    fn make_item(low: i64, owner: ObjectGuid) -> Item {
        let mut item = Item::new(0);
        item.initialize_created_state(ItemCreateInfo {
            guid: ObjectGuid::create_item(1, low),
            item_id: 2589,
            context: ItemContext::None,
            owner: Some(owner),
            max_durability: 0,
            expiration: 0,
            spell_charges: [0; 5],
        });
        item.set_count(1);
        item
    }

    #[tokio::test]
    async fn commit_outcome_unknown_quarantines_auction_against_buyout_bid_cancel_and_expiry() {
        let port = ScriptedAuctionPort::new();
        let mgr = AuctionHouseMgrLikeCpp::new(Some(
            port.clone() as Arc<dyn AuctionHousePersistencePortLikeCpp>
        ));
        let seller = ObjectGuid::create_player(1, 10);
        let buyer = ObjectGuid::create_player(1, 20);
        let (auction_id, _) = mgr
            .sell_item_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                seller,
                1,
                10_000,
                make_item(9001, seller),
                500,
                2_000,
                100,
                12 * 60,
            )
            .await
            .unwrap();

        // Buyout hits CommitOutcomeUnknown -> auction is permanently quarantined.
        port.mode.store(OUTCOME_UNKNOWN, Ordering::SeqCst);
        let err = mgr
            .place_bid_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                auction_id,
                buyer,
                2,
                10_000,
                2_000,
            )
            .await
            .unwrap_err();
        assert_eq!(err, AuctionResultLikeCpp::DatabaseError);
        assert!(mgr.is_auction_quarantined_like_cpp(auction_id));
        assert_eq!(port.buyout_calls.load(Ordering::SeqCst), 1);

        // Even after DB recovers, subsequent buyout, bid, cancel, and expiry are rejected without DB calls.
        port.mode.store(OUTCOME_COMMIT, Ordering::SeqCst);
        assert_eq!(
            mgr.place_bid_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                auction_id,
                buyer,
                2,
                10_000,
                2_000,
            )
            .await
            .unwrap_err(),
            AuctionResultLikeCpp::DatabaseError
        );
        assert_eq!(
            mgr.place_bid_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                auction_id,
                buyer,
                2,
                10_000,
                500,
            )
            .await
            .unwrap_err(),
            AuctionResultLikeCpp::DatabaseError
        );
        assert_eq!(
            mgr.cancel_auction_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                auction_id,
                seller,
                10_000,
            )
            .await
            .unwrap_err(),
            AuctionResultLikeCpp::DatabaseError
        );
        let expired = mgr.expire_due_auctions_like_cpp(i64::MAX).await;
        assert!(expired.is_empty());
        assert_eq!(port.buyout_calls.load(Ordering::SeqCst), 1);
        assert_eq!(port.bid_calls.load(Ordering::SeqCst), 0);
        assert_eq!(port.cancel_calls.load(Ordering::SeqCst), 0);
        assert_eq!(port.expire_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn commit_outcome_unknown_on_bid_cancel_expiry_quarantines_while_rollback_allows_retry() {
        let port = ScriptedAuctionPort::new();
        let mgr = AuctionHouseMgrLikeCpp::new(Some(
            port.clone() as Arc<dyn AuctionHousePersistencePortLikeCpp>
        ));
        let seller = ObjectGuid::create_player(1, 30);
        let buyer = ObjectGuid::create_player(1, 40);
        let (a_bid, _) = mgr
            .sell_item_like_cpp(
                2,
                seller,
                1,
                10_000,
                make_item(9101, seller),
                500,
                2_000,
                100,
                1,
            )
            .await
            .unwrap();
        let (a_cancel, _) = mgr
            .sell_item_like_cpp(
                2,
                seller,
                1,
                10_000,
                make_item(9102, seller),
                500,
                2_000,
                100,
                1,
            )
            .await
            .unwrap();
        let (a_expire, _) = mgr
            .sell_item_like_cpp(
                2,
                seller,
                1,
                10_000,
                make_item(9103, seller),
                500,
                2_000,
                100,
                1,
            )
            .await
            .unwrap();

        // Definite rollback on bid must NOT quarantine.
        port.mode.store(OUTCOME_ROLLBACK, Ordering::SeqCst);
        assert_eq!(
            mgr.place_bid_like_cpp(2, a_bid, buyer, 2, 10_000, 500)
                .await
                .unwrap_err(),
            AuctionResultLikeCpp::DatabaseError
        );
        assert!(!mgr.is_auction_quarantined_like_cpp(a_bid));

        // CommitOutcomeUnknown on bid, cancel, and expire must each quarantine.
        port.mode.store(OUTCOME_UNKNOWN, Ordering::SeqCst);
        assert!(
            mgr.place_bid_like_cpp(2, a_bid, buyer, 2, 10_000, 500)
                .await
                .is_err()
        );
        assert!(mgr.is_auction_quarantined_like_cpp(a_bid));
        assert!(
            mgr.cancel_auction_like_cpp(2, a_cancel, seller, 10_000)
                .await
                .is_err()
        );
        assert!(mgr.is_auction_quarantined_like_cpp(a_cancel));
        let expired = mgr.expire_due_auctions_like_cpp(i64::MAX).await;
        assert!(expired.is_empty());
        assert!(mgr.is_auction_quarantined_like_cpp(a_expire));
        assert_eq!(port.expire_calls.load(Ordering::SeqCst), 1);

        // Next expiry pass skips all 3 quarantined auctions completely.
        port.mode.store(OUTCOME_COMMIT, Ordering::SeqCst);
        assert!(mgr.expire_due_auctions_like_cpp(i64::MAX).await.is_empty());
        assert_eq!(port.expire_calls.load(Ordering::SeqCst), 1);
    }
}
