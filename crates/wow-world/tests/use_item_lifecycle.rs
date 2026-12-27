// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for `CMSG_USE_ITEM` (`0x3298`) wired into the
//! shared spell cast and item consumption lifecycle (#36).

use std::sync::{Arc, Mutex};

use wow_constants::item::{
    InventoryResult, InventoryType, ItemBondingType, ItemClass, ItemContext, ItemSpelltriggerType,
};
use wow_constants::unit::UnitFlags;
use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, SpellCastResult};
use wow_core::{GameTime, ObjectGuid, Position};
use wow_data::item::{
    ItemEffectEntry, ItemEffectStore, ItemRecord, ItemSearchNameEntry, ItemSearchNameStore,
    ItemSparseTemplateEntry, ItemStatsStore, ItemStore,
};
use wow_data::spell::SpellInfo;
use wow_data::spell::attributes::SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL;
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL};
use wow_data::spell_db2::{
    SpellCastTimesEntry, SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
    SpellCategoriesStore, SpellCooldownsEntry, SpellCooldownsStore, SpellEffectDb2Entry,
    SpellEffectDb2Store, SpellInterruptsStore, SpellMiscEntry, SpellMiscStore,
    SpellPowerDifficultyStore, SpellPowerStore, SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, MapEntry, MapStore,
    SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp, SpellClassOptionsStore,
    SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellXSpellVisualStore,
};
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START, Item, ItemCreateInfo, MapObjectRecord, Player,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

const POTION_ITEM_ID: u32 = 118;
const POTION_SPELL_ID: i32 = 439;
const SCROLL_ITEM_ID: u32 = 3012;
const SCROLL_SPELL_ID: i32 = 8118;
const TRINKET_ITEM_ID: u32 = 19950;
const TRINKET_SPELL_ID: i32 = 24590;
const HEARTHSTONE_ITEM_ID: u32 = 6948;
const HEARTHSTONE_SPELL_ID: i32 = 8690;
const HIGH_LEVEL_ITEM_ID: u32 = 22829;
const HIGH_LEVEL_SPELL_ID: i32 = 28495;

struct UseItemFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
}

fn sparse_template(
    stackable: i32,
    bonding: ItemBondingType,
    inventory_type: InventoryType,
) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable,
        max_count: 0,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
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
        bonding: bonding as u8,
        container_slots: 0,
        inventory_type: inventory_type as i8,
    }
}

