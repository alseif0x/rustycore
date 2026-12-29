// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.208 end-to-end integration tests:
//! Disenchant, Prospecting, Milling, Skinning, Pickpocketing, CreateItem
//! equipped-bag spillover + UpdateCraftSkill, OpenLock item/trap, and Fishing
//! skill-up step curve.

use std::sync::{Arc, Mutex};

use wow_constants::item::ItemFieldFlags;
use wow_constants::unit::{UnitFlags, UnitFlags3};
use wow_constants::{ClientOpcodes, DeathState, ItemFlags, ServerOpcodes, SpellCastResult};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::MAP_COMMON;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_CREATE_ITEM, SPELL_EFFECT_DISENCHANT, SPELL_EFFECT_MILLING,
    SPELL_EFFECT_OPEN_LOCK, SPELL_EFFECT_PICKPOCKET, SPELL_EFFECT_PROSPECTING,
    SPELL_EFFECT_SKINNING,
};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    AreaTableEntry, AreaTableStore, CreatureDifficultyRecordLikeCpp,
    CreatureDifficultyStoreLikeCpp, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp,
    FishingBaseSkillStoreLikeCpp, ItemDisenchantLootEntry, ItemDisenchantLootStore,
    ItemEffectStore, ItemRandomPropertyTemplateEntry, ItemRecord, ItemSparseTemplateEntry,
    ItemStatsStore, ItemStore, LockEntry, LockStore, MapEntry, MapStore, SkillLineAbilityRecord,
    SkillLineEntry, SkillLineStore, SkillStore, SkillTiersStoreLikeCpp, SpellCastCostStoreLikeCpp,
    SpellCategoryStore, SpellClassOptionsStore, SpellDurationStore, SpellEffectInfo, SpellInfo,
    SpellReagentsEntry, SpellXSpellVisualStore,
};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_TRAP, GameObject, INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_0,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_START, Item, LootState, MapObjectRecord, Player,
    PlayerInventoryItem, PlayerSkillLoadState, PlayerSkillRecord, SpellCastMetadata,
};
use wow_loot::{LootStore, LootStoreItem, LootStoreKind, LootStores, LootTemplateRow};
use wow_map::{MapKey, MapManager};
use wow_packet::WorldPacket;
use wow_packet::packets::loot::{
    LOOT_ERROR_ALREADY_PICKPOCKETED_LIKE_CPP, LOOT_TYPE_DISENCHANTING_LIKE_CPP,
    LOOT_TYPE_MILLING_LIKE_CPP, LOOT_TYPE_PICKPOCKETING_LIKE_CPP, LOOT_TYPE_PROSPECTING_LIKE_CPP,
    LOOT_TYPE_SKINNING_LIKE_CPP,
};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_persistence::{
    InventoryItemCountPersistenceRequestLikeCpp, InventoryItemDestroyPersistenceRequestLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, StoredItemLoadOutcomeLikeCpp,
    StoredItemLootPersistenceRowLikeCpp, StoredItemLootSaveRequestLikeCpp,
    StoredItemPersistencePortLikeCpp, WrappedGiftOpenPersistenceRequestLikeCpp,
    WrappedGiftPersistenceRowLikeCpp,
};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_application::drain_outer_post_cast_signals_with_catalogs_like_cpp;
use wow_world_core::session::{
    ItemValuationCatalogsLikeCpp, LOCK_KEY_SKILL_LIKE_CPP, LOCKTYPE_LOCKPICKING_LIKE_CPP,
    SKILL_ENCHANTING_LIKE_CPP, SKILL_FISHING_SKILL_LIKE_CPP, SKILL_LOCKPICKING_LIKE_CPP,
    SKILL_SKINNING_LIKE_CPP, SPELL_ATTR1_NO_SKILL_INCREASE_LIKE_CPP, SessionHubHostLikeCpp,
    SessionState, clear_fishing_steps_for_player_like_cpp,
};
use wow_world_entities::WorldEntitiesHostLikeCpp;
use wow_world_loot_ops::LootSessionHostLikeCpp;
use wow_world_spell::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp;

struct MockStoredItemPort {
    count_updates: Arc<Mutex<Vec<(u64, u32)>>>,
    destroys: Arc<Mutex<Vec<(u64, u64)>>>,
}

