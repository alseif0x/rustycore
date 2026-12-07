// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end Auction House lifecycle, concurrency, rollback, expiry, and
//! `#37` Mail settlement tests (#39).

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::Notify;
use wow_constants::auction::{
    AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP,
    AUCTION_SHORT_TIME_MINUTES_LIKE_CPP, AuctionCommandLikeCpp, AuctionResultLikeCpp,
    calculate_auction_house_cut_like_cpp, calculate_item_auction_deposit_like_cpp,
};
use wow_constants::mail::mail_message_type;
use wow_constants::{
    InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemContext, NPCFlags1,
    ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{GameTime, ObjectGuid, Position};
use wow_data::item::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_entities::{
    Creature, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START, Item, ItemCreateInfo,
    MapObjectRecord, Player,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    AuctionItemForSale, AuctionPlaceBid, AuctionRemoveItem, AuctionReplicateItems, AuctionSellItem,
};
use wow_persistence::{
    AuctionBidPersistenceRequestLikeCpp, AuctionBuyoutPersistenceRequestLikeCpp,
    AuctionCancelPersistenceRequestLikeCpp, AuctionExpirePersistenceRequestLikeCpp,
    AuctionHousePersistencePortLikeCpp, AuctionPersistenceOutcomeLikeCpp,
    AuctionSellPersistenceRequestLikeCpp, LoadedAuctionRowLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world_core::auction::AuctionHouseMgrLikeCpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::state::SessionFixtures;
use wow_world_core::session::{HubMut, SessionCatalogs, SessionCore, SessionWorldConfig};
use wow_world_inventory::{AuctionHandlerCxLikeCpp, InventoryState};

struct FakeAuctionPort {
    next_auction_id: AtomicU32,
    next_mail_id: AtomicU64,
    fail_commits: AtomicBool,
    buyout_gate_entered: Option<Arc<Notify>>,
    buyout_gate_release: Option<Arc<Notify>>,
    loaded_rows: Mutex<Vec<LoadedAuctionRowLikeCpp>>,
    sells: Mutex<Vec<AuctionSellPersistenceRequestLikeCpp>>,
    bids: Mutex<Vec<AuctionBidPersistenceRequestLikeCpp>>,
    buyouts: Mutex<Vec<AuctionBuyoutPersistenceRequestLikeCpp>>,
    cancels: Mutex<Vec<AuctionCancelPersistenceRequestLikeCpp>>,
    expires: Mutex<Vec<AuctionExpirePersistenceRequestLikeCpp>>,
}

impl FakeAuctionPort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            next_auction_id: AtomicU32::new(10),
            next_mail_id: AtomicU64::new(500),
            fail_commits: AtomicBool::new(false),
            buyout_gate_entered: None,
            buyout_gate_release: None,
            loaded_rows: Mutex::new(Vec::new()),
            sells: Mutex::new(Vec::new()),
            bids: Mutex::new(Vec::new()),
            buyouts: Mutex::new(Vec::new()),
            cancels: Mutex::new(Vec::new()),
            expires: Mutex::new(Vec::new()),
        })
    }

    fn with_buyout_gate(entered: Arc<Notify>, release: Arc<Notify>) -> Arc<Self> {
        Arc::new(Self {
            next_auction_id: AtomicU32::new(10),
            next_mail_id: AtomicU64::new(500),
            fail_commits: AtomicBool::new(false),
            buyout_gate_entered: Some(entered),
            buyout_gate_release: Some(release),
            loaded_rows: Mutex::new(Vec::new()),
            sells: Mutex::new(Vec::new()),
            bids: Mutex::new(Vec::new()),
            buyouts: Mutex::new(Vec::new()),
            cancels: Mutex::new(Vec::new()),
            expires: Mutex::new(Vec::new()),
        })
    }

    fn outcome(&self) -> AuctionPersistenceOutcomeLikeCpp {
        if self.fail_commits.load(Ordering::SeqCst) {
            AuctionPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: "injected auction rollback".into(),
            }
        } else {
            AuctionPersistenceOutcomeLikeCpp::Committed
        }
    }
}

