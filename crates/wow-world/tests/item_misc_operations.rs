// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.157 end-to-end integration tests (`L12` / `#48`):
//! 1. `CMSG_SPLIT_ITEM`: stack splitting to empty slot, merging into existing stack,
//!    autostore (`NULL_BAG`/`NULL_SLOT`), and negative guards (`SplitFailed`, `TooFewToSplit`,
//!    `ItemCantStack`).
//! 2. `CMSG_SOCKET_GEMS`: duplicate-GUID rejection, socket color & prismatic validation,
//!    `UNIQUE_EQUIPPABLE` enforcement, 1-unit gem consumption, socket enchantment &
//!    `HasAllSocketsFilledWithMatchingColors` socket-bonus toggle, `ClearSoulboundTradeable`,
//!    and `SMSG_SOCKET_GEMS_SUCCESS`.
//! 3. `CMSG_REMOVE_NEW_ITEM`, `CMSG_READ_ITEM`, `CMSG_WRAP_ITEM`, & `CMSG_USE_CRITTER_ITEM`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::item::EnchantmentSlot;
use wow_constants::{
    ClientOpcodes, Gender, ItemFieldFlags, ItemFlags, PowerType, ServerOpcodes,
    SpellItemEnchantmentFlags,
};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    BattlePetBreedQualityEntry, BattlePetBreedQualityStore, BattlePetBreedStateEntry,
    BattlePetBreedStateStore, BattlePetSpeciesEntry, BattlePetSpeciesStateEntry,
    BattlePetSpeciesStateStore, BattlePetSpeciesStore, BattlePetXpGameTableLikeCpp,
    GemPropertiesEntry, GemPropertiesStore, ItemEffectEntry, ItemEffectStore, ItemRecord,
    ItemSocketTemplateEntry, ItemSparseTemplateEntry, ItemStatsStore, ItemStore,
    SpellItemEnchantmentEntry, SpellItemEnchantmentStore,
};
use wow_entities::{
    EQUIPMENT_SLOT_CHEST, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START, Item, NULL_BAG,
    NULL_SLOT, Player, PlayerInventoryItem,
};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_persistence::{
    BattlePetAccountPersistencePortLikeCpp, BattlePetAddRequestKeyLikeCpp,
    BattlePetPersistenceErrorLikeCpp, BattlePetProcessLeaseLikeCpp, DurableBattlePetAddLikeCpp,
    DurableBattlePetAddReceiptLikeCpp, DurableBattlePetRowLikeCpp, DurableBattlePetSlotLikeCpp,
    LoadedBattlePetAccountLikeCpp, PersistBattlePetAddOutcomeLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::BattlePetAccountRegistryLikeCpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

fn make_sparse(
    flags0: u32,
    stackable: i32,
    max_count: i32,
    container_slots: u8,
    inv_type: i8,
) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, 0, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable,
        max_count,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
        max_durability: 100,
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
        container_slots,
        inventory_type: inv_type,
    }
}

