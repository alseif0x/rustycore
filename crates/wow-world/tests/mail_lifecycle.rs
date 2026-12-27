// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end mail lifecycle tests covering all 8 C++ 3.4.3 mail handlers,
//! `MailDraftLikeCpp`, commit-before-apply persistence, online/offline delivery,
//! COD payment mails, return-to-sender, delete guards, readable text item 8383,
//! and opcode registration (#37).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::mail::{
    MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP, MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP,
    MAIL_POSTAGE_COST_COPPER_LIKE_CPP, MAX_MAILBOX_CAPACITY_LIKE_CPP, mail_check_mask,
    mail_message_type, mail_response_result, mail_response_type, mail_state, mail_stationery,
};
use wow_constants::{
    ClientOpcodes, InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemContext,
    ItemFieldFlags, ItemFlags, ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{GameTime, ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_entities::{
    GAMEOBJECT_TYPE_MAILBOX, GameObject, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START, Item,
    ItemCreateInfo, MAX_MONEY_AMOUNT, MapObjectRecord, Player, PlayerMailRecord,
};
use wow_handler::{PacketProcessing, SessionStatus};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_persistence::{
    MailPersistenceOutcomeLikeCpp, MailRecipientLookupLikeCpp, MailReturnPersistenceRequestLikeCpp,
    MailSendPersistenceRequestLikeCpp, MailStateUpdatePersistenceRequestLikeCpp,
    MailTakeItemPersistenceRequestLikeCpp, MailTakeMoneyPersistenceRequestLikeCpp,
    PersistenceFutureLikeCpp, PlayerMailPersistencePortLikeCpp,
};
use wow_world_application::{MailDraftLikeCpp, MailSenderLikeCpp, PlayerHandlerCxLikeCpp};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::state::SessionFixtures;
use wow_world_core::session::{HubMut, SessionCatalogs, SessionCore, SessionWorldConfig};
use wow_world_instances::InstanceState;
use wow_world_inventory::InventoryState;
use wow_world_lifecycle::SessionLifecycleState;
use wow_world_quest::SessionQuestState;
use wow_world_visibility::VisibilityState;

#[derive(Default)]
struct FakeMailPort {
    next_id: AtomicU64,
    fail_commits: AtomicBool,
    offline_recipients: Mutex<HashMap<String, MailRecipientLookupLikeCpp>>,
    sends: Mutex<Vec<MailSendPersistenceRequestLikeCpp>>,
    take_moneys: Mutex<Vec<MailTakeMoneyPersistenceRequestLikeCpp>>,
    take_items: Mutex<Vec<MailTakeItemPersistenceRequestLikeCpp>>,
    returns: Mutex<Vec<MailReturnPersistenceRequestLikeCpp>>,
    state_updates: Mutex<Vec<MailStateUpdatePersistenceRequestLikeCpp>>,
}

impl FakeMailPort {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            next_id: AtomicU64::new(100),
            ..Default::default()
        })
    }

    fn outcome(&self) -> MailPersistenceOutcomeLikeCpp {
        if self.fail_commits.load(Ordering::SeqCst) {
            MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: "injected test rollback".into(),
            }
        } else {
            MailPersistenceOutcomeLikeCpp::Committed
        }
    }
}

