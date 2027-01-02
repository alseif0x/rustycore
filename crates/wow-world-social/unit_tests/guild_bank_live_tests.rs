// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Focused unit tests for Wave 2 guild bank live hardening:
//! - per-guild async vault serialization (no concurrent gold/item TOCTOU dupe),
//! - exclusive player money fence (reconciliation & indeterminate quarantine),
//! - DB-seeded item GUID allocation for stack splits,
//! - deposit eligibility rejections (conjured, quest, non-empty container bag),
//! - equipped bags (`INVENTORY_SLOT_BAG_START..INVENTORY_SLOT_BAG_END`) deposit
//!   slot clearing & withdraw/auto-store placement.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::{
    DeathState, InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemFlags,
    ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_entities::{
    GAMEOBJECT_TYPE_GUILD_BANK, GameObject, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_START,
    INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item, MapObjectRecord, NULL_SLOT, Player,
    PlayerInventoryItem,
};
use wow_persistence::{
    GuildBankEventLogPersistRowLikeCpp, GuildCreatePersistRequestLikeCpp,
    GuildEventLogPersistRowLikeCpp, GuildPersistenceOutcomeLikeCpp, GuildPersistencePortLikeCpp,
    GuildRankPersistRowLikeCpp, LoadedGuildSnapshotLikeCpp, PersistenceFutureLikeCpp,
};
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, GuildBankSlotItemLikeCpp, GuildBankTabRight, GuildMemberSeed,
    GuildRegistry, bank_rights, rank_rights,
};
use wow_world_core::loot_persistence::{
    DurableLootMoneyCompletionLikeCpp, DurableLootMoneyPersistenceTrackerLikeCpp,
};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};

use crate::test_host_support::SocialTestHost;

const ITEM_ORE: u32 = 36_913;
const ITEM_CONJURED_WATER: u32 = 43_523;
const ITEM_QUEST_KEY: u32 = 49_001;
const ITEM_BAG_16: u32 = 41_599;

struct DelayedGuildPort {
    delay_ms: u64,
    money_writes: AtomicUsize,
    item_writes: AtomicUsize,
}

impl DelayedGuildPort {
    fn new(delay_ms: u64) -> Self {
        Self {
            delay_ms,
            money_writes: AtomicUsize::new(0),
            item_writes: AtomicUsize::new(0),
        }
    }

    fn committed<'a>() -> PersistenceFutureLikeCpp<'a, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
}

macro_rules! committed_noop {
    ($($name:ident($($arg:ty),*)),* $(,)?) => {
        $(
            fn $name(
                &self,
                $(_: $arg),*
            ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
                Self::committed()
            }
        )*
    };
}

impl GuildPersistencePortLikeCpp for DelayedGuildPort {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedGuildSnapshotLikeCpp::default()) })
    }
    committed_noop!(
        create_guild_like_cpp(GuildCreatePersistRequestLikeCpp),
        disband_guild_like_cpp(u64),
        add_member_like_cpp(u64, u64, u8, Option<GuildEventLogPersistRowLikeCpp>),
        remove_member_like_cpp(u64, u64, Option<GuildEventLogPersistRowLikeCpp>),
        update_member_rank_like_cpp(u64, u64, u8, Option<GuildEventLogPersistRowLikeCpp>),
        update_leader_like_cpp(u64, u64, u8, u64, u8),
        update_motd_like_cpp(u64, String),
        update_info_text_like_cpp(u64, String),
        update_member_note_like_cpp(u64, String, bool),
        add_rank_like_cpp(u64, GuildRankPersistRowLikeCpp),
        delete_rank_like_cpp(u64, u8, Vec<(u8, u8)>),
        shift_rank_orders_like_cpp(u64, Vec<(u8, u8)>),
        update_rank_permissions_like_cpp(u64, GuildRankPersistRowLikeCpp),
        update_emblem_like_cpp(u64, i32, i32, i32, i32, i32),
        buy_guild_bank_tab_like_cpp(u64, u8, Option<GuildBankEventLogPersistRowLikeCpp>),
        update_guild_bank_tab_info_like_cpp(u64, u8, String, String),
        update_guild_bank_tab_text_like_cpp(u64, u8, String),
    );
    fn update_guild_bank_money_like_cpp(
        &self,
        _: u64,
        _: u64,
        _: Option<(u64, u64)>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.money_writes.fetch_add(1, Ordering::SeqCst);
        let delay = self.delay_ms;
        Box::pin(async move {
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            GuildPersistenceOutcomeLikeCpp::Committed
        })
    }
    fn upsert_guild_bank_item_like_cpp(
        &self,
        _: u64,
        _: u8,
        _: u8,
        _: Option<u64>,
        _: Option<(u64, [u32; 8])>,
        _: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        self.item_writes.fetch_add(1, Ordering::SeqCst);
        let delay = self.delay_ms;
        Box::pin(async move {
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
            }
            GuildPersistenceOutcomeLikeCpp::Committed
        })
    }
    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Self::committed()
    }
}