fn make_item_entry(id: u32, inv_type: i8) -> ItemRecord {
    ItemRecord {
        id,
        class_id: 0,
        subclass_id: 0,
        material: 0,
        inventory_type: inv_type,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn make_stat_ench(id: u32, stat_type: u32, points: i16) -> SpellItemEnchantmentEntry {
    SpellItemEnchantmentEntry {
        id,
        effect_arg: [stat_type, 0, 0],
        effect_scaling_points: [0.0; 3],
        effect_points_min: [points, 0, 0],
        item_visual: 0,
        flags: SpellItemEnchantmentFlags::empty(),
        required_skill_id: 0,
        required_skill_rank: 0,
        item_level: 0,
        charges: 0,
        effect: [5, 0, 0], // ITEM_ENCHANTMENT_TYPE_STAT
        condition_id: 0,
        min_level: 0,
        max_level: 0,
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<ServerOpcodes> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if let Some(op) = WorldPacket::from_bytes(&bytes).server_opcode() {
            out.push(op);
        }
    }
    out
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn build_session(
    player_guid: ObjectGuid,
    item_store: Arc<ItemStore>,
    item_stats_store: Arc<ItemStatsStore>,
    gem_props: Option<Arc<GemPropertiesStore>>,
    ench_store: Option<Arc<SpellItemEnchantmentStore>>,
    item_effect_store: Option<Arc<ItemEffectStore>>,
    species_store: Option<Arc<BattlePetSpeciesStore>>,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let canonical = Arc::new(Mutex::new(MapManager::new(300_000, 50)));
    canonical.lock().unwrap().create_world_map(0, 0);
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let handle = {
        let mut mgr = canonical.lock().unwrap();
        let mut player = Box::new(Player::new(Some(player_guid.counter() as u64), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.set_race_class_gender(1, 1, Gender::Male);
        player.unit_mut().set_level(80);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_power_index(PowerType::Rage, Some(0));
        player.set_inventory_slot_count(16);
        player
            .inventory_runtime_mut_like_cpp()
            .set_carried_inventory_loaded_like_cpp(true);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), pos)
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let (rtx, rrx) = flume::unbounded();
    let mut session = WorldSession::new(
        player_guid.counter() as u32,
        "P2157_ItemOps".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(canonical);
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(rtx);
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.items.store = Some(item_store);
        cat.items.stats_store = Some(item_stats_store);
        cat.gem_properties_store = gem_props;
        cat.spell_catalogs.spell_item_enchantment_store = ench_store;
        cat.items.effect_store = item_effect_store;
    }
    if let Some(species) = species_store {
        session
            .hub_mut()
            .fixtures
            .pets
            .battle_pet_test_fixture_like_cpp
            .battle_pet_species_store = Some(species);
    }
    session.set_state(SessionState::LoggedIn);
    (session, srx, rrx)
}

fn add_top_level_item(
    session: &mut WorldSession,
    player_guid: ObjectGuid,
    slot: u8,
    guid: ObjectGuid,
    entry: u32,
    count: u32,
    flags: ItemFieldFlags,
) {
    let mut item = Item::new(0);
    item.object_mut().create(guid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(player_guid);
    item.set_contained_in(player_guid);
    item.set_slot(slot);
    item.set_count(count);
    if !flags.is_empty() {
        item.replace_all_item_flags(flags);
    }
    let _ = SessionHubHostLikeCpp::core(session).with_owned_player_mut_like_cpp(|p| {
        let rt = p.inventory_runtime_mut_like_cpp();
        rt.store_item_object_like_cpp(item);
        rt.store_item_in_slot_like_cpp(
            slot,
            PlayerInventoryItem {
                guid,
                db_guid: guid.counter() as u64,
                entry_id: entry,
                inventory_type: None,
            },
        );
    });
}

fn write_split_packet(
    from_bag: u8,
    from_slot: u8,
    to_bag: u8,
    to_slot: u8,
    qty: i32,
) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    // InvUpdate: 2 bits = 0 items
    w.write_bits(0, 2);
    w.flush_bits();
    w.write_uint8(from_bag);
    w.write_uint8(from_slot);
    w.write_uint8(to_bag);
    w.write_uint8(to_slot);
    w.write_int32(qty);
    WorldPacket::from_bytes(w.data())
}

#[tokio::test]
async fn split_item_creates_new_stack_merges_existing_and_enforces_guards() {
    let player_guid = ObjectGuid::create_player(0, 57_001);
    let item_store = Arc::new(ItemStore::from_records([make_item_entry(2589, 0)]));
    let stats_store = Arc::new(ItemStatsStore::from_sparse_templates([(
        2589,
        make_sparse(0, 20, 0, 0, 0),
    )]));
    let (mut session, srx, rrx) =
        build_session(player_guid, item_store, stats_store, None, None, None, None);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let src_slot = INVENTORY_SLOT_ITEM_START;
    let dst_slot = INVENTORY_SLOT_ITEM_START + 1;
    let src_guid = ObjectGuid::create_item(0, 57_100);
    add_top_level_item(
        &mut session,
        player_guid,
        src_slot,
        src_guid,
        2589,
        10,
        ItemFieldFlags::empty(),
    );

    // 1. Split 4 out of 10 into empty slot dst_slot -> src=6, dst=4 with new GUID.
    let pkt = write_split_packet(
        INVENTORY_SLOT_BAG_0,
        src_slot,
        INVENTORY_SLOT_BAG_0,
        dst_slot,
        4,
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SplitItem, pkt).await;

    let (src_cnt, dst_cnt, dst_guid) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            let rt = p.inventory_runtime_like_cpp();
            let s = rt.item_objects().get(&src_guid).unwrap().count();
            let d_inv = rt.inventory_items().get(&dst_slot).unwrap();
            let d = rt.item_objects().get(&d_inv.guid).unwrap().count();
            (s, d, d_inv.guid)
        })
        .unwrap();
    assert_eq!(src_cnt, 6);
    assert_eq!(dst_cnt, 4);
    assert_ne!(dst_guid, src_guid);
    assert!(drain_opcodes(&srx).contains(&ServerOpcodes::UpdateObject));

    // 2. Split 2 out of 6 into occupied dst_slot (4) -> src=4, dst=6 (stack merge).
    let pkt = write_split_packet(
        INVENTORY_SLOT_BAG_0,
        src_slot,
        INVENTORY_SLOT_BAG_0,
        dst_slot,
        2,
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SplitItem, pkt).await;
    let (src_cnt2, dst_cnt2) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            let rt = p.inventory_runtime_like_cpp();
            (
                rt.item_objects().get(&src_guid).unwrap().count(),
                rt.item_objects().get(&dst_guid).unwrap().count(),
            )
        })
        .unwrap();
    assert_eq!(src_cnt2, 4);
    assert_eq!(dst_cnt2, 6);

    // 3. Autostore split (NULL_BAG/NULL_SLOT) of 1 from src_slot -> finds slot +2.
    let pkt = write_split_packet(INVENTORY_SLOT_BAG_0, src_slot, NULL_BAG, NULL_SLOT, 1);
    dispatch(&mut session, &catalogs, ClientOpcodes::SplitItem, pkt).await;
    let auto_slot = INVENTORY_SLOT_ITEM_START + 2;
    let (src_cnt3, auto_cnt) = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            let rt = p.inventory_runtime_like_cpp();
            let a_inv = rt.inventory_items().get(&auto_slot).unwrap();
            (
                rt.item_objects().get(&src_guid).unwrap().count(),
                rt.item_objects().get(&a_inv.guid).unwrap().count(),
            )
        })
        .unwrap();
    assert_eq!(src_cnt3, 3);
    assert_eq!(auto_cnt, 1);

    // 4. Negative: splitting entire stack (3 == 3) or too many (9 > 3) rejects via InventoryChangeFailure.
    let _ = drain_opcodes(&rrx);
    let _ = drain_opcodes(&srx);
    let pkt_all = write_split_packet(
        INVENTORY_SLOT_BAG_0,
        src_slot,
        INVENTORY_SLOT_BAG_0,
        INVENTORY_SLOT_ITEM_START + 3,
        3,
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SplitItem, pkt_all).await;
    let ops = [drain_opcodes(&srx), drain_opcodes(&rrx)].concat();
    assert!(ops.contains(&ServerOpcodes::InventoryChangeFailure));

    let pkt_over = write_split_packet(
        INVENTORY_SLOT_BAG_0,
        src_slot,
        INVENTORY_SLOT_BAG_0,
        INVENTORY_SLOT_ITEM_START + 3,
        9,
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SplitItem, pkt_over).await;
    let ops = [drain_opcodes(&srx), drain_opcodes(&rrx)].concat();
    assert!(ops.contains(&ServerOpcodes::InventoryChangeFailure));
}