impl PlayerMailPersistencePortLikeCpp for FakeMailPort {
    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { Ok(id) })
    }

    fn lookup_recipient_by_name_like_cpp(
        &self,
        normalized_name: String,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<MailRecipientLookupLikeCpp>, String>> {
        let found = self
            .offline_recipients
            .lock()
            .unwrap()
            .get(&normalized_name)
            .cloned();
        Box::pin(async move { Ok(found) })
    }

    fn persist_send_mail_like_cpp(
        &self,
        request: MailSendPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.sends.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_take_money_like_cpp(
        &self,
        request: MailTakeMoneyPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.take_moneys.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_take_item_like_cpp(
        &self,
        request: MailTakeItemPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.take_items.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_return_mail_like_cpp(
        &self,
        request: MailReturnPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.returns.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn persist_update_mail_state_like_cpp(
        &self,
        request: MailStateUpdatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        self.state_updates.lock().unwrap().push(request);
        let outcome = self.outcome();
        Box::pin(async move { outcome })
    }

    fn return_or_delete_old_mails_like_cpp(
        &self,
        _now_unix_secs: i64,
        _online_receiver_guids: Vec<u64>,
        _server_up: bool,
    ) -> PersistenceFutureLikeCpp<'_, Result<wow_persistence::MailExpirySweepSummaryLikeCpp, String>>
    {
        Box::pin(async move { Ok(wow_persistence::MailExpirySweepSummaryLikeCpp::default()) })
    }
}

struct MailActorHarness {
    guid: ObjectGuid,
    core: SessionCore,
    catalogs: SessionCatalogs,
    config: SessionWorldConfig,
    fixtures: SessionFixtures,
    quest_state: SessionQuestState,
    inventory: InventoryState,
    lifecycle: SessionLifecycleState,
    visibility: VisibilityState,
    instances: InstanceState,
    item_guid_gen: ObjectGuidGenerator,
    send_rx: flume::Receiver<Vec<u8>>,
}

impl MailActorHarness {
    fn cx(&mut self) -> PlayerHandlerCxLikeCpp<'_> {
        let hub = HubMut {
            core: &mut self.core,
            catalogs: &self.catalogs,
            config: &self.config,
            fixtures: &mut self.fixtures,
        };
        PlayerHandlerCxLikeCpp::new(
            hub,
            &mut self.quest_state,
            &mut self.inventory,
            &self.lifecycle,
            &mut self.visibility,
            &self.instances,
        )
        .with_item_guid_generator_like_cpp(&self.item_guid_gen)
    }

    fn drain_packets(&self) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
        let mut out = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            let op = WorldPacket::from_bytes(&bytes).server_opcode();
            out.push((op, bytes));
        }
        out
    }

    fn find_mail_command_result(&self) -> Option<(u64, i32, i32, i32, u64, i32)> {
        for (op, bytes) in self.drain_packets() {
            if op == Some(ServerOpcodes::MailCommandResult) {
                let mut r = WorldPacket::from_bytes(&bytes[2..]);
                return Some((
                    r.read_uint64().unwrap(),
                    r.read_int32().unwrap(),
                    r.read_int32().unwrap(),
                    r.read_int32().unwrap(),
                    r.read_uint64().unwrap(),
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
    for (id, stackable, flags) in [
        (6948u32, 1i32, 0u32),
        (2589u32, 20i32, 0u32),
        (MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP, 1i32, 0u32),
        (99001u32, 1i32, ItemFlags::CONJURED.bits() as u32),
    ] {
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
        let tpl = ItemSparseTemplateEntry {
            flags: [flags, 0, 0, 0],
            bag_family: 0,
            start_quest_id: 0,
            stackable,
            max_count: 0,
            lock_id: 0,
            required_reputation_rank: 0,
            sell_price: 0,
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
        };
        sparse.push((id, tpl));
    }
    (
        Arc::new(ItemStore::from_records(records)),
        Arc::new(ItemStatsStore::from_sparse_templates(sparse)),
    )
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

struct MailWorldFixture {
    manager: Arc<Mutex<MapManager>>,
    registry: Arc<PlayerRegistry>,
    mailbox_guid: ObjectGuid,
    port: Arc<FakeMailPort>,
    item_store: Arc<ItemStore>,
    item_stats_store: Arc<ItemStatsStore>,
}

impl MailWorldFixture {
    fn new() -> Self {
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let registry = Arc::new(PlayerRegistry::new());
        registry.bind_canonical_map_manager(Arc::clone(&manager));

        let mailbox_guid =
            ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 144111, 1);
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(mailbox_guid);
        go.world_mut().object_mut().set_entry(144111);
        go.set_go_type(GAMEOBJECT_TYPE_MAILBOX as u8);
        go.world_mut().set_map(0, 0).unwrap();
        go.world_mut().relocate(Position::new(10.0, 10.0, 0.0, 0.0));
        go.world_mut().object_mut().add_to_world();

        {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
                .unwrap();
        }

        let (item_store, item_stats_store) = make_item_stores();
        Self {
            manager,
            registry,
            mailbox_guid,
            port: FakeMailPort::new(),
            item_store,
            item_stats_store,
        }
    }

    fn spawn_player(
        &self,
        guid_low: i64,
        account_id: u32,
        name: &str,
        race: u8,
        money: u64,
    ) -> MailActorHarness {
        let guid = ObjectGuid::create_player(1, guid_low);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_race(race);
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

        self.registry.register_or_replace(
            guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new(name, account_id, 0, race, 1, 0, 2),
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

        let mut lifecycle = SessionLifecycleState::new_like_cpp();
        let mail_port: Arc<dyn PlayerMailPersistencePortLikeCpp> = Arc::clone(&self.port) as _;
        lifecycle.set_player_mail_persistence_port_like_cpp(mail_port);

        MailActorHarness {
            guid,
            core,
            catalogs,
            config: SessionWorldConfig::default(),
            fixtures: SessionFixtures::default(),
            quest_state: SessionQuestState::new(),
            inventory: InventoryState::new_like_cpp(),
            lifecycle,
            visibility: VisibilityState::new_like_cpp(),
            instances: InstanceState::new_like_cpp(),
            item_guid_gen: ObjectGuidGenerator::new(HighGuid::Item, 50_000 + guid_low),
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

fn encode_send_mail(
    mailbox: ObjectGuid,
    target: &str,
    subject: &str,
    body: &str,
    send_money: i64,
    cod: i64,
    attachments: &[ObjectGuid],
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&mailbox);
    pkt.write_int32(mail_stationery::MAIL_STATIONERY_DEFAULT);
    pkt.write_int64(send_money);
    pkt.write_int64(cod);
    pkt.write_bits(target.len() as u32, 9);
    pkt.write_bits(subject.len() as u32, 9);
    pkt.write_bits(body.len() as u32, 11);
    pkt.write_bits(attachments.len() as u32, 5);
    pkt.flush_bits();
    pkt.write_string(target);
    pkt.write_string(subject);
    pkt.write_string(body);
    for (idx, guid) in attachments.iter().enumerate() {
        pkt.write_uint8(idx as u8);
        pkt.write_packed_guid(guid);
    }
    pkt.reset_read();
    pkt
}

#[test]
fn mail_opcodes_registered_in_dispatch_table_like_cpp() {
    let table = wow_world::session::registry::build_dispatch_table();
    let expected = [
        (
            ClientOpcodes::QueryNextMailTime,
            "handle_query_next_mail_time",
        ),
        (ClientOpcodes::SendMail, "handle_send_mail"),
        (ClientOpcodes::MailGetList, "handle_get_mail_list"),
        (ClientOpcodes::MailMarkAsRead, "handle_mail_mark_as_read"),
        (ClientOpcodes::MailDelete, "handle_mail_delete"),
        (
            ClientOpcodes::MailReturnToSender,
            "handle_mail_return_to_sender",
        ),
        (ClientOpcodes::MailTakeItem, "handle_mail_take_item"),
        (ClientOpcodes::MailTakeMoney, "handle_mail_take_money"),
        (
            ClientOpcodes::MailCreateTextItem,
            "handle_mail_create_text_item",
        ),
    ];
    for (opcode, name) in expected {
        let entry = table
            .get(opcode)
            .unwrap_or_else(|| panic!("missing {opcode:?}"));
        assert_eq!(entry.handler_name, name);
        assert_eq!(entry.status, SessionStatus::LoggedIn);
        assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    }
}

#[tokio::test]
async fn send_mail_online_with_item_and_money_commits_and_delivers_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(101, 10, "Alice", 1, 5_000);
    let mut bob = world.spawn_player(102, 10, "Bob", 1, 1_000);

    let item_guid = ObjectGuid::create_item(1, 7001);
    let item = make_item(item_guid, 2589, alice.guid, 5, false);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            item,
            7001,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    let pkt = encode_send_mail(
        world.mailbox_guid,
        "bob",
        "Linen",
        "Enjoy!",
        500,
        0,
        &[item_guid],
    );
    alice.cx().handle_send_mail(pkt).await;

    let cmd = alice.find_mail_command_result().expect("MAIL_SEND result");
    assert_eq!(cmd.1, mail_response_type::MAIL_SEND);
    assert_eq!(cmd.2, mail_response_result::MAIL_OK);
    assert_eq!(
        world.with_player(alice.guid, Player::money),
        5_000 - 500 - MAIL_POSTAGE_COST_COPPER_LIKE_CPP
    );
    assert!(world.with_player(alice.guid, |p| {
        p.inventory_runtime_like_cpp()
            .item_objects()
            .get(&item_guid)
            .is_none()
    }));
    assert_eq!(world.port.sends.lock().unwrap().len(), 1);

    // Bob received SMSG_NOTIFY_RECEIVED_MAIL and has the mail + attached item on his canonical Player.
    let bob_pkts = bob.drain_packets();
    assert!(
        bob_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::NotifyReceivedMail))
    );
    world.with_player(bob.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        let m = &p.mails_like_cpp()[0];
        assert_eq!(m.subject, "Linen");
        assert_eq!(m.body, "Enjoy!");
        assert_eq!(m.money, 500);
        assert_eq!(m.items.len(), 1);
        assert_eq!(m.items[0].item_guid, 7001);
        assert_eq!(p.mail_item_like_cpp(7001).unwrap().count(), 5);
    });

    // Bob opens mailbox -> CMSG_MAIL_GET_LIST returns SMSG_MAIL_LIST_RESULT with 1 mail.
    let mut list_pkt = WorldPacket::new_empty();
    list_pkt.write_packed_guid(&world.mailbox_guid);
    list_pkt.reset_read();
    bob.cx().handle_get_mail_list(list_pkt).await;
    let list_bytes = bob
        .drain_packets()
        .into_iter()
        .find_map(|(op, b)| (op == Some(ServerOpcodes::MailListResult)).then_some(b))
        .expect("SMSG_MAIL_LIST_RESULT");
    let mut r = WorldPacket::from_bytes(&list_bytes[2..]);
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_int32().unwrap(), 1);
}

#[tokio::test]
async fn send_mail_rollback_does_not_mutate_sender_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(201, 20, "Alice", 1, 5_000);
    let bob = world.spawn_player(202, 20, "Bob", 1, 1_000);
    let item_guid = ObjectGuid::create_item(1, 7002);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 2, false),
            7002,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    world.port.fail_commits.store(true, Ordering::SeqCst);
    let pkt = encode_send_mail(
        world.mailbox_guid,
        "Bob",
        "Fail",
        "Body",
        500,
        0,
        &[item_guid],
    );
    alice.cx().handle_send_mail(pkt).await;

    let cmd = alice.find_mail_command_result().expect("MAIL_SEND error");
    assert_eq!(cmd.2, mail_response_result::MAIL_ERR_INTERNAL_ERROR);
    assert_eq!(world.with_player(alice.guid, Player::money), 5_000);
    assert!(world.with_player(alice.guid, |p| {
        p.inventory_runtime_like_cpp()
            .item_objects()
            .contains_key(&item_guid)
    }));
    assert!(world.with_player(bob.guid, |p| p.mails_like_cpp().is_empty()));
}

#[tokio::test]
async fn send_mail_validation_rejects_self_faction_cap_money_and_soulbound_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(301, 30, "Alice", 1, 100); // Human (Alliance)
    let _orc = world.spawn_player(302, 31, "Thrall", 2, 100); // Orc (Horde)
    let full_bob = world.spawn_player(303, 30, "Fullbob", 1, 100);

    // Self-send -> MAIL_ERR_CANNOT_SEND_TO_SELF
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Alice",
            "Self",
            "",
            0,
            0,
            &[],
        ))
        .await;
    assert_eq!(
        alice.find_mail_command_result().unwrap().2,
        mail_response_result::MAIL_ERR_CANNOT_SEND_TO_SELF
    );

    // Cross-faction -> MAIL_ERR_NOT_YOUR_TEAM
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Thrall",
            "Hi",
            "",
            0,
            0,
            &[],
        ))
        .await;
    assert_eq!(
        alice.find_mail_command_result().unwrap().2,
        mail_response_result::MAIL_ERR_NOT_YOUR_TEAM
    );

    // Recipient inbox at 100 cap -> MAIL_ERR_RECIPIENT_CAP_REACHED
    world.with_player_mut(full_bob.guid, |p| {
        for i in 1..=MAX_MAILBOX_CAPACITY_LIKE_CPP {
            p.add_mail_like_cpp(PlayerMailRecord {
                mail_id: i as u64,
                ..Default::default()
            });
        }
    });
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Fullbob",
            "Hi",
            "",
            0,
            0,
            &[],
        ))
        .await;
    assert_eq!(
        alice.find_mail_command_result().unwrap().2,
        mail_response_result::MAIL_ERR_RECIPIENT_CAP_REACHED
    );

    // Insufficient money -> MAIL_ERR_NOT_ENOUGH_MONEY
    let _ally = world.spawn_player(304, 30, "Jaina", 1, 100);
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Jaina",
            "Gold",
            "",
            200,
            0,
            &[],
        ))
        .await;
    assert_eq!(
        alice.find_mail_command_result().unwrap().2,
        mail_response_result::MAIL_ERR_NOT_ENOUGH_MONEY
    );

    // Soulbound item -> MAIL_ERR_EQUIP_ERROR / MailBoundItem
    let bound_guid = ObjectGuid::create_item(1, 7003);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(bound_guid, 6948, alice.guid, 1, true),
            7003,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Jaina",
            "Bound",
            "",
            0,
            0,
            &[bound_guid],
        ))
        .await;
    let cmd = alice.find_mail_command_result().unwrap();
    assert_eq!(cmd.2, mail_response_result::MAIL_ERR_EQUIP_ERROR);
    assert_eq!(cmd.3, InventoryResult::MailBoundItem as i32);
}