impl AuctionHousePersistencePortLikeCpp for FakeAuctionPort {
    fn next_auction_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u32, String>> {
        let id = self.next_auction_id.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(id) })
    }

    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        let id = self.next_mail_id.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(id) })
    }

    fn load_auctions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<LoadedAuctionRowLikeCpp>, String>> {
        let rows = self.loaded_rows.lock().unwrap().clone();
        Box::pin(async move { Ok(rows) })
    }

    fn persist_auction_sell_like_cpp(
        &self,
        request: AuctionSellPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        self.sells.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_auction_bid_like_cpp(
        &self,
        request: AuctionBidPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        self.bids.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_auction_buyout_like_cpp(
        &self,
        request: AuctionBuyoutPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        let entered = self.buyout_gate_entered.clone();
        let release = self.buyout_gate_release.clone();
        self.buyouts.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move {
            if let Some(entered) = entered {
                entered.notify_one();
            }
            if let Some(release) = release {
                release.notified().await;
            }
            outcome
        })
    }

    fn persist_auction_cancel_like_cpp(
        &self,
        request: AuctionCancelPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        self.cancels.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_auction_expire_like_cpp(
        &self,
        request: AuctionExpirePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, AuctionPersistenceOutcomeLikeCpp> {
        self.expires.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }
}

struct AuctionActorHarness {
    guid: ObjectGuid,
    core: SessionCore,
    catalogs: SessionCatalogs,
    config: SessionWorldConfig,
    fixtures: SessionFixtures,
    inventory: InventoryState,
    send_rx: flume::Receiver<Vec<u8>>,
}

impl AuctionActorHarness {
    fn cx(&mut self) -> AuctionHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &mut self.fixtures,
        };
        AuctionHandlerCxLikeCpp::new(&mut self.inventory, hub)
    }

    fn drain_packets(&self) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            let op = WorldPacket::from_bytes(&bytes).server_opcode();
            out.push((op, bytes));
        }
        out
    }

    fn find_auction_command_result(&self) -> Option<(i32, i32, i32, i32)> {
        for (op, bytes) in self.drain_packets() {
            if op == Some(ServerOpcodes::AuctionCommandResult) {
                let mut r = WorldPacket::from_bytes(&bytes[2..]);
                return Some((
                    r.read_int32().unwrap(),
                    r.read_int32().unwrap(),
                    r.read_int32().unwrap(),
                    r.read_int32().unwrap(),
                ));
            }
        }
        None
    }
}

fn make_item_stores() -> (Arc<ItemStore>, Arc<ItemStatsStore>) {
    let mut records = Vec::new();
    let mut sparse = Vec::new();
    for (id, stackable, sell_price) in [(2589u32, 20i32, 1_000u32), (6948u32, 1i32, 0u32)] {
        records.push(ItemRecord {
            id,
            class_id: ItemClass::Miscellaneous as u8,
            subclass_id: 0,
            material: 0,
            inventory_type: InventoryType::NonEquip as i8,
            sheathe_type: 0,
            random_select: 0,
            random_suffix_group_id: 0,
            scaling_stat_distribution_id: 0,
            scaling_stat_value: 0,
        });
        sparse.push((
            id,
            ItemSparseTemplateEntry {
                flags: [0; 4],
                bag_family: 0,
                start_quest_id: 0,
                stackable,
                max_count: 0,
                lock_id: 0,
                required_reputation_rank: 0,
                sell_price,
                buy_price: 0,
                vendor_stack_count: 1,
                price_variance: 0.0,
                price_random_value: 0.0,
                max_durability: 0,
                other_faction_item_id: 0,
                content_tuning_id: 0,
                player_level_to_item_level_curve_id: 0,
                limit_category: 0,
                instance_bound: 0,
                zone_bound: [0, 0],
                required_reputation_faction: 0,
                allowable_class: -1,
                required_expansion: 0,
                bonding: 0,
                container_slots: 0,
                inventory_type: InventoryType::NonEquip as i8,
            },
        ));
    }
    (
        Arc::new(ItemStore::from_records(records)),
        Arc::new(ItemStatsStore::from_sparse_templates(sparse)),
    )
}

fn make_faction_templates() -> Arc<FactionTemplateStore> {
    Arc::new(FactionTemplateStore::from_entries([
        // Alliance player & Stormwind auctioneer (faction_template 12 -> Alliance group 2)
        FactionTemplateEntry {
            id: 12,
            faction: 72,
            flags: 0,
            faction_group: 2, // ALLIANCE
            friend_group: 2,
            enemy_group: 4,
            enemies: [0; 8],
            friend: [0; 8],
        },
        // Goblin auctioneer (faction_template 120 -> Booty Bay neutral)
        FactionTemplateEntry {
            id: 120,
            faction: 21,
            flags: 0,
            faction_group: 0,
            friend_group: 0,
            enemy_group: 0,
            enemies: [0; 8],
            friend: [0; 8],
        },
    ]))
}