fn write_socket_gems_packet(item_guid: ObjectGuid, gems: [ObjectGuid; 3]) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&item_guid);
    for g in &gems {
        w.write_packed_guid(g);
    }
    WorldPacket::from_bytes(w.data())
}

#[tokio::test]
async fn socket_gems_validates_colors_uniques_consumes_gems_and_toggles_socket_bonus() {
    let player_guid = ObjectGuid::create_player(0, 57_002);
    const CHEST: u32 = 40_550;
    const RED_GEM: u32 = 40_111;
    const ORANGE_GEM: u32 = 40_142;
    const BLUE_GEM: u32 = 40_119;
    const META_GEM: u32 = 41_285;
    const UNIQUE_GEM: u32 = 42_142;

    let item_store = Arc::new(ItemStore::from_records([
        make_item_entry(CHEST, 5),
        make_item_entry(RED_GEM, 0),
        make_item_entry(ORANGE_GEM, 0),
        make_item_entry(BLUE_GEM, 0),
        make_item_entry(META_GEM, 0),
        make_item_entry(UNIQUE_GEM, 0),
    ]));
    let stats_store = Arc::new(
        ItemStatsStore::from_sparse_templates([
            (CHEST, make_sparse(0, 1, 0, 0, 5)),
            (RED_GEM, make_sparse(0, 20, 0, 0, 0)),
            (ORANGE_GEM, make_sparse(0, 20, 0, 0, 0)),
            (BLUE_GEM, make_sparse(0, 20, 0, 0, 0)),
            (META_GEM, make_sparse(0, 20, 0, 0, 0)),
            (
                UNIQUE_GEM,
                make_sparse(ItemFlags::UNIQUE_EQUIPPABLE.bits() as u32, 20, 0, 0, 0),
            ),
        ])
        .with_gem_properties([
            (RED_GEM, 101),
            (ORANGE_GEM, 102),
            (BLUE_GEM, 103),
            (META_GEM, 104),
            (UNIQUE_GEM, 105),
        ])
        .with_socket_templates([(
            CHEST,
            ItemSocketTemplateEntry {
                socket_types: [2, 3, 0], // Red, Yellow, None
                required_skill_id: 0,
                required_skill_rank: 0,
            },
        )])
        .with_socket_bonuses([(CHEST, 2890)]),
    );
    let gem_props = Arc::new(GemPropertiesStore::from_entries([
        GemPropertiesEntry {
            id: 101,
            enchant_id: 3520,
            gem_type: 0x02,
            min_item_level: 0,
        }, // Red
        GemPropertiesEntry {
            id: 102,
            enchant_id: 3521,
            gem_type: 0x06,
            min_item_level: 0,
        }, // Orange (Red|Yellow)
        GemPropertiesEntry {
            id: 103,
            enchant_id: 3522,
            gem_type: 0x08,
            min_item_level: 0,
        }, // Blue
        GemPropertiesEntry {
            id: 104,
            enchant_id: 3523,
            gem_type: 0x01,
            min_item_level: 0,
        }, // Meta
        GemPropertiesEntry {
            id: 105,
            enchant_id: 3524,
            gem_type: 0x02,
            min_item_level: 0,
        }, // Red unique
    ]));
    let ench_store = Arc::new(SpellItemEnchantmentStore::from_entries([
        make_stat_ench(3520, 4, 16),
        make_stat_ench(3521, 4, 8),
        make_stat_ench(2890, 4, 6),
    ]));
    let (mut session, srx, rrx) = build_session(
        player_guid,
        item_store,
        stats_store,
        Some(gem_props),
        Some(ench_store),
        None,
        None,
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let chest_guid = ObjectGuid::create_item(0, 57_200);
    let red_guid = ObjectGuid::create_item(0, 57_201);
    let orange_guid = ObjectGuid::create_item(0, 57_202);
    let blue_guid = ObjectGuid::create_item(0, 57_203);
    let meta_guid = ObjectGuid::create_item(0, 57_204);
    let ugem1_guid = ObjectGuid::create_item(0, 57_205);
    let ugem2_guid = ObjectGuid::create_item(0, 57_206);

    add_top_level_item(
        &mut session,
        player_guid,
        EQUIPMENT_SLOT_CHEST,
        chest_guid,
        CHEST,
        1,
        ItemFieldFlags::BOP_TRADEABLE,
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START,
        red_guid,
        RED_GEM,
        2,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 1,
        orange_guid,
        ORANGE_GEM,
        1,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 2,
        blue_guid,
        BLUE_GEM,
        2,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 3,
        meta_guid,
        META_GEM,
        1,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 4,
        ugem1_guid,
        UNIQUE_GEM,
        1,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 5,
        ugem2_guid,
        UNIQUE_GEM,
        1,
        ItemFieldFlags::empty(),
    );

    // 1. Negative: Meta gem into Red socket -> silently rejected.
    let pkt = write_socket_gems_packet(
        chest_guid,
        [meta_guid, ObjectGuid::EMPTY, ObjectGuid::EMPTY],
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    assert!(!drain_opcodes(&srx).contains(&ServerOpcodes::SocketGemsSuccess));

    // 2. Negative: Two UNIQUE_EQUIPPABLE gems of the same entry on one item -> InventoryChangeFailure.
    let pkt = write_socket_gems_packet(chest_guid, [ugem1_guid, ugem2_guid, ObjectGuid::EMPTY]);
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    let ops = [drain_opcodes(&srx), drain_opcodes(&rrx)].concat();
    assert!(ops.contains(&ServerOpcodes::InventoryChangeFailure));

    // 3. Negative: Non-existent slot 2 without prismatic socket -> rejected.
    let pkt = write_socket_gems_packet(
        chest_guid,
        [ObjectGuid::EMPTY, ObjectGuid::EMPTY, blue_guid],
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    assert!(!drain_opcodes(&srx).contains(&ServerOpcodes::SocketGemsSuccess));

    // 4. Positive: Socket Red (slot 0) + Orange (slot 1) -> activates socket bonus 2890, consumes 1 of each, clears BOP_TRADEABLE.
    let pkt = write_socket_gems_packet(chest_guid, [red_guid, orange_guid, ObjectGuid::EMPTY]);
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    assert!(drain_opcodes(&srx).contains(&ServerOpcodes::SocketGemsSuccess));

    let (ench0, ench1, ench_bonus, is_bop_tradeable, red_remaining, orange_exists) =
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| {
                let rt = p.inventory_runtime_like_cpp();
                let chest = rt.item_objects().get(&chest_guid).unwrap();
                (
                    chest.data().enchantments[EnchantmentSlot::EnhancementSocket as usize].id,
                    chest.data().enchantments[EnchantmentSlot::EnhancementSocket2 as usize].id,
                    chest.data().enchantments[EnchantmentSlot::EnhancementSocketBonus as usize].id,
                    chest.is_bop_tradeable(),
                    rt.item_objects().get(&red_guid).map(|i| i.count()),
                    rt.item_objects().contains_key(&orange_guid),
                )
            })
            .unwrap();
    assert_eq!(ench0, 3520);
    assert_eq!(ench1, 3521);
    assert_eq!(
        ench_bonus, 2890,
        "Matching Red + Orange gems must activate socket bonus"
    );
    assert!(!is_bop_tradeable, "Socketing must clear BOP_TRADEABLE");
    assert_eq!(red_remaining, Some(1), "Red stack of 2 must decrement to 1");
    assert!(!orange_exists, "Orange stack of 1 must be fully consumed");

    // 5. Replacing Yellow socket (slot 1) with Blue gem breaks color match -> deactivates socket bonus (2890 -> 0).
    let pkt = write_socket_gems_packet(
        chest_guid,
        [ObjectGuid::EMPTY, blue_guid, ObjectGuid::EMPTY],
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    assert!(drain_opcodes(&srx).contains(&ServerOpcodes::SocketGemsSuccess));
    let bonus_after = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&chest_guid)
                .unwrap()
                .data()
                .enchantments[EnchantmentSlot::EnhancementSocketBonus as usize]
                .id
        })
        .unwrap();
    assert_eq!(
        bonus_after, 0,
        "Mismatching Blue gem in Yellow socket must clear socket bonus"
    );

    // 6. With EnhancementSocketPrismatic set, slot 2 accepts a Blue gem!
    let _ = SessionHubHostLikeCpp::core(&session).with_owned_player_mut_like_cpp(|p| {
        p.inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&chest_guid)
            .unwrap()
            .set_enchantment(EnchantmentSlot::EnhancementSocketPrismatic, 3729, 0, 0);
    });
    let pkt = write_socket_gems_packet(
        chest_guid,
        [ObjectGuid::EMPTY, ObjectGuid::EMPTY, blue_guid],
    );
    dispatch(&mut session, &catalogs, ClientOpcodes::SocketGems, pkt).await;
    assert!(drain_opcodes(&srx).contains(&ServerOpcodes::SocketGemsSuccess));
    let ench2 = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&chest_guid)
                .unwrap()
                .data()
                .enchantments[EnchantmentSlot::EnhancementSocket3 as usize]
                .id
        })
        .unwrap();
    assert_eq!(ench2, 3522);
}