fn sparse_entry(
    max_stack: i32,
    flags0: u32,
    bonding: u8,
    container_slots: u8,
    inventory_type: i8,
) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, 0, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable: max_stack,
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
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding,
        container_slots,
        inventory_type,
    }
}

fn item_record(id: u32, class_id: ItemClass, inventory_type: InventoryType) -> ItemRecord {
    ItemRecord {
        id,
        class_id: class_id as u8,
        subclass_id: 0,
        material: 0,
        inventory_type: inventory_type as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn member_seed(guid: ObjectGuid, account_id: u32, name: &str) -> GuildMemberSeed {
    GuildMemberSeed {
        guid,
        account_id,
        name: name.to_owned(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 1519,
        online: true,
        now_unix: 1_700_000_000,
    }
}

fn spawn_guild_bank(maps: &Arc<Mutex<wow_map::MapManager>>, banker: ObjectGuid) {
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(banker);
    go.world_mut().object_mut().set_entry(187_299);
    go.world_mut().set_map(0, 0).unwrap();
    go.world_mut().relocate(Position::ZERO);
    go.set_go_type(GAMEOBJECT_TYPE_GUILD_BANK as u8);
    go.world_mut().object_mut().add_to_world();
    maps.lock()
        .unwrap()
        .create_world_map(0, 0)
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
}

#[allow(clippy::too_many_arguments)]
fn make_bank_host(
    guid: ObjectGuid,
    account_id: u32,
    name: &str,
    money: u64,
    guild_id: u64,
    guild_reg: &Arc<GuildRegistry>,
    player_reg: &Arc<PlayerRegistry>,
    maps: &Arc<Mutex<wow_map::MapManager>>,
    port: &Arc<DelayedGuildPort>,
    money_tracker: Arc<DurableLootMoneyPersistenceTrackerLikeCpp>,
) -> (SocialTestHost, flume::Receiver<Vec<u8>>) {
    let (mut host, send_rx) = SocialTestHost::new();
    drop(send_rx);
    let (tx, rx) = flume::unbounded();
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (cmd_tx, cmd_rx) = flume::bounded(8);
    let conn = wow_session::SessionConnection::new(tx.clone(), pkt_rx);
    host.core = wow_world_core::session::SessionCore::new_for_world_session_like_cpp(
        account_id,
        format!("Acc{account_id}"),
        0,
        2,
        2,
        54_261,
        "enUS".into(),
        cmd_tx.clone(),
        cmd_rx,
        conn,
        vec![0; 40],
    );
    host.core.realm_id = 1;
    host.core.directory.guild_registry = Some(Arc::clone(guild_reg));
    host.core.directory.guild_persistence =
        Some(Arc::clone(port) as Arc<dyn GuildPersistencePortLikeCpp>);
    host.core.player_registry = Some(Arc::clone(player_reg));
    host.core.canonical_map_manager = Some(Arc::clone(maps));
    host.core.player_guid = Some(guid);
    host.core.current_map_id = 0;

    let mut player = Player::new(Some(u64::from(account_id)), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_name(name);
    player.unit_mut().set_race(1);
    player.unit_mut().set_class(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_death_state(DeathState::Alive);
    player.unit_mut().set_max_health(100);
    player.unit_mut().set_health(100);
    player.unit_mut().set_faction(35);
    player.set_money(money);
    player.set_inventory_slot_count(16);
    player.set_guild_id_like_cpp(guild_id);
    player.unit_mut().world_mut().set_map(0, 0).unwrap();
    player.unit_mut().world_mut().relocate(Position::ZERO);
    player.unit_mut().world_mut().object_mut().add_to_world();

    let handle = {
        let mut guard = maps.lock().unwrap();
        guard
            .create_world_map(0, 0)
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        guard.adopt_active_player_like_cpp(guid).unwrap()
    };
    host.core.player_handle_like_cpp = Some(handle);

    host.catalogs.items.store = Some(Arc::new(ItemStore::from_records([
        item_record(ITEM_ORE, ItemClass::TradeGoods, InventoryType::NonEquip),
        item_record(
            ITEM_CONJURED_WATER,
            ItemClass::Consumable,
            InventoryType::NonEquip,
        ),
        item_record(ITEM_QUEST_KEY, ItemClass::Quest, InventoryType::NonEquip),
        item_record(ITEM_BAG_16, ItemClass::Container, InventoryType::Bag),
    ])));
    host.catalogs.items.stats_store = Some(Arc::new(ItemStatsStore::from_sparse_templates([
        (ITEM_ORE, sparse_entry(20, 0, 0, 0, 0)),
        (
            ITEM_CONJURED_WATER,
            sparse_entry(20, ItemFlags::CONJURED.bits() as u32, 0, 0, 0),
        ),
        (
            ITEM_QUEST_KEY,
            sparse_entry(1, 0, ItemBondingType::Quest as u8, 0, 0),
        ),
        (
            ITEM_BAG_16,
            sparse_entry(1, 0, 0, 16, InventoryType::Bag as i8),
        ),
    ])));

    player_reg.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name.to_owned(),
                account_id,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                None,
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::ZERO,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            realm_send_tx: tx.clone(),
            send_tx: tx,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Default::default(),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Default::default(),
            visibility_refresh_pending_like_cpp: Default::default(),
        },
        money_tracker,
    );
    host.set_guild_id(guild_id);
    (host, rx)
}

fn add_backpack_item(
    maps: &Arc<Mutex<wow_map::MapManager>>,
    player_guid: ObjectGuid,
    slot: u8,
    db_guid: i64,
    entry: u32,
    count: u32,
) -> ObjectGuid {
    let item_guid = ObjectGuid::create_item(1, db_guid);
    let mut item = Item::new(0);
    item.object_mut().create(item_guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(player_guid);
    item.set_contained_in(player_guid);
    item.set_slot(slot);
    item.set_count(count);
    let mut guard = maps.lock().unwrap();
    let player = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(item);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_in_slot_like_cpp(
            slot,
            PlayerInventoryItem {
                guid: item_guid,
                entry_id: entry,
                db_guid: db_guid as u64,
                inventory_type: None,
            },
        );
    let _ = player.store_top_level_item(slot, item_guid);
    item_guid
}

fn equip_bag_with_child(
    maps: &Arc<Mutex<wow_map::MapManager>>,
    player_guid: ObjectGuid,
    bag_slot: u8,
    bag_db_guid: i64,
    bag_size: u8,
    child: (u8, i64, u32, u32),
) -> (ObjectGuid, ObjectGuid) {
    let bag_guid = ObjectGuid::create_item(1, bag_db_guid);
    let mut bag_item = Item::new(0);
    bag_item.object_mut().create(bag_guid);
    bag_item.object_mut().set_entry(ITEM_BAG_16);
    bag_item.set_owner_guid(player_guid);
    bag_item.set_contained_in(player_guid);
    bag_item.set_slot(bag_slot);
    bag_item.set_count(1);

    let (child_slot, child_db_guid, entry, count) = child;
    let child_guid = ObjectGuid::create_item(1, child_db_guid);
    let mut item = Item::new(0);
    item.object_mut().create(child_guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(player_guid);
    item.set_contained_in(bag_guid);
    item.set_container_guid_and_slot(bag_guid, bag_slot);
    item.set_slot(child_slot);
    item.set_count(count);

    let mut guard = maps.lock().unwrap();
    let player = guard
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(player_guid)
        .unwrap();
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(bag_item);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_in_slot_like_cpp(
            bag_slot,
            PlayerInventoryItem {
                guid: bag_guid,
                entry_id: ITEM_BAG_16,
                db_guid: bag_db_guid as u64,
                inventory_type: Some(InventoryType::Bag as u8),
            },
        );
    let _ = player.store_top_level_item(bag_slot, bag_guid);
    player
        .register_bag_storage(bag_slot, bag_guid, bag_size)
        .unwrap();
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(item);
    player
        .store_bag_item(bag_slot, child_slot, child_guid)
        .unwrap();
    (bag_guid, child_guid)
}

fn drain_equip_errors(rx: &flume::Receiver<Vec<u8>>) -> Vec<u8> {
    let mut errors = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 3
            && u16::from_le_bytes([bytes[0], bytes[1]])
                == ServerOpcodes::InventoryChangeFailure as u16
        {
            errors.push(bytes[2]);
        }
    }
    errors
}

#[tokio::test]
async fn concurrent_guild_bank_money_and_item_withdrawals_serialize_without_dupe() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let port = Arc::new(DelayedGuildPort::new(25));
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 187_299, 601);
    spawn_guild_bank(&maps, banker);

    let gm_guid = ObjectGuid::create_player(1, 601_001);
    let officer_guid = ObjectGuid::create_player(1, 601_002);
    let guild = guild_reg
        .create_guild("SerialVault", member_seed(gm_guid, 1, "GM"), 1_700_000_000)
        .unwrap();
    guild_reg
        .invite_member(gm_guid, officer_guid, "Officer", true, 1_700_000_001)
        .unwrap();
    guild_reg
        .accept_invite(member_seed(officer_guid, 2, "Officer"))
        .unwrap();
    guild_reg
        .assign_member_rank(gm_guid, officer_guid, 1, 1_700_000_002)
        .unwrap();
    let mut full_tabs = [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS];
    full_tabs[0] = GuildBankTabRight {
        flags: bank_rights::FULL,
        withdraw_item_limit: u32::MAX,
    };
    guild_reg
        .set_rank_permissions(gm_guid, 1, "Officer", rank_rights::ALL, u32::MAX, full_tabs)
        .unwrap();
    guild_reg
        .buy_bank_tab_like_cpp(gm_guid, 0, 1_700_000_003)
        .unwrap();
    guild_reg
        .deposit_bank_money_like_cpp(gm_guid, 50_000, 1_700_000_004)
        .unwrap();
    guild_reg
        .deposit_bank_item_like_cpp(
            gm_guid,
            0,
            0,
            GuildBankSlotItemLikeCpp {
                item_guid: ObjectGuid::create_item(1, 601_900),
                item_entry: ITEM_ORE,
                count: 10,
                max_stack: 20,
            },
            1_700_000_005,
        )
        .unwrap();

    let (mut gm_host, _gm_rx) = make_bank_host(
        gm_guid,
        1,
        "GM",
        10_000,
        guild.id,
        &guild_reg,
        &player_reg,
        &maps,
        &port,
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    let (mut off_host, _off_rx) = make_bank_host(
        officer_guid,
        2,
        "Officer",
        10_000,
        guild.id,
        &guild_reg,
        &player_reg,
        &maps,
        &port,
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    tokio::join!(
        async {
            gm_host
                .guild_bank_cx()
                .handle_live_guild_bank_money_move_like_cpp(banker, false, 50_000)
                .await;
        },
        async {
            off_host
                .guild_bank_cx()
                .handle_live_guild_bank_money_move_like_cpp(banker, false, 50_000)
                .await;
        }
    );

    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 0);
    let total_player_money = gm_host
        .inventory
        .resolved_player_money_like_cpp(gm_host.hub_ref())
        .unwrap()
        + off_host
            .inventory
            .resolved_player_money_like_cpp(off_host.hub_ref())
            .unwrap();
    assert_eq!(total_player_money, 70_000);
    assert_eq!(port.money_writes.load(Ordering::SeqCst), 1);

    tokio::join!(
        async {
            gm_host
                .guild_bank_cx()
                .handle_live_guild_bank_inventory_transfer_like_cpp(
                    banker,
                    true,
                    0,
                    0,
                    INVENTORY_SLOT_BAG_0,
                    NULL_SLOT,
                    0,
                )
                .await;
        },
        async {
            off_host
                .guild_bank_cx()
                .handle_live_guild_bank_inventory_transfer_like_cpp(
                    banker,
                    true,
                    0,
                    0,
                    INVENTORY_SLOT_BAG_0,
                    NULL_SLOT,
                    0,
                )
                .await;
        }
    );

    assert!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0]
            .slots
            .is_empty()
    );
    assert_eq!(port.item_writes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn money_move_reconciles_pending_loot_delta_and_blocks_indeterminate_tracker() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let port = Arc::new(DelayedGuildPort::new(0));
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 187_299, 602);
    spawn_guild_bank(&maps, banker);

    let gm_guid = ObjectGuid::create_player(1, 602_001);
    let guild = guild_reg
        .create_guild("FenceGuild", member_seed(gm_guid, 1, "GM"), 1_700_000_000)
        .unwrap();
    let tracker = Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default());
    let (mut gm_host, _rx) = make_bank_host(
        gm_guid,
        1,
        "GM",
        1_000,
        guild.id,
        &guild_reg,
        &player_reg,
        &maps,
        &port,
        Arc::clone(&tracker),
    );

    let mut guard = tracker.begin_like_cpp().unwrap();
    guard.commit_like_cpp(DurableLootMoneyCompletionLikeCpp {
        durable_money_before: 1_000,
        durable_money_after: 6_000,
        durable_applied_amount: 5_000,
        applied: Arc::new(AtomicBool::new(false)),
    });
    drop(guard);

    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_money_move_like_cpp(banker, true, 4_000)
        .await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 4_000);
    assert_eq!(
        gm_host
            .inventory
            .resolved_player_money_like_cpp(gm_host.hub_ref()),
        Some(2_000)
    );

    tracker.mark_indeterminate_like_cpp();
    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_money_move_like_cpp(banker, true, 1_000)
        .await;
    assert_eq!(guild_reg.get_by_id(guild.id).unwrap().bank_money, 4_000);
    assert_eq!(
        gm_host
            .inventory
            .resolved_player_money_like_cpp(gm_host.hub_ref()),
        Some(2_000)
    );
}