fn make_item(guid: ObjectGuid, entry: u32, owner: ObjectGuid, count: u32, soulbound: bool) -> Item {
    let mut item = Item::new(GameTime::now().as_secs() as i64);
    item.initialize_created_state(ItemCreateInfo {
        guid,
        item_id: entry,
        context: ItemContext::None,
        owner: Some(owner),
        max_durability: 0,
        expiration: 0,
        spell_charges: [0; 5],
    });
    item.set_count(count);
    if soulbound {
        item.set_bonding(ItemBondingType::OnAcquire);
        item.set_binding(true);
    }
    item
}

struct AuctionWorldFixture {
    manager: Arc<Mutex<MapManager>>,
    registry: Arc<PlayerRegistry>,
    auction_house: Arc<AuctionHouseMgrLikeCpp>,
    port: Arc<FakeAuctionPort>,
    alliance_auctioneer: ObjectGuid,
    goblin_auctioneer: ObjectGuid,
    item_store: Arc<ItemStore>,
    item_stats_store: Arc<ItemStatsStore>,
    faction_templates: Arc<FactionTemplateStore>,
}

impl AuctionWorldFixture {
    fn new_with_port(port: Arc<FakeAuctionPort>) -> Self {
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let registry = Arc::new(PlayerRegistry::new());
        registry.bind_canonical_map_manager(Arc::clone(&manager));

        let auction_house = Arc::new(
            AuctionHouseMgrLikeCpp::new(Some(port.clone() as Arc<dyn AuctionHousePersistencePortLikeCpp>))
                .with_mail_delivery_delay_secs(0),
        );

        let alliance_auctioneer =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 8670, 1);
        let goblin_auctioneer =
            ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 9858, 2);

        {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            for (guid, entry, faction) in [
                (alliance_auctioneer, 8670u32, 12u32),
                (goblin_auctioneer, 9858u32, 120u32),
            ] {
                let mut npc = Creature::new(false);
                npc.unit_mut().world_mut().object_mut().create(guid);
                npc.unit_mut().world_mut().object_mut().set_entry(entry);
                npc.unit_mut().world_mut().set_map(0, 0).unwrap();
                npc.unit_mut()
                    .world_mut()
                    .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
                npc.unit_mut().world_mut().object_mut().add_to_world();
                npc.unit_mut().set_max_health(100);
                npc.unit_mut().set_health(100);
                npc.unit_mut().set_faction(faction);
                npc.unit_mut()
                    .set_npc_flags_like_cpp(NPCFlags1::AUCTIONEER.bits());
                npc.ai_ownership_mut().faction = faction;
                npc.ai_ownership_mut().npc_flags = NPCFlags1::AUCTIONEER.bits();
                map.map_mut()
                    .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
                    .unwrap();
            }
        }

        let (item_store, item_stats_store) = make_item_stores();
        Self {
            manager,
            registry,
            auction_house,
            port,
            alliance_auctioneer,
            goblin_auctioneer,
            item_store,
            item_stats_store,
            faction_templates: make_faction_templates(),
        }
    }

    fn new() -> Self {
        Self::new_with_port(FakeAuctionPort::new())
    }

    fn spawn_player(
        &self,
        guid_low: i64,
        account_id: u32,
        name: &str,
        money: u64,
    ) -> AuctionActorHarness {
        let guid = ObjectGuid::create_player(1, guid_low);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_race(1);
        player.unit_mut().set_faction(12);
        player.unit_mut().set_max_health(100);
        player.unit_mut().set_health(100);
        player.set_inventory_slot_count(16);
        player.set_money(money);

        let handle = {
            let mut mgr = self.manager.lock().unwrap();
            let map = mgr.find_map_mut(0, 0).unwrap();
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(guid).unwrap()
        };

        let (send_tx, send_rx) = flume::bounded(64);
        let (cmd_tx, cmd_rx) = flume::bounded(16);
        let (_pkt_tx, pkt_rx) = flume::bounded(16);
        let conn = wow_session::SessionConnection::new(send_tx.clone(), pkt_rx);
        let mut core = SessionCore::new_for_world_session_like_cpp(
            account_id,
            format!("Acc{account_id}"),
            0,
            2,
            2,
            54261,
            "enUS".into(),
            cmd_tx.clone(),
            cmd_rx,
            conn,
            vec![],
        );
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.canonical_map_manager = Some(Arc::clone(&self.manager));
        core.player_registry = Some(Arc::clone(&self.registry));
        core.directory.auction_house = Some(Arc::clone(&self.auction_house));

        self.registry.register_or_replace(
            guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new(name, account_id, 0, 1, 1, 0, 2),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: Position::new(11.0, 10.0, 0.0, 0.0),
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx: send_tx.clone(),
                realm_send_tx: send_tx,
                command_tx: cmd_tx,
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                    DurableCreatureRuntimeCommandsLikeCpp::default(),
                )),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
                visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
            },
            Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
        );

        let mut catalogs = SessionCatalogs::default();
        catalogs.items.store = Some(Arc::clone(&self.item_store));
        catalogs.items.stats_store = Some(Arc::clone(&self.item_stats_store));
        catalogs.factions.template_store = Some(Arc::clone(&self.faction_templates));

        let mut config = SessionWorldConfig::default();
        // Use per-faction houses (Alliance=2, Goblin=7) so we verify both cut/deposit rates!
        config.allow_two_side_interaction_auction_like_cpp = false;

        AuctionActorHarness {
            guid,
            core,
            catalogs,
            config,
            fixtures: SessionFixtures::default(),
            inventory: InventoryState::new_like_cpp(),
            send_rx,
        }
    }

    fn with_player<R>(&self, guid: ObjectGuid, f: impl FnOnce(&Player) -> R) -> R {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        f(map.map().get_typed_player(guid).unwrap())
    }

    fn with_player_mut<R>(&self, guid: ObjectGuid, f: impl FnOnce(&mut Player) -> R) -> R {
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        f(map.map_mut().get_typed_player_mut(guid).unwrap())
    }
}