#[tokio::test]
async fn remove_new_item_read_item_wrap_item_and_use_critter_item_parity() {
    let player_guid = ObjectGuid::create_player(0, 57_003);
    const WRAPPER_RED: u32 = 5042;
    const WRAPPED_RED: u32 = 5043;
    const GIFT_SWORD: u32 = 12_345;
    const SOULBOUND_SWORD: u32 = 12_346;
    const BOOK_ITEM: u32 = 12_347;
    const CRITTER_ITEM: u32 = 44_984;
    const CRITTER_SPELL: i32 = 61_348;

    let item_store = Arc::new(ItemStore::from_records([
        make_item_entry(WRAPPER_RED, 0),
        make_item_entry(GIFT_SWORD, 13),
        make_item_entry(SOULBOUND_SWORD, 13),
        make_item_entry(BOOK_ITEM, 0),
        make_item_entry(CRITTER_ITEM, 0),
    ]));
    let stats_store = Arc::new(
        ItemStatsStore::from_sparse_templates([
            (
                WRAPPER_RED,
                make_sparse(ItemFlags::IS_WRAPPER.bits() as u32, 20, 0, 0, 0),
            ),
            (GIFT_SWORD, make_sparse(0, 1, 0, 0, 13)),
            (SOULBOUND_SWORD, make_sparse(0, 1, 0, 0, 13)),
            (BOOK_ITEM, make_sparse(0, 1, 0, 0, 0)),
            (CRITTER_ITEM, make_sparse(0, 1, 0, 0, 0)),
        ])
        .with_page_ids([(BOOK_ITEM, 901)]),
    );
    let effect_store = Arc::new(ItemEffectStore::from_entries([ItemEffectEntry {
        id: 1,
        legacy_slot_index: 0,
        trigger_type: 6, // ITEM_SPELLTRIGGER_ON_LEARN
        charges: -1,
        cooldown_msec: 0,
        category_cooldown_msec: 0,
        spell_category_id: 0,
        spell_id: CRITTER_SPELL,
        chr_specialization_id: 0,
        parent_item_id: CRITTER_ITEM,
    }]));
    let species_store = Arc::new(BattlePetSpeciesStore::from_entries([
        BattlePetSpeciesEntry {
            id: 211,
            description: String::new(),
            source_text: String::new(),
            creature_id: 32_589,
            summon_spell_id: CRITTER_SPELL,
            icon_file_data_id: 0,
            pet_type_enum: 4,
            flags: wow_data::BATTLE_PET_SPECIES_FLAG_WELL_KNOWN_LIKE_CPP,
            source_type_enum: 0,
            card_ui_model_scene_id: 0,
            loadout_ui_model_scene_id: 0,
        },
    ]));

    let (mut session, srx, rrx) = build_session(
        player_guid,
        item_store,
        stats_store,
        None,
        None,
        Some(effect_store),
        None,
    );
    let bp_persistence = Arc::new(FakeBattlePetPersistence::new());
    let bp_registry = Arc::new(
        BattlePetAccountRegistryLikeCpp::new_with_persistence_like_cpp(
            Arc::clone(&bp_persistence) as _,
            species_store,
            Arc::new(BattlePetBreedQualityStore::from_entries([
                BattlePetBreedQualityEntry {
                    id: 1,
                    state_multiplier: 1.0,
                    quality_enum: 0,
                },
            ])),
            Arc::new(BattlePetBreedStateStore::from_entries([
                BattlePetBreedStateEntry {
                    id: 1,
                    battle_pet_state_id: 18,
                    value: 10,
                    battle_pet_breed_id: 3,
                },
            ])),
            Arc::new(BattlePetSpeciesStateStore::from_entries([
                BattlePetSpeciesStateEntry {
                    id: 1,
                    battle_pet_state_id: 18,
                    value: 10,
                    battle_pet_species_id: 211,
                },
            ])),
            Arc::new(BattlePetXpGameTableLikeCpp::from_rows([])),
            1,
            1,
        ),
    );
    session.set_battle_pet_account_attachment_like_cpp(
        bp_registry
            .attach_like_cpp(player_guid.counter() as u32)
            .await
            .unwrap(),
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let s0 = INVENTORY_SLOT_ITEM_START;
    let s1 = INVENTORY_SLOT_ITEM_START + 1;
    let s2 = INVENTORY_SLOT_ITEM_START + 2;
    let s3 = INVENTORY_SLOT_ITEM_START + 3;
    let s4 = INVENTORY_SLOT_ITEM_START + 4;
    let wrap_guid = ObjectGuid::create_item(0, 57_300);
    let sword_guid = ObjectGuid::create_item(0, 57_301);
    let bound_guid = ObjectGuid::create_item(0, 57_302);
    let book_guid = ObjectGuid::create_item(0, 57_303);
    let critter_guid = ObjectGuid::create_item(0, 57_304);

    add_top_level_item(
        &mut session,
        player_guid,
        s0,
        wrap_guid,
        WRAPPER_RED,
        2,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        s1,
        sword_guid,
        GIFT_SWORD,
        1,
        ItemFieldFlags::NEW_ITEM,
    );
    add_top_level_item(
        &mut session,
        player_guid,
        s2,
        bound_guid,
        SOULBOUND_SWORD,
        1,
        ItemFieldFlags::SOULBOUND,
    );
    add_top_level_item(
        &mut session,
        player_guid,
        s3,
        book_guid,
        BOOK_ITEM,
        1,
        ItemFieldFlags::empty(),
    );
    add_top_level_item(
        &mut session,
        player_guid,
        s4,
        critter_guid,
        CRITTER_ITEM,
        1,
        ItemFieldFlags::empty(),
    );

    // 1. CMSG_REMOVE_NEW_ITEM clears ItemFieldFlags::NEW_ITEM and emits UpdateObject.
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&sword_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::RemoveNewItem,
        WorldPacket::from_bytes(w.data()),
    )
    .await;
    let has_new_after = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .get(&sword_guid)
                .unwrap()
                .has_item_flag(ItemFieldFlags::NEW_ITEM)
        })
        .unwrap();
    assert!(!has_new_after);
    assert!(drain_opcodes(&srx).contains(&ServerOpcodes::UpdateObject));

    // 2. CMSG_READ_ITEM: book (page_id = 901) succeeds with ReadItemResultOk; sword (no page_id) fails.
    let mut w = WorldPacket::new_empty();
    w.write_uint8(INVENTORY_SLOT_BAG_0);
    w.write_uint8(s3);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ReadItem,
        WorldPacket::from_bytes(w.data()),
    )
    .await;
    assert!(drain_opcodes(&rrx).contains(&ServerOpcodes::ReadItemResultOk));

    let mut w = WorldPacket::new_empty();
    w.write_uint8(INVENTORY_SLOT_BAG_0);
    w.write_uint8(s1);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::ReadItem,
        WorldPacket::from_bytes(w.data()),
    )
    .await;
    let ops = [drain_opcodes(&srx), drain_opcodes(&rrx)].concat();
    assert!(ops.contains(&ServerOpcodes::InventoryChangeFailure));

    // 3. CMSG_WRAP_ITEM: rejects soulbound sword; succeeds on BoE sword (5042 -> 5043, gift_creator, WRAPPED, consumes 1 wrapper).
    let make_wrap_pkt = |g_slot: u8, t_slot: u8| {
        let mut w = WorldPacket::new_empty();
        w.write_bits(2, 2);
        w.flush_bits();
        w.write_uint8(INVENTORY_SLOT_BAG_0);
        w.write_uint8(g_slot);
        w.write_uint8(INVENTORY_SLOT_BAG_0);
        w.write_uint8(t_slot);
        WorldPacket::from_bytes(w.data())
    };
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::WrapItem,
        make_wrap_pkt(s0, s2),
    )
    .await;
    let ops = [drain_opcodes(&srx), drain_opcodes(&rrx)].concat();
    assert!(
        ops.contains(&ServerOpcodes::InventoryChangeFailure),
        "Soulbound item must not be wrappable"
    );

    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::WrapItem,
        make_wrap_pkt(s0, s1),
    )
    .await;
    let (wrapped_entry, gift_creator, is_wrapped, wrap_remaining) =
        SessionHubHostLikeCpp::core(&session)
            .with_owned_player_like_cpp(|p| {
                let rt = p.inventory_runtime_like_cpp();
                let item = rt.item_objects().get(&sword_guid).unwrap();
                (
                    item.object().entry(),
                    item.data().gift_creator,
                    item.is_wrapped(),
                    rt.item_objects().get(&wrap_guid).unwrap().count(),
                )
            })
            .unwrap();
    assert_eq!(wrapped_entry, WRAPPED_RED);
    assert_eq!(gift_creator, player_guid);
    assert!(is_wrapped);
    assert_eq!(wrap_remaining, 1);

    // 4. CMSG_USE_CRITTER_ITEM: learns BattlePetSpecies 211 and destroys critter item.
    let mut w = WorldPacket::new_empty();
    w.write_packed_guid(&critter_guid);
    dispatch(
        &mut session,
        &catalogs,
        ClientOpcodes::UseCritterItem,
        WorldPacket::from_bytes(w.data()),
    )
    .await;
    let critter_exists = SessionHubHostLikeCpp::core(&session)
        .with_owned_player_like_cpp(|p| {
            p.inventory_runtime_like_cpp()
                .item_objects()
                .contains_key(&critter_guid)
        })
        .unwrap();
    assert!(
        !critter_exists,
        "UseCritterItem must destroy the critter item"
    );
    assert!(drain_opcodes(&rrx).contains(&ServerOpcodes::BattlePetUpdates));
    assert_eq!(bp_persistence.pets.lock().unwrap().len(), 1);
    assert_eq!(bp_persistence.pets.lock().unwrap()[0].species, 211);
}