#[tokio::test]
async fn send_mail_offline_cross_account_uses_one_hour_delay_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(401, 40, "Alice", 1, 2_000);
    world.port.offline_recipients.lock().unwrap().insert(
        "Uther".into(),
        MailRecipientLookupLikeCpp {
            guid_low: 999,
            account_id: 99, // different account
            race: 1,
            level: 80,
            mail_count: 3,
        },
    );

    let before = GameTime::now().as_secs() as i64;
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "uther",
            "Off",
            "Hi",
            250,
            0,
            &[],
        ))
        .await;
    let cmd = alice.find_mail_command_result().unwrap();
    assert_eq!(cmd.2, mail_response_result::MAIL_OK);

    let sends = world.port.sends.lock().unwrap();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].mail.receiver, 999);
    assert_eq!(sends[0].mail.money, 250);
    assert!(
        sends[0].mail.deliver_time >= before + MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP as i64
    );
}

#[tokio::test]
async fn mail_take_money_enforces_max_money_and_credits_like_cpp() {
    let world = MailWorldFixture::new();
    let mut bob = world.spawn_player(501, 50, "Bob", 1, MAX_MONEY_AMOUNT - 50);
    let now = GameTime::now().as_secs();
    world.with_player_mut(bob.guid, |p| {
        p.add_mail_like_cpp(PlayerMailRecord {
            mail_id: 55,
            message_type: mail_message_type::MAIL_NORMAL,
            sender: 500,
            receiver: 501,
            deliver_time: now.saturating_sub(10),
            expire_time: now + 86_400,
            money: 100,
            ..Default::default()
        });
    });

    // Overflow -> TooMuchGold
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&world.mailbox_guid);
    pkt.write_uint64(55);
    pkt.write_uint64(100);
    pkt.reset_read();
    bob.cx().handle_mail_take_money(pkt).await;
    let cmd = bob.find_mail_command_result().unwrap();
    assert_eq!(cmd.2, mail_response_result::MAIL_ERR_EQUIP_ERROR);
    assert_eq!(cmd.3, InventoryResult::TooMuchGold as i32);

    // Now lower money so it fits -> succeeds!
    world.with_player_mut(bob.guid, |p| p.set_money(1_000));
    let mut pkt2 = WorldPacket::new_empty();
    pkt2.write_packed_guid(&world.mailbox_guid);
    pkt2.write_uint64(55);
    pkt2.write_uint64(100);
    pkt2.reset_read();
    bob.cx().handle_mail_take_money(pkt2).await;
    let cmd2 = bob.find_mail_command_result().unwrap();
    assert_eq!(cmd2.1, mail_response_type::MAIL_MONEY_TAKEN);
    assert_eq!(cmd2.2, mail_response_result::MAIL_OK);
    assert_eq!(world.with_player(bob.guid, Player::money), 1_100);
    assert_eq!(
        world.with_player(bob.guid, |p| p.mail_by_id_like_cpp(55).unwrap().money),
        0
    );
    assert_eq!(world.port.take_moneys.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn mail_take_item_with_cod_pays_sender_and_stores_item_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(601, 60, "Alice", 1, 5_000);
    let mut bob = world.spawn_player(602, 60, "Bob", 1, 2_000);

    let item_guid = ObjectGuid::create_item(1, 7601);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 4, false),
            7601,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    // Alice sends COD=750 item to Bob.
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Bob",
            "COD Cloth",
            "",
            0,
            750,
            &[item_guid],
        ))
        .await;
    assert_eq!(
        alice.find_mail_command_result().unwrap().2,
        mail_response_result::MAIL_OK
    );
    let _ = bob.drain_packets();

    let mail_id = world.with_player(bob.guid, |p| p.mails_like_cpp()[0].mail_id);

    // Bob takes the COD item -> pays 750c, receives item, Alice gets COD payment mail.
    let mut take_pkt = WorldPacket::new_empty();
    take_pkt.write_packed_guid(&world.mailbox_guid);
    take_pkt.write_uint64(mail_id);
    take_pkt.write_uint64(7601);
    take_pkt.reset_read();
    bob.cx().handle_mail_take_item(take_pkt).await;

    let cmd = bob.find_mail_command_result().unwrap();
    assert_eq!(cmd.1, mail_response_type::MAIL_ITEM_TAKEN, "cmd={cmd:?}");
    assert_eq!(cmd.2, mail_response_result::MAIL_OK, "cmd={cmd:?}");
    assert_eq!(cmd.4, 7601);
    assert_eq!(cmd.5, 4);
    assert_eq!(world.with_player(bob.guid, Player::money), 2_000 - 750);
    assert!(world.with_player(bob.guid, |p| {
        p.inventory_runtime_like_cpp()
            .item_objects()
            .contains_key(&item_guid)
    }));
    assert_eq!(
        world.with_player(bob.guid, |p| p.mail_by_id_like_cpp(mail_id).unwrap().cod),
        0
    );

    // Alice received COD payment mail!
    assert!(
        alice
            .drain_packets()
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::NotifyReceivedMail))
    );
    world.with_player(alice.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        let cod_mail = &p.mails_like_cpp()[0];
        assert_eq!(cod_mail.money, 750);
        assert_eq!(
            cod_mail.checked_flags,
            mail_check_mask::MAIL_CHECK_MASK_COD_PAYMENT
        );
    });
    assert!(
        world.port.take_items.lock().unwrap()[0]
            .cod_payment_mail
            .is_some()
    );
}