#[tokio::test]
async fn sell_list_bid_outbid_raise_buyout_and_mail_settlement_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(101, 10, "Alice", 5_000);
    let mut bob = world.spawn_player(102, 11, "Bob", 10_000);
    let mut charlie = world.spawn_player(103, 12, "Charlie", 10_000);

    let item_guid = ObjectGuid::create_item(1, 9001);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 5, false),
            9001,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    // 1. Alice lists item (sell_price=1000 -> deposit = ceil(floor(1000*0.15)/100)*100 = 200c).
    let expected_deposit = calculate_item_auction_deposit_like_cpp(
        AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        1_000,
        AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
    );
    assert_eq!(expected_deposit, 200);
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.alliance_auctioneer,
            min_bid: 1_000,
            buyout_price: 5_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item_guid,
                use_count: 1,
            }],
        })
        .await;
    let sell_cmd = alice.find_auction_command_result().expect("SellItem result");
    let auction_id = sell_cmd.0;
    assert_eq!(sell_cmd.1, AuctionCommandLikeCpp::SellItem as i32);
    assert_eq!(sell_cmd.2, AuctionResultLikeCpp::Ok as i32);
    assert_eq!(world.with_player(alice.guid, Player::money), 5_000 - expected_deposit);
    assert!(world.with_player(alice.guid, |p| !p.inventory_runtime_like_cpp().item_objects().contains_key(&item_guid)));

    // 2. Owner list & Replicate list return the active listing.
    let mut owner_pkt = WorldPacket::new_empty();
    owner_pkt.write_packed_guid(&world.alliance_auctioneer);
    owner_pkt.reset_read();
    alice.cx().handle_auction_list_owner_items(owner_pkt).await;
    let owner_bytes = alice
        .drain_packets()
        .into_iter()
        .find_map(|(op, b)| (op == Some(ServerOpcodes::AuctionListOwnerItemsResult)).then_some(b))
        .expect("Owner items result");
    let mut or = WorldPacket::from_bytes(&owner_bytes[2..]);
    assert_eq!(or.read_int32().unwrap(), 1);

    bob.cx()
        .handle_auction_replicate_items(AuctionReplicateItems {
            auctioneer: world.alliance_auctioneer,
            change_number_global: 0,
            change_number_cursor: 0,
            change_number_tombstone: 0,
            count: 50,
            tainted_by: None,
        })
        .await;
    assert!(
        bob.drain_packets()
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::AuctionReplicateResponse))
    );

    // 3. Bob bids 1_000 -> debited 1_000, Alice notified of bid.
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 1_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );
    assert_eq!(world.with_player(bob.guid, Player::money), 9_000);
    assert!(
        alice
            .drain_packets()
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::AuctionOwnerBidNotification))
    );

    // 4. Charlie outbids with 2_000 -> Bob receives Outbid notification + 1_000 refund mail!
    charlie
        .cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 2_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        charlie.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );
    assert_eq!(world.with_player(charlie.guid, Player::money), 8_000);
    let bob_pkts = bob.drain_packets();
    assert!(bob_pkts.iter().any(|(op, _)| *op == Some(ServerOpcodes::AuctionOutbidNotification)));
    assert!(bob_pkts.iter().any(|(op, _)| *op == Some(ServerOpcodes::NotifyReceivedMail)));
    world.with_player(bob.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].money, 1_000);
        assert_eq!(p.mails_like_cpp()[0].message_type, mail_message_type::MAIL_AUCTION);
    });

    // 5. Charlie raises his OWN bid to 3_000 -> only pays delta 1_000!
    charlie
        .cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 3_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        charlie.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );
    assert_eq!(world.with_player(charlie.guid, Player::money), 7_000);

    // 6. Bob buys out at 5_000!
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 5_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );
    assert_eq!(world.with_player(bob.guid, Player::money), 4_000);
    assert_eq!(
        world
            .auction_house
            .house_auction_count_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP),
        0
    );

    // Charlie got Outbid refund mail of 3_000!
    world.with_player(charlie.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].money, 3_000);
    });
    // Bob got Won mail (newest -> index 0) with attached item 9001, plus earlier Outbid mail (index 1) of 1_000!
    world.with_player(bob.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 2); // Won + earlier 1000 outbid
        let won = &p.mails_like_cpp()[0];
        let outbid = &p.mails_like_cpp()[1];
        assert_eq!(outbid.money, 1_000);
        assert_eq!(won.items.len(), 1);
        assert_eq!(won.items[0].item_guid, 9001);
        assert_eq!(p.mail_item_like_cpp(9001).unwrap().count(), 5);
    });
    // Alice got Sold mail with 5_000 + 200 deposit - 5% cut (250) = 4_950!
    let expected_cut =
        calculate_auction_house_cut_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, 5_000);
    assert_eq!(expected_cut, 250);
    world.with_player(alice.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].money, 5_000 + expected_deposit - expected_cut);
    });
}