impl StoredItemPersistencePortLikeCpp for MockStoredItemPort {
    fn load_wrapped_gift_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, StoredItemLoadOutcomeLikeCpp<WrappedGiftPersistenceRowLikeCpp>>
    {
        Box::pin(async { StoredItemLoadOutcomeLikeCpp::Missing })
    }
    fn open_wrapped_gift_like_cpp(
        &self,
        _: WrappedGiftOpenPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn update_inventory_item_count_like_cpp(
        &self,
        req: InventoryItemCountPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        self.count_updates
            .lock()
            .unwrap()
            .push((req.item_guid, req.count));
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn destroy_inventory_item_like_cpp(
        &self,
        req: InventoryItemDestroyPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        self.destroys
            .lock()
            .unwrap()
            .push((req.owner_guid, req.item_guid));
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
    fn load_stored_item_money_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<'_, StoredItemLoadOutcomeLikeCpp<u32>> {
        Box::pin(async { StoredItemLoadOutcomeLikeCpp::Missing })
    }
    fn load_stored_item_loot_like_cpp(
        &self,
        _: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        StoredItemLoadOutcomeLikeCpp<Vec<StoredItemLootPersistenceRowLikeCpp>>,
    > {
        Box::pin(async { StoredItemLoadOutcomeLikeCpp::Missing })
    }
    fn save_stored_item_loot_like_cpp(
        &self,
        _: StoredItemLootSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

fn sparse(
    flags0: u32,
    stackable: i32,
    lock_id: u16,
    sell_price: u32,
    container_slots: u8,
) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [flags0, 0, 0, 0],
        bag_family: 0,
        start_quest_id: 0,
        stackable,
        max_count: 0,
        lock_id,
        required_reputation_rank: 0,
        sell_price,
        buy_price: sell_price * 4,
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
        bonding: 0,
        container_slots,
        inventory_type: 0,
    }
}

fn item_record(id: u32, class_id: u8, subclass_id: u8) -> ItemRecord {
    ItemRecord {
        id,
        class_id,
        subclass_id,
        material: 0,
        inventory_type: 0,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

fn db2_eff(
    id: u32,
    spell_id: i32,
    effect: u32,
    bp: i32,
    m1: i32,
    item_type: i32,
    target_a: i16,
) -> SpellEffectDb2Entry {
    SpellEffectDb2Entry {
        id,
        spell_id: spell_id as u32,
        difficulty_id: 0,
        effect_index: 0,
        effect,
        effect_aura: 0,
        effect_aura_period: 0,
        effect_attributes: 0,
        effect_amplitude: 0.0,
        effect_bonus_coefficient: 0.0,
        effect_chain_amplitude: 1.0,
        effect_chain_targets: 0,
        effect_item_type: item_type,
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
        effect_base_points: bp,
        effect_die_sides: 0,
        effect_misc_value: [m1, 0],
        effect_radius_index: [0; 2],
        effect_spell_class_mask: [0; 4],
        implicit_target: [target_a, 0],
    }
}

fn build_spell_store(
    specs: Vec<(i32, [i32; 15], SpellEffectDb2Entry)>,
) -> (Arc<wow_data::SpellStore>, Arc<SpellMiscStore>) {
    let mut store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(id, _, _)| (*id as u32, 0u8)),
    );
    let (mut cats, mut miscs, mut effs) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (sid, attrs, eff)) in specs.into_iter().enumerate() {
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: eff.effect,
                effect_base_points: eff.effect_base_points,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: eff.effect,
                    effect_aura: 0,
                    effect_base_points: eff.effect_base_points,
                    effect_misc_value_1: eff.effect_misc_value[0],
                    effect_misc_value_2: eff.effect_misc_value[1],
                    ..Default::default()
                }],
            },
        );
        cats.push(SpellCategoriesEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 1,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        miscs.push(SpellMiscEntry {
            id: (idx + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            attributes: attrs,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 1,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
        });
        effs.push(eff);
    }
    let misc_store = Arc::new(SpellMiscStore::from_entries(miscs.clone()));
    let hydrated = Arc::new(store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effs),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));
    (hydrated, misc_store)
}

fn loot_store_single(kind: LootStoreKind, entry: u32, item_id: u32) -> LootStore {
    let mut store = LootStore::for_kind_like_cpp(kind);
    store
        .load_rows_like_cpp(
            [LootTemplateRow {
                entry,
                item: LootStoreItem {
                    item_id,
                    reference: 0,
                    chance: 100.0,
                    needs_quest: false,
                    loot_mode: 1,
                    group_id: 0,
                    min_count: 1,
                    max_count: 1,
                },
            }],
            |_| true,
        )
        .unwrap();
    store
}

fn difficulty_row(
    entry: u32,
    skin_loot_id: u32,
    pickpocket_loot_id: u32,
) -> CreatureDifficultyRecordLikeCpp {
    let mut row = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    row.entry = entry;
    row.difficulty_id = 0;
    row.skin_loot_id = skin_loot_id;
    row.pickpocket_loot_id = pickpocket_loot_id;
    row
}

fn sla_row(id: u32, skill_line: u16, spell: i32, low: i16, high: i16) -> SkillLineAbilityRecord {
    SkillLineAbilityRecord {
        id,
        race_mask: 0,
        skill_line,
        spell,
        min_skill_line_rank: 1,
        class_mask: 0,
        supercedes_spell: 0,
        acquire_method: 0,
        trivial_rank_high: high,
        trivial_rank_low: low,
        flags: 0,
        num_skill_ups: 1,
        skillup_skill_line_id: skill_line as i16,
    }
}

fn add_item(
    mgr: &Arc<Mutex<MapManager>>,
    map: u32,
    pguid: ObjectGuid,
    slot: u8,
    db_guid: i64,
    entry: u32,
    count: u32,
) -> ObjectGuid {
    let iguid = ObjectGuid::create_item(1, db_guid);
    let mut m = mgr.lock().unwrap();
    let p = m
        .find_map_mut(map, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(pguid)
        .unwrap();
    let mut item = Item::new(0);
    item.object_mut().create(iguid);
    item.object_mut().set_entry(entry);
    item.set_owner_guid(pguid);
    item.set_contained_in(pguid);
    item.set_slot(slot);
    item.set_count(count);
    let inv = p.inventory_runtime_mut_like_cpp();
    inv.store_item_object_like_cpp(item);
    inv.store_item_in_slot_like_cpp(
        slot,
        PlayerInventoryItem {
            guid: iguid,
            entry_id: entry,
            db_guid: db_guid as u64,
            inventory_type: None,
        },
    );
    let _ = p.store_top_level_item(slot, iguid);
    iguid
}

fn set_skill(
    mgr: &Arc<Mutex<MapManager>>,
    map: u32,
    pguid: ObjectGuid,
    sid: u16,
    val: u16,
    max: u16,
) {
    let mut m = mgr.lock().unwrap();
    let p = m
        .find_map_mut(map, 0)
        .unwrap()
        .map_mut()
        .get_typed_player_mut(pguid)
        .unwrap();
    let mut rows = p.skill_records_like_cpp().to_vec();
    if let Some(r) = rows.iter_mut().find(|r| r.skill_line_id == u32::from(sid)) {
        r.current_value = val;
        r.max_value = max;
        r.state = PlayerSkillLoadState::Unchanged;
    } else {
        rows.push(PlayerSkillRecord {
            skill_line_id: u32::from(sid),
            step: 1,
            current_value: val,
            max_value: max,
            profession_slot: -1,
            state: PlayerSkillLoadState::Unchanged,
        });
    }
    let tomb = p.non_durable_skill_tombstones_like_cpp().clone();
    p.replace_skill_records_like_cpp(rows, true, false, None, tomb);
}

fn read_skill(mgr: &Arc<Mutex<MapManager>>, map: u32, pguid: ObjectGuid, sid: u16) -> u16 {
    mgr.lock()
        .unwrap()
        .find_map(map, 0)
        .unwrap()
        .map()
        .get_typed_player(pguid)
        .unwrap()
        .skill_records_like_cpp()
        .iter()
        .find(|r| r.skill_line_id == u32::from(sid))
        .map(|r| r.current_value)
        .unwrap_or(0)
}

async fn exec_spell(
    session: &mut WorldSession,
    hc: &SessionHandlerCatalogsLikeCpp,
    sid: i32,
    tguid: ObjectGuid,
    tdata: SpellTargetData,
) {
    let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, sid as u32, 1);
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        session,
        hc.id_generators.item.as_ref(),
        hc.creature_spawns.as_ref(),
        sid,
        tguid,
        cast_id,
        SpellCastVisual::default(),
        tdata,
        SpellCastMetadata::default(),
    )
    .await;
}