#[tokio::test]
async fn deposit_rejects_conjured_quest_and_nonempty_container_bags_and_uses_seeded_split_guids() {
    let guild_reg = Arc::new(GuildRegistry::new());
    guild_reg.set_item_guid_generator_like_cpp(Arc::new(ObjectGuidGenerator::new(
        HighGuid::Item,
        880_000,
    )));
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let port = Arc::new(DelayedGuildPort::new(0));
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 187_299, 603);
    spawn_guild_bank(&maps, banker);

    let gm_guid = ObjectGuid::create_player(1, 603_001);
    let guild = guild_reg
        .create_guild("ChecksGuild", member_seed(gm_guid, 1, "GM"), 1_700_000_000)
        .unwrap();
    guild_reg
        .buy_bank_tab_like_cpp(gm_guid, 0, 1_700_000_001)
        .unwrap();
    let (mut gm_host, rx) = make_bank_host(
        gm_guid,
        1,
        "GM",
        10_000,
        guild.id,
        &guild_reg,
        &player_reg,
        &maps,
        &port,
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let bp0 = INVENTORY_SLOT_ITEM_START;
    let bp1 = INVENTORY_SLOT_ITEM_START + 1;
    let bp2 = INVENTORY_SLOT_ITEM_START + 2;
    let bp3 = INVENTORY_SLOT_ITEM_START + 3;
    add_backpack_item(&maps, gm_guid, bp0, 603_100, ITEM_CONJURED_WATER, 5);
    add_backpack_item(&maps, gm_guid, bp1, 603_101, ITEM_QUEST_KEY, 1);
    let bag_in_bp = add_backpack_item(&maps, gm_guid, bp2, 603_102, ITEM_BAG_16, 1);
    {
        let mut child = Item::new(0);
        child
            .object_mut()
            .create(ObjectGuid::create_item(1, 603_103));
        child.object_mut().set_entry(ITEM_ORE);
        child.set_owner_guid(gm_guid);
        child.set_contained_in(bag_in_bp);
        child.set_container_guid_and_slot(bag_in_bp, bp2);
        child.set_slot(0);
        child.set_count(1);
        maps.lock()
            .unwrap()
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(gm_guid)
            .unwrap()
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(child);
    }
    add_backpack_item(&maps, gm_guid, bp3, 603_104, ITEM_ORE, 10);

    for (slot, expected) in [
        (bp0, InventoryResult::CantSwap as u8),
        (bp1, InventoryResult::CantSwap as u8),
        (bp2, InventoryResult::DestroyNonemptyBag as u8),
    ] {
        gm_host
            .guild_bank_cx()
            .handle_live_guild_bank_inventory_transfer_like_cpp(
                banker,
                false,
                0,
                0,
                INVENTORY_SLOT_BAG_0,
                slot,
                0,
            )
            .await;
        assert_eq!(drain_equip_errors(&rx), vec![expected]);
    }
    assert!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0]
            .slots
            .is_empty()
    );

    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_inventory_transfer_like_cpp(
            banker,
            false,
            0,
            0,
            INVENTORY_SLOT_BAG_0,
            bp3,
            4,
        )
        .await;
    let vaulted = guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0]
        .slots
        .get(&0)
        .cloned()
        .expect("split deposit stored");
    assert_eq!(vaulted.count, 4);
    assert_eq!(vaulted.item_guid.counter(), 880_000);
}