#[tokio::test]
async fn mail_return_delete_mark_read_and_create_text_item_like_cpp() {
    let world = MailWorldFixture::new();
    let mut alice = world.spawn_player(701, 70, "Alice", 1, 5_000);
    let mut bob = world.spawn_player(702, 70, "Bob", 1, 2_000);
    let item_guid = ObjectGuid::create_item(1, 7701);
    world.with_player_mut(alice.guid, |p| {
        assert!(p.trade_store_item_like_cpp(
            make_item(item_guid, 2589, alice.guid, 1, false),
            7701,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START
        ));
    });

    // Send COD mail with body -> test mark_as_read, delete blocked on COD, create_text_item 8383, return_to_sender.
    alice
        .cx()
        .handle_send_mail(encode_send_mail(
            world.mailbox_guid,
            "Bob",
            "Contract",
            "Read me!",
            0,
            300,
            &[item_guid],
        ))
        .await;
    let _ = alice.drain_packets();
    let _ = bob.drain_packets();
    let mail_id = world.with_player(bob.guid, |p| p.mails_like_cpp()[0].mail_id);

    // 1. Mark as read
    let mut read_pkt = WorldPacket::new_empty();
    read_pkt.write_packed_guid(&world.mailbox_guid);
    read_pkt.write_uint64(mail_id);
    read_pkt.reset_read();
    bob.cx().handle_mail_mark_as_read(read_pkt).await;
    world.with_player(bob.guid, |p| {
        let m = p.mail_by_id_like_cpp(mail_id).unwrap();
        assert_ne!(m.checked_flags & mail_check_mask::MAIL_CHECK_MASK_READ, 0);
        assert_eq!(m.state, mail_state::MAIL_STATE_CHANGED);
    });

    // 2. Delete must reject COD mail
    let mut del_pkt = WorldPacket::new_empty();
    del_pkt.write_uint64(mail_id);
    del_pkt.write_int32(0);
    del_pkt.reset_read();
    bob.cx().handle_mail_delete(del_pkt).await;
    let del_cmd = bob.find_mail_command_result().unwrap();
    assert_eq!(del_cmd.1, mail_response_type::MAIL_DELETED);
    assert_eq!(del_cmd.2, mail_response_result::MAIL_ERR_INTERNAL_ERROR);

    // 3. Create text item (8383)
    let mut copy_pkt = WorldPacket::new_empty();
    copy_pkt.write_packed_guid(&world.mailbox_guid);
    copy_pkt.write_uint64(mail_id);
    copy_pkt.reset_read();
    bob.cx().handle_mail_create_text_item(copy_pkt).await;
    let copy_cmd = bob.find_mail_command_result().unwrap();
    assert_eq!(copy_cmd.1, mail_response_type::MAIL_MADE_PERMANENT);
    assert_eq!(copy_cmd.2, mail_response_result::MAIL_OK);
    world.with_player(bob.guid, |p| {
        let letter = p
            .inventory_runtime_like_cpp()
            .item_objects()
            .values()
            .find(|it| it.object().entry() == MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP)
            .expect("readable letter 8383 stored in Bob inventory");
        assert!(letter.has_item_flag(ItemFieldFlags::READABLE));
        assert_eq!(letter.text(), "Read me!");
    });

    // 4. Return to sender -> moves mail & item back to Alice with RETURNED flag and cod=0
    let mut ret_pkt = WorldPacket::new_empty();
    ret_pkt.write_uint64(mail_id);
    ret_pkt.write_packed_guid(&alice.guid);
    ret_pkt.reset_read();
    bob.cx().handle_mail_return_to_sender(ret_pkt).await;
    let ret_cmd = bob.find_mail_command_result().unwrap();
    assert_eq!(ret_cmd.1, mail_response_type::MAIL_RETURNED_TO_SENDER);
    assert_eq!(ret_cmd.2, mail_response_result::MAIL_OK);
    assert!(world.with_player(bob.guid, |p| p.mails_like_cpp().is_empty()));
    world.with_player(alice.guid, |p| {
        assert_eq!(p.mails_like_cpp().len(), 1);
        let returned = &p.mails_like_cpp()[0];
        assert_ne!(
            returned.checked_flags & mail_check_mask::MAIL_CHECK_MASK_RETURNED,
            0
        );
        assert_eq!(returned.cod, 0);
        assert_eq!(returned.items.len(), 1);
        assert_eq!(returned.items[0].item_guid, 7701);
        assert!(p.mail_item_like_cpp(7701).is_some());
    });

    // 5. Alice can now delete the non-COD returned mail cleanly
    let returned_id = world.with_player(alice.guid, |p| p.mails_like_cpp()[0].mail_id);
    let mut del_ok = WorldPacket::new_empty();
    del_ok.write_uint64(returned_id);
    del_ok.write_int32(0);
    del_ok.reset_read();
    alice.cx().handle_mail_delete(del_ok).await;
    let del_ok_cmd = alice.find_mail_command_result().unwrap();
    assert_eq!(del_ok_cmd.1, mail_response_type::MAIL_DELETED);
    assert_eq!(del_ok_cmd.2, mail_response_result::MAIL_OK);
    assert!(world.with_player(alice.guid, |p| p.mails_like_cpp().is_empty()));
}

