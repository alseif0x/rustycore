// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#1438` compiled WITHOUT `cfg(test)`
//! or `test-fixtures`:
//! - Vendor sell preamble (`CANT_FIND_VENDOR`, `NO_SELL_VENDOR`, feign death
//!   removal) and `SMSG_BUY_FAILED` / `SMSG_SELL_RESPONSE` realm routing.
//! - Selling an equipped item (`slot < 19`), startup `ItemSparse` hotfix sell
//!   price overlay + `RecordRemoved` erasure, and `MoneyEarnedFromSales` /
//!   `SellItemsToVendors` criteria updates (`ItemHandler.cpp:365-485`).
//! - TraitConfig unresolved-tree normalization (keeping granted-rank-only
//!   entries, rejecting spent entries in `trait_authority_complete_like_cpp`,
//!   and keeping login-normalized configs `Unchanged` for `_SaveTraits`).

use std::sync::{Arc, Mutex};

use wow_constants::{
    CreatureFlagsExtra, DeathState, InventoryType, ItemBondingType, ItemClass, ItemContext,
    NPCFlags1, SellResult, ServerOpcodes, UnitState,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::item::stats::ItemSparseTemplateEntry;
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::skill_talent::SkillLineXTraitTreeStore;
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::trait_tree::{
    TraitCondStore, TraitCostEntry, TraitCostStore, TraitCurrencyEntry, TraitCurrencySourceStore,
    TraitCurrencyStore, TraitEdgeStore, TraitNodeEntry, TraitNodeEntryEntry, TraitNodeEntryStore,
    TraitNodeEntryXTraitCondStore, TraitNodeEntryXTraitCostStore, TraitNodeGroupStore,
    TraitNodeGroupXTraitCondStore, TraitNodeGroupXTraitCostStore, TraitNodeGroupXTraitNodeStore,
    TraitNodeStore, TraitNodeXTraitCondStore, TraitNodeXTraitCostEntry, TraitNodeXTraitCostStore,
    TraitNodeXTraitNodeEntryEntry, TraitNodeXTraitNodeEntryStore, TraitTreeEntry,
    TraitTreeLoadoutEntryStore, TraitTreeLoadoutStore, TraitTreeSkillLineIndexLikeCpp,
    TraitTreeStore, TraitTreeXTraitCostStore, TraitTreeXTraitCurrencyEntry,
    TraitTreeXTraitCurrencyStore,
};
use wow_data::{
    Db2HotfixRemovalStoreLikeCpp, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, ItemRecord,
    ItemStatsStore, ItemStore, MapEntry, MapStore, SpecSetMemberStore,
};
use wow_entities::{
    AuraApplicationLikeCpp, BUYBACK_SLOT_START, Creature, MapObjectRecord, Player,
    PlayerInventoryItem, PlayerTraitConfigSaveState, PlayerTraitConfigState,
    RepresentedAuraEffectLikeCpp,
};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{SellItem, SellResponse};
use wow_packet::packets::update::{TraitConfigCreateData, TraitEntryCreateData};
use wow_persistence::{
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, PlayerMoneyTransactionOutcomeLikeCpp,
    VendorRefundCleanupPersistenceLikeCpp, VendorTradePersistencePortLikeCpp,
    VendorTradePersistenceRequestLikeCpp,
};
use wow_world::session::WorldSession;
use wow_world::session::registry::build_dispatch_table;
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_inventory::{
    RepresentedVendorSaleCriteriaEventLikeCpp, VendorSessionHostLikeCpp,
    handle_sell_item_with_generator_like_cpp,
};

const MAP_ID: u32 = 0;
const ITEM_SPARSE_HASH: u32 = 0x919B_E54E;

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

fn creature_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, MAP_ID as u16, 0, entry, counter)
}