fn item_record(id: u32, class: ItemClass, inventory_type: InventoryType) -> ItemRecord {
    ItemRecord {
        id,
        class_id: class as u8,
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

fn make_spell_info(
    spell_id: i32,
    cast_time_ms: u32,
    recovery_time_ms: u32,
    effect_type: u32,
    base_points: i32,
    aura_type: i32,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms,
        cooldown_ms: 0,
        recovery_time_ms,
        effect_type,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: (aura_type != 0).then_some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: Vec::new(),
    }
}

fn build_use_item_packet(
    pack_slot: u8,
    slot: u8,
    cast_item: ObjectGuid,
    cast_id: ObjectGuid,
    spell_id: i32,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint8(pack_slot);
    pkt.write_uint8(slot);
    pkt.write_packed_guid(&cast_item);
    pkt.write_packed_guid(&cast_id);
    pkt.write_int32(0); // misc[0]
    pkt.write_int32(0); // misc[1]
    pkt.write_int32(spell_id);
    SpellCastVisual::default().write(&mut pkt);
    pkt.write_float(0.0); // pitch
    pkt.write_float(0.0); // speed
    pkt.write_packed_guid(&ObjectGuid::EMPTY); // crafting_npc
    pkt.write_uint32(0); // currencies_count
    pkt.write_uint32(0); // reagents_count
    pkt.write_uint32(0); // removed_mods_count
    pkt.write_bits(0, 5); // send_cast_flags
    pkt.write_bit(false); // has_move_update
    pkt.write_bits(0, 2); // weight_count
    pkt.write_bit(false); // has_crafting_order
    pkt.flush_bits();
    SpellTargetData::default().write(&mut pkt);
    pkt
}

impl UseItemFixture {
    fn new(player_level: u8) -> Self {
        let (_, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            1,
            "UseItemTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 5001);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(0, 0).unwrap();
            player
                .unit_mut()
                .world_mut()
                .relocate(Position::new(10.0, 10.0, 0.0, 0.0));
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_death_state(DeathState::Alive);
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_health(100);
            player.unit_mut().set_level(player_level);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.set_inventory_slot_count(16);
            player
                .inventory_runtime_mut_like_cpp()
                .set_equipment_inventory_authority_complete_like_cpp(true);
            player.set_currencies_loaded_like_cpp(true);
            player
                .unit_mut()
                .subsystems_mut()
                .spells
                .history
                .cooldowns_loaded = true;
            player
                .unit_mut()
                .subsystems_mut()
                .spells
                .history
                .charges_loaded = true;
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
        }
        session.set_state(SessionState::LoggedIn);

        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_currency_types_store(Arc::new(CurrencyTypesStore::from_entries([])));
        session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        wow_world::session::install_serverside_spell_catalog(
            &mut session,
            Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
        );
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });

        let specs = [
            (
                1u32,
                POTION_SPELL_ID,
                0u32,
                60_000u32,
                SPELL_EFFECT_HEAL,
                40i32,
                0i32,
                0u32,
            ),
            (2, SCROLL_SPELL_ID, 0, 0, SPELL_EFFECT_APPLY_AURA, 5, 4, 0),
            (
                3,
                TRINKET_SPELL_ID,
                0,
                120_000,
                SPELL_EFFECT_APPLY_AURA,
                50,
                4,
                0,
            ),
            (
                4,
                HEARTHSTONE_SPELL_ID,
                10_000,
                1_800_000,
                SPELL_EFFECT_APPLY_AURA,
                0,
                4,
                SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL,
            ),
            (
                5,
                HIGH_LEVEL_SPELL_ID,
                0,
                60_000,
                SPELL_EFFECT_HEAL,
                500,
                0,
                0,
            ),
        ];

        let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
            specs.iter().map(|(_, sid, ..)| (*sid as u32, 0)),
        );
        let mut categories = Vec::new();
        let mut miscs = Vec::new();
        let mut effects = Vec::new();
        let mut cooldowns = Vec::new();
        let mut cast_times = Vec::new();
        for (idx, sid, cast_ms, cd_ms, eff_type, bp, aura, attr0) in specs {
            spell_store.insert(
                sid,
                make_spell_info(sid, cast_ms, cd_ms, eff_type, bp, aura),
            );
            let mut attributes = [0i32; 15];
            attributes[0] = attr0 as i32;
            let casting_time_index = if cast_ms > 0 {
                cast_times.push(SpellCastTimesEntry {
                    id: idx,
                    base: cast_ms as i32,
                    per_level: 0,
                    minimum: cast_ms as i32,
                });
                idx as u16
            } else {
                0
            };
            categories.push(SpellCategoriesEntry {
                id: idx,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type: 0,
                start_recovery_category: 0,
                charge_category: 0,
                spell_id: sid as u32,
            });
            miscs.push(SpellMiscEntry {
                id: idx,
                attributes,
                difficulty_id: 0,
                casting_time_index,
                spell_id: sid as u32,
                ..Default::default()
            });
            effects.push(SpellEffectDb2Entry {
                id: idx,
                difficulty_id: 0,
                effect_index: 0,
                effect: eff_type,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura: aura as i16,
                effect_aura_period: 0,
                effect_base_points: bp,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_die_sides: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: 0,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 0.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_misc_value: [0; 2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [1, 0], // TARGET_UNIT_CASTER
                spell_id: sid as u32,
            });
            cooldowns.push(SpellCooldownsEntry {
                id: idx,
                difficulty_id: 0,
                category_recovery_time: 0,
                recovery_time: cd_ms as i32,
                spell_id: sid as u32,
                ..Default::default()
            });
        }
        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries(cast_times),
            SpellCooldownsStore::from_entries(cooldowns),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        );
        spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
        spell_store.install_effective_cast_costs_like_cpp(
            SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp([], []),
        );
        session.set_spell_store(Arc::new(spell_store));
        session.set_spell_chain_store(Arc::new(SpellChainStoreLikeCpp::default()));
        session.set_spell_group_store(Arc::new(SpellGroupStoreLikeCpp::default()));
        session
            .set_spell_group_stack_rule_store(Arc::new(SpellGroupStackRuleStoreLikeCpp::default()));
        assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));

        session.set_item_store(Arc::new(ItemStore::from_records([
            item_record(
                POTION_ITEM_ID,
                ItemClass::Consumable,
                InventoryType::NonEquip,
            ),
            item_record(
                SCROLL_ITEM_ID,
                ItemClass::Consumable,
                InventoryType::NonEquip,
            ),
            item_record(TRINKET_ITEM_ID, ItemClass::Armor, InventoryType::Trinket),
            item_record(
                HEARTHSTONE_ITEM_ID,
                ItemClass::Miscellaneous,
                InventoryType::NonEquip,
            ),
            item_record(
                HIGH_LEVEL_ITEM_ID,
                ItemClass::Consumable,
                InventoryType::NonEquip,
            ),
        ])));
        session.set_item_stats_store(Arc::new(ItemStatsStore::from_sparse_templates([
            (
                POTION_ITEM_ID,
                sparse_template(20, ItemBondingType::None, InventoryType::NonEquip),
            ),
            (
                SCROLL_ITEM_ID,
                sparse_template(1, ItemBondingType::OnUse, InventoryType::NonEquip),
            ),
            (
                TRINKET_ITEM_ID,
                sparse_template(1, ItemBondingType::OnEquip, InventoryType::Trinket),
            ),
            (
                HEARTHSTONE_ITEM_ID,
                sparse_template(1, ItemBondingType::OnAcquire, InventoryType::NonEquip),
            ),
            (
                HIGH_LEVEL_ITEM_ID,
                sparse_template(20, ItemBondingType::None, InventoryType::NonEquip),
            ),
        ])));
        session.set_item_search_name_store(Arc::new(ItemSearchNameStore::from_entries([
            ItemSearchNameEntry {
                id: HIGH_LEVEL_ITEM_ID,
                allowable_race: -1,
                display: "Super Healing Potion".into(),
                overall_quality_id: 1,
                expansion_id: 0,
                min_faction_id: 0,
                min_reputation: 0,
                allowable_class: -1,
                required_level: 60,
                required_skill: 0,
                required_skill_rank: 0,
                required_ability: 0,
                item_level: 65,
                flags: [0; 4],
            },
        ])));
        session.set_item_effect_store(Arc::new(ItemEffectStore::from_entries([
            ItemEffectEntry {
                id: 1,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnUse as i8,
                charges: -1, // expendable consumable
                cooldown_msec: 60_000,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: POTION_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: POTION_ITEM_ID,
            },
            ItemEffectEntry {
                id: 2,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnUse as i8,
                charges: 3, // positive charges, non-expendable
                cooldown_msec: -1,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: SCROLL_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: SCROLL_ITEM_ID,
            },
            ItemEffectEntry {
                id: 3,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnUse as i8,
                charges: 0,
                cooldown_msec: 120_000,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: TRINKET_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: TRINKET_ITEM_ID,
            },
            ItemEffectEntry {
                id: 4,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnUse as i8,
                charges: 0,
                cooldown_msec: 1_800_000,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: HEARTHSTONE_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: HEARTHSTONE_ITEM_ID,
            },
            ItemEffectEntry {
                id: 5,
                legacy_slot_index: 0,
                trigger_type: ItemSpelltriggerType::OnUse as i8,
                charges: -1,
                cooldown_msec: 60_000,
                category_cooldown_msec: -1,
                spell_category_id: 0,
                spell_id: HIGH_LEVEL_SPELL_ID,
                chr_specialization_id: 0,
                parent_item_id: HIGH_LEVEL_ITEM_ID,
            },
        ])));

        Self {
            session,
            catalogs: SessionHandlerCatalogsLikeCpp::default(),
            manager,
            send_rx,
            player_guid,
        }
    }

    fn give_item(
        &self,
        guid_low: i64,
        entry: u32,
        slot: u8,
        count: u32,
        spell_charges: i32,
    ) -> ObjectGuid {
        let item_guid = ObjectGuid::create_item(1, guid_low);
        let mut item = Item::new(GameTime::now().as_secs() as i64);
        item.initialize_created_state(ItemCreateInfo {
            guid: item_guid,
            item_id: entry,
            context: ItemContext::None,
            owner: Some(self.player_guid),
            max_durability: 0,
            expiration: 0,
            spell_charges: [spell_charges, 0, 0, 0, 0],
        });
        item.set_count(count);
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        let player = map
            .map_mut()
            .get_typed_player_mut(self.player_guid)
            .unwrap();
        player.store_top_level_item(slot, item_guid).unwrap();
        player
            .inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .insert(item_guid, item);
        item_guid
    }

    fn with_player<R>(&self, f: impl FnOnce(&Player) -> R) -> R {
        let mgr = self.manager.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap();
        f(map.map().get_typed_player(self.player_guid).unwrap())
    }

    fn with_player_mut<R>(&self, f: impl FnOnce(&mut Player) -> R) -> R {
        let mut mgr = self.manager.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap();
        f(map
            .map_mut()
            .get_typed_player_mut(self.player_guid)
            .unwrap())
    }

    async fn dispatch_use_item(
        &mut self,
        pack_slot: u8,
        slot: u8,
        cast_item: ObjectGuid,
        spell_id: i32,
    ) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
        while self.send_rx.try_recv().is_ok() {}
        let cast_id = ObjectGuid::create_player(1, 900_000 + i64::from(spell_id));
        let pkt = build_use_item_packet(pack_slot, slot, cast_item, cast_id, spell_id);
        let entry = registered_handler_entries_like_cpp()
            .find(|e| e.opcode == ClientOpcodes::UseItem)
            .expect("CMSG_USE_ITEM must be registered");
        (entry.handler)(&mut self.session, &self.catalogs, pkt).await;
        let mut out = Vec::new();
        while let Ok(bytes) = self.send_rx.try_recv() {
            let op = WorldPacket::from_bytes(&bytes).server_opcode();
            out.push((op, bytes));
        }
        out
    }
}