#[tokio::test]
async fn two_buyers_concurrent_buyout_race_prevents_double_buy_like_cpp() {
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let port = FakeAuctionPort::with_buyout_gate(Arc::clone(&entered), Arc::clone(&release));
    let world = AuctionWorldFixture::new_with_port(Arc::clone(&port));

    let seller = ObjectGuid::create_player(1, 201);
    let buyer_a = ObjectGuid::create_player(1, 202);
    let buyer_b = ObjectGuid::create_player(1, 203);
    let item = make_item(ObjectGuid::create_item(1, 9201), 2589, seller, 1, false);

    let (auction_id, _) = world
        .auction_house
        .sell_item_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            seller,
            20,
            5_000,
            item,
            1_000,
            3_000,
            100,
            AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
        )
        .await
        .expect("sell");

    // Buyer A enters buyout commit and pauses at the DB barrier.
    let mgr_a = Arc::clone(&world.auction_house);
    let task_a = tokio::spawn(async move {
        mgr_a
            .place_bid_like_cpp(
                AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
                auction_id,
                buyer_a,
                21,
                10_000,
                3_000,
            )
            .await
    });
    entered.notified().await;

    // While Buyer A is mid-commit, Buyer B attempts to buyout the exact same auction -> AuctionHouseBusy!
    let res_b_mid = world
        .auction_house
        .place_bid_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            auction_id,
            buyer_b,
            22,
            10_000,
            3_000,
        )
        .await;
    assert_eq!(res_b_mid.unwrap_err(), AuctionResultLikeCpp::AuctionHouseBusy);

    // Release Buyer A's commit -> Buyer A wins cleanly!
    release.notify_one();
    let res_a = task_a.await.unwrap().expect("Buyer A wins");
    assert!(res_a.bought_out);
    assert_eq!(res_a.price_paid, 3_000);

    // Buyer B retries after Buyer A commits -> ItemNotFound!
    let res_b_after = world
        .auction_house
        .place_bid_like_cpp(
            AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
            auction_id,
            buyer_b,
            22,
            10_000,
            3_000,
        )
        .await;
    assert_eq!(res_b_after.unwrap_err(), AuctionResultLikeCpp::ItemNotFound);
    assert_eq!(port.buyouts.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn sell_and_buyout_rollback_leave_state_unchanged_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(301, 30, "Alice", 5_000);
    let mut bob = world.spawn_player(302, 31, "Bob", 5_000);
    let item_guid = ObjectGuid::create_item(1, 9301);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 1, false),
            9301,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    // Inject rollback on sell -> Alice keeps money and item!
    world.port.fail_commits.store(true, Ordering::SeqCst);
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.alliance_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item_guid,
                use_count: 1,
            }],
        })
        .await;
    assert_eq!(
        alice.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::DatabaseError as i32
    );
    assert_eq!(world.with_player(alice.guid, Player::money), 5_000);
    assert!(world.with_player(alice.guid, |p| p.inventory_runtime_like_cpp().item_objects().contains_key(&item_guid)));

    // Now allow sell, then inject rollback on buyout -> Bob keeps money and auction stays live!
    world.port.fail_commits.store(false, Ordering::SeqCst);
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.alliance_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item_guid,
                use_count: 1,
            }],
        })
        .await;
    let auction_id = alice.find_auction_command_result().unwrap().0;

    world.port.fail_commits.store(true, Ordering::SeqCst);
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 2_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::DatabaseError as i32
    );
    assert_eq!(world.with_player(bob.guid, Player::money), 5_000);
    assert_eq!(
        world
            .auction_house
            .house_auction_count_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP),
        1
    );
}