#[tokio::test]
async fn equipped_bag_deposit_clears_slot_and_withdraw_supports_equipped_bags() {
    let guild_reg = Arc::new(GuildRegistry::new());
    let player_reg = Arc::new(PlayerRegistry::new());
    let maps = Arc::new(Mutex::new(wow_map::MapManager::default()));
    let port = Arc::new(DelayedGuildPort::new(0));
    let banker = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 187_299, 604);
    spawn_guild_bank(&maps, banker);

    let gm_guid = ObjectGuid::create_player(1, 604_001);
    let guild = guild_reg
        .create_guild("BagsGuild", member_seed(gm_guid, 1, "GM"), 1_700_000_000)
        .unwrap();
    guild_reg
        .buy_bank_tab_like_cpp(gm_guid, 0, 1_700_000_001)
        .unwrap();
    let (mut gm_host, rx) = make_bank_host(
        gm_guid,
        1,
        "GM",
        10_000,
        guild.id,
        &guild_reg,
        &player_reg,
        &maps,
        &port,
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    let bag_slot = INVENTORY_SLOT_BAG_START;
    let (bag_guid, child_guid) = equip_bag_with_child(
        &maps,
        gm_guid,
        bag_slot,
        604_200,
        16,
        (2, 604_201, ITEM_ORE, 5),
    );

    // 1. Deposit from equipped bag slot 2 -> vault tab 0 slot 0.
    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_inventory_transfer_like_cpp(banker, false, 0, 0, bag_slot, 2, 0)
        .await;
    assert_eq!(
        guild_reg.get_by_id(guild.id).unwrap().bank_tabs[0].slots[&0].count,
        5
    );
    {
        let guard = maps.lock().unwrap();
        let player = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(gm_guid)
            .unwrap();
        assert!(
            !player
                .inventory_runtime_like_cpp()
                .item_objects()
                .contains_key(&child_guid)
        );
        assert_eq!(
            player.inventory().bags[usize::from(bag_slot)]
                .as_ref()
                .unwrap()
                .slots[2],
            None
        );
    }
    let _ = drain_equip_errors(&rx);

    // 2. Explicit withdraw from vault tab 0 slot 0 directly into equipped bag slot 4.
    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_inventory_transfer_like_cpp(banker, true, 0, 0, bag_slot, 4, 0)
        .await;
    assert!(drain_equip_errors(&rx).is_empty());
    {
        let guard = maps.lock().unwrap();
        let player = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(gm_guid)
            .unwrap();
        let placed_guid = player.inventory().bags[usize::from(bag_slot)]
            .as_ref()
            .unwrap()
            .slots[4]
            .expect("item placed in equipped bag slot 4");
        let placed = player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&placed_guid)
            .expect("withdrawn item object present");
        assert_eq!(placed.container_guid(), bag_guid);
        assert_eq!(placed.data().contained_in, bag_guid);
        assert_eq!(placed.slot(), 4);
        assert_eq!(placed.count(), 5);
    }

    // 3. Fill entire backpack and auto-store from vault into equipped bag without InvFull.
    for s in INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END {
        add_backpack_item(&maps, gm_guid, s, 604_300 + i64::from(s), ITEM_QUEST_KEY, 1);
    }
    guild_reg
        .deposit_bank_item_like_cpp(
            gm_guid,
            0,
            1,
            GuildBankSlotItemLikeCpp {
                item_guid: ObjectGuid::create_item(1, 604_400),
                item_entry: ITEM_ORE,
                count: 3,
                max_stack: 20,
            },
            1_700_000_010,
        )
        .unwrap();
    gm_host
        .guild_bank_cx()
        .handle_live_guild_bank_inventory_transfer_like_cpp(
            banker,
            true,
            0,
            1,
            INVENTORY_SLOT_BAG_0,
            NULL_SLOT,
            0,
        )
        .await;
    assert!(drain_equip_errors(&rx).is_empty());
    let guard = maps.lock().unwrap();
    let player = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(gm_guid)
        .unwrap();
    let placed_guid = player.inventory().bags[usize::from(bag_slot)]
        .as_ref()
        .unwrap()
        .slots[4]
        .expect("existing stack in equipped bag slot 4");
    assert_eq!(
        player
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&placed_guid)
            .unwrap()
            .count(),
        8
    );
}