fn parse_inventory_change_failure(packets: &[(Option<ServerOpcodes>, Vec<u8>)]) -> Option<i32> {
    packets.iter().find_map(|(op, bytes)| {
        if *op != Some(ServerOpcodes::InventoryChangeFailure) {
            return None;
        }
        let mut pkt = WorldPacket::from_bytes(bytes);
        let _ = pkt.read_uint16().ok()?;
        pkt.read_int32().ok()
    })
}

fn parse_cast_failed_reason(packets: &[(Option<ServerOpcodes>, Vec<u8>)]) -> Option<i32> {
    packets.iter().find_map(|(op, bytes)| {
        if *op != Some(ServerOpcodes::CastFailed) {
            return None;
        }
        let mut pkt = WorldPacket::from_bytes(bytes);
        let _ = pkt.read_uint16().ok()?;
        let _cast_id = pkt.read_packed_guid().ok()?;
        let _spell_id = pkt.read_int32().ok()?;
        let _visual = SpellCastVisual::read(&mut pkt).ok()?;
        pkt.read_int32().ok()
    })
}

#[tokio::test]
async fn healing_potion_checks_full_hp_heals_consumes_stack_and_enforces_cooldown_like_cpp() {
    let mut fx = UseItemFixture::new(80);
    let potion_guid = fx.give_item(7001, POTION_ITEM_ID, INVENTORY_SLOT_ITEM_START, 2, -1);

    // 1. At full health (100/100) -> CastFailed(AlreadyAtFullHealth), stack unchanged!
    let full_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            potion_guid,
            POTION_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_cast_failed_reason(&full_pkts),
        Some(SpellCastResult::AlreadyAtFullHealth as i32)
    );
    assert_eq!(
        fx.with_player(|p| p
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&potion_guid)
            .unwrap()
            .count()),
        2
    );

    // 2. Injured (45/100) -> SpellPrepare + SpellStart + SpellGo, healed to 85, stack 2 -> 1!
    fx.with_player_mut(|p| p.unit_mut().set_health(45));
    let heal_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            potion_guid,
            POTION_SPELL_ID,
        )
        .await;
    assert!(
        heal_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellPrepare))
    );
    assert!(
        heal_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellGo)),
        "expected SpellGo, got ops: {:?}, cast_failed: {:?}",
        heal_pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        parse_cast_failed_reason(&heal_pkts)
    );
    assert!(fx.with_player(|p| p.unit().data().health) > 45);
    assert_eq!(
        fx.with_player(|p| p
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&potion_guid)
            .unwrap()
            .count()),
        1
    );

    // 3. Immediate reuse while still injured -> CastFailed(NotReady) due to item cooldown!
    fx.with_player_mut(|p| p.unit_mut().set_health(50));
    let cd_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            potion_guid,
            POTION_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_cast_failed_reason(&cd_pkts),
        Some(SpellCastResult::NotReady as i32)
    );
    assert_eq!(
        fx.with_player(|p| p
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&potion_guid)
            .unwrap()
            .count()),
        1
    );
}