struct FakeBattlePetLease {
    held: Arc<AtomicBool>,
    fence: u64,
}
impl Drop for FakeBattlePetLease {
    fn drop(&mut self) {
        self.held.store(false, Ordering::Release);
    }
}
impl BattlePetProcessLeaseLikeCpp for FakeBattlePetLease {
    fn fence_like_cpp(&self) -> u64 {
        self.fence
    }
    fn is_valid_like_cpp(&self) -> bool {
        self.held.load(Ordering::Acquire)
    }
}

struct FakeBattlePetPersistence {
    held: Arc<AtomicBool>,
    fence: AtomicU64,
    next_guid: AtomicU64,
    pets: Mutex<Vec<DurableBattlePetRowLikeCpp>>,
    slots: Mutex<Vec<DurableBattlePetSlotLikeCpp>>,
}
impl FakeBattlePetPersistence {
    fn new() -> Self {
        let slots = (0..3)
            .map(|index| DurableBattlePetSlotLikeCpp {
                index,
                pet_guid_counter: None,
                locked: false,
            })
            .collect();
        Self {
            held: Arc::new(AtomicBool::new(false)),
            fence: AtomicU64::new(0),
            next_guid: AtomicU64::new(100),
            pets: Mutex::new(Vec::new()),
            slots: Mutex::new(slots),
        }
    }
}
impl BattlePetAccountPersistencePortLikeCpp for FakeBattlePetPersistence {
    fn try_acquire_process_lease<'a>(
        &'a self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<Option<Box<dyn BattlePetProcessLeaseLikeCpp>>, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            Ok(self
                .held
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
                .then(|| {
                    let fence = self.fence.fetch_add(1, Ordering::AcqRel) + 1;
                    Box::new(FakeBattlePetLease {
                        held: Arc::clone(&self.held),
                        fence,
                    }) as Box<dyn BattlePetProcessLeaseLikeCpp>
                }))
        })
    }
    fn load_account<'a>(
        &'a self,
        _account_id: u32,
        _realm_id: u16,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<LoadedBattlePetAccountLikeCpp, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            Ok(LoadedBattlePetAccountLikeCpp {
                pets: self.pets.lock().unwrap().clone(),
                slots: self.slots.lock().unwrap().clone(),
            })
        })
    }
    fn allocate_guid_counter_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move { Ok(self.next_guid.fetch_add(1, Ordering::AcqRel)) })
    }
    fn insert_pet_idempotently<'a>(
        &'a self,
        request: DurableBattlePetAddLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<PersistBattlePetAddOutcomeLikeCpp, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move {
            self.pets.lock().unwrap().push(request.pet);
            Ok(PersistBattlePetAddOutcomeLikeCpp::Inserted)
        })
    }
    fn lookup_add_request<'a>(
        &'a self,
        _account_id: u32,
        _request_key: BattlePetAddRequestKeyLikeCpp,
    ) -> PersistenceFutureLikeCpp<
        'a,
        Result<Option<DurableBattlePetAddReceiptLikeCpp>, BattlePetPersistenceErrorLikeCpp>,
    > {
        Box::pin(async move { Ok(None) })
    }
    fn update_pet<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        pet: DurableBattlePetRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            if let Some(existing) = self
                .pets
                .lock()
                .unwrap()
                .iter_mut()
                .find(|p| p.guid_counter == pet.guid_counter)
            {
                *existing = pet;
            }
            Ok(())
        })
    }
    fn delete_pet<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        pet_guid_counter: u64,
        _slots: Vec<DurableBattlePetSlotLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            self.pets
                .lock()
                .unwrap()
                .retain(|p| p.guid_counter != pet_guid_counter);
            Ok(())
        })
    }
    fn replace_slots<'a>(
        &'a self,
        _account_id: u32,
        _fence: u64,
        slots: Vec<DurableBattlePetSlotLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'a, Result<(), BattlePetPersistenceErrorLikeCpp>> {
        Box::pin(async move {
            *self.slots.lock().unwrap() = slots;
            Ok(())
        })
    }
}