#[tokio::test]
async fn cancel_auction_with_bidder_charges_penalty_refunds_bidder_and_returns_item_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(401, 40, "Alice", 5_000);
    let mut bob = world.spawn_player(402, 41, "Bob", 5_000);
    let item_guid = ObjectGuid::create_item(1, 9401);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 2, false),
            9401,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.alliance_auctioneer,
            min_bid: 2_000,
            buyout_price: 5_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item_guid,
                use_count: 1,
            }],
        })
        .await;
    let auction_id = alice.find_auction_command_result().unwrap().0;
    let alice_after_deposit = world.with_player(alice.guid, Player::money);

    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            bid_amount: 2_000,
            tainted_by: None,
        })
        .await;
    let _ = bob.drain_packets();
    let _ = alice.drain_packets();

    // Alice cancels with active bidder (2_000) -> 5% cancel cost = 100c!
    alice
        .cx()
        .handle_auction_remove_item(AuctionRemoveItem {
            auctioneer: world.alliance_auctioneer,
            auction_id,
            tainted_by: None,
        })
        .await;
    let cancel_cmd = alice.find_auction_command_result().unwrap();
    assert_eq!(cancel_cmd.1, AuctionCommandLikeCpp::Cancel as i32);
    assert_eq!(cancel_cmd.2, AuctionResultLikeCpp::Ok as i32);
    assert_eq!(world.with_player(alice.guid, Player::money), alice_after_deposit - 100);

    // Bob got his 2_000 bid refunded via mail; Alice got her item back via mail.
    world.with_player(bob.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].money, 2_000);
    });
    world.with_player(alice.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        assert_eq!(p.mails_like_cpp()[0].items[0].item_guid, 9401);
    });
}