#[tokio::test]
async fn charged_bind_on_use_item_binds_decrements_charges_and_blocks_zero_charges_like_cpp() {
    let mut fx = UseItemFixture::new(80);
    let scroll_guid = fx.give_item(7002, SCROLL_ITEM_ID, INVENTORY_SLOT_ITEM_START, 1, 3);
    assert!(!fx.with_player(|p| {
        p.inventory_runtime_like_cpp()
            .item_objects()
            .get(&scroll_guid)
            .unwrap()
            .is_soul_bound()
    }));

    let pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            scroll_guid,
            SCROLL_SPELL_ID,
        )
        .await;
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellPrepare))
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellGo))
    );
    fx.with_player(|p| {
        let item = p
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&scroll_guid)
            .expect("non-expendable charged item remains in inventory");
        assert!(item.is_soul_bound(), "OnUse item must bind on first use");
        assert_eq!(item.data().spell_charges[0], 2);
    });

    // Zero charges remaining -> CastFailed(NoChargesRemain)
    fx.with_player_mut(|p| {
        p.inventory_runtime_mut_like_cpp()
            .item_objects_mut()
            .get_mut(&scroll_guid)
            .unwrap()
            .set_spell_charges(0, 0);
    });
    let zero_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            scroll_guid,
            SCROLL_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_cast_failed_reason(&zero_pkts),
        Some(SpellCastResult::NoChargesRemain as i32)
    );
}