fn spawn_vendor(
    map: &mut wow_map::Map,
    guid: ObjectGuid,
    entry: u32,
    npc_flags: u32,
    flags_extra: u32,
) {
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
    creature.unit_mut().world_mut().object_mut().add_to_world();
    creature.unit_mut().set_death_state(DeathState::Alive);
    creature.unit_mut().set_max_health(100);
    creature.unit_mut().set_health(100);
    creature.unit_mut().set_npc_flags_like_cpp(npc_flags);
    creature.unit_mut().set_faction(35);
    creature.set_ai_identity_runtime(entry, 35, npc_flags, 0);
    creature.set_flags_extra_runtime_like_cpp(flags_extra);
    map.insert_map_object_record(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
}

fn sparse_template(sell_price: u32, inventory_type: InventoryType) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable: 1,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price,
        buy_price: sell_price.saturating_mul(4),
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
        max_durability: 50,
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
        inventory_type: inventory_type as i8,
    }
}

fn item_record(id: u32, inventory_type: InventoryType) -> ItemRecord {
    ItemRecord {
        id,
        class_id: ItemClass::Weapon as u8,
        subclass_id: 0,
        material: 1,
        inventory_type: inventory_type as i8,
        sheathe_type: 1,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

struct VendorTestFixture {
    session: WorldSession,
    manager: Arc<Mutex<MapManager>>,
    handle: PlayerHandle,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    normal_vendor: ObjectGuid,
    no_sell_vendor: ObjectGuid,
}

impl VendorTestFixture {
    fn new(feign_death: bool) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            77,
            "VendorParity".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            packet_rx,
            send_tx,
            build_dispatch_table(),
        );

        let player_guid = ObjectGuid::create_player(1, 9101);
        let normal_vendor = creature_guid(9102, 9102);
        let no_sell_vendor = creature_guid(9103, 9103);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(MAP_ID, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_health(100);
            player.unit_mut().set_level(80);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(3);
            player.unit_mut().set_faction(1);
            player.set_money(1_000);
            player.set_inventory_slot_count(16);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
            if feign_death {
                player.unit_mut().add_unit_state(UnitState::DIED.bits());
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .insert_runtime_application_like_cpp(AuraApplicationLikeCpp {
                        spell_id: 5384,
                        difficulty_id: 0,
                        caster_guid: player_guid,
                        slot: 0,
                        duration_total: 360_000,
                        duration_remaining: 360_000,
                        stack_count: 1,
                        aura_flags: 0x01,
                        effect_mask: 0x01,
                        aura_interrupt_flags: 0,
                        aura_interrupt_flags2: 0,
                        represented_effect: Some(RepresentedAuraEffectLikeCpp::FeignDeath),
                        represented_amount: 0,
                        represented_effect_amounts: Vec::new(),
                        represented_misc_value: None,
                        represented_multiplier: 1.0,
                        applied_at: std::time::Instant::now(),
                    });
            }
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();

            spawn_vendor(
                map.map_mut(),
                normal_vendor,
                9102,
                NPCFlags1::VENDOR.bits(),
                0,
            );
            spawn_vendor(
                map.map_mut(),
                no_sell_vendor,
                9103,
                NPCFlags1::VENDOR.bits(),
                CreatureFlagsExtra::NO_SELL_VENDOR.bits(),
            );
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
        }
        session.set_state(SessionState::LoggedIn);
        CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
            .set_vendor_trade_persistence_port_like_cpp(Arc::new(CommitVendorTradePort));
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
        let mut spell_store =
            wow_world_test_support::spell_catalog::canonical_spell_store([(5384_u32, 0)]);
        spell_store.insert(
            5384,
            SpellInfo {
                spell_id: 5384,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_APPLY_AURA,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(65), // SPELL_AURA_FEIGN_DEATH
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: 65,
                    ..Default::default()
                }],
            },
        );
        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([SpellCategoriesEntry {
                id: 1,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type: 0,
                start_recovery_category: 0,
                charge_category: 0,
                spell_id: 5384,
            }]),
            SpellMiscStore::from_entries([SpellMiscEntry {
                id: 1,
                attributes: [0; 15],
                difficulty_id: 0,
                casting_time_index: 0,
                spell_id: 5384,
                ..Default::default()
            }]),
            SpellEffectDb2Store::from_entries([SpellEffectDb2Entry {
                id: 1,
                effect_aura: 65,
                difficulty_id: 0,
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA as u32,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura_period: 0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: 0,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 1.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_base_points: 0,
                effect_die_sides: 0,
                effect_misc_value: [0; 2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [1, 0],
                spell_id: 5384,
            }]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        );
        spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
        session.set_spell_store(Arc::new(spell_store));
        session.set_faction_template_store(Arc::new(FactionTemplateStore::from_entries([
            FactionTemplateEntry {
                id: 1,
                faction: 1,
                flags: 0,
                faction_group: 2,
                friend_group: 2,
                enemy_group: 4,
                enemies: [0; 8],
                friend: [0; 8],
            },
            FactionTemplateEntry {
                id: 35,
                faction: 35,
                flags: 0,
                faction_group: 1,
                friend_group: 7,
                enemy_group: 0,
                enemies: [0; 8],
                friend: [0; 8],
            },
        ])));

        let overlaid_stats = ItemStatsStore::from_sparse_templates([
            (5001, sparse_template(100, InventoryType::WeaponMainhand)),
            (5002, sparse_template(200, InventoryType::WeaponOffhand)),
        ])
        .with_table_hash_like_cpp(ITEM_SPARSE_HASH)
        .apply_hotfix_sell_price_overlays_like_cpp(
            [(5001, 250)],
            [(5001, 400)],
            &Db2HotfixRemovalStoreLikeCpp::from_status_rows_like_cpp([(
                ITEM_SPARSE_HASH,
                5002,
                2, // RecordRemoved
            )]),
        )
        .unwrap();
        session.set_item_stats_store(Arc::new(overlaid_stats));
        session.set_item_store(Arc::new(ItemStore::from_records([
            item_record(5001, InventoryType::WeaponMainhand),
            item_record(5002, InventoryType::WeaponOffhand),
        ])));

        Self {
            session,
            manager,
            handle,
            send_rx,
            player_guid,
            normal_vendor,
            no_sell_vendor,
        }
    }

    fn equip_item(&mut self, slot: u8, entry_id: u32, db_guid: u64) -> ObjectGuid {
        let item_guid = ObjectGuid::create_item(1, db_guid as i64);
        let runtime_item = <WorldSession as VendorSessionHostLikeCpp>::make_inventory_item_object(
            &self.session,
            item_guid,
            entry_id,
            self.player_guid,
            1,
            50,
            ItemContext::None,
            slot,
        );
        let mut mgr = self.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(self.handle, |player| {
            player
                .inventory_runtime_mut_like_cpp()
                .store_item_in_slot_like_cpp(
                    slot,
                    PlayerInventoryItem {
                        guid: item_guid,
                        entry_id,
                        db_guid,
                        inventory_type: Some(InventoryType::WeaponMainhand as u8),
                    },
                );
            player
                .inventory_runtime_mut_like_cpp()
                .store_item_object_like_cpp(runtime_item);
        })
        .unwrap();
        item_guid
    }

    fn drain_packets(&self) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        while let Ok(pkt) = self.send_rx.try_recv() {
            packets.push(pkt);
        }
        packets
    }
}