#[tokio::test]
async fn expire_due_auctions_goblin_cut_validation_and_startup_load_like_cpp() {
    let world = AuctionWorldFixture::new();
    let mut alice = world.spawn_player(501, 50, "Alice", 50_000);
    let mut bob = world.spawn_player(502, 51, "Bob", 50_000);

    // 1. Soulbound item rejected on sell
    let bound_guid = ObjectGuid::create_item(1, 9500);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(bound_guid, 6948, alice.guid, 1, true),
            9500,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: bound_guid,
                use_count: 1,
            }],
        })
        .await;
    let bound_cmd = alice.find_auction_command_result().unwrap();
    assert_eq!(bound_cmd.2, AuctionResultLikeCpp::Inventory as i32);
    assert_eq!(bound_cmd.3, InventoryResult::TradeBoundItem as i32);

    // 2. List two auctions on Goblin house (15% cut!): one bid by Bob, one unbid.
    let item1 = ObjectGuid::create_item(1, 9501);
    let item2 = ObjectGuid::create_item(1, 9502);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item1, 2589, alice.guid, 1, false),
            9501,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 1
        ));
        assert!(p.trade_store_item_like_cpp(
            make_item(item2, 2589, alice.guid, 1, false),
            9502,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 2
        ));
    });
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 10_000,
            buyout_price: 20_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item1,
                use_count: 1,
            }],
        })
        .await;
    let a1 = alice.find_auction_command_result().unwrap().0;

    // Own bid rejected -> BidOwn
    alice
        .cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 10_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        alice.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::BidOwn as i32
    );

    // Low bid rejected -> HigherBid
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 5_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::HigherBid as i32
    );

    // Valid bid by Bob on a1
    bob.cx()
        .handle_auction_place_bid(AuctionPlaceBid {
            auctioneer: world.goblin_auctioneer,
            auction_id: a1,
            bid_amount: 10_000,
            tainted_by: None,
        })
        .await;
    assert_eq!(
        bob.find_auction_command_result().unwrap().2,
        AuctionResultLikeCpp::Ok as i32
    );

    // Unbid auction a2
    alice
        .cx()
        .handle_auction_sell_item(AuctionSellItem {
            auctioneer: world.goblin_auctioneer,
            min_bid: 1_000,
            buyout_price: 2_000,
            runtime: AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
            tainted_by: None,
            items: vec![AuctionItemForSale {
                guid: item2,
                use_count: 1,
            }],
        })
        .await;
    let _a2 = alice.find_auction_command_result().unwrap().0;

    // Expire both auctions!
    let future_now = GameTime::now().as_secs() as i64 + 100_000;
    let expired = world.auction_house.expire_due_auctions_like_cpp(future_now).await;
    assert_eq!(expired.len(), 2);
    assert_eq!(
        world
            .auction_house
            .house_auction_count_like_cpp(AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP),
        0
    );

    let goblin_deposit = calculate_item_auction_deposit_like_cpp(
        AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP,
        1_000,
        AUCTION_SHORT_TIME_MINUTES_LIKE_CPP,
    );
    let goblin_cut =
        calculate_auction_house_cut_like_cpp(AUCTION_HOUSE_GOBLIN_ID_LIKE_CPP, 10_000);
    assert_eq!(goblin_cut, 1_500);

    let won_settle = expired.iter().find(|e| e.had_bidder).expect("won settle");
    assert_eq!(won_settle.mails.len(), 2);
    assert_eq!(won_settle.mails[0].receiver_guid, bob.guid);
    assert_eq!(won_settle.mails[1].receiver_guid, alice.guid);
    assert_eq!(
        won_settle.mails[1].record.money,
        10_000 + goblin_deposit - goblin_cut
    );

    let unbid_settle = expired.iter().find(|e| !e.had_bidder).expect("unbid settle");
    assert_eq!(unbid_settle.mails.len(), 1);
    assert_eq!(unbid_settle.mails[0].receiver_guid, alice.guid);
    assert_eq!(unbid_settle.mails[0].items[0].object().guid(), item2);

    // 3. Startup DB hydration loads persisted auctions cleanly!
    world.port.loaded_rows.lock().unwrap().push(LoadedAuctionRowLikeCpp {
        id: 777,
        auction_house_id: AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP,
        owner_guid: 501,
        bidder_guid: 502,
        min_bid: 1_000,
        buyout_or_unit_price: 5_000,
        deposit: 100,
        bid_amount: 1_500,
        start_time: 100,
        end_time: 99_999,
        server_flags: 0,
        item_guid: 9777,
        item_entry: 2589,
        item_count: 3,
        bidder_history: vec![502],
    });
    let hydrated = AuctionHouseMgrLikeCpp::new(Some(
        world.port.clone() as Arc<dyn AuctionHousePersistencePortLikeCpp>
    ));
    assert_eq!(hydrated.load_from_persistence_like_cpp(1).await.unwrap(), 1);
    let loaded = hydrated
        .get_auction_like_cpp(AUCTION_HOUSE_ALLIANCE_ID_LIKE_CPP, 777)
        .expect("hydrated auction 777");
    assert_eq!(loaded.bid_amount, 1_500);
    assert_eq!(loaded.item.count(), 3);
}