#[tokio::test]
async fn p2_208_salvage_gathering_crafting_open_lock_and_fishing_skillups() {
    const MAP_ID: u32 = 0;
    const SPELL_DISENCHANT: i32 = 13_262;
    const SPELL_PROSPECT: i32 = 31_252;
    const SPELL_MILL: i32 = 51_005;
    const SPELL_SKIN: i32 = 8_613;
    const SPELL_PICKPOCKET: i32 = 921;
    const SPELL_CRAFT_LINEN: i32 = 3_275;
    const SPELL_CRAFT_NO_SKILLUP: i32 = 3_276;
    const SPELL_PICK_LOCK: i32 = 1_804;
    const SPELL_DISARM_TRAP: i32 = 1_842;

    const ITEM_GREEN_SWORD: u32 = 2_001;
    const ITEM_DUST: u32 = 10_940;
    const ITEM_ORE: u32 = 2_770;
    const ITEM_GEM: u32 = 774;
    const ITEM_HERB: u32 = 765;
    const ITEM_PIGMENT: u32 = 39_151;
    const ITEM_LEATHER: u32 = 2_318;
    const ITEM_JUNKBOX: u32 = 16_882;
    const ITEM_LOCKBOX: u32 = 4_632;
    const ITEM_BANDAGE: u32 = 1_251;
    const ITEM_BAG_4SLOT: u32 = 4_496;
    const CREATURE_BEAST: u32 = 700;
    const CREATURE_BANDIT: u32 = 701;
    const DE_LOOT_ID: u32 = 12;

    let (spell_store, misc_store) = build_spell_store(vec![
        (
            SPELL_DISENCHANT,
            [0; 15],
            db2_eff(1, SPELL_DISENCHANT, SPELL_EFFECT_DISENCHANT, 0, 0, 0, 0),
        ),
        (
            SPELL_PROSPECT,
            [0; 15],
            db2_eff(2, SPELL_PROSPECT, SPELL_EFFECT_PROSPECTING, 0, 0, 0, 0),
        ),
        (
            SPELL_MILL,
            [0; 15],
            db2_eff(3, SPELL_MILL, SPELL_EFFECT_MILLING, 0, 0, 0, 0),
        ),
        (
            SPELL_SKIN,
            [0; 15],
            db2_eff(4, SPELL_SKIN, SPELL_EFFECT_SKINNING, 0, 0, 0, 1),
        ),
        (
            SPELL_PICKPOCKET,
            [0; 15],
            db2_eff(5, SPELL_PICKPOCKET, SPELL_EFFECT_PICKPOCKET, 0, 0, 0, 1),
        ),
        (
            SPELL_CRAFT_LINEN,
            [0; 15],
            db2_eff(
                6,
                SPELL_CRAFT_LINEN,
                SPELL_EFFECT_CREATE_ITEM,
                1,
                0,
                ITEM_BANDAGE as i32,
                1,
            ),
        ),
        (
            SPELL_CRAFT_NO_SKILLUP,
            [
                0,
                SPELL_ATTR1_NO_SKILL_INCREASE_LIKE_CPP as i32,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
            ],
            db2_eff(
                7,
                SPELL_CRAFT_NO_SKILLUP,
                SPELL_EFFECT_CREATE_ITEM,
                1,
                0,
                ITEM_BANDAGE as i32,
                1,
            ),
        ),
        (
            SPELL_PICK_LOCK,
            [0; 15],
            db2_eff(
                8,
                SPELL_PICK_LOCK,
                SPELL_EFFECT_OPEN_LOCK,
                0,
                LOCKTYPE_LOCKPICKING_LIKE_CPP,
                0,
                0,
            ),
        ),
        (
            SPELL_DISARM_TRAP,
            [0; 15],
            db2_eff(9, SPELL_DISARM_TRAP, SPELL_EFFECT_OPEN_LOCK, 0, 4, 0, 0),
        ),
    ]);

    let item_store = Arc::new(ItemStore::from_records([
        item_record(ITEM_GREEN_SWORD, 2, 7),
        item_record(ITEM_DUST, 7, 12),
        item_record(ITEM_ORE, 7, 7),
        item_record(ITEM_GEM, 7, 7),
        item_record(ITEM_HERB, 7, 9),
        item_record(ITEM_PIGMENT, 7, 16),
        item_record(ITEM_LEATHER, 7, 6),
        item_record(ITEM_JUNKBOX, 15, 0),
        item_record(ITEM_LOCKBOX, 15, 0),
        item_record(ITEM_BANDAGE, 0, 7),
        item_record(ITEM_BAG_4SLOT, 1, 0),
    ]));
    let item_stats = Arc::new(ItemStatsStore::from_sparse_and_random_property_templates(
        [
            (ITEM_GREEN_SWORD, sparse(0, 1, 0, 100, 0)),
            (ITEM_DUST, sparse(0, 20, 0, 10, 0)),
            (
                ITEM_ORE,
                sparse(ItemFlags::IS_PROSPECTABLE.bits() as u32, 20, 0, 5, 0),
            ),
            (ITEM_GEM, sparse(0, 20, 0, 10, 0)),
            (
                ITEM_HERB,
                sparse(ItemFlags::IS_MILLABLE.bits() as u32, 20, 0, 5, 0),
            ),
            (ITEM_PIGMENT, sparse(0, 20, 0, 10, 0)),
            (ITEM_LEATHER, sparse(0, 20, 0, 10, 0)),
            (ITEM_JUNKBOX, sparse(0, 1, 0, 10, 0)),
            (ITEM_LOCKBOX, sparse(0, 1, 55, 10, 0)),
            (ITEM_BANDAGE, sparse(0, 20, 0, 5, 0)),
            (ITEM_BAG_4SLOT, sparse(0, 1, 0, 20, 4)),
        ],
        [(
            ITEM_GREEN_SWORD,
            ItemRandomPropertyTemplateEntry {
                item_level: 20,
                quality: 2,
                inventory_type: 13,
            },
        )],
    ));
    let disenchant_store = Arc::new(ItemDisenchantLootStore::from_entries([
        ItemDisenchantLootEntry {
            id: DE_LOOT_ID,
            subclass: -1,
            quality: 2,
            min_level: 1,
            max_level: 30,
            skill_required: 1,
            expansion_id: -2,
            class_id: 2,
        },
    ]));

    let mut loot_stores = LootStores::new();
    loot_stores.insert(
        LootStoreKind::Disenchant,
        loot_store_single(LootStoreKind::Disenchant, DE_LOOT_ID, ITEM_DUST),
    );
    loot_stores.insert(
        LootStoreKind::Prospecting,
        loot_store_single(LootStoreKind::Prospecting, ITEM_ORE, ITEM_GEM),
    );
    loot_stores.insert(
        LootStoreKind::Milling,
        loot_store_single(LootStoreKind::Milling, ITEM_HERB, ITEM_PIGMENT),
    );
    loot_stores.insert(
        LootStoreKind::Skinning,
        loot_store_single(LootStoreKind::Skinning, 901, ITEM_LEATHER),
    );
    loot_stores.insert(
        LootStoreKind::Pickpocketing,
        loot_store_single(LootStoreKind::Pickpocketing, 902, ITEM_JUNKBOX),
    );
    let loot_stores = Arc::new(loot_stores);

    let creature_difficulty = Arc::new(CreatureDifficultyStoreLikeCpp::from_records(
        [
            difficulty_row(CREATURE_BEAST, 901, 0),
            difficulty_row(CREATURE_BANDIT, 0, 902),
        ],
        |_| 1.0,
    ));
    let skill_store = Arc::new(SkillStore::from_skill_line_abilities_like_cpp([
        sla_row(1, SKILL_ENCHANTING_LIKE_CPP, SPELL_DISENCHANT, 200, 300),
        sla_row(2, 129, SPELL_CRAFT_LINEN, 50, 100),
        sla_row(3, 129, SPELL_CRAFT_NO_SKILLUP, 50, 100),
    ]));
    let sl_entry = |id: u16, cat: i8| SkillLineEntry {
        id: u32::from(id),
        display_name: String::new(),
        alternate_verb: String::new(),
        description: String::new(),
        horde_display_name: String::new(),
        override_source_info_display_name: String::new(),
        category_id: cat,
        spell_icon_file_id: 0,
        can_link: 0,
        parent_skill_line_id: 0,
        parent_tier_index: 0,
        flags: 0,
        spell_book_spell_id: 0,
    };
    let skill_line_store = Arc::new(SkillLineStore::from_entries([
        sl_entry(SKILL_SKINNING_LIKE_CPP, 11),
        sl_entry(SKILL_FISHING_SKILL_LIKE_CPP, 9),
    ]));
    let lock_store = Arc::new(LockStore::from_entries([LockEntry {
        id: 55,
        index: [LOCKTYPE_LOCKPICKING_LIKE_CPP, 0, 0, 0, 0, 0, 0, 0],
        skill: [50, 0, 0, 0, 0, 0, 0, 0],
        lock_type: [LOCK_KEY_SKILL_LIKE_CPP, 0, 0, 0, 0, 0, 0, 0],
        action: [1, 0, 0, 0, 0, 0, 0, 0],
    }]));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_guid = ObjectGuid::create_player(1, 208_01);
    clear_fishing_steps_for_player_like_cpp(player_guid);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_ID, 0);
        let mut player = Box::new(Player::new(Some(208_01), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(4);
        player.unit_mut().set_level(60);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.set_inventory_slot_count(INVENTORY_DEFAULT_SIZE);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(
            h,
            MapKey::new(MAP_ID, 0),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        208_01,
        "P2208".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        send_tx.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.install_realm_send_channel_for_test(realm_tx);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = MAP_ID as u16;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(misc_store);
        cat.spell_catalogs.spell_duration_store =
            Some(Arc::new(SpellDurationStore::from_entries([])));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
        cat.maps.store = Some(Arc::new(MapStore::from_entries([MapEntry {
            id: MAP_ID,
            instance_type: MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
    }
    session.set_item_store(Arc::clone(&item_store));
    session.set_item_stats_store(Arc::clone(&item_stats));
    session.set_loot_stores(Arc::clone(&loot_stores));
    session.set_skill_store(Arc::clone(&skill_store));
    session.set_skill_line_store(Arc::clone(&skill_line_store));
    session.set_skill_tiers_store(Arc::new(SkillTiersStoreLikeCpp::default()));
    session.set_lock_store(Arc::clone(&lock_store));
    session.set_area_table_store(Arc::new(AreaTableStore::from_entries([AreaTableEntry {
        id: 800,
        continent_id: 0,
        parent_area_id: 0,
        area_bit: -1,
        exploration_level: 0,
        mount_flags: 0,
        flags: 0,
    }])));
    session.set_fishing_base_skill_store(Arc::new(FishingBaseSkillStoreLikeCpp::from_entries([(
        800, 1,
    )])));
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
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);

    let count_updates = Arc::new(Mutex::new(Vec::new()));
    let destroys = Arc::new(Mutex::new(Vec::new()));
    wow_world_character::CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_stored_item_persistence_port_like_cpp(Arc::new(MockStoredItemPort {
            count_updates: Arc::clone(&count_updates),
            destroys: Arc::clone(&destroys),
        }));

    let mut valuation = ItemValuationCatalogsLikeCpp::default();
    valuation.disenchant_loot = Arc::clone(&disenchant_store);
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let release_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::LootRelease)
        .expect("LootRelease registered");

    // 1. Disenchant: loot response + craft skill-up + destroy 1 on CMSG_LOOT_RELEASE
    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_ENCHANTING_LIKE_CPP,
        50,
        300,
    );
    let sword_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_ITEM_START,
        5001,
        ITEM_GREEN_SWORD,
        1,
    );
    let _ = drain_opcodes(&send_rx);
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_DISENCHANT,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: sword_guid,
            ..Default::default()
        },
    )
    .await;
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .contains_key(&sword_guid)
    );
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let pkts = drain_opcodes(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::LootResponse as u16)
    );
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
    assert_eq!(
        read_skill(&manager, MAP_ID, player_guid, SKILL_ENCHANTING_LIKE_CPP),
        51
    );
    let de_loot = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(sword_guid)
        .expect("de loot");
    assert_eq!(de_loot.loot_type, LOOT_TYPE_DISENCHANTING_LIKE_CPP);
    assert!(de_loot.items.iter().any(|i| i.item_id == ITEM_DUST));
    let mut rel_pkt = WorldPacket::new_empty();
    rel_pkt.write_packed_guid(&sword_guid);
    (release_entry.handler)(&mut session, &catalogs, rel_pkt).await;
    assert!(
        !manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .contains_key(&sword_guid)
    );
    assert!(
        destroys
            .lock()
            .unwrap()
            .iter()
            .any(|&(_, db_guid)| db_guid == 5001)
    );

    // 2. Prospecting & Milling: 5-stack loot + consume 5 on release, reject < 5
    let ore_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 1,
        5002,
        ITEM_ORE,
        7,
    );
    let herb_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 2,
        5003,
        ITEM_HERB,
        6,
    );
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PROSPECT,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: ore_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let p_loot = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(ore_guid)
        .expect("prospect loot");
    assert_eq!(p_loot.loot_type, LOOT_TYPE_PROSPECTING_LIKE_CPP);
    assert!(p_loot.items.iter().any(|i| i.item_id == ITEM_GEM));
    let mut rel_ore = WorldPacket::new_empty();
    rel_ore.write_packed_guid(&ore_guid);
    (release_entry.handler)(&mut session, &catalogs, rel_ore).await;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&ore_guid)
            .unwrap()
            .count(),
        2
    );
    assert!(count_updates.lock().unwrap().contains(&(5002, 2)));
    // Negative: remaining 2 ore (< 5) produces NO loot window
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PROSPECT,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: ore_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    assert!(
        LootSessionHostLikeCpp::loot(&session)
            .cached_loot_for_owner_like_cpp(ore_guid)
            .is_none()
    );
    // Milling 6 herbs -> 1 left after release
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_MILL,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: herb_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let m_loot = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(herb_guid)
        .expect("mill loot");
    assert_eq!(m_loot.loot_type, LOOT_TYPE_MILLING_LIKE_CPP);
    assert!(m_loot.items.iter().any(|i| i.item_id == ITEM_PIGMENT));
    let mut rel_herb = WorldPacket::new_empty();
    rel_herb.write_packed_guid(&herb_guid);
    (release_entry.handler)(&mut session, &catalogs, rel_herb).await;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&herb_guid)
            .unwrap()
            .count(),
        1
    );

    // 3. Skinning: UNIT_FLAG3_ALREADY_SKINNED + Skinning loot + Gather skill-up
    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_SKINNING_LIKE_CPP,
        50,
        300,
    );
    let beast_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        MAP_ID as u16,
        0,
        CREATURE_BEAST,
        801,
    );
    {
        let mut mgr = manager.lock().unwrap();
        let mut beast = Creature::new(false);
        beast.unit_mut().world_mut().object_mut().create(beast_guid);
        beast
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(CREATURE_BEAST);
        beast.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
        beast.unit_mut().set_level(15);
        beast.unit_mut().set_death_state(DeathState::Corpse);
        beast.unit_mut().set_health(0);
        beast
            .unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::SKINNABLE);
        beast
            .unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 10.0, 0.0, 0.0));
        mgr.find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(beast).unwrap())
            .unwrap();
    }
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_SKIN,
        beast_guid,
        SpellTargetData {
            unit: beast_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let s_loot = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(beast_guid)
        .expect("skin loot");
    assert_eq!(s_loot.loot_type, LOOT_TYPE_SKINNING_LIKE_CPP);
    assert!(s_loot.items.iter().any(|i| i.item_id == ITEM_LEATHER));
    assert_eq!(
        read_skill(&manager, MAP_ID, player_guid, SKILL_SKINNING_LIKE_CPP),
        51
    );
    assert_ne!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_creature(beast_guid)
            .unwrap()
            .unit()
            .data()
            .flags3
            & UnitFlags3::ALREADY_SKINNED.bits(),
        0
    );

    // 4. Pickpocket: loot + extra copper + refill timer + ALREADY_PICKPOCKETED (15)
    let bandit_guid = ObjectGuid::create_world_object(
        HighGuid::Creature,
        0,
        1,
        MAP_ID as u16,
        0,
        CREATURE_BANDIT,
        802,
    );
    {
        let mut mgr = manager.lock().unwrap();
        let mut bandit = Creature::new(false);
        bandit
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(bandit_guid);
        bandit
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(CREATURE_BANDIT);
        bandit.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
        bandit.unit_mut().set_level(60);
        bandit.unit_mut().set_max_health(2_000);
        bandit.unit_mut().set_health(2_000);
        bandit
            .unit_mut()
            .world_mut()
            .relocate(Position::new(12.0, 10.0, 0.0, 0.0));
        mgr.find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(bandit).unwrap())
            .unwrap();
    }
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PICKPOCKET,
        bandit_guid,
        SpellTargetData {
            unit: bandit_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let pp_loot = LootSessionHostLikeCpp::loot(&session)
        .cached_loot_for_owner_like_cpp(bandit_guid)
        .expect("pp loot");
    assert_eq!(pp_loot.loot_type, LOOT_TYPE_PICKPOCKETING_LIKE_CPP);
    assert!(pp_loot.items.iter().any(|i| i.item_id == ITEM_JUNKBOX));
    assert!(pp_loot.coins <= 600);
    if let Some(loot) = LootSessionHostLikeCpp::loot_mut(&mut session)
        .cached_loot_for_owner_mut_like_cpp(bandit_guid)
    {
        loot.items.clear();
        loot.coins = 0;
        loot.unlooted_count = 0;
    }
    let _ = drain_opcodes(&send_rx);
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PICKPOCKET,
        bandit_guid,
        SpellTargetData {
            unit: bandit_guid,
            ..Default::default()
        },
    )
    .await;
    drain_outer_post_cast_signals_with_catalogs_like_cpp(
        &mut session,
        Some(&valuation),
        Some(creature_difficulty.as_ref()),
    )
    .await;
    let pp2 = drain_opcodes(&send_rx);
    let err = pp2
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::LootResponse as u16)
        .expect("already pickpocketed");
    let mut wp = WorldPacket::from_bytes(&err.1);
    let _ = wp.read_packed_guid().unwrap();
    let _ = wp.read_packed_guid().unwrap();
    assert_eq!(
        wp.read_uint8().unwrap(),
        LOOT_ERROR_ALREADY_PICKPOCKETED_LIKE_CPP
    );

    // 5. CreateItem: equipped bag spillover + UpdateObject CREATE + Container VALUES + UpdateCraftSkill + NO_SKILL_INCREASE
    set_skill(&manager, MAP_ID, player_guid, 129, 20, 150);
    let bag_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_BAG_START,
        6000,
        ITEM_BAG_4SLOT,
        1,
    );
    {
        let mut mgr = manager.lock().unwrap();
        mgr.find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap()
            .register_bag_storage(INVENTORY_SLOT_BAG_START, bag_guid, 4)
            .unwrap();
    }
    let backpack_end = INVENTORY_SLOT_ITEM_START + INVENTORY_DEFAULT_SIZE;
    for slot in INVENTORY_SLOT_ITEM_START..backpack_end {
        if manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .inventory_items()
            .contains_key(&slot)
        {
            continue;
        }
        add_item(
            &manager,
            MAP_ID,
            player_guid,
            slot,
            6100 + i64::from(slot),
            ITEM_DUST,
            1,
        );
    }
    let _ = drain_opcodes(&send_rx);
    let _ = drain_opcodes(&realm_rx);
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_CRAFT_LINEN,
        player_guid,
        SpellTargetData::default(),
    )
    .await;
    let craft_pkts = drain_opcodes(&send_rx);
    let craft_realm_pkts = drain_opcodes(&realm_rx);
    assert!(
        craft_pkts
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
            .count()
            >= 2,
        "equipped-bag craft must emit Item CREATE + ContainerData Slots VALUES UpdateObject"
    );
    let push_bytes = craft_realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
        .expect("ItemPushResult emitted");
    let mut push_wp = WorldPacket::from_bytes(&push_bytes.1);
    assert_eq!(push_wp.read_packed_guid().unwrap(), player_guid);
    assert_eq!(push_wp.read_uint8().unwrap(), INVENTORY_SLOT_BAG_START);
    assert_eq!(push_wp.read_int32().unwrap(), 0);
    assert_eq!(read_skill(&manager, MAP_ID, player_guid, 129), 21);
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .values()
            .any(|i| i.object().entry() == ITEM_BANDAGE && i.data().contained_in == bag_guid)
    );
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_CRAFT_NO_SKILLUP,
        player_guid,
        SpellTargetData::default(),
    )
    .await;
    assert_eq!(read_skill(&manager, MAP_ID, player_guid, 129), 21);

    // 6. OpenLock: locked item validation/unlock/skill-up + Rogue Disarm Trap (1842)
    let lockbox_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_ITEM_START + 3,
        7001,
        ITEM_LOCKBOX,
        1,
    );
    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_LOCKPICKING_LIKE_CPP,
        25,
        300,
    );
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PICK_LOCK,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: lockbox_guid,
            ..Default::default()
        },
    )
    .await;
    assert!(
        !manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&lockbox_guid)
            .unwrap()
            .has_item_flag(ItemFieldFlags::UNLOCKED)
    );
    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_LOCKPICKING_LIKE_CPP,
        60,
        300,
    );
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_PICK_LOCK,
        ObjectGuid::EMPTY,
        SpellTargetData {
            item: lockbox_guid,
            ..Default::default()
        },
    )
    .await;
    assert!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap()
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&lockbox_guid)
            .unwrap()
            .has_item_flag(ItemFieldFlags::UNLOCKED)
    );
    assert_eq!(
        read_skill(&manager, MAP_ID, player_guid, SKILL_LOCKPICKING_LIKE_CPP),
        61
    );

    let trap_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID as u16, 0, 177_777, 901);
    {
        let mut mgr = manager.lock().unwrap();
        let mut trap = GameObject::new();
        trap.world_mut().object_mut().create(trap_guid);
        trap.world_mut().object_mut().set_entry(177_777);
        trap.world_mut().set_map(MAP_ID, 0).unwrap();
        trap.set_go_type(GAMEOBJECT_TYPE_TRAP as u8);
        trap.set_created_by(bandit_guid);
        trap.set_loot_state(LootState::Ready, None);
        trap.world_mut()
            .relocate(Position::new(11.0, 11.0, 0.0, 0.0));
        mgr.find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(trap).unwrap())
            .unwrap();
    }
    exec_spell(
        &mut session,
        &catalogs,
        SPELL_DISARM_TRAP,
        trap_guid,
        SpellTargetData {
            unit: trap_guid,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_game_object(trap_guid)
            .unwrap()
            .loot_state(),
        LootState::JustDeactivated
    );

    // 7. Fishing bobber skill-up step curve (<75 => 1 step, 100 => 2 steps)
    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_FISHING_SKILL_LIKE_CPP,
        70,
        300,
    );
    let bobber_1 =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID as u16, 0, 35591, 911);
    {
        let st = WorldEntitiesHostLikeCpp::world_entities_mut(&mut session)
            .ensure_represented_gameobject_use_state_like_cpp(bobber_1);
        st.owner_guid = Some(player_guid);
        st.fishing_area_level = Some(1);
        st.fishing_roll = Some(50);
    }
    assert!(
        wow_world_entities::use_represented_gameobject_fishing_node_like_cpp(
            &mut session,
            bobber_1,
            player_guid
        )
    );
    assert_eq!(
        read_skill(&manager, MAP_ID, player_guid, SKILL_FISHING_SKILL_LIKE_CPP),
        71
    );

    set_skill(
        &manager,
        MAP_ID,
        player_guid,
        SKILL_FISHING_SKILL_LIKE_CPP,
        100,
        300,
    );
    for (idx, expected) in [(912i64, 100u16), (913i64, 101u16)] {
        let bobber = ObjectGuid::create_world_object(
            HighGuid::GameObject,
            0,
            1,
            MAP_ID as u16,
            0,
            35591,
            idx,
        );
        {
            let st = WorldEntitiesHostLikeCpp::world_entities_mut(&mut session)
                .ensure_represented_gameobject_use_state_like_cpp(bobber);
            st.owner_guid = Some(player_guid);
            st.fishing_area_level = Some(1);
            st.fishing_roll = Some(50);
        }
        assert!(
            wow_world_entities::use_represented_gameobject_fishing_node_like_cpp(
                &mut session,
                bobber,
                player_guid
            )
        );
        assert_eq!(
            read_skill(&manager, MAP_ID, player_guid, SKILL_FISHING_SKILL_LIKE_CPP),
            expected
        );
    }
}