#[tokio::test]
async fn sell_preamble_rejects_missing_and_no_sell_vendors_and_removes_feign_death() {
    let mut fixture = VendorTestFixture::new(true);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 100);
    let missing_item = ObjectGuid::create_item(1, 555);

    // 1. Missing vendor -> CANT_FIND_VENDOR with empty vendor GUID.
    handle_sell_item_with_generator_like_cpp(
        &mut fixture.session,
        &item_gen,
        SellItem {
            vendor_guid: creature_guid(9999, 9999),
            item_guid: missing_item,
            amount: 1,
        },
    )
    .await;
    let packets = fixture.drain_packets();
    assert_eq!(
        packets,
        vec![
            SellResponse::error(ObjectGuid::EMPTY, missing_item, SellResult::CantFindVendor)
                .to_bytes()
        ]
    );

    // 2. NO_SELL_VENDOR -> CANT_SELL_TO_THIS_MERCHANT with vendor GUID; feign death still active.
    handle_sell_item_with_generator_like_cpp(
        &mut fixture.session,
        &item_gen,
        SellItem {
            vendor_guid: fixture.no_sell_vendor,
            item_guid: missing_item,
            amount: 1,
        },
    )
    .await;
    let packets = fixture.drain_packets();
    assert_eq!(
        packets,
        vec![
            SellResponse::error(
                fixture.no_sell_vendor,
                missing_item,
                SellResult::CantSellToThisMerchant
            )
            .to_bytes()
        ]
    );
    {
        let mgr = fixture.manager.lock().unwrap();
        let died = mgr
            .with_player_like_cpp(fixture.handle, |player| {
                player.unit().has_unit_state(UnitState::DIED.bits())
            })
            .unwrap();
        assert!(died, "rejected NO_SELL_VENDOR must not remove feign death");
    }

    // 3. Valid vendor -> removes feign death before item lookup -> CANT_FIND_ITEM.
    handle_sell_item_with_generator_like_cpp(
        &mut fixture.session,
        &item_gen,
        SellItem {
            vendor_guid: fixture.normal_vendor,
            item_guid: missing_item,
            amount: 1,
        },
    )
    .await;
    let packets = fixture.drain_packets();
    assert!(
        packets.contains(
            &SellResponse::error(
                fixture.normal_vendor,
                missing_item,
                SellResult::CantFindItem
            )
            .to_bytes()
        ),
        "missing item after valid vendor must send CantFindItem"
    );
    {
        let mgr = fixture.manager.lock().unwrap();
        let (died, auras_empty) = mgr
            .with_player_like_cpp(fixture.handle, |player| {
                (
                    player.unit().has_unit_state(UnitState::DIED.bits()),
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .runtime_applications_like_cpp()
                        .is_empty(),
                )
            })
            .unwrap();
        assert!(
            !died,
            "valid vendor sell must clear feign death UNIT_STATE_DIED"
        );
        assert!(
            auras_empty,
            "valid vendor sell must remove SPELL_AURA_FEIGN_DEATH"
        );
    }
}

