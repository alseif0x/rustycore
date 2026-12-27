// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.231 end-to-end live gameplay overlay integration tests:
//! 1. Live `game_event_npc_vendor` overlay through BOTH `handle_list_inventory`
//!    (`SMSG_VENDOR_INVENTORY`) and `handle_buy_item_with_generator_like_cpp` (`CMSG_BUY_ITEM`),
//!    verifying exact slot/muid alignment while active and disappearance once stopped.
//! 2. Live `game_event_creature_quest` and `game_event_gameobject_quest` starter overlays
//!    through quest-giver dialog status (`!`), quest menu preparation, GO questgiver use,
//!    and accept validation, verifying starters appear while active and vanish when stopped.
//! 3. Live `ConditionType::ActiveEvent` (`12`) evaluation via
//!    `is_area_trigger_client_conditions_met_for_player_like_cpp` automatically falling back
//!    to `global_game_event_control_port_like_cpp()` active event IDs.

use std::sync::{Arc, Mutex};

use wow_constants::{
    ConditionSourceType, ConditionType, DeathState, InventoryType, ItemBondingType, ItemClass,
    ItemVendorType, NPCFlags1, ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::stats::ItemSparseTemplateEntry;
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestStore, QuestTemplate,
};
use wow_data::{
    Condition, ConditionEntriesByTypeStore, DifficultyStore, ItemRecord, ItemStatsStore, ItemStore,
    MapEntry, MapStore,
};
use wow_entities::{Creature, GameObject, MapObjectRecord, Player, QuestgiverUseSource};
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::gossip::Hello;
use wow_packet::packets::misc::BuyItem;
use wow_packet::packets::quest::quest_giver_status;
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerMoneyTransactionOutcomeLikeCpp,
    VendorCatalogOutcomeLikeCpp, VendorCatalogPersistencePortLikeCpp, VendorCatalogRowLikeCpp,
    VendorRefundCleanupPersistenceLikeCpp, VendorTradePersistencePortLikeCpp,
    VendorTradePersistenceRequestLikeCpp,
};
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::game_event_runtime_bridge::{
    GameEventActiveVendorItemLikeCpp, GameEventControlResultLikeCpp, GameEventInfoSnapshotLikeCpp,
    GameEventRuntimeControlPortLikeCpp, install_global_game_event_control_port_like_cpp,
};
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_core::session::{
    FullPlayerConditionContextLikeCpp, SessionHubHostLikeCpp,
    is_area_trigger_client_conditions_met_for_player_like_cpp,
};
use wow_world_inventory::{handle_buy_item_with_generator_like_cpp, handle_list_inventory};
use wow_world_quest::{
    RepresentedQuestGiverStatusSourceLikeCpp,
    get_represented_quest_giver_status_with_catalog_like_cpp,
    represented_creature_quest_menu_items_like_cpp,
    represented_quest_giver_accept_source_allows_quest_like_cpp,
    use_represented_gameobject_questgiver_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const MAP_ID: u32 = 0;
const EVENT_ID: u16 = 24;
const VENDOR_ENTRY: u32 = 81_001;
const STATIC_ITEM_ID: u32 = 81_100;
const EVENT_ITEM_ID: u32 = 81_101;
const QUESTGIVER_NPC_ENTRY: u32 = 81_002;
const QUESTGIVER_GO_ENTRY: u32 = 81_003;
const EVENT_CREATURE_QUEST_ID: u32 = 81_201;
const EVENT_GO_QUEST_ID: u32 = 81_202;
const GAMEOBJECT_TYPE_QUESTGIVER: u8 = 2;

struct FakeOverlayEventPort {
    active: Mutex<bool>,
}

impl GameEventRuntimeControlPortLikeCpp for FakeOverlayEventPort {
    fn active_events_like_cpp(&self) -> Vec<(u16, String)> {
        if *self.active.lock().unwrap() {
            vec![(EVENT_ID, "Brewfest Overlay Test".into())]
        } else {
            Vec::new()
        }
    }

    fn event_info_like_cpp(
        &self,
        _event_id: u16,
        _now_unix_secs: u64,
    ) -> Option<GameEventInfoSnapshotLikeCpp> {
        None
    }

    fn start_event_like_cpp(
        &self,
        event_id: u16,
        _now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp {
        *self.active.lock().unwrap() = true;
        GameEventControlResultLikeCpp::Started {
            event_id,
            description: "Brewfest Overlay Test".into(),
        }
    }

    fn stop_event_like_cpp(
        &self,
        event_id: u16,
        _now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp {
        *self.active.lock().unwrap() = false;
        GameEventControlResultLikeCpp::Stopped {
            event_id,
            description: "Brewfest Overlay Test".into(),
        }
    }

    fn active_world_state_updates_like_cpp(&self) -> Vec<(i32, i32)> {
        Vec::new()
    }

    fn world_state_updates_for_event_like_cpp(&self, _event_id: u16) -> Vec<(i32, i32)> {
        Vec::new()
    }

    fn active_npc_vendor_items_like_cpp(
        &self,
        creature_entry: u32,
    ) -> Vec<GameEventActiveVendorItemLikeCpp> {
        if *self.active.lock().unwrap() && creature_entry == VENDOR_ENTRY {
            vec![GameEventActiveVendorItemLikeCpp {
                item: EVENT_ITEM_ID,
                maxcount: 0,
                incrtime: 0,
                extended_cost: 0,
                vendor_type: ItemVendorType::Item as u8,
                player_condition_id: 0,
                ignore_filtering: false,
            }]
        } else {
            Vec::new()
        }
    }

    fn active_quest_ids_for_giver_like_cpp(
        &self,
        is_gameobject: bool,
        giver_entry: u32,
    ) -> Vec<u32> {
        if !*self.active.lock().unwrap() {
            return Vec::new();
        }
        if !is_gameobject && giver_entry == QUESTGIVER_NPC_ENTRY {
            vec![EVENT_CREATURE_QUEST_ID]
        } else if is_gameobject && giver_entry == QUESTGIVER_GO_ENTRY {
            vec![EVENT_GO_QUEST_ID]
        } else {
            Vec::new()
        }
    }
}

struct StaticVendorCatalogPort;

impl VendorCatalogPersistencePortLikeCpp for StaticVendorCatalogPort {
    fn load_vendor_rows_like_cpp(
        &self,
        _root_entry: u32,
        vendor_entry: u32,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<Vec<VendorCatalogRowLikeCpp>>>
    {
        let rows = if vendor_entry == VENDOR_ENTRY {
            vec![VendorCatalogRowLikeCpp {
                item_id: STATIC_ITEM_ID as i32,
                max_count: 0,
                extended_cost: 0,
                item_type: ItemVendorType::Item as u8,
                buy_price: 500,
                max_durability: 0,
                buy_count: 1,
                do_not_filter: false,
                incr_time: 0,
                player_condition_id: 0,
                has_vendor_conditions: false,
            }]
        } else {
            Vec::new()
        };
        Box::pin(async move { VendorCatalogOutcomeLikeCpp::Loaded(rows) })
    }

    fn load_creature_entry_by_spawn_like_cpp(
        &self,
        _spawn_guid: u64,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<u32>> {
        Box::pin(async { VendorCatalogOutcomeLikeCpp::Missing })
    }

    fn load_item_sell_price_like_cpp(
        &self,
        _item_entry: u32,
    ) -> PersistenceFutureLikeCpp<'_, VendorCatalogOutcomeLikeCpp<u64>> {
        Box::pin(async { VendorCatalogOutcomeLikeCpp::Missing })
    }
}

struct CommitVendorTradePort;

impl VendorTradePersistencePortLikeCpp for CommitVendorTradePort {
    fn persist_vendor_trade_like_cpp(
        &self,
        _request: VendorTradePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PlayerMoneyTransactionOutcomeLikeCpp> {
        Box::pin(async { PlayerMoneyTransactionOutcomeLikeCpp::Committed })
    }

    fn clear_refund_metadata_like_cpp(
        &self,
        _request: VendorRefundCleanupPersistenceLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn sparse_template(buy_price: u32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 20,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: buy_price / 4,
        buy_price,
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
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
        bonding: ItemBondingType::None as u8,
        container_slots: 0,
        inventory_type: InventoryType::NonEquip as i8,
    }
}

fn item_record(id: u32) -> ItemRecord {
    ItemRecord {
        id,
        class_id: ItemClass::Consumable as u8,
        subclass_id: 0,
        material: 0,
        inventory_type: InventoryType::NonEquip as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn quest_template(id: u32) -> QuestTemplate {
    QuestTemplate {
        id,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 0,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 0,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: format!("Holiday Quest {id}"),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: Vec::new(),
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 0,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    }
}

fn spawn_creature(
    map: &mut wow_map::Map,
    guid: ObjectGuid,
    entry: u32,
    npc_flags: u32,
    pos: Position,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().set_max_health(100);
    creature.unit_mut().set_health(100);
    creature.unit_mut().set_npc_flags_like_cpp(npc_flags);
    creature.set_npc_flags_runtime_like_cpp(npc_flags);
    creature.unit_mut().set_faction(35);
    creature.set_ai_identity_runtime(entry, 35, npc_flags, 0);
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn decode_vendor_inventory_item_ids(raw: &[u8]) -> Vec<(i32, i32)> {
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let _vendor_guid = pkt.read_packed_guid().expect("vendor_guid");
    let _reason = pkt.read_uint8().expect("reason");
    let count = pkt.read_int32().expect("item count");
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let _price = pkt.read_uint64().expect("price");
        let muid = pkt.read_int32().expect("muid");
        let _item_type = pkt.read_int32().expect("item_type");
        let _durability = pkt.read_int32().expect("durability");
        let _stack_count = pkt.read_int32().expect("stack_count");
        let _quantity = pkt.read_int32().expect("quantity");
        let _extended_cost = pkt.read_int32().expect("extended_cost");
        let _player_condition_failed = pkt.read_int32().expect("player_condition_failed");
        let _locked = pkt.read_bit().expect("locked");
        let _do_not_filter = pkt.read_bit().expect("do_not_filter");
        let _refundable = pkt.read_bit().expect("refundable");
        pkt.reset_bits();
        let item_id = pkt.read_int32().expect("item_id");
        let _seed = pkt.read_int32().expect("seed");
        let _prop_id = pkt.read_int32().expect("prop_id");
        let has_bonus = pkt.read_bit().expect("has_bonus");
        pkt.reset_bits();
        let mod_count = pkt.read_bits(6).expect("mod_count");
        pkt.reset_bits();
        assert!(!has_bonus && mod_count == 0);
        out.push((muid, item_id));
    }
    out
}

#[tokio::test]
async fn live_event_vendor_questgiver_and_active_event_condition_overlays_p2_231() {
    let event_port = Arc::new(FakeOverlayEventPort {
        active: Mutex::new(true),
    });
    install_global_game_event_control_port_like_cpp(Some(event_port.clone()));

    let origin = Position::new(10.0, 10.0, 0.0, 0.0);
    let player_guid = ObjectGuid::create_player(1, 9001);
    let vendor_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        MAP_ID as u16,
        0,
        VENDOR_ENTRY,
        101,
    );
    let quest_npc_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        MAP_ID as u16,
        0,
        QUESTGIVER_NPC_ENTRY,
        102,
    );
    let quest_go_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        MAP_ID as u16,
        0,
        QUESTGIVER_GO_ENTRY,
        103,
    );

    let manager = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let handle = {
        let mut player = Player::new(Some(9001), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_name("OverlayTester");
        player.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
        player.unit_mut().world_mut().relocate(origin);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_level(80);
        player.unit_mut().set_faction(1);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.set_money(10_000);
        player.set_inventory_slot_count(16);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        player.unit_mut().world_mut().object_mut().add_to_world();

        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_ID, 0);
        let h = mgr
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(MAP_ID, 0), origin)
            .unwrap();
        let map = mgr.find_map_mut(MAP_ID, 0).unwrap().map_mut();
        spawn_creature(
            map,
            vendor_guid,
            VENDOR_ENTRY,
            NPCFlags1::VENDOR.bits(),
            origin,
        );
        spawn_creature(
            map,
            quest_npc_guid,
            QUESTGIVER_NPC_ENTRY,
            NPCFlags1::QUEST_GIVER.bits(),
            origin,
        );
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(quest_go_guid);
        go.world_mut().object_mut().set_entry(QUESTGIVER_GO_ENTRY);
        go.world_mut().set_map(MAP_ID, 0).unwrap();
        go.world_mut().relocate(origin);
        go.set_go_type(GAMEOBJECT_TYPE_QUESTGIVER);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
        h
    };

    let (tx_inst, rx_inst) = flume::bounded(128);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        9001,
        "OverlayTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = MAP_ID as u16;
    }
    session.set_state(SessionState::LoggedIn);

    let item_store =
        ItemStore::from_records([item_record(STATIC_ITEM_ID), item_record(EVENT_ITEM_ID)]);
    let item_stats = ItemStatsStore::from_sparse_templates([
        (STATIC_ITEM_ID, sparse_template(500)),
        (EVENT_ITEM_ID, sparse_template(1_200)),
    ]);
    session.set_item_store(Arc::new(item_store));
    session.set_item_stats_store(Arc::new(item_stats));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: MAP_ID,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_vendor_catalog_persistence_port_like_cpp(Arc::new(StaticVendorCatalogPort));
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_vendor_trade_persistence_port_like_cpp(Arc::new(CommitVendorTradePort));

    let quest_store = Arc::new(QuestStore::from_template_rows_like_cpp(vec![
        quest_template(EVENT_CREATURE_QUEST_ID),
        quest_template(EVENT_GO_QUEST_ID),
    ]));
    session.set_quest_store(Arc::clone(&quest_store));

    // --- 1. Live game_event_npc_vendor listing + purchase while active ---
    handle_list_inventory(&mut session, Hello { unit: vendor_guid }).await;
    let vendor_pkt = rx_inst
        .try_iter()
        .find(|raw| u16::from_le_bytes([raw[0], raw[1]]) == ServerOpcodes::VendorInventory as u16)
        .expect("SMSG_VENDOR_INVENTORY must be sent");
    let listed_active = decode_vendor_inventory_item_ids(&vendor_pkt);
    assert_eq!(
        listed_active,
        vec![(1, STATIC_ITEM_ID as i32), (2, EVENT_ITEM_ID as i32)],
        "active game_event_npc_vendor item must appear immediately after static DB vendor rows"
    );

    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 50_000);
    handle_buy_item_with_generator_like_cpp(
        &mut session,
        &item_gen,
        BuyItem {
            vendor_guid,
            container_guid: ObjectGuid::EMPTY,
            quantity: 1,
            muid: 2,   // matches muid=2 from SMSG_VENDOR_INVENTORY
            slot: 255, // NULL_SLOT -> auto-place in backpack
            item_type: ItemVendorType::Item as i32,
            item_id: EVENT_ITEM_ID as i32,
        },
    )
    .await;
    {
        let mgr = manager.lock().unwrap();
        let (coinage, has_event_item) = mgr
            .with_player_like_cpp(handle, |p| {
                (
                    p.active_data().coinage,
                    p.inventory_item_counts_like_cpp()
                        .get(&EVENT_ITEM_ID)
                        .copied()
                        .unwrap_or(0)
                        >= 1,
                )
            })
            .expect("player present");
        assert_eq!(
            coinage,
            10_000 - 1_200,
            "buying event vendor item at muid 2 must deduct ItemSparse buy_price (1200)"
        );
        assert!(
            has_event_item,
            "purchased game_event_npc_vendor item must be in player inventory"
        );
    }

    // --- 2. Live game_event_{creature,gameobject}_quest overlays while active ---
    let npc_status_active = get_represented_quest_giver_status_with_catalog_like_cpp(
        &session,
        None,
        RepresentedQuestGiverStatusSourceLikeCpp::Creature {
            entry: QUESTGIVER_NPC_ENTRY,
        },
    );
    assert_ne!(
        npc_status_active & quest_giver_status::QUEST,
        0,
        "active game_event_creature_quest must light up creature questgiver status"
    );
    let go_status_active = get_represented_quest_giver_status_with_catalog_like_cpp(
        &session,
        None,
        RepresentedQuestGiverStatusSourceLikeCpp::GameObject {
            entry: QUESTGIVER_GO_ENTRY,
        },
    );
    assert_ne!(
        go_status_active & quest_giver_status::QUEST,
        0,
        "active game_event_gameobject_quest must light up GO questgiver status"
    );
    let npc_menu_ids: Vec<u32> = represented_creature_quest_menu_items_like_cpp(
        &session,
        &quest_store,
        QUESTGIVER_NPC_ENTRY,
    )
    .into_iter()
    .map(|item| item.quest.id)
    .collect();
    assert_eq!(npc_menu_ids, vec![EVENT_CREATURE_QUEST_ID]);
    while rx_inst.try_recv().is_ok() {}
    assert!(use_represented_gameobject_questgiver_like_cpp(
        &mut session,
        quest_go_guid,
        player_guid,
        QUESTGIVER_GO_ENTRY,
        QuestgiverUseSource { gossip_id: 0 },
    ));
    let go_opcodes: Vec<u16> = rx_inst
        .try_iter()
        .filter(|raw| raw.len() >= 2)
        .map(|raw| u16::from_le_bytes([raw[0], raw[1]]))
        .collect();
    assert!(
        go_opcodes.contains(&(ServerOpcodes::QuestGiverQuestDetails as u16))
            || go_opcodes.contains(&(ServerOpcodes::QuestGiverRequestItems as u16)),
        "using GO questgiver with active game_event_gameobject_quest must open quest dialog; got opcodes={go_opcodes:#x?}",
    );
    assert!(represented_quest_giver_accept_source_allows_quest_like_cpp(
        &session,
        quest_npc_guid,
        EVENT_CREATURE_QUEST_ID,
        &quest_store,
    ));
    wow_world_quest::QuestSessionHostLikeCpp::world_entities_mut(&mut session)
        .ensure_represented_gameobject_use_state_like_cpp(quest_go_guid)
        .go_type = Some(GAMEOBJECT_TYPE_QUESTGIVER);
    assert!(represented_quest_giver_accept_source_allows_quest_like_cpp(
        &session,
        quest_go_guid,
        EVENT_GO_QUEST_ID,
        &quest_store,
    ));

    // --- 3. Live ConditionType::ActiveEvent automatic fallback ---
    let trigger_id = 7_724_u32;
    let mut cond_store = ConditionEntriesByTypeStore::default();
    cond_store.add_condition_like_cpp(Condition {
        source_type: ConditionSourceType::AreaTriggerClientTriggered,
        source_group: 0,
        source_entry: trigger_id as i32,
        source_id: 0,
        else_group: 0,
        condition_type: ConditionType::ActiveEvent,
        condition_target: 0,
        condition_value1: u32::from(EVENT_ID),
        condition_value2: 0,
        condition_value3: 0,
        condition_string_value1: String::new(),
        negative_condition: false,
        error_type: 0,
        error_text_id: 0,
        script_id: 0,
        reference_id: 0,
    });
    let cond_ctx = FullPlayerConditionContextLikeCpp {
        active_event_ids: &[], // intentionally empty: must fall back to global event control port!
        ..Default::default()
    };
    {
        let mgr = manager.lock().unwrap();
        let met = mgr
            .with_player_like_cpp(handle, |p| {
                is_area_trigger_client_conditions_met_for_player_like_cpp(
                    &cond_store,
                    trigger_id,
                    p,
                    &cond_ctx,
                )
            })
            .expect("player present");
        assert!(
            met,
            "ConditionType::ActiveEvent(24) must pass when event 24 is active"
        );
    }

    // --- 4. Deactivate event: vendor item, questgiver overlays, and ActiveEvent condition all clear ---
    *event_port.active.lock().unwrap() = false;
    while rx_inst.try_recv().is_ok() {}
    handle_list_inventory(&mut session, Hello { unit: vendor_guid }).await;
    let vendor_pkt_inactive = rx_inst
        .try_iter()
        .find(|raw| u16::from_le_bytes([raw[0], raw[1]]) == ServerOpcodes::VendorInventory as u16)
        .expect("SMSG_VENDOR_INVENTORY after stop");
    assert_eq!(
        decode_vendor_inventory_item_ids(&vendor_pkt_inactive),
        vec![(1, STATIC_ITEM_ID as i32)],
        "event vendor item must vanish after event stops"
    );

    assert_eq!(
        get_represented_quest_giver_status_with_catalog_like_cpp(
            &session,
            None,
            RepresentedQuestGiverStatusSourceLikeCpp::Creature {
                entry: QUESTGIVER_NPC_ENTRY,
            },
        ),
        quest_giver_status::NONE
    );
    assert_eq!(
        get_represented_quest_giver_status_with_catalog_like_cpp(
            &session,
            None,
            RepresentedQuestGiverStatusSourceLikeCpp::GameObject {
                entry: QUESTGIVER_GO_ENTRY,
            },
        ),
        quest_giver_status::NONE
    );
    assert!(
        !represented_quest_giver_accept_source_allows_quest_like_cpp(
            &session,
            quest_npc_guid,
            EVENT_CREATURE_QUEST_ID,
            &quest_store,
        )
    );
    assert!(
        !represented_quest_giver_accept_source_allows_quest_like_cpp(
            &session,
            quest_go_guid,
            EVENT_GO_QUEST_ID,
            &quest_store,
        )
    );
    {
        let mgr = manager.lock().unwrap();
        let met = mgr
            .with_player_like_cpp(handle, |p| {
                is_area_trigger_client_conditions_met_for_player_like_cpp(
                    &cond_store,
                    trigger_id,
                    p,
                    &cond_ctx,
                )
            })
            .expect("player present");
        assert!(
            !met,
            "ConditionType::ActiveEvent(24) must fail after event 24 stops"
        );
    }

    install_global_game_event_control_port_like_cpp(None);
}