#[test]
fn bank_and_item_misc_registration_exact_set_preserves_metadata() {
    let mut builder = wow_world::session::registry::WorldPacketHandlerRegistryBuilder::new();
    wow_world_inventory::register_bank_handlers_like_cpp(&mut builder).unwrap();
    let registry = builder.build();
    let expected = [
        (
            ClientOpcodes::ChangeBankBagSlotFlag,
            wow_handler::PacketProcessing::Inplace,
            "handle_change_bank_bag_slot_flag",
        ),
        (
            ClientOpcodes::SplitItem,
            wow_handler::PacketProcessing::Inplace,
            "handle_split_item",
        ),
        (
            ClientOpcodes::SocketGems,
            wow_handler::PacketProcessing::Inplace,
            "handle_socket_gems",
        ),
        (
            ClientOpcodes::ReadItem,
            wow_handler::PacketProcessing::Inplace,
            "handle_read_item",
        ),
        (
            ClientOpcodes::RemoveNewItem,
            wow_handler::PacketProcessing::Inplace,
            "handle_remove_new_item",
        ),
        (
            ClientOpcodes::WrapItem,
            wow_handler::PacketProcessing::ThreadUnsafe,
            "handle_wrap_item",
        ),
        (
            ClientOpcodes::UseCritterItem,
            wow_handler::PacketProcessing::ThreadUnsafe,
            "handle_use_critter_item",
        ),
    ];
    assert_eq!(registry.len(), expected.len());
    for (opcode, processing, name) in expected {
        let entry = registry.get(opcode).unwrap();
        assert_eq!(entry.status, wow_handler::SessionStatus::LoggedIn);
        assert_eq!(entry.processing, processing);
        assert_eq!(entry.handler_name, name);
    }
}