#[tokio::test]
async fn selling_equipped_item_uses_hotfix_price_clears_slot_and_records_criteria_like_cpp() {
    let mut fixture = VendorTestFixture::new(false);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 200);

    // Slot 15 (main-hand weapon, slot < 19): hotfix custom SellPrice = 400 (DB2 was 100).
    let equipped_guid = fixture.equip_item(15, 5001, 5001);
    // Slot 16 (off-hand weapon): erased by RecordRemoved -> CantFindItem.
    let removed_guid = fixture.equip_item(16, 5002, 5002);

    handle_sell_item_with_generator_like_cpp(
        &mut fixture.session,
        &item_gen,
        SellItem {
            vendor_guid: fixture.normal_vendor,
            item_guid: removed_guid,
            amount: 1,
        },
    )
    .await;
    assert_eq!(
        fixture.drain_packets(),
        vec![
            SellResponse::error(
                fixture.normal_vendor,
                removed_guid,
                SellResult::CantFindItem
            )
            .to_bytes()
        ],
        "ItemSparse record removed by hotfix_data must fail with CantFindItem"
    );

    handle_sell_item_with_generator_like_cpp(
        &mut fixture.session,
        &item_gen,
        SellItem {
            vendor_guid: fixture.normal_vendor,
            item_guid: equipped_guid,
            amount: 1,
        },
    )
    .await;
    let packets = fixture.drain_packets();
    assert!(
        packets.iter().all(|pkt| {
            u16::from_le_bytes([pkt[0], pkt[1]]) != ServerOpcodes::SellResponse as u16
        }),
        "selling an equipped item must succeed without SMSG_SELL_RESPONSE error"
    );
    assert!(
        packets
            .iter()
            .any(|pkt| u16::from_le_bytes([pkt[0], pkt[1]]) == ServerOpcodes::UpdateObject as u16),
        "successful sale must publish UpdateObject values"
    );

    {
        let mgr = fixture.manager.lock().unwrap();
        let (money, slot15_empty, buyback_guid) = mgr
            .with_player_like_cpp(fixture.handle, |player| {
                (
                    player.money(),
                    player
                        .inventory_runtime_like_cpp()
                        .inventory_items()
                        .get(&15)
                        .is_none(),
                    player
                        .inventory_runtime_like_cpp()
                        .buyback_items()
                        .get(&BUYBACK_SLOT_START)
                        .map(|item| item.guid),
                )
            })
            .unwrap();
        assert_eq!(
            money, 1_400,
            "sale must credit custom hotfix sell price (400), not DB2 price (100)"
        );
        assert!(slot15_empty, "equipped slot 15 must be emptied after sale");
        assert_eq!(
            buyback_guid,
            Some(equipped_guid),
            "sold equipped item must move into buyback slot"
        );
    }

    let (inventory, _) =
        <WorldSession as VendorSessionHostLikeCpp>::split_inventory_mut(&mut fixture.session);
    assert_eq!(
        inventory.represented_vendor_sale_criteria_events_like_cpp(),
        &[
            RepresentedVendorSaleCriteriaEventLikeCpp::MoneyEarnedFromSales { amount: 400 },
            RepresentedVendorSaleCriteriaEventLikeCpp::SellItemsToVendors { quantity: 1 },
        ],
        "ItemHandler.cpp:447-448 criteria events must fire in order"
    );
}