#[tokio::test]
async fn trinket_requires_equipped_slot_and_hearthstone_enforces_combat_and_timed_cast_like_cpp() {
    let mut fx = UseItemFixture::new(80);

    // 1. Trinket in backpack -> InventoryChangeFailure(ItemNotFound)
    let bag_trinket = fx.give_item(7003, TRINKET_ITEM_ID, INVENTORY_SLOT_ITEM_START, 1, 0);
    let bag_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            bag_trinket,
            TRINKET_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_inventory_change_failure(&bag_pkts),
        Some(InventoryResult::ItemNotFound as i32)
    );

    // 2. Equipped trinket (slot 12) -> succeeds!
    let eq_trinket = fx.give_item(7004, TRINKET_ITEM_ID, 12, 1, 0);
    let eq_pkts = fx
        .dispatch_use_item(INVENTORY_SLOT_BAG_0, 12, eq_trinket, TRINKET_SPELL_ID)
        .await;
    assert!(
        eq_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellGo))
    );

    // 3. Hearthstone while in combat -> InventoryChangeFailure(NotInCombat)
    let hs_guid = fx.give_item(
        7005,
        HEARTHSTONE_ITEM_ID,
        INVENTORY_SLOT_ITEM_START + 1,
        1,
        0,
    );
    fx.with_player_mut(|p| {
        p.unit_mut().set_unit_flags_like_cpp(UnitFlags::IN_COMBAT);
    });
    let combat_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 1,
            hs_guid,
            HEARTHSTONE_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_inventory_change_failure(&combat_pkts),
        Some(InventoryResult::NotInCombat as i32)
    );

    // 4. Out of combat -> SpellPrepare + SpellStart (timed 10s cast installed, no immediate SpellGo)
    fx.with_player_mut(|p| {
        p.unit_mut().set_unit_flags_like_cpp(UnitFlags::empty());
    });
    let hs_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START + 1,
            hs_guid,
            HEARTHSTONE_SPELL_ID,
        )
        .await;
    assert!(
        hs_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellPrepare))
    );
    assert!(
        hs_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellStart))
    );
    assert!(
        !hs_pkts
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::SpellGo))
    );
    assert!(fx.with_player(|p| p.unit().subsystems().spells.execution.active.is_some()));
}

#[tokio::test]
async fn use_item_rejects_dead_player_guid_mismatch_and_underleveled_item_like_cpp() {
    let mut fx = UseItemFixture::new(10);
    let high_lvl_guid = fx.give_item(7006, HIGH_LEVEL_ITEM_ID, INVENTORY_SLOT_ITEM_START, 1, -1);

    // 1. GUID mismatch at (255, 23) -> ItemNotFound
    let wrong_guid = ObjectGuid::create_item(1, 999_999);
    let mismatch_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            wrong_guid,
            HIGH_LEVEL_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_inventory_change_failure(&mismatch_pkts),
        Some(InventoryResult::ItemNotFound as i32)
    );

    // 2. Under-leveled (level 10 < required 60) -> CantEquipLevelI
    let lvl_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            high_lvl_guid,
            HIGH_LEVEL_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_inventory_change_failure(&lvl_pkts),
        Some(InventoryResult::CantEquipLevelI as i32)
    );

    // 3. Dead player -> PlayerDead
    fx.with_player_mut(|p| {
        p.unit_mut().set_death_state(DeathState::Corpse);
        p.unit_mut().set_health(0);
    });
    let dead_pkts = fx
        .dispatch_use_item(
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
            high_lvl_guid,
            HIGH_LEVEL_SPELL_ID,
        )
        .await;
    assert_eq!(
        parse_inventory_change_failure(&dead_pkts),
        Some(InventoryResult::PlayerDead as i32)
    );
}