#[tokio::test]
async fn mail_draft_delivers_auction_and_template_mail_like_cpp() {
    let world = MailWorldFixture::new();
    let bob = world.spawn_player(801, 80, "Bob", 1, 0);
    let registry = Arc::clone(&world.registry);
    let mail_id = MailDraftLikeCpp::new("Auction Won", "Your item is enclosed.")
        .with_money(4_200)
        .send_mail_to_like_cpp(
            bob.guid,
            MailSenderLikeCpp::from_auction_house(2),
            mail_check_mask::MAIL_CHECK_MASK_NONE,
            0,
            Some(&(world.port.clone() as Arc<dyn PlayerMailPersistencePortLikeCpp>)),
            |receiver_guid, record, items, delay| {
                registry.deliver_online_mail_like_cpp(receiver_guid, record, items, delay)
            },
        )
        .await
        .expect("MailDraft send");

    assert!(mail_id >= 100);
    assert!(
        bob.drain_packets()
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::NotifyReceivedMail))
    );
    world.with_player(bob.guid, |p| {
        let m = p.mail_by_id_like_cpp(mail_id).unwrap();
        assert_eq!(m.message_type, mail_message_type::MAIL_AUCTION);
        assert_eq!(m.stationery_id, mail_stationery::MAIL_STATIONERY_AUCTION);
        assert_eq!(m.sender, 2);
        assert_eq!(m.money, 4_200);
    });
}