#[tokio::test]
async fn p2_208_first_aid_linen_bandage_consumes_reagents_and_publishes_343_backpack_slots() {
    const MAP_ID: u32 = 0;
    const SPELL_CRAFT_LINEN: i32 = 3_275;
    const ITEM_LINEN_CLOTH: u32 = 2_589;
    const ITEM_LINEN_BANDAGE: u32 = 1_251;

    let (mut spell_store, misc_store) = build_spell_store(vec![(
        SPELL_CRAFT_LINEN,
        [0; 15],
        db2_eff(
            1,
            SPELL_CRAFT_LINEN,
            SPELL_EFFECT_CREATE_ITEM,
            1,
            0,
            ITEM_LINEN_BANDAGE as i32,
            1,
        ),
    )]);
    Arc::get_mut(&mut spell_store)
        .expect("unique SpellStore Arc")
        .install_effective_cast_costs_like_cpp(
            SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp(
                [SpellReagentsEntry {
                    id: 19_602,
                    spell_id: SPELL_CRAFT_LINEN,
                    reagent: [ITEM_LINEN_CLOTH as i32, 0, 0, 0, 0, 0, 0, 0],
                    reagent_count: [1, 0, 0, 0, 0, 0, 0, 0],
                }],
                [],
            ),
        );

    let item_store = Arc::new(ItemStore::from_records([
        item_record(ITEM_LINEN_CLOTH, 7, 5),
        item_record(ITEM_LINEN_BANDAGE, 0, 7),
    ]));
    let item_stats = Arc::new(ItemStatsStore::from_sparse_and_random_property_templates(
        [
            (ITEM_LINEN_CLOTH, sparse(0, 20, 0, 5, 0)),
            (ITEM_LINEN_BANDAGE, sparse(0, 20, 0, 5, 0)),
        ],
        [],
    ));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_guid = ObjectGuid::create_player(1, 208_02);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(MAP_ID, 0);
        let mut player = Box::new(Player::new(Some(208_02), false));
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(6);
        player.unit_mut().set_level(55);
        player.unit_mut().set_max_health(5_000);
        player.unit_mut().set_health(5_000);
        player.unit_mut().set_death_state(DeathState::Alive);
        player.set_inventory_slot_count(INVENTORY_DEFAULT_SIZE);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(
            h,
            MapKey::new(MAP_ID, 0),
            Position::new(10.0, 10.0, 0.0, 0.0),
        )
        .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        208_02,
        "P2208CRAFT".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.install_realm_send_channel_for_test(realm_tx);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = MAP_ID as u16;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.spell_catalogs.spell_misc_store = Some(misc_store);
        cat.spell_catalogs.spell_duration_store =
            Some(Arc::new(SpellDurationStore::from_entries([])));
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    }
    session.set_item_store(item_store);
    session.set_item_stats_store(item_stats);
    session.set_item_effect_store(Arc::new(ItemEffectStore::from_entries([])));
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
    wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true);
    session.set_state(SessionState::LoggedIn);

    let cloth_guid = add_item(
        &manager,
        MAP_ID,
        player_guid,
        INVENTORY_SLOT_ITEM_START,
        9001,
        ITEM_LINEN_CLOTH,
        2,
    );
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let _ = drain_opcodes(&send_rx);
    let _ = drain_opcodes(&realm_rx);

    let client_meta = SpellCastMetadata {
        from_client: true,
        ..Default::default()
    };

    // Cast 1: Linen Cloth 2 -> 1, Linen Bandage created in 3.4.3 backpack slot 36 (`INVENTORY_SLOT_ITEM_START + 1`).
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        catalogs.id_generators.item.as_ref(),
        catalogs.creature_spawns.as_ref(),
        SPELL_CRAFT_LINEN,
        player_guid,
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, SPELL_CRAFT_LINEN as u32, 1),
        SpellCastVisual::default(),
        SpellTargetData::default(),
        client_meta,
    )
    .await;
    let cast1_inst = drain_opcodes(&send_rx);
    let cast1_realm = drain_opcodes(&realm_rx);
    assert!(
        cast1_inst
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
            .count()
            >= 3,
        "cast 1 must publish reagent stack decrement + created item CREATE + Player InvSlots VALUES"
    );
    let push1 = cast1_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
        .expect("cast 1 ItemPushResult");
    let mut push1_wp = WorldPacket::from_bytes(&push1.1);
    assert_eq!(push1_wp.read_packed_guid().unwrap(), player_guid);
    assert_eq!(push1_wp.read_uint8().unwrap(), INVENTORY_SLOT_BAG_0);
    assert_eq!(
        push1_wp.read_int32().unwrap(),
        i32::from(INVENTORY_SLOT_ITEM_START + 1)
    );
    let (cloth_after_1, bandage_slot_guid, inv_slot_36) = {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        let cloth_cnt = p.inventory_runtime_like_cpp().item_objects()[&cloth_guid].count();
        let b_guid = p.get_item_by_pos(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START + 1);
        let inv_36 = p.active_data().inv_slots[usize::from(INVENTORY_SLOT_ITEM_START + 1)];
        (cloth_cnt, b_guid, inv_36)
    };
    assert_eq!(cloth_after_1, 1);
    let bandage_guid = bandage_slot_guid.expect("Linen Bandage registered in canonical slot 36");
    assert_eq!(inv_slot_36, bandage_guid);

    // Cast 2: Linen Cloth 1 -> 0 (stack destroyed + InvSlots[35] cleared), Linen Bandage merges 1 -> 2.
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        catalogs.id_generators.item.as_ref(),
        catalogs.creature_spawns.as_ref(),
        SPELL_CRAFT_LINEN,
        player_guid,
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, SPELL_CRAFT_LINEN as u32, 2),
        SpellCastVisual::default(),
        SpellTargetData::default(),
        client_meta,
    )
    .await;
    let cast2_inst = drain_opcodes(&send_rx);
    let _ = drain_opcodes(&realm_rx);
    assert!(
        cast2_inst
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
            .count()
            >= 3,
        "cast 2 must publish reagent DESTROY + Player InvSlots[35] clear + bandage count VALUES"
    );
    {
        let mgr = manager.lock().unwrap();
        let p = mgr
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert_eq!(
            p.get_item_by_pos(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START),
            None
        );
        assert!(
            !p.inventory_runtime_like_cpp()
                .inventory_items()
                .contains_key(&INVENTORY_SLOT_ITEM_START)
        );
        assert_eq!(
            p.active_data().inv_slots[usize::from(INVENTORY_SLOT_ITEM_START)],
            ObjectGuid::EMPTY
        );
        assert_eq!(
            p.inventory_runtime_like_cpp().item_objects()[&bandage_guid].count(),
            2
        );
    }

    // Cast 3: 0 Linen Cloth remaining -> rejected with SMSG_CAST_FAILED(Reagents, 2589).
    let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
        &mut session,
        catalogs.id_generators.item.as_ref(),
        catalogs.creature_spawns.as_ref(),
        SPELL_CRAFT_LINEN,
        player_guid,
        ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, SPELL_CRAFT_LINEN as u32, 3),
        SpellCastVisual::default(),
        SpellTargetData::default(),
        client_meta,
    )
    .await;
    let cast3_inst = drain_opcodes(&send_rx);
    let fail = cast3_inst
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::CastFailed as u16)
        .expect("cast 3 must emit CastFailed(Reagents)");
    let mut fail_wp = WorldPacket::from_bytes(&fail.1);
    let _ = fail_wp.read_packed_guid().unwrap();
    let _ = fail_wp.read_int32().unwrap();
    let _ = SpellCastVisual::read(&mut fail_wp).unwrap();
    assert_eq!(
        fail_wp.read_int32().unwrap(),
        SpellCastResult::Reagents as i32
    );
    assert_eq!(fail_wp.read_int32().unwrap(), ITEM_LINEN_CLOTH as i32);
}