#[test]
fn unresolved_trait_config_keeps_granted_only_rejects_spent_and_stays_unchanged() {
    let mut fixture = VendorTestFixture::new(false);

    let trees = TraitTreeStore::from_entries([TraitTreeEntry {
        id: 10,
        trait_system_id: 7,
        unused1000_1: 0,
        first_trait_node_id: 100,
        player_condition_id: 0,
        flags: 0,
        unused1000_2: 0.0,
        unused1000_3: 0.0,
    }]);
    let nodes = TraitNodeStore::from_entries([TraitNodeEntry {
        id: 100,
        trait_tree_id: 10,
        pos_x: 0,
        pos_y: 0,
        node_type: 0,
        flags: 0,
    }]);
    let node_entries = TraitNodeEntryStore::from_entries([TraitNodeEntryEntry {
        id: 1000,
        trait_definition_id: 1,
        max_ranks: 1,
        node_entry_type: 0,
    }]);
    let index = TraitTreeSkillLineIndexLikeCpp::from_effective_stores_like_cpp(
        &SkillLineXTraitTreeStore::from_entries([]),
        &trees,
        |_| false,
        |_| Vec::new(),
    )
    .with_trait_graph_like_cpp(
        &trees,
        &nodes,
        &node_entries,
        &TraitNodeEntryXTraitCondStore::from_entries([]),
        &TraitNodeEntryXTraitCostStore::from_entries([]),
        &TraitNodeGroupStore::from_entries([]),
        &TraitNodeGroupXTraitCondStore::from_entries([]),
        &TraitNodeGroupXTraitCostStore::from_entries([]),
        &TraitNodeGroupXTraitNodeStore::from_entries([]),
        &TraitNodeXTraitCondStore::from_entries([]),
        &TraitNodeXTraitCostStore::from_entries([TraitNodeXTraitCostEntry {
            id: 1,
            trait_node_id: 100,
            trait_cost_id: 50,
        }]),
        &TraitNodeXTraitNodeEntryStore::from_entries([TraitNodeXTraitNodeEntryEntry {
            id: 1,
            trait_node_id: 100,
            trait_node_entry_id: 1000,
            index: 0,
        }]),
        &TraitEdgeStore::from_entries([]),
        &TraitCostStore::from_entries([TraitCostEntry {
            internal_name: String::new(),
            id: 50,
            amount: 1,
            trait_currency_id: 9,
        }]),
        &TraitCondStore::from_entries([]),
        &TraitTreeLoadoutStore::from_entries([]),
        &TraitTreeLoadoutEntryStore::from_entries([]),
        &TraitTreeXTraitCostStore::from_entries([]),
    )
    .with_trait_currency_data_like_cpp(
        &TraitCurrencyStore::from_entries([TraitCurrencyEntry {
            id: 9,
            currency_type: 2, // TraitSourced
            currency_types_id: 0,
            flags: 0,
            icon: 0,
        }]),
        &TraitCurrencySourceStore::from_entries([]),
        &TraitTreeXTraitCurrencyStore::from_entries([TraitTreeXTraitCurrencyEntry {
            id: 1,
            index: 0,
            trait_tree_id: 10,
            trait_currency_id: 9,
        }]),
        &SpecSetMemberStore::from_entries([]),
    );
    fixture
        .session
        .set_trait_tree_skill_line_index(Arc::new(index));

    // Config whose trait_system_id (99) has no resolved trees, carrying ONLY a granted-rank entry.
    let granted_only = TraitConfigCreateData {
        id: 1,
        config_type: 3,
        chr_specialization_id: 0,
        combat_config_flags: 0,
        local_identifier: 0,
        skill_line_id: 0,
        trait_system_id: 99,
        name: "unresolved-granted".into(),
        entries: vec![TraitEntryCreateData {
            trait_node_id: 100,
            trait_node_entry_id: 1000,
            rank: 0,
            granted_ranks: 1,
        }],
    };
    let normalized_granted = SessionHubHostLikeCpp::hub_ref(&fixture.session)
        .normalize_trait_configs_like_cpp(&[granted_only.clone()])
        .expect("graph loaded");
    assert_eq!(
        normalized_granted[0].entries, granted_only.entries,
        "C++ ValidateConfig keeps unresolved-tree configs whose entries are granted-rank-only"
    );
    assert!(
        SessionHubHostLikeCpp::hub_ref(&fixture.session).trait_authority_complete_like_cpp(
            &normalized_granted,
            &node_entries,
            fixture.player_guid,
        )
    );

    // Negative check: unresolved trees with non-empty spent (`rank > 0`) entries MUST fail authority.
    let spent_unresolved = TraitConfigCreateData {
        id: 2,
        config_type: 3,
        chr_specialization_id: 0,
        combat_config_flags: 0,
        local_identifier: 0,
        skill_line_id: 0,
        trait_system_id: 99,
        name: "unresolved-spent".into(),
        entries: vec![TraitEntryCreateData {
            trait_node_id: 100,
            trait_node_entry_id: 1000,
            rank: 1,
            granted_ranks: 0,
        }],
    };
    assert!(
        !SessionHubHostLikeCpp::hub_ref(&fixture.session).trait_authority_complete_like_cpp(
            &[spent_unresolved.clone()],
            &node_entries,
            fixture.player_guid,
        ),
        "unresolved trees with non-empty spent entries must return false"
    );
    let normalized_spent = SessionHubHostLikeCpp::hub_ref(&fixture.session)
        .normalize_trait_configs_like_cpp(&[spent_unresolved])
        .expect("graph loaded");
    assert!(
        normalized_spent[0].entries.is_empty(),
        "spending TraitSourced currency with no resolved trees fails ValidateConfig and empties entries"
    );

    // _SaveTraits hazard: login-normalized configs stay marked Unchanged.
    {
        let mut mgr = fixture.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fixture.handle, |player| {
            let spells = &mut player.gameplay_state_mut().spells;
            spells.replace_trait_config_rows_like_cpp(
                [(2, PlayerTraitConfigState::from((3, 0, 0)))]
                    .into_iter()
                    .collect(),
                true,
            );
            spells.set_trait_entry_rows_state_like_cpp(true, false);
        })
        .unwrap();
    }
    assert!(
        SessionHubHostLikeCpp::hub_mut(&mut fixture.session)
            .retain_loaded_trait_configs_like_cpp(&normalized_spent)
    );
    {
        let mgr = fixture.manager.lock().unwrap();
        let save_state = mgr
            .with_player_like_cpp(fixture.handle, |player| {
                player
                    .gameplay_state()
                    .spells
                    .trait_config_rows_like_cpp()
                    .get(&2)
                    .expect("hydrated config row")
                    .save_state
            })
            .unwrap();
        assert_eq!(
            save_state,
            PlayerTraitConfigSaveState::Unchanged,
            "login-normalized trait config must remain Unchanged for _SaveTraits"
        );
    }
}
